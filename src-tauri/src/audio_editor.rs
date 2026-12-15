use std::path::Path;
use std::process::Command;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

use crate::models::HardwareProfile;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x08000000;

pub fn compute_waveform_peaks(
    hw: &HardwareProfile,
    file_path: &Path,
    temp_dir: &Path,
    num_buckets: usize,
) -> anyhow::Result<(Vec<f32>, f64)> {
    if !file_path.exists() {
        return Ok((Vec::new(), 0.0));
    }
    let ext = file_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    if ext == "wav" {
        return compute_wav_peaks(file_path, num_buckets);
    }

    if !hw.has_ffmpeg {
        return Ok((Vec::new(), 0.0));
    }

    // Extrai WAV temporário mono leve para calcular waveform de MP4/MP3/Opus
    let tmp_wav = temp_dir.join(format!("wf_{}.wav", uuid::Uuid::new_v4().simple()));
    let mut cmd = Command::new(&hw.ffmpeg_path);
    cmd.args([
        "-y",
        "-hide_banner",
        "-loglevel",
        "error",
        "-i",
        &file_path.to_string_lossy(),
        "-vn",
        "-ac",
        "1",
        "-ar",
        "16000",
        &tmp_wav.to_string_lossy(),
    ]);
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let status = cmd.status()?;
    if !status.success() || !tmp_wav.exists() {
        let _ = std::fs::remove_file(&tmp_wav);
        return Ok((Vec::new(), 0.0));
    }
    let res = compute_wav_peaks(&tmp_wav, num_buckets);
    let _ = std::fs::remove_file(&tmp_wav);
    res
}

fn compute_wav_peaks(wav_path: &Path, num_buckets: usize) -> anyhow::Result<(Vec<f32>, f64)> {
    let mut reader = hound::WavReader::open(wav_path)?;
    let spec = reader.spec();
    let total_samples = reader.len() as usize;
    let sr = spec.sample_rate.max(1) as f64;
    let ch = spec.channels.max(1) as f64;
    let duration = total_samples as f64 / (sr * ch);

    let buckets = num_buckets.clamp(32, 2000);
    let mut peaks = vec![0.0f32; buckets];
    if total_samples == 0 {
        return Ok((peaks, duration));
    }
    let samples_per_bucket = (total_samples / buckets).max(1);

    let mut idx = 0usize;
    match spec.sample_format {
        hound::SampleFormat::Int => {
            let max_val = ((1i64 << (spec.bits_per_sample.saturating_sub(1))) as f32).max(1.0);
            for s in reader.samples::<i32>().flatten() {
                let b = (idx / samples_per_bucket).min(buckets - 1);
                let v = (s as f32 / max_val).abs();
                if v > peaks[b] {
                    peaks[b] = v;
                }
                idx += 1;
            }
        }
        hound::SampleFormat::Float => {
            for s in reader.samples::<f32>().flatten() {
                let b = (idx / samples_per_bucket).min(buckets - 1);
                let v = s.abs();
                if v > peaks[b] {
                    peaks[b] = v;
                }
                idx += 1;
            }
        }
    }

    let max_peak = peaks.iter().copied().fold(0.0f32, f32::max);
    if max_peak > 0.001 && max_peak < 0.7 {
        let scale = 0.9 / max_peak;
        for p in &mut peaks {
            *p = (*p * scale).min(1.0);
        }
    }
    Ok((peaks, duration))
}

