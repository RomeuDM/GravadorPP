use std::path::Path;
use futures_util::StreamExt;
use tokio::io::AsyncWriteExt;

use crate::diarization::{extract_tar_bz2, SHERPA_BIN_URL, SHERPA_EMB_URL, SHERPA_SEG_URL};
use crate::models::WhisperModelInfo;
use crate::paths::AppPaths;

pub fn catalog_models(paths: &AppPaths) -> Vec<WhisperModelInfo> {
    let _ = std::fs::create_dir_all(&paths.models_dir);
    let defs = [
        (
            "tiny-q5_1",
            "Whisper Tiny (Q5_1)",
            "ggml-tiny-q5_1.bin",
            "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-tiny-q5_1.bin",
            32u64,
            "~95 MB",
            "realtime",
            "Ultra-rápido para tempo real em qualquer CPU.",
        ),
        (
            "base-q5_1",
            "Whisper Base (Q5_1)",
            "ggml-base-q5_1.bin",
            "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base-q5_1.bin",
            60,
            "~150 MB",
            "realtime",
            "Equilíbrio ideal para tempo real contínuo em PT-BR.",
        ),
        (
            "small-q5_1",
            "Whisper Small (Q5_1)",
            "ggml-small-q5_1.bin",
            "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small-q5_1.bin",
            190,
            "~380 MB",
            "balanced",
            "Excelente precisão e velocidade em notebooks com Intel Graphics.",
        ),
        (
            "large-v3-turbo-q5_0",
            "Whisper Large v3 Turbo (Q5_0)",
            "ggml-large-v3-turbo-q5_0.bin",
            "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo-q5_0.bin",
            574,
            "~950 MB",
            "robust",
            "Máxima precisão em português. Carregado na memória somente quando você quiser.",
        ),
    ];

    defs.into_iter()
        .map(|(id, name, file, url, mb, ram, role, desc)| {
            let local_path = paths.models_dir.join(file);
            let meta = std::fs::metadata(&local_path).ok();
            let size = meta.map(|m| m.len()).unwrap_or(0);
            WhisperModelInfo {
                id: id.into(),
                name: name.into(),
                file_name: file.into(),
                download_url: url.into(),
                expected_size_mb: mb,
                estimated_ram: ram.into(),
                role: role.into(),
                description: desc.into(),
                is_downloaded: size > 1_000_000,
                actual_size_bytes: size,
                local_path: local_path.to_string_lossy().to_string(),
            }
        })
        .collect()
}

pub fn resolve_model(paths: &AppPaths, preferred_id: &str, fallback_role: Option<&str>) -> Option<WhisperModelInfo> {
    let models = catalog_models(paths);
    if let Some(m) = models.iter().find(|m| m.id == preferred_id && m.is_downloaded) {
        return Some(m.clone());
    }
    if let Some(role) = fallback_role {
        if let Some(m) = models.iter().find(|m| m.role == role && m.is_downloaded) {
            return Some(m.clone());
        }
    }
    models.into_iter().find(|m| m.is_downloaded)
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
