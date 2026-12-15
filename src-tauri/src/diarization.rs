use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

use crate::asr_utils::load_audio_as_16k_mono_f32;
use crate::audio_preprocess::{self, PreprocessConfig};
use crate::models::{DiarizationStatus, HardwareProfile, TranscriptSegment};
use crate::paths::AppPaths;
use crate::sherpa_asr;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x08000000;

pub const SHERPA_BIN_URL: &str = "https://github.com/k2-fsa/sherpa-onnx/releases/download/v2.0.4/sherpa-onnx-v2.0.4-win-x64-shared-MT-Release-no-tts.tar.bz2";
pub const SHERPA_SEG_URL: &str = "https://github.com/k2-fsa/sherpa-onnx/releases/download/speaker-segmentation-models/sherpa-onnx-pyannote-segmentation-3-0.tar.bz2";
pub const SHERPA_EMB_URL: &str = "https://github.com/k2-fsa/sherpa-onnx/releases/download/speaker-recongition-models/3dspeaker_speech_campplus_sv_en_voxceleb_16k.onnx";

#[derive(Debug, Clone)]
pub struct DiarizationSpan {
    pub start: f64,
    pub end: f64,
    pub speaker: String,
}

pub fn get_diarization_status(paths: &AppPaths) -> DiarizationStatus {
    let bin = find_in_dir(&paths.diarization_dir, "sherpa-onnx-offline-speaker-diarization.exe");
    let seg = find_seg_model(&paths.diarization_dir);
    let emb = paths
        .diarization_dir
        .join("3dspeaker_speech_campplus_sv_en_voxceleb_16k.onnx");

    let is_installed = bin.is_some() && seg.is_some() && emb.exists();

    DiarizationStatus {
        is_installed,
        binary_path: bin.map(|p| p.to_string_lossy().to_string()).unwrap_or_default(),
        seg_model_path: seg.map(|p| p.to_string_lossy().to_string()).unwrap_or_default(),
        emb_model_path: if emb.exists() {
            emb.to_string_lossy().to_string()
        } else {
            String::new()
        },
        expected_size_mb: 66,
    }
}

#[allow(clippy::too_many_arguments)]
pub async fn run_diarization_with_control(
    paths: &AppPaths,
    hw: &HardwareProfile,
    input_audio_path: &Path,
    preprocess_cfg: &PreprocessConfig,
    cluster_threshold: f32,
    num_speakers: i32,
    threads_override: usize,
    cancel: Arc<AtomicBool>,
) -> anyhow::Result<Vec<DiarizationSpan>> {
    if cancel.load(Ordering::Relaxed) {
        anyhow::bail!("CANCELLED");
    }
    let status = get_diarization_status(paths);
    if !status.is_installed {
        anyhow::bail!("Diarização Sherpa-ONNX não instalada.");
    }

    let mut samples = load_audio_as_16k_mono_f32(hw, &paths.temp_dir, input_audio_path).await?;
    if samples.len() < 8_000 {
        return Ok(Vec::new());
    }
    if cancel.load(Ordering::Relaxed) {
        anyhow::bail!("CANCELLED");
    }

    audio_preprocess::preprocess_pcm_16k_with_config(&mut samples, preprocess_cfg);
    let prepared_wav = paths
        .temp_dir
        .join(format!("diar_prep_{}.wav", uuid::Uuid::new_v4().simple()));
    audio_preprocess::write_16k_mono_wav(&prepared_wav, &samples)?;

    let threads = if threads_override > 0 {
        threads_override.clamp(1, 32).to_string()
    } else {
        hw.recommended_threads.clamp(2, 6).to_string()
    };
    let thr = cluster_threshold.clamp(0.30, 0.90);
    let mut args = vec![
        format!("--segmentation.pyannote-model={}", status.seg_model_path),
        format!("--embedding.model={}", status.emb_model_path),
        format!("--clustering.cluster-threshold={thr:.2}"),
        "--min-duration-on=0.25".into(),
        "--min-duration-off=0.45".into(),
        format!("--segmentation.num-threads={threads}"),
        format!("--embedding.num-threads={threads}"),
    ];
    if num_speakers >= 2 {
        args.push(format!("--clustering.num-clusters={}", num_speakers.clamp(2, 10)));
    }
    args.push(prepared_wav.to_string_lossy().to_string());

    let mut cmd = tokio::process::Command::new(&status.binary_path);
    cmd.args(&args);
    cmd.stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            let _ = std::fs::remove_file(&prepared_wav);
            anyhow::bail!("Falha ao iniciar diarização Sherpa-ONNX: {e}");
        }
    };

    let out_res = sherpa_asr::wait_child_with_cancel(child, cancel).await;
    let _ = std::fs::remove_file(&prepared_wav);

    let out = out_res?;
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );

    if !out.status.success() {
        anyhow::bail!("Diarização Sherpa-ONNX falhou: {}", combined.trim());
    }

    Ok(parse_diarization_output(&combined))
}

