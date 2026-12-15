use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

#[cfg(target_os = "windows")]
#[allow(unused_imports)]
use std::os::windows::process::CommandExt;

use crate::asr_registry::AsrRunOptions;
use crate::asr_utils::{deduplicate_repetitive_segments, load_audio_as_16k_mono_f32, ProgressCallback};
use crate::audio_editor;
use crate::audio_preprocess;
use crate::models::{HardwareProfile, TranscriptSegment};
use crate::paths::AppPaths;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x08000000;

pub fn find_sherpa_offline_bin(paths: &AppPaths) -> Option<PathBuf> {
    for base in [&paths.diarization_dir, &paths.models_dir] {
        if let Some(p) =
            find_file_recursive(base, |name| name.eq_ignore_ascii_case("sherpa-onnx-offline.exe"))
        {
            return Some(p);
        }
    }
    None
}

pub fn find_sherpa_online_bin(paths: &AppPaths) -> Option<PathBuf> {
    for base in [&paths.diarization_dir, &paths.models_dir] {
        if let Some(p) = find_file_recursive(base, |name| name.eq_ignore_ascii_case("sherpa-onnx.exe"))
        {
            return Some(p);
        }
    }
    None
}

pub fn resolve_parakeet_files(dir: &Path) -> Option<(PathBuf, PathBuf, PathBuf, PathBuf)> {
    let enc = find_file_recursive(dir, |name| {
        let low = name.to_ascii_lowercase();
        low.contains("encoder") && low.ends_with(".onnx")
    })?;
    let dec = find_file_recursive(dir, |name| {
        let low = name.to_ascii_lowercase();
        low.contains("decoder") && low.ends_with(".onnx")
    })?;
    let joiner = find_file_recursive(dir, |name| {
        let low = name.to_ascii_lowercase();
        low.contains("joiner") && low.ends_with(".onnx")
    })?;
    let tok = find_file_recursive(dir, |name| name.eq_ignore_ascii_case("tokens.txt"))?;
    Some((enc, dec, joiner, tok))
}

pub fn resolve_cohere_2b_files(dir: &Path) -> Option<(PathBuf, PathBuf, PathBuf)> {
    let enc = find_file_recursive(dir, |name| name.eq_ignore_ascii_case("encoder.onnx"))?;
    let enc_data = find_file_recursive(dir, |name| name.eq_ignore_ascii_case("encoder.onnx.data"))?;
    let dec = find_file_recursive(dir, |name| name.eq_ignore_ascii_case("decoder.onnx"))?;
    let dec_data = find_file_recursive(dir, |name| name.eq_ignore_ascii_case("decoder.onnx.data"))?;
    let tok = find_file_recursive(dir, |name| name.eq_ignore_ascii_case("tokens.txt"))?;

    let enc_ok = std::fs::metadata(&enc_data).map(|m| m.len() > 10_000_000).unwrap_or(false);
    let dec_ok = std::fs::metadata(&dec_data).map(|m| m.len() > 1_000_000).unwrap_or(false);
    if !enc_ok || !dec_ok {
        return None;
    }
    Some((enc, dec, tok))
}

pub fn dir_total_bytes(dir: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    let mut sum = 0u64;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            sum = sum.saturating_add(dir_total_bytes(&p));
        } else if let Ok(m) = std::fs::metadata(&p) {
            sum = sum.saturating_add(m.len());
        }
    }
    sum
}