pub fn detect_speech_windows_pcm(
    samples_16k: &[f32],
    min_silence_sec: f64,
    min_chunk_sec: f64,
    max_chunk_sec: f64,
) -> Vec<(usize, usize)> {
    let sr = 16_000usize;
    if samples_16k.len() < sr / 4 {
        return if samples_16k.is_empty() {
            Vec::new()
        } else {
            vec![(0, samples_16k.len())]
        };
    }

    let frame_len = sr / 20; // 50ms = 800 samples
    let total_sec = samples_16k.len() as f64 / sr as f64;
    let mut rms_db = Vec::with_capacity(samples_16k.len() / frame_len + 1);
    for chunk in samples_16k.chunks(frame_len) {
        let sum_sq: f64 = chunk.iter().map(|&s| (s as f64) * (s as f64)).sum();
        let rms = (sum_sq / chunk.len().max(1) as f64).sqrt().max(1e-7);
        rms_db.push(20.0 * rms.log10());
    }

    let thr_db = estimate_adaptive_threshold_db(&rms_db);
    let raw = frames_to_intervals(&rms_db, 0.05, total_sec, thr_db, min_silence_sec, min_chunk_sec, max_chunk_sec, 48);

    raw.into_iter()
        .filter_map(|(s, e)| {
            let i0 = ((s * sr as f64).floor() as usize).min(samples_16k.len());
            let i1 = ((e * sr as f64).ceil() as usize).min(samples_16k.len());
            if i1 > i0 + (sr / 5) {
                Some((i0, i1))
            } else {
                None
            }
        })
        .collect()
}

fn estimate_adaptive_threshold_db(rms_db: &[f64]) -> f64 {
    if rms_db.is_empty() {
        return -36.0;
    }
    let mut sorted = rms_db.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let p20_idx = (sorted.len() / 5).min(sorted.len() - 1);
    let p85_idx = ((sorted.len() * 85) / 100).min(sorted.len() - 1);
    let noise_floor = sorted[p20_idx];
    let speech_ref = sorted[p85_idx];
    // Se houver faixa dinâmica clara, coloca limiar entre ruído e fala; senão fallback seguro
    let candidate = if speech_ref - noise_floor >= 10.0 {
        (noise_floor + 10.0).min(speech_ref - 6.0)
    } else {
        noise_floor + 8.0
    };
    candidate.clamp(-45.0, -24.0)
}

