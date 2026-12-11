use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

use parking_lot::Mutex;
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

use crate::models::{HardwareProfile, TranscriptSegment, WhisperEngineStatus};

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x08000000;

struct LoadedModel {
    model_id: String,
    model_path: PathBuf,
    using_gpu: bool,
    ctx: Arc<WhisperContext>,
}

pub struct WhisperEngine {
    hw: HardwareProfile,
    loaded: Mutex<Option<LoadedModel>>,
    status: Mutex<WhisperEngineStatus>,
    infer_lock: Arc<tokio::sync::Mutex<()>>,
}

impl WhisperEngine {
    pub fn new(hw: HardwareProfile) -> Self {
        Self {
            hw,
            loaded: Mutex::new(None),
            status: Mutex::new(WhisperEngineStatus {
                state: "stopped".into(),
                loaded_model_id: None,
                using_gpu: false,
                message: "Aguardando modelo para aquecer na RAM".into(),
            }),
            infer_lock: Arc::new(tokio::sync::Mutex::new(())),
        }
    }

    pub fn get_status(&self) -> WhisperEngineStatus {
        self.status.lock().clone()
    }

    pub fn stop(&self) {
        *self.loaded.lock() = None;
        *self.status.lock() = WhisperEngineStatus {
            state: "stopped".into(),
            loaded_model_id: None,
            using_gpu: false,
            message: "Motor Whisper em espera".into(),
        };
    }

    pub async fn ensure_model_loaded(
        &self,
        model_id: &str,
        model_path: &Path,
        prefer_gpu: bool,
    ) -> anyhow::Result<(Arc<WhisperContext>, bool)> {
        if !model_path.exists() {
            anyhow::bail!("Arquivo do modelo não encontrado: {}", model_path.display());
        }

        // Já quente na memória com a mesma configuração
        {
            let guard = self.loaded.lock();
            if let Some(m) = guard.as_ref() {
                if m.model_id == model_id && m.model_path == model_path && m.using_gpu == prefer_gpu {
                    return Ok((m.ctx.clone(), m.using_gpu));
                }
            }
        }

        *self.status.lock() = WhisperEngineStatus {
            state: "loading".into(),
            loaded_model_id: Some(model_id.to_string()),
            using_gpu: prefer_gpu,
            message: format!("Carregando {model_id} no processo..."),
        };

        // Libera modelo anterior antes de carregar o novo
        *self.loaded.lock() = None;

        let path_owned = model_path.to_path_buf();
        let res = tokio::task::spawn_blocking(move || -> anyhow::Result<(WhisperContext, bool)> {
            let mut params = WhisperContextParameters::default();
            params.use_gpu(prefer_gpu);
            let path_str = path_owned.to_string_lossy().to_string();

            match WhisperContext::new_with_params(&path_str, params) {
                Ok(ctx) => Ok((ctx, prefer_gpu)),
                Err(err) if prefer_gpu => {
                    let mut cpu_params = WhisperContextParameters::default();
                    cpu_params.use_gpu(false);
                    let ctx = WhisperContext::new_with_params(&path_str, cpu_params).map_err(|e2| {
                        anyhow::anyhow!("Falha ao carregar modelo (GPU: {err}; CPU: {e2})")
                    })?;
                    Ok((ctx, false))
                }
                Err(err) => Err(anyhow::anyhow!("Falha ao carregar modelo: {err}")),
            }
        })
        .await;

        match res {
            Ok(Ok((ctx, actual_gpu))) => {
                let arc_ctx = Arc::new(ctx);
                *self.loaded.lock() = Some(LoadedModel {
                    model_id: model_id.to_string(),
                    model_path: model_path.to_path_buf(),
                    using_gpu: actual_gpu,
                    ctx: arc_ctx.clone(),
                });
                *self.status.lock() = WhisperEngineStatus {
                    state: "ready".into(),
                    loaded_model_id: Some(model_id.to_string()),
                    using_gpu: actual_gpu,
                    message: format!(
                        "Modelo {model_id} quente em memória ({})",
                        if actual_gpu { "Vulkan GPU" } else { "CPU" }
                    ),
                };
                Ok((arc_ctx, actual_gpu))
            }
            Ok(Err(err)) => {
                *self.status.lock() = WhisperEngineStatus {
                    state: "error".into(),
                    loaded_model_id: None,
                    using_gpu: false,
                    message: err.to_string(),
                };
                Err(err)
            }
            Err(join_err) => {
                let msg = join_err.to_string();
                *self.status.lock() = WhisperEngineStatus {
                    state: "error".into(),
                    loaded_model_id: None,
                    using_gpu: false,
                    message: msg.clone(),
                };
                Err(anyhow::anyhow!(msg))
            }
        }
    }

