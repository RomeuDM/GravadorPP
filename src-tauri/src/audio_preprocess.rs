use std::path::Path;

#[derive(Debug, Clone, Copy)]
pub struct PreprocessConfig {
    pub auto_normalize: bool,
    pub target_rms: f32,
    pub max_gain: f32,
    pub highpass_hz: f32,
}

impl Default for PreprocessConfig {
    fn default() -> Self {
        Self {
            auto_normalize: true,
            target_rms: 0.15,
            max_gain: 10.0,
            highpass_hz: 75.0,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct AudioPreprocessStats {
    pub rms_before: f32,
    pub rms_after: f32,
    pub applied_gain: f32,
}

/// Pré-processamento compartilhado de PCM 16 kHz mono antes de qualquer motor ASR ou diarização:
/// 1) Remove DC offset e sub-graves opcionais com filtro passa-alta de 1 polo (`highpass_hz`);
/// 2) Quando `auto_normalize == true`, normaliza faixas baixas para `target_rms` (limitado por `max_gain`)
///    com limitador suave, sem amplificar silêncio puro.
pub fn preprocess_pcm_16k_for_asr(samples: &mut [f32], auto_normalize: bool) -> AudioPreprocessStats {
    let cfg = PreprocessConfig {
        auto_normalize,
        ..Default::default()
    };
    preprocess_pcm_16k_with_config(samples, &cfg)
}

pub fn preprocess_pcm_16k_with_config(
    samples: &mut [f32],
    cfg: &PreprocessConfig,
) -> AudioPreprocessStats {
    if samples.is_empty() {
        return AudioPreprocessStats {
            rms_before: 0.0,
            rms_after: 0.0,
            applied_gain: 1.0,
        };
    }

    let mean = (samples.iter().map(|&x| x as f64).sum::<f64>() / samples.len() as f64) as f32;
    let use_hp = cfg.highpass_hz > 1.0;
    let alpha = if use_hp {
        let hz = cfg.highpass_hz.clamp(15.0, 300.0) as f64;
        let rc = 1.0 / (2.0 * std::f64::consts::PI * hz);
        let dt = 1.0 / 16_000.0;
        (rc / (rc + dt)) as f32
    } else {
        0.0
    };

    let mut prev_x = samples
        .first()
        .map(|&x| if x.is_finite() { x - mean } else { 0.0 })
        .unwrap_or(0.0);
    let mut prev_y = 0.0f32;
    let mut total_sq = 0.0f64;

    for s in samples.iter_mut() {
        let centered = if s.is_finite() { *s - mean } else { 0.0 };
        let val = if use_hp {
            let hp = alpha * (prev_y + centered - prev_x);
            prev_x = centered;
            prev_y = hp;
            hp
        } else {
            centered
        };
        *s = val;
        total_sq += (val as f64) * (val as f64);
    }

    let rms_before = (total_sq / samples.len() as f64).sqrt() as f32;
    if !cfg.auto_normalize {
        for s in samples.iter_mut() {
            *s = soft_limit(*s);
        }
        return AudioPreprocessStats {
            rms_before,
            rms_after: rms_before,
            applied_gain: 1.0,
        };
    }

    // Calcula RMS apenas nos frames com fala (janelas de 20 ms = 320 amostras)
    let win = 320usize;
    let mut active_sq = 0.0f64;
    let mut active_cnt = 0usize;
    for chunk in samples.chunks(win) {
        let sq: f64 = chunk.iter().map(|&x| (x as f64) * (x as f64)).sum();
        let w_rms = (sq / chunk.len() as f64).sqrt() as f32;
        if w_rms > 0.0025 {
            active_sq += sq;
            active_cnt += chunk.len();
        }
    }

    let active_rms = if active_cnt > 0 {
        (active_sq / active_cnt as f64).sqrt() as f32
    } else {
        rms_before
    };

    let target = cfg.target_rms.clamp(0.05, 0.35);
    let max_g = cfg.max_gain.clamp(1.0, 24.0);
    let threshold = (target * 0.78).min(0.18);

    let gain = if active_rms > 0.0025 && active_rms < threshold {
        (target / active_rms).clamp(1.0, max_g)
    } else {
        1.0
    };

    let mut after_sq = 0.0f64;
    for s in samples.iter_mut() {
        let limited = soft_limit(*s * gain);
        *s = limited;
        after_sq += (limited as f64) * (limited as f64);
    }
    let rms_after = (after_sq / samples.len() as f64).sqrt() as f32;

    AudioPreprocessStats {
        rms_before,
        rms_after,
        applied_gain: gain,
    }
}

#[inline]
fn soft_limit(v: f32) -> f32 {
    let a = v.abs();
    if a <= 0.88 {
        v
    } else {
        v.signum() * (0.88 + 0.10 * ((a - 0.88) / 0.10).tanh())
    }
}

pub fn write_16k_mono_wav(path: &Path, samples: &[f32]) -> anyhow::Result<()> {
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p)?;
    }
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 16_000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(path, spec)?;
    for &s in samples {
        let clamped = soft_limit(s).clamp(-1.0, 1.0);
        writer.write_sample((clamped * i16::MAX as f32) as i16)?;
    }
    writer.finalize()?;
    Ok(())
}