fn frames_to_intervals(
    rms_db: &[f64],
    frame_dur: f64,
    total_sec: f64,
    enter_db: f64,
    min_silence_sec: f64,
    min_chunk_sec: f64,
    max_chunk_sec: f64,
    max_chunks: usize,
) -> Vec<(f64, f64)> {
    if rms_db.is_empty() {
        return Vec::new();
    }
    let exit_db = enter_db - 3.0;
    let mut active = false;
    let mut intervals: Vec<(f64, f64)> = Vec::new();
    let mut cur_start = -1.0f64;
    let mut silence_accum = 0.0f64;

    for (i, &db) in rms_db.iter().enumerate() {
        let t = i as f64 * frame_dur;
        if !active {
            if db >= enter_db {
                active = true;
                cur_start = (t - 0.15).max(0.0);
                silence_accum = 0.0;
            }
        } else if db >= exit_db {
            silence_accum = 0.0;
        } else {
            silence_accum += frame_dur;
            if silence_accum >= min_silence_sec {
                let end = (t - silence_accum + 0.20).min(total_sec);
                if end > cur_start {
                    intervals.push((cur_start, end));
                }
                active = false;
                cur_start = -1.0;
                silence_accum = 0.0;
            }
        }
    }
    if active && cur_start >= 0.0 {
        intervals.push((cur_start, total_sec));
    }

    // 1. Funde intervalos com lacuna menor que min_silence_sec
    let mut merged: Vec<(f64, f64)> = Vec::with_capacity(intervals.len());
    for (s, e) in intervals {
        if let Some(last) = merged.last_mut() {
            if s - last.1 < min_silence_sec {
                last.1 = last.1.max(e);
                continue;
            }
        }
        merged.push((s, e));
    }

    // 2. Funde trechos muito curtos ao vizinho próximo (gap < 5s) ou descarta cliques (< min_chunk_sec)
    let mut idx = 0;
    while idx < merged.len() {
        let dur = merged[idx].1 - merged[idx].0;
        if dur < min_chunk_sec {
            let left_gap = if idx > 0 { merged[idx].0 - merged[idx - 1].1 } else { f64::INFINITY };
            let right_gap = if idx + 1 < merged.len() {
                merged[idx + 1].0 - merged[idx].1
            } else {
                f64::INFINITY
            };
            if left_gap <= right_gap && left_gap < 5.0 && idx > 0 {
                merged[idx - 1].1 = merged[idx].1;
                merged.remove(idx);
                continue;
            } else if right_gap < 5.0 && idx + 1 < merged.len() {
                merged[idx + 1].0 = merged[idx].0;
                merged.remove(idx);
                continue;
            } else {
                merged.remove(idx);
                continue;
            }
        }
        idx += 1;
    }

    // 3. Divide blocos maiores que max_chunk_sec no vale de menor energia entre [0.7*max, max]
    let mut split_list: Vec<(f64, f64)> = Vec::with_capacity(merged.len());
    for (mut s, e) in merged {
        while e - s > max_chunk_sec && max_chunk_sec >= 10.0 {
            let search_start_t = s + max_chunk_sec * 0.65;
            let search_end_t = (s + max_chunk_sec).min(e - 1.0);
            let f0 = ((search_start_t / frame_dur) as usize).min(rms_db.len().saturating_sub(1));
            let f1 = ((search_end_t / frame_dur) as usize).min(rms_db.len().saturating_sub(1));
            let mut min_idx = f0;
            let mut min_val = f64::INFINITY;
            for fi in f0..=f1 {
                if rms_db[fi] < min_val {
                    min_val = rms_db[fi];
                    min_idx = fi;
                }
            }
            let cut_t = (min_idx as f64 * frame_dur).max(s + min_chunk_sec).min(e - 0.5);
            split_list.push((s, cut_t));
            s = cut_t;
        }
        if e - s >= 0.5 {
            split_list.push((s, e));
        }
    }

    // 4. Teto de segurança para nunca explodir em centenas de arquivos
    while split_list.len() > max_chunks && split_list.len() > 1 {
        let mut best_i = 0usize;
        let mut best_gap = f64::INFINITY;
        for i in 0..(split_list.len() - 1) {
            let gap = split_list[i + 1].0 - split_list[i].1;
            if gap < best_gap {
                best_gap = gap;
                best_i = i;
            }
        }
        let next_end = split_list[best_i + 1].1;
        split_list[best_i].1 = next_end;
        split_list.remove(best_i + 1);
    }

    if split_list.is_empty() && total_sec >= 0.5 {
        split_list.push((0.0, total_sec));
    }

    split_list
        .into_iter()
        .map(|(s, e)| ((s * 100.0).round() / 100.0, (e * 100.0).round() / 100.0))
        .collect()
}

pub fn detect_speech_chunks_by_silence(
    wav_path: &Path,
    silence_threshold_db: f64,
    min_silence_sec: f64,
    min_chunk_sec: f64,
) -> anyhow::Result<Vec<(f64, f64)>> {
    if !wav_path.exists() {
        return Ok(Vec::new());
    }
    let mut reader = hound::WavReader::open(wav_path)?;
    let spec = reader.spec();
    let sr = spec.sample_rate.max(1) as usize;
    let ch = spec.channels.max(1) as usize;
    let total_samples = reader.len() as usize;
    let total_sec = total_samples as f64 / (sr * ch) as f64;

    let window_samples = (sr / 20).max(1) * ch; // 50ms
    let frame_dur = window_samples as f64 / (sr * ch) as f64;
    let max_val = ((1i64 << (spec.bits_per_sample.saturating_sub(1))) as f64).max(1.0);

    let mut rms_db = Vec::new();
    let mut win_sum_sq = 0.0f64;
    let mut win_count = 0usize;

    let mut push_sample = |norm: f64| {
        win_sum_sq += norm * norm;
        win_count += 1;
        if win_count >= window_samples {
            let rms = (win_sum_sq / win_count as f64).sqrt().max(1e-7);
            rms_db.push(20.0 * rms.log10());
            win_sum_sq = 0.0;
            win_count = 0;
        }
    };

    match spec.sample_format {
        hound::SampleFormat::Int => {
            for s in reader.samples::<i32>().flatten() {
                push_sample(s as f64 / max_val);
            }
        }
        hound::SampleFormat::Float => {
            for s in reader.samples::<f32>().flatten() {
                push_sample(s as f64);
            }
        }
    }

    let enter_db = if silence_threshold_db == 0.0 {
        estimate_adaptive_threshold_db(&rms_db)
    } else {
        silence_threshold_db
    };

    Ok(frames_to_intervals(
        &rms_db,
        frame_dur,
        total_sec,
        enter_db,
        min_silence_sec,
        min_chunk_sec,
        300.0,
        40,
    ))
}

