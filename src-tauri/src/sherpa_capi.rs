use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_float, c_int};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

use libloading::Library;
use parking_lot::Mutex;

use crate::asr_registry::{AsrModelSpec, AsrRunOptions};
use crate::asr_utils::{deduplicate_repetitive_segments, ProgressCallback};
use crate::audio_editor;
use crate::models::{HardwareProfile, TranscriptSegment, WhisperEngineStatus};
use crate::paths::AppPaths;
use crate::sherpa_asr;

// C-API structs matching sherpa-onnx v2.0.4 include/sherpa-onnx/c-api/c-api.h

#[repr(C)]
#[derive(Copy, Clone)]
struct SherpaOnnxOnlineTransducerModelConfig {
    encoder: *const c_char,
    decoder: *const c_char,
    joiner: *const c_char,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct SherpaOnnxOnlineParaformerModelConfig {
    encoder: *const c_char,
    decoder: *const c_char,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct SherpaOnnxOnlineZipformer2CtcModelConfig {
    model: *const c_char,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct SherpaOnnxOnlineNemoCtcModelConfig {
    model: *const c_char,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct SherpaOnnxOnlineToneCtcModelConfig {
    model: *const c_char,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct SherpaOnnxKaldiModelConfig {
    model_dir: *const c_char,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct SherpaOnnxOnlineModelConfig {
    transducer: SherpaOnnxOnlineTransducerModelConfig,
    paraformer: SherpaOnnxOnlineParaformerModelConfig,
    zipformer2_ctc: SherpaOnnxOnlineZipformer2CtcModelConfig,
    tokens: *const c_char,
    num_threads: i32,
    provider: *const c_char,
    debug: i32,
    model_type: *const c_char,
    modeling_unit: *const c_char,
    bpe_vocab: *const c_char,
    tokens_buf: *const c_char,
    tokens_buf_size: i32,
    nemo_ctc: SherpaOnnxOnlineNemoCtcModelConfig,
    t_one_ctc: SherpaOnnxOnlineToneCtcModelConfig,
    kaldi: SherpaOnnxKaldiModelConfig,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct SherpaOnnxFeatureConfig {
    sample_rate: i32,
    feature_dim: i32,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct SherpaOnnxOnlineCtcFstDecoderConfig {
    graph: *const c_char,
    max_active: i32,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct SherpaOnnxOfflineCtcFstDecoderConfig {
    graph: *const c_char,
    max_active: i32,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct SherpaOnnxHomophoneReplacerConfig {
    dict_dir: *const c_char,
    lexicon: *const c_char,
    rule_fsts: *const c_char,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct SherpaOnnxOnlineRecognizerConfig {
    feat_config: SherpaOnnxFeatureConfig,
    model_config: SherpaOnnxOnlineModelConfig,
    decoding_method: *const c_char,
    max_active_paths: i32,
    enable_endpoint: i32,
    rule1_min_trailing_silence: c_float,
    rule2_min_trailing_silence: c_float,
    rule3_min_utterance_length: c_float,
    hotwords_file: *const c_char,
    hotwords_score: c_float,
    ctc_fst_decoder_config: SherpaOnnxOnlineCtcFstDecoderConfig,
    rule_fsts: *const c_char,
    rule_fars: *const c_char,
    blank_penalty: c_float,
    hotwords_buf: *const c_char,
    hotwords_buf_size: i32,
    hr: SherpaOnnxHomophoneReplacerConfig,
}

#[repr(C)]
struct SherpaOnnxOnlineRecognizerResult {
    text: *const c_char,
    tokens: *const c_char,
    tokens_arr: *const *const c_char,
    timestamps: *mut c_float,
    count: i32,
    json: *const c_char,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct SherpaOnnxOfflineTransducerModelConfig {
    encoder: *const c_char,
    decoder: *const c_char,
    joiner: *const c_char,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct SherpaOnnxOfflineParaformerModelConfig {
    model: *const c_char,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct SherpaOnnxOfflineNemoEncDecCtcModelConfig {
    model: *const c_char,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct SherpaOnnxOfflineWhisperModelConfig {
    encoder: *const c_char,
    decoder: *const c_char,
    language: *const c_char,
    task: *const c_char,
    tail_paddings: i32,
    enable_token_timestamps: i32,
    enable_segment_timestamps: i32,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct SherpaOnnxOfflineCanaryModelConfig {
    encoder: *const c_char,
    decoder: *const c_char,
    src_lang: *const c_char,
    tgt_lang: *const c_char,
    use_pnc: i32,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct SherpaOnnxOfflineCohereTranscribeModelConfig {
    encoder: *const c_char,
    decoder: *const c_char,
    language: *const c_char,
    use_punct: i32,
    use_itn: i32,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct SherpaOnnxOfflineFireRedAsrModelConfig {
    encoder: *const c_char,
    decoder: *const c_char,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct SherpaOnnxOfflineFireRedAsrCtcModelConfig {
    model: *const c_char,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct SherpaOnnxOfflineW2vBertCtcModelConfig {
    model: *const c_char,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct SherpaOnnxOfflineMoonshineModelConfig {
    preprocessor: *const c_char,
    encoder: *const c_char,
    uncached_decoder: *const c_char,
    cached_decoder: *const c_char,
    merged_decoder: *const c_char,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct SherpaOnnxOfflineTdnnModelConfig {
    model: *const c_char,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct SherpaOnnxOfflineLMConfig {
    model: *const c_char,
    scale: c_float,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct SherpaOnnxOfflineSenseVoiceModelConfig {
    model: *const c_char,
    language: *const c_char,
    use_itn: i32,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct SherpaOnnxOfflineDolphinModelConfig {
    model: *const c_char,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct SherpaOnnxOfflineZipformerCtcModelConfig {
    model: *const c_char,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct SherpaOnnxOfflineWenetCtcModelConfig {
    model: *const c_char,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct SherpaOnnxOfflineOmnilingualAsrCtcModelConfig {
    model: *const c_char,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct SherpaOnnxOfflineFunASRNanoModelConfig {
    encoder_adaptor: *const c_char,
    llm: *const c_char,
    embedding: *const c_char,
    tokenizer: *const c_char,
    system_prompt: *const c_char,
    user_prompt: *const c_char,
    max_new_tokens: i32,
    temperature: c_float,
    top_p: c_float,
    seed: i32,
    language: *const c_char,
    itn: i32,
    hotwords: *const c_char,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct SherpaOnnxOfflineQwen3ASRModelConfig {
    conv_frontend: *const c_char,
    encoder: *const c_char,
    decoder: *const c_char,
    tokenizer: *const c_char,
    max_total_len: i32,
    max_new_tokens: i32,
    temperature: c_float,
    top_p: c_float,
    seed: i32,
    hotwords: *const c_char,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct SherpaOnnxOfflineMedAsrCtcModelConfig {
    model: *const c_char,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct SherpaOnnxOfflineModelConfig {
    transducer: SherpaOnnxOfflineTransducerModelConfig,
    paraformer: SherpaOnnxOfflineParaformerModelConfig,
    nemo_ctc: SherpaOnnxOfflineNemoEncDecCtcModelConfig,
    whisper: SherpaOnnxOfflineWhisperModelConfig,
    tdnn: SherpaOnnxOfflineTdnnModelConfig,
    tokens: *const c_char,
    num_threads: i32,
    debug: i32,
    provider: *const c_char,
    model_type: *const c_char,
    modeling_unit: *const c_char,
    bpe_vocab: *const c_char,
    telespeech_ctc: *const c_char,
    sense_voice: SherpaOnnxOfflineSenseVoiceModelConfig,
    moonshine: SherpaOnnxOfflineMoonshineModelConfig,
    fire_red_asr: SherpaOnnxOfflineFireRedAsrModelConfig,
    dolphin: SherpaOnnxOfflineDolphinModelConfig,
    zipformer_ctc: SherpaOnnxOfflineZipformerCtcModelConfig,
    canary: SherpaOnnxOfflineCanaryModelConfig,
    wenet_ctc: SherpaOnnxOfflineWenetCtcModelConfig,
    omnilingual: SherpaOnnxOfflineOmnilingualAsrCtcModelConfig,
    medasr: SherpaOnnxOfflineMedAsrCtcModelConfig,
    funasr_nano: SherpaOnnxOfflineFunASRNanoModelConfig,
    fire_red_asr_ctc: SherpaOnnxOfflineFireRedAsrCtcModelConfig,
    qwen3_asr: SherpaOnnxOfflineQwen3ASRModelConfig,
    cohere_transcribe: SherpaOnnxOfflineCohereTranscribeModelConfig,
    w2v_bert_ctc: SherpaOnnxOfflineW2vBertCtcModelConfig,
    kaldi: SherpaOnnxKaldiModelConfig,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct SherpaOnnxOfflineRecognizerConfig {
    feat_config: SherpaOnnxFeatureConfig,
    model_config: SherpaOnnxOfflineModelConfig,
    lm_config: SherpaOnnxOfflineLMConfig,
    decoding_method: *const c_char,
    max_active_paths: i32,
    hotwords_file: *const c_char,
    hotwords_score: c_float,
    rule_fsts: *const c_char,
    rule_fars: *const c_char,
    blank_penalty: c_float,
    hr: SherpaOnnxHomophoneReplacerConfig,
    ctc_fst_decoder_config: SherpaOnnxOfflineCtcFstDecoderConfig,
}

#[repr(C)]
struct SherpaOnnxOfflineRecognizerResult {
    text: *const c_char,
    timestamps: *mut c_float,
    count: i32,
    tokens: *const c_char,
    tokens_arr: *const *const c_char,
    json: *const c_char,
    lang: *const c_char,
    emotion: *const c_char,
    event: *const c_char,
    durations: *mut c_float,
    ys_log_probs: *mut c_float,
    segment_timestamps: *const c_float,
    segment_durations: *const c_float,
    segment_texts: *const c_char,
    segment_texts_arr: *const *const c_char,
    segment_count: i32,
}

enum SherpaOnlineRecognizerOpaque {}
enum SherpaOnlineStreamOpaque {}
enum SherpaOfflineRecognizerOpaque {}
enum SherpaOfflineStreamOpaque {}

type FnGetVersionStr = unsafe extern "C" fn() -> *const c_char;
type FnCreateOnlineRecognizer =
    unsafe extern "C" fn(*const SherpaOnnxOnlineRecognizerConfig) -> *const SherpaOnlineRecognizerOpaque;
type FnDestroyOnlineRecognizer = unsafe extern "C" fn(*const SherpaOnlineRecognizerOpaque);
type FnCreateOnlineStream =
    unsafe extern "C" fn(*const SherpaOnlineRecognizerOpaque) -> *const SherpaOnlineStreamOpaque;
type FnDestroyOnlineStream = unsafe extern "C" fn(*const SherpaOnlineStreamOpaque);
type FnOnlineAcceptWaveform =
    unsafe extern "C" fn(*const SherpaOnlineStreamOpaque, i32, *const c_float, i32);
type FnIsOnlineReady =
    unsafe extern "C" fn(*const SherpaOnlineRecognizerOpaque, *const SherpaOnlineStreamOpaque) -> c_int;
type FnDecodeOnline =
    unsafe extern "C" fn(*const SherpaOnlineRecognizerOpaque, *const SherpaOnlineStreamOpaque);
type FnGetOnlineResult = unsafe extern "C" fn(
    *const SherpaOnlineRecognizerOpaque,
    *const SherpaOnlineStreamOpaque,
) -> *const SherpaOnnxOnlineRecognizerResult;
type FnDestroyOnlineResult = unsafe extern "C" fn(*const SherpaOnnxOnlineRecognizerResult);
type FnOnlineInputFinished = unsafe extern "C" fn(*const SherpaOnlineStreamOpaque);
type FnOnlineSetOption =
    unsafe extern "C" fn(*const SherpaOnlineStreamOpaque, *const c_char, *const c_char);

type FnCreateOfflineRecognizer = unsafe extern "C" fn(
    *const SherpaOnnxOfflineRecognizerConfig,
) -> *const SherpaOfflineRecognizerOpaque;
type FnDestroyOfflineRecognizer = unsafe extern "C" fn(*const SherpaOfflineRecognizerOpaque);
type FnCreateOfflineStream =
    unsafe extern "C" fn(*const SherpaOfflineRecognizerOpaque) -> *const SherpaOfflineStreamOpaque;
type FnDestroyOfflineStream = unsafe extern "C" fn(*const SherpaOfflineStreamOpaque);
type FnAcceptWaveformOffline =
    unsafe extern "C" fn(*const SherpaOfflineStreamOpaque, i32, *const c_float, i32);
type FnDecodeOfflineStream =
    unsafe extern "C" fn(*const SherpaOfflineRecognizerOpaque, *const SherpaOfflineStreamOpaque);
type FnGetOfflineResult =
    unsafe extern "C" fn(*const SherpaOfflineStreamOpaque) -> *const SherpaOnnxOfflineRecognizerResult;
type FnDestroyOfflineResult = unsafe extern "C" fn(*const SherpaOnnxOfflineRecognizerResult);

struct SherpaApi {
    _lib: Library,
    version: String,
    create_online_rec: FnCreateOnlineRecognizer,
    destroy_online_rec: FnDestroyOnlineRecognizer,
    create_online_stream: FnCreateOnlineStream,
    destroy_online_stream: FnDestroyOnlineStream,
    online_accept_waveform: FnOnlineAcceptWaveform,
    is_online_ready: FnIsOnlineReady,
    decode_online: FnDecodeOnline,
    get_online_result: FnGetOnlineResult,
    destroy_online_result: FnDestroyOnlineResult,
    online_input_finished: FnOnlineInputFinished,
    online_set_option: FnOnlineSetOption,
    create_offline_rec: FnCreateOfflineRecognizer,
    destroy_offline_rec: FnDestroyOfflineRecognizer,
    create_offline_stream: FnCreateOfflineStream,
    destroy_offline_stream: FnDestroyOfflineStream,
    accept_waveform_offline: FnAcceptWaveformOffline,
    decode_offline_stream: FnDecodeOfflineStream,
    get_offline_result: FnGetOfflineResult,
    destroy_offline_result: FnDestroyOfflineResult,
}

unsafe impl Send for SherpaApi {}
unsafe impl Sync for SherpaApi {}

static SHERPA_API: OnceLock<Result<Arc<SherpaApi>, String>> = OnceLock::new();

pub fn find_sherpa_capi_dll(paths: &AppPaths) -> Option<PathBuf> {
    for base in [&paths.diarization_dir, &paths.models_dir] {
        if let Some(p) =
            sherpa_asr::find_file_recursive(base, |n| n.eq_ignore_ascii_case("sherpa-onnx-c-api.dll"))
        {
            return Some(p);
        }
    }
    None
}

pub fn probe_capi_version(paths: &AppPaths) -> Option<String> {
    let dll = find_sherpa_capi_dll(paths)?;
    get_or_load_api(&dll).ok().map(|api| api.version.clone())
}

fn get_or_load_api(dll_path: &Path) -> anyhow::Result<Arc<SherpaApi>> {
    let res = SHERPA_API.get_or_init(|| load_api_inner(dll_path).map_err(|e| e.to_string()));
    match res {
        Ok(api) => Ok(api.clone()),
        Err(msg) => anyhow::bail!("{msg}"),
    }
}

fn load_api_inner(dll_path: &Path) -> anyhow::Result<Arc<SherpaApi>> {
    if !dll_path.exists() {
        anyhow::bail!("sherpa-onnx-c-api.dll não encontrada em {}", dll_path.display());
    }

    #[cfg(target_os = "windows")]
    let lib: Library = unsafe {
        // LOAD_WITH_ALTERED_SEARCH_PATH (0x08) para resolver onnxruntime.dll vizinha sem depender de PATH
        libloading::os::windows::Library::load_with_flags(dll_path, 0x0000_0008)
            .map(Library::from)
            .map_err(|e| anyhow::anyhow!("Falha ao carregar sherpa-onnx-c-api.dll: {e}"))?
    };

    #[cfg(not(target_os = "windows"))]
    let lib: Library = unsafe {
        Library::new(dll_path)
            .map_err(|e| anyhow::anyhow!("Falha ao carregar sherpa-onnx-c-api: {e}"))?
    };

    unsafe {
        let get_ver: libloading::Symbol<FnGetVersionStr> = lib.get(b"SherpaOnnxGetVersionStr\0")?;
        let ver_ptr = get_ver();
        let version = if ver_ptr.is_null() {
            String::new()
        } else {
            CStr::from_ptr(ver_ptr).to_string_lossy().to_string()
        };
        if !version.starts_with("2.0.") {
            anyhow::bail!("Versão incompatível da sherpa-onnx-c-api.dll: '{version}' (esperado 2.0.x)");
        }

        let create_online_rec = *lib.get::<FnCreateOnlineRecognizer>(b"SherpaOnnxCreateOnlineRecognizer\0")?;
        let destroy_online_rec = *lib.get::<FnDestroyOnlineRecognizer>(b"SherpaOnnxDestroyOnlineRecognizer\0")?;
        let create_online_stream = *lib.get::<FnCreateOnlineStream>(b"SherpaOnnxCreateOnlineStream\0")?;
        let destroy_online_stream = *lib.get::<FnDestroyOnlineStream>(b"SherpaOnnxDestroyOnlineStream\0")?;
        let online_accept_waveform = *lib.get::<FnOnlineAcceptWaveform>(b"SherpaOnnxOnlineStreamAcceptWaveform\0")?;
        let is_online_ready = *lib.get::<FnIsOnlineReady>(b"SherpaOnnxIsOnlineStreamReady\0")?;
        let decode_online = *lib.get::<FnDecodeOnline>(b"SherpaOnnxDecodeOnlineStream\0")?;
        let get_online_result = *lib.get::<FnGetOnlineResult>(b"SherpaOnnxGetOnlineStreamResult\0")?;
        let destroy_online_result = *lib.get::<FnDestroyOnlineResult>(b"SherpaOnnxDestroyOnlineRecognizerResult\0")?;
        let online_input_finished = *lib.get::<FnOnlineInputFinished>(b"SherpaOnnxOnlineStreamInputFinished\0")?;
        let online_set_option = *lib.get::<FnOnlineSetOption>(b"SherpaOnnxOnlineStreamSetOption\0")?;

        let create_offline_rec = *lib.get::<FnCreateOfflineRecognizer>(b"SherpaOnnxCreateOfflineRecognizer\0")?;
        let destroy_offline_rec = *lib.get::<FnDestroyOfflineRecognizer>(b"SherpaOnnxDestroyOfflineRecognizer\0")?;
        let create_offline_stream = *lib.get::<FnCreateOfflineStream>(b"SherpaOnnxCreateOfflineStream\0")?;
        let destroy_offline_stream = *lib.get::<FnDestroyOfflineStream>(b"SherpaOnnxDestroyOfflineStream\0")?;
        let accept_waveform_offline = *lib.get::<FnAcceptWaveformOffline>(b"SherpaOnnxAcceptWaveformOffline\0")?;
        let decode_offline_stream = *lib.get::<FnDecodeOfflineStream>(b"SherpaOnnxDecodeOfflineStream\0")?;
        let get_offline_result = *lib.get::<FnGetOfflineResult>(b"SherpaOnnxGetOfflineStreamResult\0")?;
        let destroy_offline_result = *lib.get::<FnDestroyOfflineResult>(b"SherpaOnnxDestroyOfflineRecognizerResult\0")?;

        Ok(Arc::new(SherpaApi {
            _lib: lib,
            version,
            create_online_rec,
            destroy_online_rec,
            create_online_stream,
            destroy_online_stream,
            online_accept_waveform,
            is_online_ready,
            decode_online,
            get_online_result,
            destroy_online_result,
            online_input_finished,
            online_set_option,
            create_offline_rec,
            destroy_offline_rec,
            create_offline_stream,
            destroy_offline_stream,
            accept_waveform_offline,
            decode_offline_stream,
            get_offline_result,
            destroy_offline_result,
        }))
    }
}

enum RecognizerHandle {
    Online(*const SherpaOnlineRecognizerOpaque),
    Offline(*const SherpaOfflineRecognizerOpaque),
}

unsafe impl Send for RecognizerHandle {}

struct LoadedSherpaRecognizer {
    model_id: String,
    config_key: String,
    api: Arc<SherpaApi>,
    handle: RecognizerHandle,
}

impl Drop for LoadedSherpaRecognizer {
    fn drop(&mut self) {
        unsafe {
            match self.handle {
                RecognizerHandle::Online(ptr) if !ptr.is_null() => (self.api.destroy_online_rec)(ptr),
                RecognizerHandle::Offline(ptr) if !ptr.is_null() => (self.api.destroy_offline_rec)(ptr),
                _ => {}
            }
        }
    }
}

pub struct SherpaEngine {
    hw: HardwareProfile,
    loaded: Arc<Mutex<Option<LoadedSherpaRecognizer>>>,
    status: Mutex<WhisperEngineStatus>,
    infer_lock: Arc<tokio::sync::Mutex<()>>,
}

impl SherpaEngine {
    pub fn new(hw: HardwareProfile) -> Self {
        Self {
            hw,
            loaded: Arc::new(Mutex::new(None)),
            status: Mutex::new(WhisperEngineStatus {
                state: "stopped".into(),
                loaded_model_id: None,
                using_gpu: false,
                message: "Motor Sherpa-ONNX em espera".into(),
            }),
            infer_lock: Arc::new(tokio::sync::Mutex::new(())),
        }
    }

    pub fn get_status(&self) -> WhisperEngineStatus {
        self.status.lock().clone()
    }

    pub fn loaded_model_id(&self) -> Option<String> {
        self.loaded.lock().as_ref().map(|m| m.model_id.clone())
    }

    pub fn stop(&self) {
        *self.loaded.lock() = None;
        *self.status.lock() = WhisperEngineStatus {
            state: "stopped".into(),
            loaded_model_id: None,
            using_gpu: false,
            message: "Motor Sherpa-ONNX em espera".into(),
        };
    }

    pub async fn ensure_model_loaded(
        &self,
        paths: &AppPaths,
        spec: &AsrModelSpec,
        model_dir: &Path,
        language: &str,
        opts: &AsrRunOptions,
    ) -> anyhow::Result<()> {
        let norm_lang = if spec.engine == "sherpa-offline-cohere" {
            map_sherpa_language(language)
        } else {
            map_online_language(language)
        };
        let threads = if opts.threads > 0 {
            opts.threads.clamp(1, 32) as i32
        } else {
            self.hw.recommended_threads.clamp(1, 8) as i32
        };
        let config_key = format!(
            "{}|{}|{}|{}|{}|{}|{}|{}|{}",
            spec.engine,
            if spec.engine == "sherpa-offline-cohere" { norm_lang.as_str() } else { "*" },
            opts.decoding_method,
            opts.beam_size,
            threads,
            opts.hotwords.trim(),
            opts.hotwords_score,
            opts.cohere_use_punct,
            opts.cohere_use_itn,
        );

        {
            let guard = self.loaded.lock();
            if let Some(m) = guard.as_ref() {
                if m.model_id == spec.id && m.config_key == config_key {
                    return Ok(());
                }
            }
        }

        let Some(dll_path) = find_sherpa_capi_dll(paths) else {
            anyhow::bail!("sherpa-onnx-c-api.dll não encontrada.");
        };

        *self.status.lock() = WhisperEngineStatus {
            state: "loading".into(),
            loaded_model_id: Some(spec.id.to_string()),
            using_gpu: false,
            message: format!("Carregando {} em RAM (Sherpa C-API)...", spec.name),
        };
        *self.loaded.lock() = None;

        let mid = spec.id.to_string();
        let mname = spec.name.to_string();
        let engine_kind = spec.engine.to_string();
        let mdir = model_dir.to_path_buf();
        let opts_owned = opts.clone();
        let loaded_arc = self.loaded.clone();

        let res = tokio::task::spawn_blocking(move || -> anyhow::Result<()> {
            let api = get_or_load_api(&dll_path)?;
            let handle =
                create_recognizer_handle(&api, &engine_kind, &mdir, &norm_lang, threads, &opts_owned)?;
            *loaded_arc.lock() = Some(LoadedSherpaRecognizer {
                model_id: mid,
                config_key,
                api,
                handle,
            });
            Ok(())
        })
        .await;

        match res {
            Ok(Ok(())) => {
                *self.status.lock() = WhisperEngineStatus {
                    state: "ready".into(),
                    loaded_model_id: Some(spec.id.to_string()),
                    using_gpu: false,
                    message: format!("Modelo {mname} quente em memória (Sherpa CPU)"),
                };
                Ok(())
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
            Err(je) => {
                let msg = je.to_string();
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

    #[allow(clippy::too_many_arguments)]
    pub async fn transcribe_pcm_f32_with_control(
        &self,
        paths: &AppPaths,
        spec: &AsrModelSpec,
        model_dir: &Path,
        samples_16k_mono: Vec<f32>,
        language: &str,
        opts: &AsrRunOptions,
        cancel: Arc<AtomicBool>,
        on_progress: ProgressCallback,
    ) -> anyhow::Result<Vec<TranscriptSegment>> {
        if samples_16k_mono.is_empty() {
            return Ok(Vec::new());
        }
        if cancel.load(Ordering::Relaxed) {
            anyhow::bail!("CANCELLED");
        }

        // Fallback automático via CLI se C-API DLL não estiver presente ou falhar no carregamento
        if find_sherpa_capi_dll(paths).is_none() {
            return sherpa_asr::transcribe_pcm_via_cli(
                paths,
                &self.hw,
                spec.engine,
                spec.id,
                model_dir,
                &samples_16k_mono,
                language,
                opts,
                cancel,
                on_progress,
            )
            .await;
        }

        let _guard = self.infer_lock.lock().await;
        if cancel.load(Ordering::Relaxed) {
            anyhow::bail!("CANCELLED");
        }

        on_progress(5, format!("Preparando {} na RAM...", spec.name));
        if let Err(capi_err) = self
            .ensure_model_loaded(paths, spec, model_dir, language, opts)
            .await
        {
            eprintln!("Sherpa C-API fallback para CLI ({capi_err})");
            return sherpa_asr::transcribe_pcm_via_cli(
                paths,
                &self.hw,
                spec.engine,
                spec.id,
                model_dir,
                &samples_16k_mono,
                language,
                opts,
                cancel,
                on_progress,
            )
            .await;
        }

        let loaded_arc = self.loaded.clone();
        let label = spec.badge.to_string();
        let req_lang = map_online_language(language);
        let max_win_sec = opts.speech_window_max_sec.clamp(8.0, 30.0);

        tokio::task::spawn_blocking(move || -> anyhow::Result<Vec<TranscriptSegment>> {
            let sr = 16_000usize;
            let total_sec = samples_16k_mono.len() as f64 / sr as f64;
            let windows: Vec<(usize, usize)> = if total_sec <= 6.5 {
                vec![(0, samples_16k_mono.len())]
            } else {
                let detected = audio_editor::detect_speech_windows_pcm(
                    &samples_16k_mono,
                    1.0,
                    2.0,
                    max_win_sec,
                );
                if detected.is_empty() {
                    vec![(0, samples_16k_mono.len())]
                } else {
                    detected
                }
            };

            let total_blocks = windows.len().max(1);
            let guard = loaded_arc.lock();
            let rec = guard
                .as_ref()
                .ok_or_else(|| anyhow::anyhow!("Modelo Sherpa-ONNX não está carregado."))?;

            let mut all_segments = Vec::new();
            for (idx, (s_idx, e_idx)) in windows.into_iter().enumerate() {
                if cancel.load(Ordering::Relaxed) {
                    anyhow::bail!("CANCELLED");
                }
                let slice = &samples_16k_mono[s_idx..e_idx];
                if slice.len() < sr / 6 {
                    continue;
                }

                if total_blocks > 1 {
                    let pct = ((idx as f64 / total_blocks as f64) * 88.0 + 8.0)
                        .round()
                        .clamp(8.0, 97.0) as u8;
                    on_progress(
                        pct,
                        format!("{label}: bloco {}/{} • {}%", idx + 1, total_blocks, pct),
                    );
                } else {
                    on_progress(50, format!("Decodificando com {label}..."));
                }

                let txt = match rec.handle {
                    RecognizerHandle::Online(ptr) => {
                        decode_online_slice(&rec.api, ptr, slice, &req_lang)
                    }
                    RecognizerHandle::Offline(ptr) => decode_offline_slice(&rec.api, ptr, slice),
                };

                let trimmed = txt.trim().to_string();
                if !trimmed.is_empty() {
                    all_segments.push(TranscriptSegment {
                        start: ((s_idx as f64 / sr as f64) * 100.0).round() / 100.0,
                        end: ((e_idx as f64 / sr as f64) * 100.0).round() / 100.0,
                        text: trimmed,
                        speaker: None,
                    });
                }
            }

            Ok(deduplicate_repetitive_segments(all_segments))
        })
        .await?
    }
}

fn cstr(s: &str) -> anyhow::Result<CString> {
    Ok(CString::new(s)?)
}

fn create_recognizer_handle(
    api: &SherpaApi,
    engine_kind: &str,
    model_dir: &Path,
    lang: &str,
    threads: i32,
    opts: &AsrRunOptions,
) -> anyhow::Result<RecognizerHandle> {
    let provider_c = cstr("cpu")?;
    let decoding_str = if opts.decoding_method == "modified_beam_search" {
        "modified_beam_search"
    } else {
        "greedy_search"
    };
    let decoding_c = cstr(decoding_str)?;
    let beam_size = opts.beam_size.clamp(2, 10);
    let modeling_unit_c = cstr("cjkchar")?;
    let hw_clean = opts
        .hotwords
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    let use_hotwords = decoding_str == "modified_beam_search" && !hw_clean.is_empty();
    let hw_c = if use_hotwords {
        cstr(&format!("{hw_clean}\n")).ok()
    } else {
        None
    };

    match engine_kind {
        "sherpa-online-transducer" => {
            let (enc, dec, joiner, tok) = sherpa_asr::resolve_parakeet_files(model_dir).ok_or_else(|| {
                anyhow::anyhow!(
                    "Arquivos do modelo streaming incompletos em {}",
                    model_dir.display()
                )
            })?;
            let enc_c = cstr(&enc.to_string_lossy())?;
            let dec_c = cstr(&dec.to_string_lossy())?;
            let joiner_c = cstr(&joiner.to_string_lossy())?;
            let tok_c = cstr(&tok.to_string_lossy())?;

            // Sherpa-ONNX online recognizer espera 80 por padrão (ou 128 dependendo do modelo).
            // Tenta com hotwords se configurados e faz fallback sem hotwords caso o modelo rejeite.
            for allow_hw in if hw_c.is_some() { vec![true, false] } else { vec![false] } {
                for feat_dim in [80i32, 128i32] {
                    for model_type_str in ["", "nemo_transducer", "conformer"] {
                        let mtype_c = cstr(model_type_str)?;
                        let mut cfg: SherpaOnnxOnlineRecognizerConfig = unsafe { std::mem::zeroed() };
                        cfg.feat_config.sample_rate = 16_000;
                        cfg.feat_config.feature_dim = feat_dim;
                        cfg.model_config.transducer.encoder = enc_c.as_ptr();
                        cfg.model_config.transducer.decoder = dec_c.as_ptr();
                        cfg.model_config.transducer.joiner = joiner_c.as_ptr();
                        cfg.model_config.tokens = tok_c.as_ptr();
                        cfg.model_config.num_threads = threads;
                        cfg.model_config.provider = provider_c.as_ptr();
                        cfg.model_config.debug = 0;
                        cfg.model_config.model_type = mtype_c.as_ptr();
                        cfg.model_config.modeling_unit = modeling_unit_c.as_ptr();
                        cfg.decoding_method = decoding_c.as_ptr();
                        cfg.max_active_paths = beam_size;
                        cfg.hotwords_score = opts.hotwords_score;
                        if allow_hw {
                            if let Some(ref hc) = hw_c {
                                cfg.hotwords_buf = hc.as_ptr();
                                cfg.hotwords_buf_size = hc.as_bytes().len() as i32;
                            }
                        }

                        let ptr = unsafe { (api.create_online_rec)(&cfg) };
                        if !ptr.is_null() {
                            return Ok(RecognizerHandle::Online(ptr));
                        }
                    }
                }
            }
            anyhow::bail!("SherpaOnnxCreateOnlineRecognizer falhou para {}", model_dir.display())
        }
        "sherpa-offline-transducer" => {
            let (enc, dec, joiner, tok) = sherpa_asr::resolve_parakeet_files(model_dir).ok_or_else(|| {
                anyhow::anyhow!("Arquivos do Parakeet incompletos em {}", model_dir.display())
            })?;
            let enc_c = cstr(&enc.to_string_lossy())?;
            let dec_c = cstr(&dec.to_string_lossy())?;
            let joiner_c = cstr(&joiner.to_string_lossy())?;
            let tok_c = cstr(&tok.to_string_lossy())?;
            let mtype_c = cstr("nemo_transducer")?;

            let mut cfg: SherpaOnnxOfflineRecognizerConfig = unsafe { std::mem::zeroed() };
            cfg.feat_config.sample_rate = 16_000;
            cfg.feat_config.feature_dim = 80;
            cfg.model_config.transducer.encoder = enc_c.as_ptr();
            cfg.model_config.transducer.decoder = dec_c.as_ptr();
            cfg.model_config.transducer.joiner = joiner_c.as_ptr();
            cfg.model_config.tokens = tok_c.as_ptr();
            cfg.model_config.num_threads = threads;
            cfg.model_config.provider = provider_c.as_ptr();
            cfg.model_config.model_type = mtype_c.as_ptr();
            cfg.decoding_method = decoding_c.as_ptr();
            cfg.max_active_paths = beam_size;
            cfg.hotwords_score = opts.hotwords_score;
            if let Some(ref hc) = hw_c {
                cfg.hotwords_file = hc.as_ptr();
            }

            let mut ptr = unsafe { (api.create_offline_rec)(&cfg) };
            if ptr.is_null() && hw_c.is_some() {
                cfg.hotwords_file = std::ptr::null();
                ptr = unsafe { (api.create_offline_rec)(&cfg) };
            }
            if ptr.is_null() && decoding_str == "modified_beam_search" {
                let fallback_dec = cstr("greedy_search")?;
                cfg.decoding_method = fallback_dec.as_ptr();
                ptr = unsafe { (api.create_offline_rec)(&cfg) };
            }
            if ptr.is_null() {
                anyhow::bail!("SherpaOnnxCreateOfflineRecognizer falhou para Parakeet.");
            }
            Ok(RecognizerHandle::Offline(ptr))
        }
        "sherpa-offline-cohere" => {
            let (enc, dec, tok) = sherpa_asr::resolve_cohere_2b_files(model_dir).ok_or_else(|| {
                anyhow::anyhow!("Arquivos do Cohere 2B incompletos em {}", model_dir.display())
            })?;
            let enc_c = cstr(&enc.to_string_lossy())?;
            let dec_c = cstr(&dec.to_string_lossy())?;
            let tok_c = cstr(&tok.to_string_lossy())?;
            let lang_c = cstr(lang)?;

            let mut cfg: SherpaOnnxOfflineRecognizerConfig = unsafe { std::mem::zeroed() };
            cfg.feat_config.sample_rate = 16_000;
            cfg.feat_config.feature_dim = 80;
            cfg.model_config.cohere_transcribe.encoder = enc_c.as_ptr();
            cfg.model_config.cohere_transcribe.decoder = dec_c.as_ptr();
            cfg.model_config.cohere_transcribe.language = lang_c.as_ptr();
            cfg.model_config.cohere_transcribe.use_punct = if opts.cohere_use_punct { 1 } else { 0 };
            cfg.model_config.cohere_transcribe.use_itn = if opts.cohere_use_itn { 1 } else { 0 };
            cfg.model_config.tokens = tok_c.as_ptr();
            cfg.model_config.num_threads = threads;
            cfg.model_config.provider = provider_c.as_ptr();
            cfg.decoding_method = decoding_c.as_ptr();
            cfg.max_active_paths = beam_size;

            let mut ptr = unsafe { (api.create_offline_rec)(&cfg) };
            if ptr.is_null() && decoding_str == "modified_beam_search" {
                let fallback_dec = cstr("greedy_search")?;
                cfg.decoding_method = fallback_dec.as_ptr();
                ptr = unsafe { (api.create_offline_rec)(&cfg) };
            }
            if ptr.is_null() {
                anyhow::bail!("SherpaOnnxCreateOfflineRecognizer falhou para Cohere 2B.");
            }
            Ok(RecognizerHandle::Offline(ptr))
        }
        _ => anyhow::bail!("Engine Sherpa C-API não suportado: {engine_kind}"),
    }
}

fn decode_online_slice(
    api: &SherpaApi,
    rec_ptr: *const SherpaOnlineRecognizerOpaque,
    samples: &[f32],
    language: &str,
) -> String {
    unsafe {
        let stream = (api.create_online_stream)(rec_ptr);
        if stream.is_null() {
            return String::new();
        }

        if !language.is_empty() && language != "auto" {
            if let (Ok(k), Ok(v)) = (cstr("language"), cstr(language)) {
                (api.online_set_option)(stream, k.as_ptr(), v.as_ptr());
            }
        }

        // Alimenta em chunks de 200ms (3200 amostras @ 16kHz), exatamente como sherpa-onnx streaming espera
        for chunk in samples.chunks(3_200) {
            (api.online_accept_waveform)(stream, 16_000, chunk.as_ptr(), chunk.len() as i32);
            while (api.is_online_ready)(rec_ptr, stream) != 0 {
                (api.decode_online)(rec_ptr, stream);
            }
        }
        // Tail padding de 0.6s para liberar frames finais do encoder cache-aware
        let tail = vec![0.0f32; 9_600];
        (api.online_accept_waveform)(stream, 16_000, tail.as_ptr(), tail.len() as i32);
        (api.online_input_finished)(stream);

        while (api.is_online_ready)(rec_ptr, stream) != 0 {
            (api.decode_online)(rec_ptr, stream);
        }

        let res = (api.get_online_result)(rec_ptr, stream);
        let text = if !res.is_null() && !(*res).text.is_null() {
            CStr::from_ptr((*res).text).to_string_lossy().trim().to_string()
        } else {
            String::new()
        };
        if !res.is_null() {
            (api.destroy_online_result)(res);
        }
        (api.destroy_online_stream)(stream);
        text
    }
}

fn decode_offline_slice(
    api: &SherpaApi,
    rec_ptr: *const SherpaOfflineRecognizerOpaque,
    samples: &[f32],
) -> String {
    unsafe {
        let stream = (api.create_offline_stream)(rec_ptr);
        if stream.is_null() {
            return String::new();
        }

        (api.accept_waveform_offline)(stream, 16_000, samples.as_ptr(), samples.len() as i32);
        (api.decode_offline_stream)(rec_ptr, stream);

        let res = (api.get_offline_result)(stream);
        let text = if !res.is_null() && !(*res).text.is_null() {
            CStr::from_ptr((*res).text).to_string_lossy().trim().to_string()
        } else {
            String::new()
        };
        if !res.is_null() {
            (api.destroy_offline_result)(res);
        }
        (api.destroy_offline_stream)(stream);
        text
    }
}

fn map_sherpa_language(lang: &str) -> String {
    let low = lang.trim().to_ascii_lowercase();
    let primary = low.split(['-', '_']).next().unwrap_or("pt");
    match primary {
        "ar" | "de" | "el" | "en" | "es" | "fr" | "it" | "ja" | "ko" | "nl" | "pl" | "pt"
        | "vi" | "zh" => primary.to_string(),
        _ => "pt".to_string(),
    }
}

fn map_online_language(lang: &str) -> String {
    let low = lang.trim().to_ascii_lowercase();
    if low.is_empty() || low == "auto" {
        return "auto".to_string();
    }
    low.split(['-', '_']).next().unwrap_or("auto").to_string()
}
