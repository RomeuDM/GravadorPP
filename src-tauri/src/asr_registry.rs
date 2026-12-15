use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crate::asr_utils::{self, ProgressCallback};
use crate::audio_preprocess::{self, PreprocessConfig};
use crate::cohere_engine::{self, CohereEngine, COHERE_REPO_DIR};
use crate::models::{
    AppSettings, HardwareProfile, TranscriptSegment, WhisperEngineStatus, WhisperModelInfo,
};
use crate::paths::AppPaths;
use crate::sherpa_asr;
use crate::sherpa_capi::{self, SherpaEngine};

#[derive(Debug, Clone)]
pub struct AsrRunOptions {
    pub preprocess: PreprocessConfig,
    pub decoding_method: String,
    pub beam_size: i32,
    pub speech_window_max_sec: f64,
    pub threads: usize,
    pub hotwords: String,
    pub hotwords_score: f32,
    pub cohere_use_punct: bool,
    pub cohere_use_itn: bool,
}

impl Default for AsrRunOptions {
    fn default() -> Self {
        Self {
            preprocess: PreprocessConfig::default(),
            decoding_method: "greedy_search".to_string(),
            beam_size: 4,
            speech_window_max_sec: 18.0,
            threads: 0,
            hotwords: String::new(),
            hotwords_score: 1.5,
            cohere_use_punct: true,
            cohere_use_itn: true,
        }
    }
}