pub fn cut_segment(
    hw: &HardwareProfile,
    source_path: &Path,
    output_path: &Path,
    start_sec: f64,
    end_sec: f64,
    format: &str,
) -> anyhow::Result<u64> {
    if end_sec <= start_sec {
        anyhow::bail!("O tempo final deve ser maior que o inicial.");
    }
    if let Some(parent) = output_path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let src_ext = source_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    if src_ext == "wav" && format.eq_ignore_ascii_case("wav") {
        cut_wav_native(source_path, output_path, start_sec, end_sec)?;
        return Ok(std::fs::metadata(output_path)?.len());
    }

    if !hw.has_ffmpeg {
        anyhow::bail!("FFmpeg necessário para exportar neste formato.");
    }

    let s_str = format!("{:.3}", start_sec);
    let e_str = format!("{:.3}", end_sec);
    let codec_args: Vec<&str> = match format.to_ascii_lowercase().as_str() {
        "mp3" => vec!["-vn", "-c:a", "libmp3lame", "-b:a", "192k"],
        "opus" => vec!["-vn", "-c:a", "libopus", "-b:a", "96k"],
        "mp4" => vec!["-c", "copy"],
        _ => vec!["-vn", "-c:a", "pcm_s16le"],
    };

    let mut cmd = Command::new(&hw.ffmpeg_path);
    cmd.args([
        "-y",
        "-hide_banner",
        "-loglevel",
        "error",
        "-ss",
        &s_str,
        "-to",
        &e_str,
        "-i",
        &source_path.to_string_lossy(),
    ]);
    cmd.args(&codec_args);
    cmd.arg(output_path.to_string_lossy().as_ref());
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let out = cmd.output()?;
    if !out.status.success() || !output_path.exists() {
        let err = String::from_utf8_lossy(&out.stderr);
        anyhow::bail!("Erro ao cortar trecho: {err}");
    }
    Ok(std::fs::metadata(output_path)?.len())
}

fn cut_wav_native(src: &Path, dst: &Path, start_sec: f64, end_sec: f64) -> anyhow::Result<()> {
    let mut reader = hound::WavReader::open(src)?;
    let spec = reader.spec();
    let total = reader.len() as usize;
    let rate_ch = (spec.sample_rate as usize) * (spec.channels as usize);
    let ch = spec.channels.max(1) as usize;

    let start_idx = (((start_sec * rate_ch as f64) as usize) / ch) * ch;
    let end_idx = ((((end_sec * rate_ch as f64) as usize) / ch) * ch).min(total);
    let start_idx = start_idx.min(end_idx);

    let mut writer = hound::WavWriter::create(dst, spec)?;
    match spec.sample_format {
        hound::SampleFormat::Int => {
            for (i, s) in reader.samples::<i32>().enumerate() {
                if i < start_idx {
                    continue;
                }
                if i >= end_idx {
                    break;
                }
                if let Ok(v) = s {
                    if spec.bits_per_sample <= 16 {
                        writer.write_sample(v as i16)?;
                    } else {
                        writer.write_sample(v)?;
                    }
                }
            }
        }
        hound::SampleFormat::Float => {
            for (i, s) in reader.samples::<f32>().enumerate() {
                if i < start_idx {
                    continue;
                }
                if i >= end_idx {
                    break;
                }
                if let Ok(v) = s {
                    writer.write_sample(v)?;
                }
            }
        }
    }
    writer.finalize()?;
    Ok(())
}

