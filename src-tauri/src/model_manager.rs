use std::path::Path;
use futures_util::StreamExt;
use tokio::io::AsyncWriteExt;

use crate::asr_registry::{self, AsrDownloadSource};
use crate::cohere_engine;
use crate::diarization::{extract_tar_bz2, SHERPA_BIN_URL, SHERPA_EMB_URL, SHERPA_SEG_URL};
use crate::models::WhisperModelInfo;
use crate::paths::AppPaths;
use crate::sherpa_asr;

pub fn catalog_models(paths: &AppPaths) -> Vec<WhisperModelInfo> {
    asr_registry::build_catalog(paths)
}

pub fn resolve_model(paths: &AppPaths, preferred_id: &str, fallback_role: Option<&str>) -> Option<WhisperModelInfo> {
    let models = catalog_models(paths);
    if let Some(m) = models.iter().find(|m| m.id == preferred_id && m.is_downloaded) {
        return Some(m.clone());
    }
    if let Some(role) = fallback_role {
        if role == "realtime" {
            if let Some(m) = models.iter().find(|m| m.supports_realtime && m.is_downloaded) {
                return Some(m.clone());
            }
        }
        if let Some(m) = models.iter().find(|m| m.role == role && m.is_downloaded) {
            return Some(m.clone());
        }
    }
    models.into_iter().find(|m| m.is_downloaded)
}

pub fn resolve_realtime_model(paths: &AppPaths, preferred_id: &str) -> Option<WhisperModelInfo> {
    let models = catalog_models(paths);
    if let Some(m) = models
        .iter()
        .find(|m| m.id == preferred_id && m.is_downloaded && m.supports_realtime)
    {
        return Some(m.clone());
    }
    models
        .into_iter()
        .find(|m| m.is_downloaded && m.supports_realtime)
}

pub async fn download_model_by_id<F>(
    paths: &AppPaths,
    model: &WhisperModelInfo,
    on_progress: F,
) -> anyhow::Result<()>
where
    F: Fn(f64, u64, u64) + Send + Sync + Clone,
{
    let spec = asr_registry::find_spec(&model.id)
        .ok_or_else(|| anyhow::anyhow!("Modelo desconhecido: {}", model.id))?;
    match spec.source {
        AsrDownloadSource::SingleFile(url) => {
            download_file_with_progress(url, Path::new(&model.local_path), spec.expected_size_mb, on_progress).await
        }
        AsrDownloadSource::TarBz2Ort(_) => download_cohere_model_bundle(paths, model, on_progress).await,
        AsrDownloadSource::TarBz2Sherpa(_) => download_sherpa_tarball_model(paths, model, on_progress).await,
        AsrDownloadSource::HfFilesSherpa { base_url, files } => {
            download_hf_files_sherpa_model(paths, Path::new(&model.local_path), spec.expected_size_mb, base_url, files, on_progress).await
        }
    }
}

pub async fn download_file_with_progress<F>(
    url: &str,
    dest_path: &Path,
    expected_mb: u64,
    on_progress: F,
) -> anyhow::Result<()>
where
    F: Fn(f64, u64, u64) + Send + Sync,
{
    if let Some(parent) = dest_path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let tmp_path = dest_path.with_extension("downloading");

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(1800))
        .build()?;
    let resp = client.get(url).send().await?.error_for_status()?;
    let total = resp.content_length().unwrap_or(expected_mb * 1024 * 1024);

    let mut file = tokio::fs::File::create(&tmp_path).await?;
    let mut stream = resp.bytes_stream();
    let mut downloaded: u64 = 0;
    let mut last_emit = std::time::Instant::now();

    while let Some(chunk) = stream.next().await {
        let bytes = chunk?;
        file.write_all(&bytes).await?;
        downloaded += bytes.len() as u64;

        if last_emit.elapsed().as_millis() >= 150 || downloaded >= total {
            last_emit = std::time::Instant::now();
            let pct = if total > 0 {
                (downloaded as f64 / total as f64 * 100.0).clamp(0.0, 100.0)
            } else {
                0.0
            };
            on_progress(pct, downloaded, total);
        }
    }
    file.flush().await?;
    drop(file);

    tokio::fs::rename(&tmp_path, dest_path).await?;
    on_progress(100.0, downloaded, downloaded);
    Ok(())
}