    pub async fn transcribe_pcm_f32(
        &self,
        model_id: &str,
        model_path: &Path,
        prefer_gpu: bool,
        samples_16k_mono: Vec<f32>,
        language: &str,
    ) -> anyhow::Result<Vec<TranscriptSegment>> {
        if samples_16k_mono.is_empty() {
            return Ok(Vec::new());
        }

        let _guard = self.infer_lock.lock().await;
        let (ctx, _) = self
            .ensure_model_loaded(model_id, model_path, prefer_gpu)
            .await?;

        let threads = self.hw.recommended_threads.max(1) as i32;
        let lang = language.trim().to_string();

        tokio::task::spawn_blocking(move || -> anyhow::Result<Vec<TranscriptSegment>> {
            let mut state = ctx
                .create_state()
                .map_err(|e| anyhow::anyhow!("Erro ao criar estado Whisper: {e}"))?;

            let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
            params.set_n_threads(threads);
            if lang.is_empty() || lang.eq_ignore_ascii_case("auto") {
                params.set_language(None);
            } else {
                params.set_language(Some(&lang));
            }
            params.set_print_special(false);
            params.set_print_progress(false);
            params.set_print_realtime(false);
            params.set_print_timestamps(false);

            state
                .full(params, &samples_16k_mono)
                .map_err(|e| anyhow::anyhow!("Erro na inferência Whisper: {e}"))?;

            let n = state.full_n_segments();
            let mut out = Vec::with_capacity(n.max(0) as usize);
            for seg in state.as_iter() {
                let txt = seg.to_str_lossy().unwrap_or_default();
                let t0 = seg.start_timestamp() as f64 / 100.0;
                let t1 = seg.end_timestamp() as f64 / 100.0;
                let trimmed = txt.trim().to_string();
                if !trimmed.is_empty() {
                    out.push(TranscriptSegment {
                        start: (t0 * 100.0).round() / 100.0,
                        end: (t1 * 100.0).round() / 100.0,
                        text: trimmed,
                        speaker: None,
                    });
                }
            }
            Ok(out)
        })
        .await?
    }

    pub async fn transcribe_file(
        &self,
        hw: &HardwareProfile,
        temp_dir: &Path,
        model_id: &str,
        model_path: &Path,
        prefer_gpu: bool,
        input_path: &Path,
        language: &str,
    ) -> anyhow::Result<Vec<TranscriptSegment>> {
        let input_owned = input_path.to_path_buf();
        let tmp_dir_owned = temp_dir.to_path_buf();
        let ffmpeg = hw.ffmpeg_path.clone();
        let has_ffmpeg = hw.has_ffmpeg;

        let samples = tokio::task::spawn_blocking(move || -> anyhow::Result<Vec<f32>> {
            let ext = input_owned
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();

            if ext == "wav" {
                return load_wav_as_16k_mono_f32(&input_owned);
            }

            if !has_ffmpeg {
                anyhow::bail!("FFmpeg necessário para decodificar arquivo {ext}.");
            }

            let tmp_wav = tmp_dir_owned.join(format!("ws_{}.wav", uuid::Uuid::new_v4().simple()));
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
                    "FFmpeg falhou ao preparar áudio para Whisper: {}",
                    String::from_utf8_lossy(&out.stderr)
                );
            }
            let res = load_wav_as_16k_mono_f32(&tmp_wav);
            let _ = std::fs::remove_file(&tmp_wav);
            res
        })
        .await??;

        self.transcribe_pcm_f32(model_id, model_path, prefer_gpu, samples, language)
            .await
    }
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

    // Downmix para mono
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

    // Reamostragem linear rápida para 16 kHz (ex: 48 kHz -> 16 kHz)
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
