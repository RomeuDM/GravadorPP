use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

use ort::environment::Environment;
use ort::session::Session;
use ort::value::{Tensor, ValueType};
use parking_lot::Mutex;
use rustfft::{num_complex::Complex, FftPlanner};

use crate::asr_utils::{deduplicate_repetitive_segments, load_audio_as_16k_mono_f32, ProgressCallback};
use crate::audio_editor;
use crate::models::{HardwareProfile, TranscriptSegment, WhisperEngineStatus};
use crate::paths::AppPaths;

pub const COHERE_REPO_DIR: &str = "sherpa-onnx-cohere-transcribe-2.0-nano-int8";
const EOS_TOKEN: &str = "<|endoftext|>";

static ORT_ENV: OnceLock<Result<Environment, String>> = OnceLock::new();

pub struct LoadedCohereModel {
    pub model_id: String,
    pub model_dir: PathBuf,
    encoder: Session,
    decoder: Session,
    mel_input_name: String,
    offset_is_scalar: bool,
    cache_dims: [usize; 5],
    tokens_map: HashMap<String, i64>,
    id_to_token: Vec<String>,
    eos_id: i64,
}

pub struct CohereEngine {
    hw: HardwareProfile,
    loaded: Arc<Mutex<Option<LoadedCohereModel>>>,
    status: Mutex<WhisperEngineStatus>,
    infer_lock: Arc<tokio::sync::Mutex<()>>,
}