impl AsrRunOptions {
    pub fn from_settings(s: &AppSettings) -> Self {
        let decoding_method = if s.asr_decoding_method == "modified_beam_search" {
            "modified_beam_search".to_string()
        } else {
            "greedy_search".to_string()
        };
        Self {
            preprocess: PreprocessConfig {
                auto_normalize: s.auto_normalize_asr_audio,
                target_rms: s.asr_target_rms.clamp(0.05, 0.35),
                max_gain: s.asr_max_gain.clamp(1.0, 24.0),
                highpass_hz: s.asr_highpass_hz.clamp(0.0, 300.0),
            },
            decoding_method,
            beam_size: s.asr_beam_size.clamp(2, 10),
            speech_window_max_sec: s.asr_speech_window_max_sec.clamp(8.0, 30.0),
            threads: s.asr_threads.min(32),
            hotwords: s.asr_hotwords.clone(),
            hotwords_score: s.asr_hotwords_score.clamp(0.5, 5.0),
            cohere_use_punct: s.cohere_use_punct,
            cohere_use_itn: s.cohere_use_itn,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub enum AsrDownloadSource {
    SingleFile(&'static str),
    TarBz2Ort(&'static str),
    TarBz2Sherpa(&'static str),
    HfFilesSherpa {
        base_url: &'static str,
        files: &'static [(&'static str, u64)],
    },
}

#[derive(Debug, Clone, Copy)]
pub struct AsrModelSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub file_name: &'static str,
    pub family: &'static str,
    pub badge: &'static str,
    pub engine: &'static str,
    pub role: &'static str,
    pub supports_realtime: bool,
    pub supports_offline: bool,
    pub supports_keep_warm: bool,
    pub languages: &'static str,
    pub expected_size_mb: u64,
    pub estimated_ram: &'static str,
    pub description: &'static str,
    pub source: AsrDownloadSource,
}

const COHERE_2B_FILES: &[(&str, u64)] = &[
    ("tokens.txt", 1),
    ("decoder.onnx", 1),
    ("decoder.onnx.data", 139),
    ("encoder.onnx", 10),
    ("encoder.onnx.data", 2000),
];

pub static ASR_CATALOG: &[AsrModelSpec] = &[
    AsrModelSpec {
        id: "nemotron-3.5-asr-streaming-0.6b-int8",
        name: "NVIDIA Nemotron 3.5 ASR Streaming (0.6B INT8)",
        file_name: "sherpa-onnx-nemotron-3.5-asr-streaming-0.6b-560ms-int8-2026-06-11",
        family: "nemotron",
        badge: "Nemotron 3.5 Streaming",
        engine: "sherpa-online-transducer",
        role: "realtime",
        supports_realtime: true,
        supports_offline: true,
        supports_keep_warm: true,
        languages: "40 idiomas (incl. PT-BR)",
        expected_size_mb: 454,
        estimated_ram: "~750 MB",
        description: "nvidia/nemotron-3.5-asr-streaming-0.6b — streaming multilíngue ultrarrápido com pontuação nativa via Sherpa-ONNX.",
        source: AsrDownloadSource::TarBz2Sherpa(
            "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-nemotron-3.5-asr-streaming-0.6b-560ms-int8-2026-06-11.tar.bz2",
        ),
    },
    AsrModelSpec {
        id: "parakeet-tdt-0.6b-v3-int8",
        name: "Parakeet TDT 0.6B v3 (INT8)",
        file_name: "sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8",
        family: "parakeet",
        badge: "Parakeet ONNX",
        engine: "sherpa-offline-transducer",
        role: "robust",
        supports_realtime: false,
        supports_offline: true,
        supports_keep_warm: true,
        languages: "25 idiomas (incl. PT-BR)",
        expected_size_mb: 466,
        estimated_ram: "~950 MB",
        description: "NVIDIA FastConformer-TDT v3. Super rápido em CPU via Sherpa-ONNX em RAM.",
        source: AsrDownloadSource::TarBz2Sherpa(
            "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8.tar.bz2",
        ),
    },
    AsrModelSpec {
        id: "parakeet-ultra-int8",
        name: "Moondream Parakeet Ultra (0.6B INT8)",
        file_name: "sherpa-onnx-nemo-parakeet-tdt-0.6b-ultra-int8",
        family: "parakeet",
        badge: "Parakeet Ultra",
        engine: "sherpa-offline-transducer",
        role: "robust",
        supports_realtime: false,
        supports_offline: true,
        supports_keep_warm: true,
        languages: "25 idiomas (incl. PT-BR)",
        expected_size_mb: 465,
        estimated_ram: "~950 MB",
        description: "moondream/parakeet-ultra — pós-treino do Parakeet v3 com alta precisão multilíngue.",
        source: AsrDownloadSource::TarBz2Sherpa(
            "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-nemo-parakeet-tdt-0.6b-ultra-int8.tar.bz2",
        ),
    },
    AsrModelSpec {
        id: "cohere-transcribe-2.0-nano-int8",
        name: "Cohere Transcribe 2.0 Nano (INT8)",
        file_name: COHERE_REPO_DIR,
        family: "cohere",
        badge: "Cohere Nano",
        engine: "cohere",
        role: "robust",
        supports_realtime: false,
        supports_offline: true,
        supports_keep_warm: true,
        languages: "14 idiomas (incl. PT-BR)",
        expected_size_mb: 492,
        estimated_ram: "~850 MB",
        description: "Modelo Conformer ASR 2.0 via ONNX Runtime local em memória.",
        source: AsrDownloadSource::TarBz2Ort(
            "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-cohere-transcribe-2.0-nano-int8.tar.bz2",
        ),
    },
    AsrModelSpec {
        id: "cohere-transcribe-2.0-2b-int8",
        name: "Cohere Transcribe 2.0 (2B INT8)",
        file_name: "cohere-transcribe-2.0-2b-int8",
        family: "cohere",
        badge: "Cohere 2B ONNX",
        engine: "sherpa-offline-cohere",
        role: "robust",
        supports_realtime: false,
        supports_offline: true,
        supports_keep_warm: true,
        languages: "14 idiomas (incl. PT-BR)",
        expected_size_mb: 2150,
        estimated_ram: "~2.5 GB",
        description: "Cohere Transcribe 2.0 completo (2B params). Máxima precisão ASR via Sherpa-ONNX.",
        source: AsrDownloadSource::HfFilesSherpa {
            base_url: "https://huggingface.co/sakurasui/cohere-transcribe-2.0-sherpa-onnx-int8/resolve/main",
            files: COHERE_2B_FILES,
        },
    },
];

pub fn find_spec(model_id: &str) -> Option<&'static AsrModelSpec> {
    ASR_CATALOG.iter().find(|m| m.id == model_id)
}

pub fn source_url_string(src: AsrDownloadSource) -> &'static str {
    match src {
        AsrDownloadSource::SingleFile(u)
        | AsrDownloadSource::TarBz2Ort(u)
        | AsrDownloadSource::TarBz2Sherpa(u) => u,
        AsrDownloadSource::HfFilesSherpa { base_url, .. } => base_url,
    }
}

pub fn is_spec_downloaded(paths: &AppPaths, spec: &AsrModelSpec) -> (bool, u64) {
    let local_path = paths.models_dir.join(spec.file_name);
    match spec.engine {
        "cohere" => {
            let bytes = cohere_engine::dir_onnx_total_bytes(&local_path);
            let ok = cohere_engine::resolve_cohere_files(&local_path).is_some()
                && cohere_engine::find_onnxruntime_dll(paths).is_some();
            (ok, bytes)
        }
        "sherpa-online-transducer" | "sherpa-offline-transducer" => {
            let bytes = sherpa_asr::dir_total_bytes(&local_path);
            let has_runtime = sherpa_capi::find_sherpa_capi_dll(paths).is_some()
                || if spec.engine == "sherpa-online-transducer" {
                    sherpa_asr::find_sherpa_online_bin(paths).is_some()
                } else {
                    sherpa_asr::find_sherpa_offline_bin(paths).is_some()
                };
            let ok = sherpa_asr::resolve_parakeet_files(&local_path).is_some() && has_runtime;
            (ok, bytes)
        }
        "sherpa-offline-cohere" => {
            let bytes = sherpa_asr::dir_total_bytes(&local_path);
            let has_runtime = sherpa_capi::find_sherpa_capi_dll(paths).is_some()
                || sherpa_asr::find_sherpa_offline_bin(paths).is_some();
            let ok = sherpa_asr::resolve_cohere_2b_files(&local_path).is_some() && has_runtime;
            (ok, bytes)
        }
        _ => {
            let sz = std::fs::metadata(&local_path).map(|m| m.len()).unwrap_or(0);
            (sz > 1_000_000, sz)
        }
    }
}

pub fn build_catalog(paths: &AppPaths) -> Vec<WhisperModelInfo> {
    let _ = std::fs::create_dir_all(&paths.models_dir);
    ASR_CATALOG
        .iter()
        .map(|spec| {
            let local_path = paths.models_dir.join(spec.file_name);
            let (is_downloaded, actual_size_bytes) = is_spec_downloaded(paths, spec);
            WhisperModelInfo {
                id: spec.id.into(),
                name: spec.name.into(),
                file_name: spec.file_name.into(),
                download_url: source_url_string(spec.source).into(),
                expected_size_mb: spec.expected_size_mb,
                estimated_ram: spec.estimated_ram.into(),
                role: spec.role.into(),
                engine: spec.engine.into(),
                family: spec.family.into(),
                badge: spec.badge.into(),
                supports_realtime: spec.supports_realtime,
                supports_offline: spec.supports_offline,
                supports_keep_warm: spec.supports_keep_warm,
                languages: spec.languages.into(),
                description: spec.description.into(),
                is_downloaded,
                actual_size_bytes,
                local_path: local_path.to_string_lossy().to_string(),
            }
        })
        .collect()
}

pub struct AsrManager {
    pub cohere: Arc<CohereEngine>,
    pub sherpa: Arc<SherpaEngine>,
}

impl AsrManager {
    pub fn new(hw: HardwareProfile) -> Self {
        Self {
            cohere: Arc::new(CohereEngine::new(hw.clone())),
            sherpa: Arc::new(SherpaEngine::new(hw)),
        }
    }