pub fn run_diarization(
    paths: &AppPaths,
    wav_16k_mono_path: &Path,
) -> anyhow::Result<Vec<DiarizationSpan>> {
    let status = get_diarization_status(paths);
    if !status.is_installed {
        anyhow::bail!("Diarização Sherpa-ONNX não instalada.");
    }

    let mut cmd = Command::new(&status.binary_path);
    cmd.args([
        &format!("--segmentation.pyannote-model={}", status.seg_model_path),
        &format!("--embedding.model={}", status.emb_model_path),
        "--clustering.cluster-threshold=0.58",
        "--min-duration-on=0.25",
        "--min-duration-off=0.45",
        "--segmentation.num-threads=4",
        "--embedding.num-threads=4",
        &wav_16k_mono_path.to_string_lossy(),
    ]);
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let out = cmd.output()?;
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );

    if !out.status.success() {
        anyhow::bail!("Sherpa-ONNX falhou: {combined}");
    }

    Ok(parse_diarization_output(&combined))
}

pub fn assign_speakers_to_segments(
    segments: &mut [TranscriptSegment],
    spans: &[DiarizationSpan],
    prefix: Option<&str>,
) {
    if spans.is_empty() {
        return;
    }

    for seg in segments.iter_mut() {
        let mut best_speaker: Option<&str> = None;
        let mut best_overlap = 0.0f64;

        for sp in spans {
            let ov = seg.end.min(sp.end) - seg.start.max(sp.start);
            if ov > best_overlap {
                best_overlap = ov;
                best_speaker = Some(&sp.speaker);
            }
        }

        // Se não houve sobreposição direta, pega o span mais próximo dentro de 1.5s da borda/centro
        if best_speaker.is_none() {
            let mid = (seg.start + seg.end) * 0.5;
            if let Some(nearest) = spans.iter().min_by(|a, b| {
                let da = if mid < a.start {
                    a.start - mid
                } else if mid > a.end {
                    mid - a.end
                } else {
                    0.0
                };
                let db = if mid < b.start {
                    b.start - mid
                } else if mid > b.end {
                    mid - b.end
                } else {
                    0.0
                };
                da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
            }) {
                let dist = if mid < nearest.start {
                    nearest.start - mid
                } else if mid > nearest.end {
                    mid - nearest.end
                } else {
                    0.0
                };
                if dist <= 1.5 {
                    best_speaker = Some(&nearest.speaker);
                }
            }
        }

        if let Some(sp) = best_speaker {
            seg.speaker = Some(match prefix {
                Some(p) => format!("{p} • {sp}"),
                None => sp.to_string(),
            });
        }
    }
}

pub fn parse_diarization_output(text: &str) -> Vec<DiarizationSpan> {
    let mut spans = Vec::new();
    for line in text.lines() {
        let l = line.trim();
        // Formatos comuns do sherpa-onnx: "0.240 -- 2.180 speaker_00" ou "0.240 -- 2.180 speaker 0"
        if let Some((left, right)) = l.split_once("--") {
            let start_opt = left.trim().split_whitespace().last().and_then(|s| s.parse::<f64>().ok());
            let mut right_parts = right.split_whitespace();
            let end_opt = right_parts.next().and_then(|s| s.parse::<f64>().ok());
            let spk_raw = right_parts.collect::<Vec<_>>().join(" ");

            if let (Some(start), Some(end)) = (start_opt, end_opt) {
                if !spk_raw.is_empty() {
                    let num = spk_raw
                        .chars()
                        .filter(|c| c.is_ascii_digit())
                        .collect::<String>()
                        .parse::<usize>()
                        .unwrap_or(0);
                    spans.push(DiarizationSpan {
                        start,
                        end,
                        speaker: format!("Falante {}", num + 1),
                    });
                }
            }
        }
    }
    spans
}

fn find_seg_model(dir: &Path) -> Option<PathBuf> {
    let int8 = find_in_dir(dir, "model.int8.onnx");
    if int8.is_some() {
        return int8;
    }
    find_in_dir(dir, "model.onnx")
}

fn find_in_dir(dir: &Path, filename: &str) -> Option<PathBuf> {
    if !dir.exists() {
        return None;
    }
    let entries = std::fs::read_dir(dir).ok()?;
    for e in entries.flatten() {
        let p = e.path();
        if p.is_file() {
            if let Some(n) = p.file_name().and_then(|s| s.to_str()) {
                if n.eq_ignore_ascii_case(filename) {
                    return Some(p);
                }
            }
        } else if p.is_dir() {
            if let Some(found) = find_in_dir(&p, filename) {
                return Some(found);
            }
        }
    }
    None
}

pub fn extract_tar_bz2(archive_path: &Path, dest_dir: &Path) -> anyhow::Result<()> {
    std::fs::create_dir_all(dest_dir)?;
    let mut cmd = Command::new("tar.exe");
    cmd.args([
        "-xjf",
        &archive_path.to_string_lossy(),
        "-C",
        &dest_dir.to_string_lossy(),
    ]);
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let out = cmd.output()?;
    if !out.status.success() {
        anyhow::bail!(
            "Falha ao extrair arquivo {}: {}",
            archive_path.display(),
            String::from_utf8_lossy(&out.stderr)
        );
    }
    Ok(())
}