pub fn remove_segment(
    hw: &HardwareProfile,
    source_path: &Path,
    output_path: &Path,
    start_sec: f64,
    end_sec: f64,
) -> anyhow::Result<u64> {
    if end_sec <= start_sec {
        anyhow::bail!("O tempo final deve ser maior que o inicial.");
    }
    if let Some(parent) = output_path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let ext = source_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    if ext == "wav" {
        remove_segment_wav(source_path, output_path, start_sec, end_sec)?;
        return Ok(std::fs::metadata(output_path)?.len());
    }

    if !hw.has_ffmpeg {
        anyhow::bail!("FFmpeg necessário para editar arquivo {ext}.");
    }

    // Para vídeo MP4: mantém [0..start] + [end..]
    let s_str = format!("{:.3}", start_sec);
    let e_str = format!("{:.3}", end_sec);
    let filter = if start_sec <= 0.05 {
        format!("[0:v]trim=start={e_str},setpts=PTS-STARTPTS[v];[0:a]atrim=start={e_str},asetpts=PTS-STARTPTS[a]")
    } else {
        format!(
            "[0:v]trim=end={s_str},setpts=PTS-STARTPTS[v0];\
             [0:v]trim=start={e_str},setpts=PTS-STARTPTS[v1];\
             [0:a]atrim=end={s_str},asetpts=PTS-STARTPTS[a0];\
             [0:a]atrim=start={e_str},asetpts=PTS-STARTPTS[a1];\
             [v0][a0][v1][a1]concat=n=2:v=1:a=1[v][a]"
        )
    };

    let mut cmd = Command::new(&hw.ffmpeg_path);
    cmd.args([
        "-y",
        "-hide_banner",
        "-loglevel",
        "error",
        "-i",
        &source_path.to_string_lossy(),
        "-filter_complex",
        &filter,
        "-map",
        "[v]",
        "-map",
        "[a]",
        "-c:v",
        "libx264",
        "-preset",
        "veryfast",
        "-c:a",
        "aac",
        "-b:a",
        "128k",
        &output_path.to_string_lossy(),
    ]);
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let out = cmd.output()?;
    if !out.status.success() || !output_path.exists() {
        let err = String::from_utf8_lossy(&out.stderr);
        anyhow::bail!("Erro ao remover trecho: {err}");
    }
    Ok(std::fs::metadata(output_path)?.len())
}

fn remove_segment_wav(src: &Path, dst: &Path, start_sec: f64, end_sec: f64) -> anyhow::Result<()> {
    let mut reader = hound::WavReader::open(src)?;
    let spec = reader.spec();
    let total = reader.len() as usize;
    let rate_ch = (spec.sample_rate as usize) * (spec.channels as usize);
    let ch = spec.channels.max(1) as usize;

    let cut_start = (((start_sec * rate_ch as f64) as usize) / ch) * ch;
    let cut_end = ((((end_sec * rate_ch as f64) as usize) / ch) * ch).min(total);
    let cut_start = cut_start.min(cut_end);

    if cut_start == 0 && cut_end >= total {
        anyhow::bail!("Não é possível remover a gravação inteira.");
    }

    let mut writer = hound::WavWriter::create(dst, spec)?;
    match spec.sample_format {
        hound::SampleFormat::Int => {
            for (i, s) in reader.samples::<i32>().enumerate() {
                if i >= cut_start && i < cut_end {
                    continue;
                }
                if let Ok(v) = s {
                    if spec.bits_per_sample <= 16 {
                        writer.write_sample(v as i16)?;
                    } else {
                        writer.write_sample(v)?;
                    }
                }
            }
        }
        hound::SampleFormat::Float => {
            for (i, s) in reader.samples::<f32>().enumerate() {
                if i >= cut_start && i < cut_end {
                    continue;
                }
                if let Ok(v) = s {
                    writer.write_sample(v)?;
                }
            }
        }
    }
    writer.finalize()?;
    Ok(())
}