    pub fn get_status(&self) -> WhisperEngineStatus {
        for st in [self.sherpa.get_status(), self.cohere.get_status()] {
            if st.state == "ready" || st.state == "loading" {
                return st;
            }
        }
        WhisperEngineStatus {
            state: "stopped".into(),
            loaded_model_id: None,
            using_gpu: false,
            message: "Nenhum modelo carregado na RAM".into(),
        }
    }

    pub fn unload_all(&self) {
        self.cohere.stop();
        self.sherpa.stop();
    }

    pub fn unload_if_matches(&self, model_id: &str) {
        if self.cohere.get_status().loaded_model_id.as_deref() == Some(model_id) {
            self.cohere.stop();
        }
        if self.sherpa.loaded_model_id().as_deref() == Some(model_id) {
            self.sherpa.stop();
        }
    }

    pub async fn load_model(
        &self,
        paths: &AppPaths,
        model_id: &str,
        language: &str,
        opts: &AsrRunOptions,
    ) -> anyhow::Result<WhisperEngineStatus> {
        let spec = find_spec(model_id)
            .ok_or_else(|| anyhow::anyhow!("Modelo desconhecido: {model_id}"))?;
        let (ok, _) = is_spec_downloaded(paths, spec);
        if !ok {
            anyhow::bail!("Modelo '{}' não está baixado ou faltam arquivos.", spec.name);
        }
        let local_path = paths.models_dir.join(spec.file_name);

        match spec.engine {
            "cohere" => {
                self.sherpa.stop();
                let dll = cohere_engine::find_onnxruntime_dll(paths).ok_or_else(|| {
                    anyhow::anyhow!("onnxruntime.dll não encontrada. Reinstale o modelo.")
                })?;
                self.cohere
                    .ensure_model_loaded(spec.id, &local_path, &dll, opts.threads)
                    .await?;
            }
            _ => {
                self.cohere.stop();
                self.sherpa
                    .ensure_model_loaded(paths, spec, &local_path, language, opts)
                    .await?;
            }
        }
        Ok(self.get_status())
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn transcribe_file(
        &self,
        paths: &AppPaths,
        hw: &HardwareProfile,
        model_id: &str,
        input_path: &Path,
        language: &str,
        opts: &AsrRunOptions,
        cancel: Arc<AtomicBool>,
        on_progress: ProgressCallback,
    ) -> anyhow::Result<Vec<TranscriptSegment>> {
        if cancel.load(Ordering::Relaxed) {
            anyhow::bail!("CANCELLED");
        }
        let spec = find_spec(model_id)
            .ok_or_else(|| anyhow::anyhow!("Modelo desconhecido: {model_id}"))?;

        on_progress(1, format!("Preparando áudio para {}...", spec.name));
        let mut samples =
            asr_utils::load_audio_as_16k_mono_f32(hw, &paths.temp_dir, input_path).await?;
        if samples.is_empty() {
            return Ok(Vec::new());
        }
        audio_preprocess::preprocess_pcm_16k_with_config(&mut samples, &opts.preprocess);

        self.transcribe_preprocessed_pcm(
            paths,
            spec,
            samples,
            language,
            opts,
            cancel,
            on_progress,
        )
        .await
    }

    pub async fn transcribe_realtime_pcm(
        &self,
        paths: &AppPaths,
        model_id: &str,
        mut samples_16k_mono: Vec<f32>,
        language: &str,
        opts: &AsrRunOptions,
    ) -> anyhow::Result<Vec<TranscriptSegment>> {
        if samples_16k_mono.is_empty() {
            return Ok(Vec::new());
        }
        let spec = find_spec(model_id)
            .ok_or_else(|| anyhow::anyhow!("Modelo desconhecido: {model_id}"))?;
        if !spec.supports_realtime {
            anyhow::bail!("Modelo '{}' não suporta tempo real.", spec.name);
        }
        audio_preprocess::preprocess_pcm_16k_with_config(&mut samples_16k_mono, &opts.preprocess);

        let cancel = Arc::new(AtomicBool::new(false));
        let noop: ProgressCallback = Arc::new(|_, _| {});
        self.transcribe_preprocessed_pcm(
            paths,
            spec,
            samples_16k_mono,
            language,
            opts,
            cancel,
            noop,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn transcribe_preprocessed_pcm(
        &self,
        paths: &AppPaths,
        spec: &AsrModelSpec,
        samples_16k_mono: Vec<f32>,
        language: &str,
        opts: &AsrRunOptions,
        cancel: Arc<AtomicBool>,
        on_progress: ProgressCallback,
    ) -> anyhow::Result<Vec<TranscriptSegment>> {
        let model_path = paths.models_dir.join(spec.file_name);
        match spec.engine {
            "cohere" => {
                self.sherpa.stop();
                let dll = cohere_engine::find_onnxruntime_dll(paths).ok_or_else(|| {
                    anyhow::anyhow!("onnxruntime.dll não encontrada. Reinstale o modelo Cohere.")
                })?;
                self.cohere
                    .transcribe_pcm_f32_with_control(
                        spec.id,
                        &model_path,
                        &dll,
                        samples_16k_mono,
                        language,
                        opts.threads,
                        opts.speech_window_max_sec,
                        opts.cohere_use_punct,
                        cancel,
                        on_progress,
                    )
                    .await
            }
            _ => {
                self.cohere.stop();
                self.sherpa
                    .transcribe_pcm_f32_with_control(
                        paths,
                        spec,
                        &model_path,
                        samples_16k_mono,
                        language,
                        opts,
                        cancel,
                        on_progress,
                    )
                    .await
            }
        }
    }
}
