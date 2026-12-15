use std::collections::HashSet;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

use crate::models::{HardwareProfile, TranscriptSegment};

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x08000000;

pub type ProgressCallback = Arc<dyn Fn(u8, String) + Send + Sync>;

pub async fn load_audio_as_16k_mono_f32(
    hw: &HardwareProfile,
    temp_dir: &Path,
    input_path: &Path,
) -> anyhow::Result<Vec<f32>> {
    let input_owned = input_path.to_path_buf();
    let tmp_dir_owned = temp_dir.to_path_buf();
    let ffmpeg = hw.ffmpeg_path.clone();
    let has_ffmpeg = hw.has_ffmpeg;

    tokio::task::spawn_blocking(move || -> anyhow::Result<Vec<f32>> {
        let ext = input_owned
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();

        if ext == "wav" {
            if let Ok(reader) = hound::WavReader::open(&input_owned) {
                let sp = reader.spec();
                if sp.sample_rate == 16_000 || !has_ffmpeg {
                    return load_wav_as_16k_mono_f32(&input_owned);
                }
            } else {
                return load_wav_as_16k_mono_f32(&input_owned);
            }
        }

        if !has_ffmpeg {
            anyhow::bail!("FFmpeg necessário para decodificar arquivo {ext}.");
        }

        let tmp_wav = tmp_dir_owned.join(format!("asr_{}.wav", uuid::Uuid::new_v4().simple()));
        let mut cmd = Command::new(&ffmpeg);
        cmd.args([
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-i",
            &input_owned.to_string_lossy(),
            "-vn",
            "-ac",
            "1",
            "-ar",
            "16000",
            "-c:a",
            "pcm_s16le",
            &tmp_wav.to_string_lossy(),
        ]);
        #[cfg(target_os = "windows")]
        cmd.creation_flags(CREATE_NO_WINDOW);

        let out = cmd.output()?;
        if !out.status.success() || !tmp_wav.exists() {
            let _ = std::fs::remove_file(&tmp_wav);
            anyhow::bail!(
                "FFmpeg falhou ao preparar áudio para transcrição: {}",
                String::from_utf8_lossy(&out.stderr)
            );
        }
        let res = load_wav_as_16k_mono_f32(&tmp_wav);
        let _ = std::fs::remove_file(&tmp_wav);
        res
    })
    .await?
}

fn normalize_text_key(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric() || c.is_whitespace())
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn collapse_internal_repetition(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.len() < 8 {
        return text.trim().to_string();
    }
    for n in 2..=6 {
        if words.len() >= n * 3 {
            let pattern = &words[0..n];
            let mut count = 0usize;
            for chunk in words.chunks_exact(n) {
                if chunk == pattern {
                    count += 1;
                } else {
                    break;
                }
            }
            if count >= 3 {
                return pattern.join(" ");
            }
        }
    }
    text.trim().to_string()
}

pub fn deduplicate_repetitive_segments(segments: Vec<TranscriptSegment>) -> Vec<TranscriptSegment> {
    if segments.is_empty() {
        return segments;
    }
    let mut cleaned: Vec<TranscriptSegment> = Vec::with_capacity(segments.len());
    let mut last_key = String::new();
    let mut consecutive_same = 0usize;
    let mut last_start = -100.0f64;
    let mut recent_keys: Vec<(String, f64)> = Vec::new();

    for mut seg in segments {
        seg.text = collapse_internal_repetition(&seg.text);
        let key = normalize_text_key(&seg.text);
        if key.is_empty() {
            continue;
        }

        if key == last_key {
            consecutive_same += 1;
            let dt = (seg.start - last_start).abs();
            if consecutive_same >= 1 && ((24.0..=35.0).contains(&dt) || consecutive_same >= 2) {
                last_start = seg.start;
                continue;
            }
        } else {
            let is_periodic_echo = recent_keys.iter().rev().take(3).any(|(rk, rt)| {
                rk == &key && (25.0..=34.0).contains(&(seg.start - *rt).abs())
            });
            if is_periodic_echo && key.split_whitespace().count() >= 2 {
                last_start = seg.start;
                last_key = key;
                consecutive_same = 1;
                continue;
            }
            last_key = key.clone();
            consecutive_same = 0;
        }

        last_start = seg.start;
        recent_keys.push((key, seg.start));
        if recent_keys.len() > 8 {
            recent_keys.remove(0);
        }
        cleaned.push(seg);
    }

    let unique_count: HashSet<String> = cleaned.iter().map(|s| normalize_text_key(&s.text)).collect();
    if cleaned.len() >= 4 && unique_count.len() == 1 {
        cleaned.truncate(1);
    }

    cleaned
}

fn load_wav_as_16k_mono_f32(path: &Path) -> anyhow::Result<Vec<f32>> {
    let mut reader = hound::WavReader::open(path)?;
    let spec = reader.spec();
    let ch = spec.channels.max(1) as usize;
    let sr = spec.sample_rate.max(1);

    let raw_f32: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => reader.samples::<f32>().filter_map(Result::ok).collect(),
        hound::SampleFormat::Int => {
            let max_val = ((1i64 << (spec.bits_per_sample.saturating_sub(1))) as f32).max(1.0);
            reader
                .samples::<i32>()
                .filter_map(Result::ok)
                .map(|s| s as f32 / max_val)
                .collect()
        }
    };

    let mono: Vec<f32> = if ch == 1 {
        raw_f32
    } else {
        raw_f32
            .chunks_exact(ch)
            .map(|frame| frame.iter().sum::<f32>() / ch as f32)
            .collect()
    };

    if sr == 16_000 {
        return Ok(mono);
    }

    let out_len = ((mono.len() as f64) * 16_000.0 / sr as f64).round() as usize;
    if out_len == 0 || mono.is_empty() {
        return Ok(Vec::new());
    }
    let ratio = sr as f64 / 16_000.0;
    let mut resampled = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let src_pos = i as f64 * ratio;
        let idx = (src_pos as usize).min(mono.len() - 1);
        let next = (idx + 1).min(mono.len() - 1);
        let frac = (src_pos - idx as f64) as f32;
        resampled.push(mono[idx] * (1.0 - frac) + mono[next] * frac);
    }
    Ok(resampled)
}