pub fn detect_non_silence_bounds(
    hw: &HardwareProfile,
    file_path: &Path,
    temp_dir: &Path,
    silence_threshold_db: f64,
) -> anyhow::Result<Option<(f64, f64)>> {
    if !file_path.exists() {
        return Ok(None);
    }
    let ext = file_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    if ext == "wav" {
        return detect_non_silence_bounds_wav(file_path, silence_threshold_db);
    }
    if !hw.has_ffmpeg {
        return Ok(None);
    }
    let tmp_wav = temp_dir.join(format!("sil_{}.wav", uuid::Uuid::new_v4().simple()));
    let mut cmd = Command::new(&hw.ffmpeg_path);
    cmd.args([
        "-y",
        "-hide_banner",
        "-loglevel",
        "error",
        "-i",
        &file_path.to_string_lossy(),
        "-vn",
        "-ac",
        "1",
        "-ar",
        "16000",
        &tmp_wav.to_string_lossy(),
    ]);
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let ok = cmd.status().map(|s| s.success()).unwrap_or(false);
    let res = if ok && tmp_wav.exists() {
        detect_non_silence_bounds_wav(&tmp_wav, silence_threshold_db)
    } else {
        Ok(None)
    };
    let _ = std::fs::remove_file(&tmp_wav);
    res
}

fn detect_non_silence_bounds_wav(wav_path: &Path, silence_threshold_db: f64) -> anyhow::Result<Option<(f64, f64)>> {
    let mut reader = hound::WavReader::open(wav_path)?;
    let spec = reader.spec();
    let sr = spec.sample_rate.max(1) as usize;
    let ch = spec.channels.max(1) as usize;
    let total_samples = reader.len() as usize;
    let total_sec = total_samples as f64 / (sr * ch) as f64;
    if total_sec < 0.3 {
        return Ok(None);
    }

    let window_samples = (sr / 20).max(1) * ch; // 50ms
    let threshold = 10.0f64.powf(silence_threshold_db / 20.0);
    let max_val = ((1i64 << (spec.bits_per_sample.saturating_sub(1))) as f64).max(1.0);

    let mut first_sound: Option<f64> = None;
    let mut last_sound: Option<f64> = None;
    let mut win_sum_sq = 0.0f64;
    let mut win_count = 0usize;
    let mut current_time = 0.0f64;

    let mut step = |norm: f64| {
        win_sum_sq += norm * norm;
        win_count += 1;
        if win_count >= window_samples {
            let rms = (win_sum_sq / win_count as f64).sqrt();
            let step_dur = win_count as f64 / (sr * ch) as f64;
            if rms >= threshold {
                if first_sound.is_none() {
                    first_sound = Some((current_time - 0.12).max(0.0));
                }
                last_sound = Some((current_time + step_dur + 0.12).min(total_sec));
            }
            current_time += step_dur;
            win_sum_sq = 0.0;
            win_count = 0;
        }
    };

    match spec.sample_format {
        hound::SampleFormat::Int => {
            for s in reader.samples::<i32>().flatten() {
                step(s as f64 / max_val);
            }
        }
        hound::SampleFormat::Float => {
            for s in reader.samples::<f32>().flatten() {
                step(s as f64);
            }
        }
    }

    match (first_sound, last_sound) {
        (Some(s), Some(e)) if e > s + 0.15 => Ok(Some(((s * 100.0).round() / 100.0, (e * 100.0).round() / 100.0))),
        _ => Ok(None),
    }
}

pub fn media_duration_seconds(hw: &HardwareProfile, path: &Path, temp_dir: &Path) -> f64 {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if ext == "wav" {
        if let Ok(r) = hound::WavReader::open(path) {
            let s = r.spec();
            let denom = (s.sample_rate.max(1) as f64) * (s.channels.max(1) as f64);
            return ((r.len() as f64 / denom) * 100.0).round() / 100.0;
        }
    }
    compute_waveform_peaks(hw, path, temp_dir, 32)
        .map(|(_, d)| (d * 100.0).round() / 100.0)
        .unwrap_or(0.0)
}