pub async fn transcribe_file_with_control(
    paths: &AppPaths,
    hw: &HardwareProfile,
    engine: &str,
    model_id: &str,
    model_dir: &Path,
    input_path: &Path,
    language: &str,
    cancel: Arc<AtomicBool>,
    on_progress: ProgressCallback,
) -> anyhow::Result<Vec<TranscriptSegment>> {
    if cancel.load(Ordering::Relaxed) {
        anyhow::bail!("CANCELLED");
    }
    on_progress(2, format!("Preparando áudio para {model_id}..."));
    let samples = load_audio_as_16k_mono_f32(hw, &paths.temp_dir, input_path).await?;
    transcribe_pcm_via_cli(
        paths,
        hw,
        engine,
        model_id,
        model_dir,
        &samples,
        language,
        &AsrRunOptions::default(),
        cancel,
        on_progress,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn transcribe_pcm_via_cli(
    paths: &AppPaths,
    hw: &HardwareProfile,
    engine: &str,
    _model_id: &str,
    model_dir: &Path,
    samples: &[f32],
    language: &str,
    opts: &AsrRunOptions,
    cancel: Arc<AtomicBool>,
    on_progress: ProgressCallback,
) -> anyhow::Result<Vec<TranscriptSegment>> {
    if cancel.load(Ordering::Relaxed) {
        anyhow::bail!("CANCELLED");
    }
    if samples.is_empty() {
        return Ok(Vec::new());
    }

    let is_online = engine == "sherpa-online-transducer";
    let bin_path = if is_online {
        find_sherpa_online_bin(paths).ok_or_else(|| {
            anyhow::anyhow!("sherpa-onnx.exe não encontrado. Reinstale o modelo em Configurações.")
        })?
    } else {
        find_sherpa_offline_bin(paths).ok_or_else(|| {
            anyhow::anyhow!("sherpa-onnx-offline.exe não encontrado. Reinstale o modelo em Configurações.")
        })?
    };

    let sr = 16_000usize;
    let total_sec = samples.len() as f64 / sr as f64;
    let max_win = opts.speech_window_max_sec.clamp(8.0, 30.0);
    let windows = if total_sec <= 6.5 {
        vec![(0usize, samples.len())]
    } else {
        let detected = audio_editor::detect_speech_windows_pcm(samples, 1.0, 2.0, max_win);
        if detected.is_empty() {
            vec![(0usize, samples.len())]
        } else {
            detected
        }
    };

    let threads = if opts.threads > 0 {
        opts.threads.clamp(1, 32).to_string()
    } else {
        hw.recommended_threads.clamp(1, 8).to_string()
    };
    let lang = map_cohere_language(language);
    let decoding = if opts.decoding_method == "modified_beam_search" {
        "modified_beam_search"
    } else {
        "greedy_search"
    };

    let mut base_args: Vec<String> = Vec::new();
    match engine {
        "sherpa-parakeet" | "sherpa-offline-transducer" => {
            let (enc, dec, joiner, tok) = resolve_parakeet_files(model_dir).ok_or_else(|| {
                anyhow::anyhow!("Arquivos do Parakeet incompletos em {}", model_dir.display())
            })?;
            base_args.push("--model-type=nemo_transducer".into());
            base_args.push(format!("--tokens={}", tok.to_string_lossy()));
            base_args.push(format!("--encoder={}", enc.to_string_lossy()));
            base_args.push(format!("--decoder={}", dec.to_string_lossy()));
            base_args.push(format!("--joiner={}", joiner.to_string_lossy()));
            base_args.push(format!("--decoding-method={decoding}"));
            base_args.push(format!("--num-threads={threads}"));
        }
        "sherpa-online-transducer" => {
            let (enc, dec, joiner, tok) = resolve_parakeet_files(model_dir).ok_or_else(|| {
                anyhow::anyhow!("Arquivos do Nemotron incompletos em {}", model_dir.display())
            })?;
            base_args.push(format!("--tokens={}", tok.to_string_lossy()));
            base_args.push(format!("--encoder={}", enc.to_string_lossy()));
            base_args.push(format!("--decoder={}", dec.to_string_lossy()));
            base_args.push(format!("--joiner={}", joiner.to_string_lossy()));
            base_args.push(format!("--decoding-method={decoding}"));
            base_args.push(format!("--num-threads={threads}"));
        }
        "sherpa-cohere-2b" | "sherpa-offline-cohere" => {
            let (enc, dec, tok) = resolve_cohere_2b_files(model_dir).ok_or_else(|| {
                anyhow::anyhow!(
                    "Arquivos do Cohere Transcribe 2.0 (2B) incompletos em {}",
                    model_dir.display()
                )
            })?;
            base_args.push(format!("--tokens={}", tok.to_string_lossy()));
            base_args.push(format!("--cohere-transcribe-encoder={}", enc.to_string_lossy()));
            base_args.push(format!("--cohere-transcribe-decoder={}", dec.to_string_lossy()));
            base_args.push(format!("--cohere-transcribe-language={lang}"));
            base_args.push(format!("--cohere-transcribe-use-punct={}", opts.cohere_use_punct));
            base_args.push(format!("--cohere-transcribe-use-itn={}", opts.cohere_use_itn));
            base_args.push(format!("--decoding-method={decoding}"));
            base_args.push(format!("--num-threads={threads}"));
        }
        _ => anyhow::bail!("Engine Sherpa desconhecido: {engine}"),
    }

    let valid_windows: Vec<(usize, usize)> = windows
        .into_iter()
        .filter(|(s, e)| *e > *s + (sr / 6))
        .collect();
    if valid_windows.is_empty() {
        return Ok(Vec::new());
    }

    let batches: Vec<&[(usize, usize)]> = valid_windows.chunks(8).collect();
    let total_batches = batches.len().max(1);
    let mut all_segments = Vec::new();
    let label = match engine {
        "sherpa-cohere-2b" | "sherpa-offline-cohere" => "Cohere 2B",
        "sherpa-online-transducer" => "Nemotron 3.5",
        _ => "Parakeet",
    };

    for (batch_idx, batch) in batches.into_iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            anyhow::bail!("CANCELLED");
        }

        let pct = ((batch_idx as f64 / total_batches as f64) * 86.0 + 6.0)
            .round()
            .clamp(6.0, 94.0) as u8;
        on_progress(
            pct,
            format!("{label}: lote {}/{} • {}%", batch_idx + 1, total_batches, pct),
        );

        let mut wav_paths: Vec<PathBuf> = Vec::with_capacity(batch.len());
        let mut batch_times: Vec<(f64, f64)> = Vec::with_capacity(batch.len());
        for (i, &(s_idx, e_idx)) in batch.iter().enumerate() {
            let tmp_wav = paths
                .temp_dir
                .join(format!("sh_{}_{}.wav", uuid::Uuid::new_v4().simple(), i));
            audio_preprocess::write_16k_mono_wav(&tmp_wav, &samples[s_idx..e_idx])?;
            wav_paths.push(tmp_wav);
            batch_times.push((
                ((s_idx as f64 / sr as f64) * 100.0).round() / 100.0,
                ((e_idx as f64 / sr as f64) * 100.0).round() / 100.0,
            ));
        }

        let mut cmd = tokio::process::Command::new(&bin_path);
        cmd.args(&base_args);
        for p in &wav_paths {
            cmd.arg(p.to_string_lossy().as_ref());
        }
        cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
        #[cfg(target_os = "windows")]
        cmd.creation_flags(CREATE_NO_WINDOW);

        let child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                cleanup_temp_wavs(&wav_paths);
                return Err(anyhow::anyhow!("Falha ao iniciar executável Sherpa-ONNX: {e}"));
            }
        };

        let out_res = wait_child_with_cancel(child, cancel.clone()).await;
        cleanup_temp_wavs(&wav_paths);

        let output = out_res?;
        if !output.status.success() {
            let stderr_txt = String::from_utf8_lossy(&output.stderr);
            anyhow::bail!("Sherpa-ONNX ASR falhou: {}", stderr_txt.trim());
        }

        let stdout_txt = String::from_utf8_lossy(&output.stdout);
        let texts = parse_sherpa_stdout_json_lines(&stdout_txt);
        for (idx, txt) in texts.into_iter().enumerate() {
            if txt.is_empty() {
                continue;
            }
            if let Some(&(start, end)) = batch_times.get(idx) {
                all_segments.push(TranscriptSegment {
                    start,
                    end,
                    text: txt,
                    speaker: None,
                });
            }
        }
    }

    Ok(deduplicate_repetitive_segments(all_segments))
}