pub async fn install_diarization_bundle<F>(paths: &AppPaths, on_progress: F) -> anyhow::Result<()>
where
    F: Fn(f64, &str) + Send + Sync + Clone,
{
    tokio::fs::create_dir_all(&paths.diarization_dir).await?;
    let bin_archive = paths.temp_dir.join("sherpa-bin.tar.bz2");
    let seg_archive = paths.temp_dir.join("sherpa-seg.tar.bz2");
    let emb_file = paths
        .diarization_dir
        .join("3dspeaker_speech_campplus_sv_en_voxceleb_16k.onnx");

    let p1 = on_progress.clone();
    download_file_with_progress(SHERPA_BIN_URL, &bin_archive, 32, move |pct, _, _| {
        p1(pct * 0.45, "Baixando runtime Sherpa-ONNX...");
    })
    .await?;

    on_progress(48.0, "Extraindo runtime Sherpa-ONNX...");
    extract_tar_bz2(&bin_archive, &paths.diarization_dir)?;
    let _ = tokio::fs::remove_file(&bin_archive).await;

    let p2 = on_progress.clone();
    download_file_with_progress(SHERPA_SEG_URL, &seg_archive, 6, move |pct, _, _| {
        p2(50.0 + pct * 0.15, "Baixando modelo de segmentação Pyannote...");
    })
    .await?;

    on_progress(68.0, "Extraindo segmentação...");
    extract_tar_bz2(&seg_archive, &paths.diarization_dir)?;
    let _ = tokio::fs::remove_file(&seg_archive).await;

    let p3 = on_progress.clone();
    download_file_with_progress(SHERPA_EMB_URL, &emb_file, 29, move |pct, _, _| {
        p3(70.0 + pct * 0.30, "Baixando extrator de voz 3D-Speaker...");
    })
    .await?;

    on_progress(100.0, "Diarização pronta!");
    Ok(())
}

pub async fn download_cohere_model_bundle<F>(
    paths: &AppPaths,
    model: &WhisperModelInfo,
    on_progress: F,
) -> anyhow::Result<()>
where
    F: Fn(f64, u64, u64) + Send + Sync + Clone,
{
    tokio::fs::create_dir_all(&paths.models_dir).await?;
    let archive = paths.temp_dir.join(format!("{}.tar.bz2", model.id));
    let expected_bytes = model.expected_size_mb * 1024 * 1024;

    let p1 = on_progress.clone();
    download_file_with_progress(
        &model.download_url,
        &archive,
        model.expected_size_mb,
        move |pct, dl, tot| {
            p1(pct * 0.75, dl, tot);
        },
    )
    .await?;

    on_progress(76.0, expected_bytes, expected_bytes);
    extract_tar_bz2(&archive, &paths.models_dir)?;
    let _ = tokio::fs::remove_file(&archive).await;

    if cohere_engine::find_onnxruntime_dll(paths).is_none() {
        tokio::fs::create_dir_all(&paths.diarization_dir).await?;
        let ort_archive = paths.temp_dir.join("sherpa-ort-runtime.tar.bz2");
        let p2 = on_progress.clone();
        download_file_with_progress(SHERPA_BIN_URL, &ort_archive, 32, move |pct, dl, tot| {
            p2(78.0 + pct * 0.18, dl, tot);
        })
        .await?;
        extract_tar_bz2(&ort_archive, &paths.diarization_dir)?;
        let _ = tokio::fs::remove_file(&ort_archive).await;
    }

    on_progress(100.0, expected_bytes, expected_bytes);
    Ok(())
}