impl CohereEngine {
    pub fn new(hw: HardwareProfile) -> Self {
        Self {
            hw,
            loaded: Arc::new(Mutex::new(None)),
            status: Mutex::new(WhisperEngineStatus {
                state: "stopped".into(),
                loaded_model_id: None,
                using_gpu: false,
                message: "Motor Cohere em espera".into(),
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
            message: "Motor Cohere em espera".into(),
        };
    }

    pub async fn ensure_model_loaded(
        &self,
        model_id: &str,
        model_dir: &Path,
        dll_path: &Path,
        threads_override: usize,
    ) -> anyhow::Result<()> {
        if !model_dir.exists() {
            anyhow::bail!("Pasta do modelo Cohere não encontrada: {}", model_dir.display());
        }
        if !dll_path.exists() {
            anyhow::bail!("onnxruntime.dll não encontrada: {}", dll_path.display());
        }

        let threads = if threads_override > 0 {
            threads_override.clamp(1, 32)
        } else {
            self.hw.recommended_threads.clamp(1, 8)
        };

        {
            let guard = self.loaded.lock();
            if let Some(m) = guard.as_ref() {
                if m.model_id == model_id && m.model_dir == model_dir {
                    return Ok(());
                }
            }
        }

        *self.status.lock() = WhisperEngineStatus {
            state: "loading".into(),
            loaded_model_id: Some(model_id.to_string()),
            using_gpu: false,
            message: format!("Carregando {model_id} (ONNX Runtime)..."),
        };
        *self.loaded.lock() = None;

        let mid = model_id.to_string();
        let mdir = model_dir.to_path_buf();
        let dll = dll_path.to_path_buf();
        let loaded_arc = self.loaded.clone();

        let res = tokio::task::spawn_blocking(move || -> anyhow::Result<()> {
            let env = get_or_init_ort_env(&dll)?;
            let (enc_path, dec_path, tok_path) = resolve_cohere_files(&mdir)
                .ok_or_else(|| anyhow::anyhow!("Arquivos encoder/decoder/tokens.txt incompletos em {}", mdir.display()))?;

            let (tokens_map, id_to_token) = load_tokens_txt(&tok_path)?;
            let eos_id = *tokens_map.get(EOS_TOKEN).unwrap_or(&3);

            let encoder = Session::builder(&env)?
                .with_intra_threads(threads)
                .map_err(|e| anyhow::anyhow!("{e}"))?
                .commit_from_file(&enc_path)?;
            let decoder = Session::builder(&env)?
                .with_intra_threads(threads)
                .map_err(|e| anyhow::anyhow!("{e}"))?
                .commit_from_file(&dec_path)?;

            let mel_input_name = encoder
                .inputs()
                .first()
                .map(|o| o.name().to_string())
                .unwrap_or_else(|| "audio_signal".to_string());

            let offset_is_scalar = decoder
                .inputs()
                .iter()
                .find(|o| o.name() == "offset")
                .map(|o| match o.dtype() {
                    ValueType::Tensor { shape, .. } => shape.is_empty(),
                    _ => true,
                })
                .unwrap_or(true);

            let cache_dims = extract_decoder_cache_dims(&decoder)?;

            *loaded_arc.lock() = Some(LoadedCohereModel {
                model_id: mid,
                model_dir: mdir,
                encoder,
                decoder,
                mel_input_name,
                offset_is_scalar,
                cache_dims,
                tokens_map,
                id_to_token,
                eos_id,
            });
            Ok(())
        })
        .await;

        match res {
            Ok(Ok(())) => {
                *self.status.lock() = WhisperEngineStatus {
                    state: "ready".into(),
                    loaded_model_id: Some(model_id.to_string()),
                    using_gpu: false,
                    message: format!("Modelo {model_id} carregado (ONNX CPU)"),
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

    pub async fn transcribe_file_with_control(
        &self,
        hw: &HardwareProfile,
        temp_dir: &Path,
        model_id: &str,
        model_dir: &Path,
        dll_path: &Path,
        input_path: &Path,
        language: &str,
        cancel: Arc<AtomicBool>,
        on_progress: ProgressCallback,
    ) -> anyhow::Result<Vec<TranscriptSegment>> {
        if cancel.load(Ordering::Relaxed) {
            anyhow::bail!("CANCELLED");
        }
        on_progress(2, "Decodificando áudio para Cohere Transcribe 2.0...".into());
        let samples = load_audio_as_16k_mono_f32(hw, temp_dir, input_path).await?;
        self.transcribe_pcm_f32_with_control(
            model_id,
            model_dir,
            dll_path,
            samples,
            language,
            0,
            24.0,
            true,
            cancel,
            on_progress,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn transcribe_pcm_f32_with_control(
        &self,
        model_id: &str,
        model_dir: &Path,
        dll_path: &Path,
        samples_16k_mono: Vec<f32>,
        language: &str,
        threads_override: usize,
        speech_window_max_sec: f64,
        use_punct: bool,
        cancel: Arc<AtomicBool>,
        on_progress: ProgressCallback,
    ) -> anyhow::Result<Vec<TranscriptSegment>> {
        if samples_16k_mono.is_empty() {
            return Ok(Vec::new());
        }
        if cancel.load(Ordering::Relaxed) {
            anyhow::bail!("CANCELLED");
        }

        let _guard = self.infer_lock.lock().await;
        if cancel.load(Ordering::Relaxed) {
            anyhow::bail!("CANCELLED");
        }

        on_progress(5, format!("Carregando {model_id} (ONNX)..."));
        self.ensure_model_loaded(model_id, model_dir, dll_path, threads_override)
            .await?;

        let lang = map_cohere_language(language);
        let max_win = speech_window_max_sec.clamp(8.0, 30.0);
        let loaded_arc = self.loaded.clone();

        tokio::task::spawn_blocking(move || -> anyhow::Result<Vec<TranscriptSegment>> {
            let sr = 16_000usize;
            let windows = {
                let detected =
                    audio_editor::detect_speech_windows_pcm(&samples_16k_mono, 1.2, 2.0, max_win);
                if detected.is_empty() {
                    vec![(0, samples_16k_mono.len())]
                } else {
                    detected
                }
            };

            let total_blocks = windows.len().max(1);
            let mut segments = Vec::new();
            let mut guard = loaded_arc.lock();
            let model = guard
                .as_mut()
                .ok_or_else(|| anyhow::anyhow!("Modelo Cohere não carregado."))?;

            let prompt_tokens = build_cohere_v2_prompt(&model.tokens_map, &lang, use_punct)?;

            for (idx, (s_idx, e_idx)) in windows.into_iter().enumerate() {
                if cancel.load(Ordering::Relaxed) {
                    anyhow::bail!("CANCELLED");
                }
                let slice = &samples_16k_mono[s_idx..e_idx];
                if slice.len() < sr / 4 {
                    continue;
                }

                let pct = ((idx as f64 / total_blocks as f64) * 90.0 + 8.0).clamp(8.0, 98.0) as u8;
                on_progress(
                    pct,
                    format!("Cohere 2.0: bloco {}/{} • {}%", idx + 1, total_blocks, pct),
                );

                let text = decode_cohere_window(model, slice, &prompt_tokens, &cancel)?;
                if !text.trim().is_empty() {
                    let t0 = s_idx as f64 / sr as f64;
                    let t1 = e_idx as f64 / sr as f64;
                    segments.push(TranscriptSegment {
                        start: (t0 * 100.0).round() / 100.0,
                        end: (t1 * 100.0).round() / 100.0,
                        text: text.trim().to_string(),
                        speaker: None,
                    });
                }
            }

            Ok(deduplicate_repetitive_segments(segments))
        })
        .await?
    }
}

fn get_or_init_ort_env(dll_path: &Path) -> anyhow::Result<Environment> {
    let res = ORT_ENV.get_or_init(|| {
        ort::init_from(dll_path)
            .map_err(|e| format!("Falha ao carregar onnxruntime.dll: {e}"))?
            .build()
            .map_err(|e| format!("Falha ao inicializar ORT Environment: {e}"))
    });
    match res {
        Ok(env) => Ok(env.clone()),
        Err(msg) => anyhow::bail!("{msg}"),
    }
}

pub fn find_onnxruntime_dll(paths: &AppPaths) -> Option<PathBuf> {
    for base in [&paths.diarization_dir, &paths.models_dir] {
        if let Some(p) = find_file_recursive(base, |name| name.eq_ignore_ascii_case("onnxruntime.dll")) {
            return Some(p);
        }
    }
    None
}

pub fn resolve_cohere_files(dir: &Path) -> Option<(PathBuf, PathBuf, PathBuf)> {
    let enc = find_file_recursive(dir, |name| {
        let low = name.to_ascii_lowercase();
        low.contains("encoder") && low.ends_with(".onnx")
    })?;
    let dec = find_file_recursive(dir, |name| {
        let low = name.to_ascii_lowercase();
        low.contains("decoder") && low.ends_with(".onnx")
    })?;
    let tok = find_file_recursive(dir, |name| name.eq_ignore_ascii_case("tokens.txt"))?;
    Some((enc, dec, tok))
}

pub fn dir_onnx_total_bytes(dir: &Path) -> u64 {
    resolve_cohere_files(dir)
        .map(|(e, d, t)| {
            [e, d, t]
                .iter()
                .filter_map(|p| std::fs::metadata(p).ok().map(|m| m.len()))
                .sum()
        })
        .unwrap_or(0)
}

fn find_file_recursive<F>(dir: &Path, pred: F) -> Option<PathBuf>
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

fn load_tokens_txt(path: &Path) -> anyhow::Result<(HashMap<String, i64>, Vec<String>)> {
    let raw = std::fs::read_to_string(path)?;
    let mut map = HashMap::new();
    let mut pairs = Vec::new();
    let mut max_id = 0usize;

    for line in raw.lines() {
        let trimmed = line.trim_end_matches(&['\r', '\n'][..]);
        if let Some((tok, id_str)) = trimmed.rsplit_once(' ') {
            if let Ok(id) = id_str.parse::<usize>() {
                map.insert(tok.to_string(), id as i64);
                pairs.push((id, tok.to_string()));
                max_id = max_id.max(id);
            }
        }
    }

    let mut id_to_token = vec![String::new(); max_id + 1];
    for (id, tok) in pairs {
        id_to_token[id] = tok;
    }
    Ok((map, id_to_token))
}

fn extract_decoder_cache_dims(decoder: &Session) -> anyhow::Result<[usize; 5]> {
    let cache_outlet = decoder
        .inputs()
        .iter()
        .find(|o| o.name() == "in_n_layer_self_k_cache")
        .or_else(|| decoder.inputs().get(1))
        .ok_or_else(|| anyhow::anyhow!("Decoder Cohere sem tensor de KV cache."))?;

    if let ValueType::Tensor { shape, .. } = cache_outlet.dtype() {
        if shape.len() == 5 {
            return Ok([
                shape[0].max(1) as usize,
                if shape[1] > 0 { shape[1] as usize } else { 1 },
                shape[2].max(1) as usize,
                shape[3].max(64) as usize,
                shape[4].max(1) as usize,
            ]);
        }
    }
    anyhow::bail!("Shape inesperado no cache do decoder Cohere.")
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

fn build_cohere_v2_prompt(
    tokens: &HashMap<String, i64>,
    lang: &str,
    use_punct: bool,
) -> anyhow::Result<Vec<i64>> {
    let lang_tok = format!("<|{lang}|>");
    let pnc_tok = if !use_punct && tokens.contains_key("<|nopnc|>") {
        "<|nopnc|>"
    } else {
        "<|pnc|>"
    };
    let template = [
        "\u{2581}",
        "<|startofcontext|>",
        "<|startoftranscript|>",
        pnc_tok,
        "<|verbatim|>",
        lang_tok.as_str(),
    ];
    let mut ids = Vec::with_capacity(template.len());
    for t in template {
        let id = tokens
            .get(t)
            .copied()
            .ok_or_else(|| anyhow::anyhow!("Token de prompt ausente em tokens.txt: {t}"))?;
        ids.push(id);
    }
    Ok(ids)
}

fn decode_cohere_window(
    model: &mut LoadedCohereModel,
    samples_16k: &[f32],
    prompt_ids: &[i64],
    cancel: &Arc<AtomicBool>,
) -> anyhow::Result<String> {
    let (mel, n_frames) = compute_cohere_mel_128(samples_16k);
    if n_frames == 0 {
        return Ok(String::new());
    }

    let mel_tensor = Tensor::from_array(([1usize, 128usize, n_frames], mel.into_boxed_slice()))?;
    let enc_outputs = model
        .encoder
        .run(ort::inputs![model.mel_input_name.as_str() => mel_tensor])?;

    let (ck_shape, ck_slice) = enc_outputs[0].try_extract_tensor::<f32>()?;
    let (cv_shape, cv_slice) = enc_outputs[1].try_extract_tensor::<f32>()?;
    let cross_k_dims: Vec<usize> = ck_shape.iter().map(|&d| d.max(1) as usize).collect();
    let cross_v_dims: Vec<usize> = cv_shape.iter().map(|&d| d.max(1) as usize).collect();
    let cross_k_vec = ck_slice.to_vec();
    let cross_v_vec = cv_slice.to_vec();
    drop(enc_outputs);

    let [nl, bs, nkv, max_seq, hdim] = model.cache_dims;
    let cache_len = nl * bs * nkv * max_seq * hdim;
    let mut k_cache_vec = vec![0.0f32; cache_len];
    let mut v_cache_vec = vec![0.0f32; cache_len];

    let max_new_tokens = max_seq.saturating_sub(prompt_ids.len());
    let budget = ((n_frames / 100) * 12).max(32).min(max_new_tokens);

    let tok_tensor = Tensor::from_array((
        [1usize, prompt_ids.len()],
        prompt_ids.to_vec().into_boxed_slice(),
    ))?;
    let kc_tensor = Tensor::from_array(([nl, bs, nkv, max_seq, hdim], k_cache_vec.into_boxed_slice()))?;
    let vc_tensor = Tensor::from_array(([nl, bs, nkv, max_seq, hdim], v_cache_vec.into_boxed_slice()))?;
    let ck_tensor = Tensor::from_array((cross_k_dims.clone(), cross_k_vec.clone().into_boxed_slice()))?;
    let cv_tensor = Tensor::from_array((cross_v_dims.clone(), cross_v_vec.clone().into_boxed_slice()))?;
    let off_tensor = make_offset_tensor(model.offset_is_scalar, 0)?;

    let dec_out = model.decoder.run(ort::inputs![
        "tokens" => tok_tensor,
        "in_n_layer_self_k_cache" => kc_tensor,
        "in_n_layer_self_v_cache" => vc_tensor,
        "n_layer_cross_k" => ck_tensor,
        "n_layer_cross_v" => cv_tensor,
        "offset" => off_tensor,
    ])?;

    let (l_shape, l_data) = dec_out[0].try_extract_tensor::<f32>()?;
    let mut next_id = argmax_last_logit(l_shape, l_data);
    let (_, ok_data) = dec_out[1].try_extract_tensor::<f32>()?;
    let (_, ov_data) = dec_out[2].try_extract_tensor::<f32>()?;
    k_cache_vec = ok_data.to_vec();
    v_cache_vec = ov_data.to_vec();
    drop(dec_out);

    let mut out_ids = Vec::with_capacity(budget);
    let mut offset_val = prompt_ids.len() as i64;
    let mut repeat_run = 0usize;

    for _ in 0..budget {
        if cancel.load(Ordering::Relaxed) {
            anyhow::bail!("CANCELLED");
        }
        if next_id == model.eos_id {
            break;
        }
        if out_ids.last().copied() == Some(next_id) {
            repeat_run += 1;
            if repeat_run >= 6 {
                break;
            }
        } else {
            repeat_run = 0;
        }
        out_ids.push(next_id);

        let step_tok = Tensor::from_array(([1usize, 1usize], vec![next_id].into_boxed_slice()))?;
        let kc_t = Tensor::from_array(([nl, bs, nkv, max_seq, hdim], k_cache_vec.into_boxed_slice()))?;
        let vc_t = Tensor::from_array(([nl, bs, nkv, max_seq, hdim], v_cache_vec.into_boxed_slice()))?;
        let ck_t = Tensor::from_array((cross_k_dims.clone(), cross_k_vec.clone().into_boxed_slice()))?;
        let cv_t = Tensor::from_array((cross_v_dims.clone(), cross_v_vec.clone().into_boxed_slice()))?;
        let off_t = make_offset_tensor(model.offset_is_scalar, offset_val)?;

        let step_out = model.decoder.run(ort::inputs![
            "tokens" => step_tok,
            "in_n_layer_self_k_cache" => kc_t,
            "in_n_layer_self_v_cache" => vc_t,
            "n_layer_cross_k" => ck_t,
            "n_layer_cross_v" => cv_t,
            "offset" => off_t,
        ])?;

        let (ls, ld) = step_out[0].try_extract_tensor::<f32>()?;
        next_id = argmax_last_logit(ls, ld);
        let (_, okd) = step_out[1].try_extract_tensor::<f32>()?;
        let (_, ovd) = step_out[2].try_extract_tensor::<f32>()?;
        k_cache_vec = okd.to_vec();
        v_cache_vec = ovd.to_vec();
        offset_val += 1;
    }

    Ok(decode_token_ids(&out_ids, &model.id_to_token))
}

fn make_offset_tensor(is_scalar: bool, val: i64) -> anyhow::Result<Tensor<i64>> {
    if is_scalar {
        Ok(Tensor::from_array((Vec::<usize>::new(), vec![val].into_boxed_slice()))?)
    } else {
        Ok(Tensor::from_array(([1usize], vec![val].into_boxed_slice()))?)
    }
}

fn argmax_last_logit(shape: &[i64], data: &[f32]) -> i64 {
    if shape.len() < 3 || data.is_empty() {
        return 3;
    }
    let vocab = shape[shape.len() - 1].max(1) as usize;
    let start = data.len().saturating_sub(vocab);
    let slice = &data[start..];
    let mut best_idx = 0usize;
    let mut best_val = f32::NEG_INFINITY;
    for (i, &v) in slice.iter().enumerate() {
        if v > best_val {
            best_val = v;
            best_idx = i;
        }
    }
    best_idx as i64
}

fn decode_token_ids(out_ids: &[i64], id_to_token: &[String]) -> String {
    let mut raw_text = String::new();
    for &id in out_ids {
        if let Some(tok) = id_to_token.get(id as usize) {
            if tok.starts_with("<|") && tok.ends_with("|>") {
                continue;
            }
            raw_text.push_str(tok);
        }
    }

    // Converte tokens de byte-fallback (<0xHH>) para UTF-8
    let mut bytes = Vec::with_capacity(raw_text.len());
    let mut i = 0;
    let raw_bytes = raw_text.as_bytes();
    while i < raw_bytes.len() {
        if i + 6 <= raw_bytes.len()
            && &raw_bytes[i..i + 3] == b"<0x"
            && raw_bytes[i + 5] == b'>'
        {
            if let Ok(hex_str) = std::str::from_utf8(&raw_bytes[i + 3..i + 5]) {
                if let Ok(b) = u8::from_str_radix(hex_str, 16) {
                    bytes.push(b);
                    i += 6;
                    continue;
                }
            }
        }
        bytes.push(raw_bytes[i]);
        i += 1;
    }

    let decoded = String::from_utf8_lossy(&bytes).replace('\u{2581}', " ");
    decoded.trim().to_string()
}

/// Extrai espectrograma Log-Mel de 128 bandas compatível com Cohere Transcribe 2.0 (NeMo/kaldi_native_fbank)
pub fn compute_cohere_mel_128(samples_16k: &[f32]) -> (Vec<f32>, usize) {
    if samples_16k.is_empty() {
        return (Vec::new(), 0);
    }

    const SR: f64 = 16_000.0;
    const FRAME_SHIFT: usize = 160; // 10ms
    const FRAME_LEN: usize = 400;   // 25ms
    const N_FFT: usize = 512;
    const N_MELS: usize = 128;

    let n_frames = (samples_16k.len() + FRAME_SHIFT / 2) / FRAME_SHIFT;
    if n_frames == 0 {
        return (Vec::new(), 0);
    }

    // Janela Hann periódica/simétrica (kaldi hann)
    let hann: Vec<f32> = (0..FRAME_LEN)
        .map(|i| {
            let w = 0.5 * (1.0 - (2.0 * std::f64::consts::PI * i as f64 / FRAME_LEN as f64).cos());
            w as f32
        })
        .collect();

    let mel_fb = build_slaney_mel_filterbank(SR, N_FFT, N_MELS, 0.0, SR / 2.0);
    let mut planner = FftPlanner::<f32>::new();
    let fft = planner.plan_fft_forward(N_FFT);
    let mut fft_buf = vec![Complex::new(0.0f32, 0.0f32); N_FFT];

    let eps = f32::EPSILON / 2.0;
    let mut mel_t_major = vec![0.0f32; n_frames * N_MELS];
    let n_bins = N_FFT / 2 + 1;
    let mut power = vec![0.0f32; n_bins];
    let mut raw_frame = vec![0.0f32; FRAME_LEN];

    let n_len = samples_16k.len() as isize;
    for t in 0..n_frames {
        let center = (t * FRAME_SHIFT) as isize;
        let start = center - (FRAME_LEN as isize) / 2;

        for j in 0..FRAME_LEN {
            let idx = (start + j as isize).clamp(0, n_len - 1) as usize;
            raw_frame[j] = samples_16k[idx];
        }

        // Pre-emphasis 0.97 + janela Hann
        for j in (1..FRAME_LEN).rev() {
            raw_frame[j] -= 0.97 * raw_frame[j - 1];
        }
        raw_frame[0] -= 0.97 * raw_frame[0];

        for j in 0..N_FFT {
            fft_buf[j] = if j < FRAME_LEN {
                Complex::new(raw_frame[j] * hann[j], 0.0)
            } else {
                Complex::new(0.0, 0.0)
            };
        }

        fft.process(&mut fft_buf);
        for k in 0..n_bins {
            power[k] = fft_buf[k].norm_sqr();
        }

        for m in 0..N_MELS {
            let row = &mel_fb[m * n_bins..(m + 1) * n_bins];
            let mut sum = 0.0f32;
            for k in 0..n_bins {
                sum += row[k] * power[k];
            }
            mel_t_major[t * N_MELS + m] = (sum + eps).ln();
        }
    }

    // Normalização por banda (NemoNormalizePerFeature com sample_variance=false) e transposição para [128, T]
    let mut out = vec![0.0f32; N_MELS * n_frames];
    let inv_t = 1.0 / n_frames as f64;
    for m in 0..N_MELS {
        let mut sum = 0.0f64;
        for t in 0..n_frames {
            sum += mel_t_major[t * N_MELS + m] as f64;
        }
        let mean = sum * inv_t;
        let mut var_sum = 0.0f64;
        for t in 0..n_frames {
            let d = mel_t_major[t * N_MELS + m] as f64 - mean;
            var_sum += d * d;
        }
        let denom = ((var_sum * inv_t).sqrt() + 1e-5) as f32;
        let mean_f32 = mean as f32;
        for t in 0..n_frames {
            out[m * n_frames + t] = (mel_t_major[t * N_MELS + m] - mean_f32) / denom;
        }
    }

    (out, n_frames)
}

fn hz_to_mel_slaney(hz: f64) -> f64 {
    let f_sp = 200.0 / 3.0;
    let min_log_hz = 1000.0;
    let min_log_mel = min_log_hz / f_sp;
    let logstep = (6.4f64).ln() / 27.0;
    if hz >= min_log_hz {
        min_log_mel + (hz / min_log_hz).ln() / logstep
    } else {
        hz / f_sp
    }
}

fn mel_to_hz_slaney(mel: f64) -> f64 {
    let f_sp = 200.0 / 3.0;
    let min_log_hz = 1000.0;
    let min_log_mel = min_log_hz / f_sp;
    let logstep = (6.4f64).ln() / 27.0;
    if mel >= min_log_mel {
        min_log_hz * (logstep * (mel - min_log_mel)).exp()
    } else {
        mel * f_sp
    }
}

fn build_slaney_mel_filterbank(
    sr: f64,
    n_fft: usize,
    n_mels: usize,
    f_min: f64,
    f_max: f64,
) -> Vec<f32> {
    let n_bins = n_fft / 2 + 1;
    let mut fb = vec![0.0f32; n_mels * n_bins];
    let fft_freqs: Vec<f64> = (0..n_bins)
        .map(|k| k as f64 * sr / n_fft as f64)
        .collect();

    let mel_min = hz_to_mel_slaney(f_min);
    let mel_max = hz_to_mel_slaney(f_max);
    let mel_pts: Vec<f64> = (0..=(n_mels + 1))
        .map(|i| mel_to_hz_slaney(mel_min + (mel_max - mel_min) * (i as f64 / (n_mels + 1) as f64)))
        .collect();

    for m in 0..n_mels {
        let f_left = mel_pts[m];
        let f_center = mel_pts[m + 1];
        let f_right = mel_pts[m + 2];
        let enorm = 2.0 / (f_right - f_left).max(1e-9);
        for (k, &freq) in fft_freqs.iter().enumerate() {
            let lower = (freq - f_left) / (f_center - f_left).max(1e-9);
            let upper = (f_right - freq) / (f_right - f_center).max(1e-9);
            let w = lower.min(upper).max(0.0) * enorm;
            fb[m * n_bins + k] = w as f32;
        }
    }
    fb
}