pub async fn wait_child_with_cancel(
    mut child: tokio::process::Child,
    cancel: Arc<AtomicBool>,
) -> anyhow::Result<std::process::Output> {
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();

    let stdout_task = tokio::spawn(async move {
        let mut buf = Vec::new();
        if let Some(mut r) = stdout_pipe {
            let _ = tokio::io::AsyncReadExt::read_to_end(&mut r, &mut buf).await;
        }
        buf
    });
    let stderr_task = tokio::spawn(async move {
        let mut buf = Vec::new();
        if let Some(mut r) = stderr_pipe {
            let _ = tokio::io::AsyncReadExt::read_to_end(&mut r, &mut buf).await;
        }
        buf
    });

    let status = loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill().await;
            let _ = child.wait().await;
            stdout_task.abort();
            stderr_task.abort();
            anyhow::bail!("CANCELLED");
        }
        if let Some(st) = child.try_wait()? {
            break st;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    };

    let stdout = stdout_task.await.unwrap_or_default();
    let stderr = stderr_task.await.unwrap_or_default();
    Ok(std::process::Output {
        status,
        stdout,
        stderr,
    })
}

pub fn parse_sherpa_stdout_json_lines(stdout: &str) -> Vec<String> {
    stdout
        .lines()
        .filter_map(|line| {
            let trimmed = line.trim();
            if !trimmed.starts_with('{') {
                return None;
            }
            serde_json::from_str::<serde_json::Value>(trimmed)
                .ok()
                .and_then(|v| v.get("text").and_then(|t| t.as_str()).map(|s| s.trim().to_string()))
        })
        .collect()
}

fn cleanup_temp_wavs(paths: &[PathBuf]) {
    for p in paths {
        let _ = std::fs::remove_file(p);
    }
}

fn map_cohere_language(lang: &str) -> String {
    let low = lang.trim().to_ascii_lowercase();
    let primary = low.split(['-', '_']).next().unwrap_or("pt");
    match primary {
        "ar" | "de" | "el" | "en" | "es" | "fr" | "it" | "ja" | "ko" | "nl" | "pl" | "pt"
        | "vi" | "zh" => primary.to_string(),
        _ => "pt".to_string(),
    }
}

pub fn find_file_recursive<F>(dir: &Path, pred: F) -> Option<PathBuf>
where
    F: Fn(&str) -> bool + Copy,
{
    let entries = std::fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            if let Some(found) = find_file_recursive(&p, pred) {
                return Some(found);
            }
        } else if let Some(name) = p.file_name().and_then(|s| s.to_str()) {
            if pred(name) {
                return Some(p);
            }
        }
    }
    None
}