async fn ensure_sherpa_offline_runtime<F>(
    paths: &AppPaths,
    start_pct: f64,
    span_pct: f64,
    expected_total_bytes: u64,
    on_progress: F,
) -> anyhow::Result<()>
where
    F: Fn(f64, u64, u64) + Send + Sync + Clone,
{
    if sherpa_asr::find_sherpa_offline_bin(paths).is_some() {
        return Ok(());
    }
    tokio::fs::create_dir_all(&paths.diarization_dir).await?;
    let runtime_archive = paths.temp_dir.join("sherpa-offline-runtime.tar.bz2");
    let p = on_progress.clone();
    download_file_with_progress(SHERPA_BIN_URL, &runtime_archive, 32, move |pct, _, _| {
        p(start_pct + pct * span_pct / 100.0, expected_total_bytes, expected_total_bytes);
    })
    .await?;
    extract_tar_bz2(&runtime_archive, &paths.diarization_dir)?;
    let _ = tokio::fs::remove_file(&runtime_archive).await;
    Ok(())
}

pub async fn download_sherpa_tarball_model<F>(
    paths: &AppPaths,
    model: &WhisperModelInfo,
    on_progress: F,
) -> anyhow::Result<()>
where
    F: Fn(f64, u64, u64) + Send + Sync + Clone,
{
    tokio::fs::create_dir_all(&paths.models_dir).await?;
    let archive = paths.temp_dir.join(format!("{}.tar.bz2", model.id));
    let expected_bytes = model.expected_size_mb * 1024 * 1024;

    let p1 = on_progress.clone();
    download_file_with_progress(
        &model.download_url,
        &archive,
        model.expected_size_mb,
        move |pct, dl, tot| {
            p1(pct * 0.78, dl, tot);
        },
    )
    .await?;

    on_progress(79.0, expected_bytes, expected_bytes);
    extract_tar_bz2(&archive, &paths.models_dir)?;
    let _ = tokio::fs::remove_file(&archive).await;

    ensure_sherpa_offline_runtime(paths, 80.0, 19.0, expected_bytes, on_progress.clone()).await?;
    on_progress(100.0, expected_bytes, expected_bytes);
    Ok(())
}

async fn download_hf_files_sherpa_model<F>(
    paths: &AppPaths,
    dest_dir: &Path,
    expected_size_mb: u64,
    base_url: &str,
    files: &[(&str, u64)],
    on_progress: F,
) -> anyhow::Result<()>
where
    F: Fn(f64, u64, u64) + Send + Sync + Clone,
{
    tokio::fs::create_dir_all(dest_dir).await?;
    let total_expected_bytes = expected_size_mb * 1024 * 1024;
    let base_url = base_url.trim_end_matches('/');
    let mut completed_bytes: u64 = 0;

    for &(fname, est_mb) in files {
        let url = format!("{base_url}/{fname}");
        let dest_file = dest_dir.join(fname);
        let p_file = on_progress.clone();
        let base_done = completed_bytes;
        download_file_with_progress(&url, &dest_file, est_mb, move |_, dl, _| {
            let cur_total = base_done.saturating_add(dl);
            let pct = (cur_total as f64 / total_expected_bytes.max(1) as f64 * 92.0).clamp(0.0, 92.0);
            p_file(pct, cur_total, total_expected_bytes);
        })
        .await?;
        let actual_len = tokio::fs::metadata(&dest_file)
            .await
            .map(|m| m.len())
            .unwrap_or(est_mb * 1024 * 1024);
        completed_bytes = completed_bytes.saturating_add(actual_len);
    }

    ensure_sherpa_offline_runtime(paths, 92.0, 7.0, total_expected_bytes, on_progress.clone())
        .await?;
    on_progress(100.0, total_expected_bytes, total_expected_bytes);
    Ok(())
}
