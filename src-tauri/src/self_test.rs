use std::time::Duration;

use crate::audio_editor;
use crate::audio_recorder::AudioRecorder;
use crate::database::DatabaseService;
use crate::hardware::detect_hardware;
use crate::models::{AppSettings, RecordingItem, TranscriptRecord, TranscriptSegment};
use crate::paths::AppPaths;

pub fn run_self_test() -> anyhow::Result<()> {
    let temp_root = std::env::temp_dir().join(format!(
        "GravadorPP_v2_SelfTest_{}",
        &uuid::Uuid::new_v4().simple().to_string()[..6]
    ));
    let paths = AppPaths::from_root(temp_root.clone());
    paths.ensure_dirs()?;

    let res = (|| -> anyhow::Result<()> {
        // 1. Hardware
        let hw = detect_hardware();
        if !hw.has_ffmpeg {
            anyhow::bail!("FFmpeg não detectado.");
        }

        // 2. SQLite + FTS5 + Speaker Rename
        let db = DatabaseService::new(paths.clone())?;
        let wav_path = paths.recordings_dir.join("sample.wav");
        generate_test_wav(&wav_path)?;

        let rec = RecordingItem {
            id: "rec-test-1".into(),
            folder_id: "folder-geral".into(),
            title: "Reunião Arquitetura Rust".into(),
            mode: "mixed".into(),
            file_path: wav_path.to_string_lossy().to_string(),
            audio_path: None,
            mic_track_path: None,
            sys_track_path: None,
            relative_media_url: paths.to_relative_media_url(&wav_path),
            relative_audio_url: None,
            duration_seconds: 6.0,
            size_bytes: std::fs::metadata(&wav_path)?.len(),
            notes: "Teste Vulkan e modelo quente".into(),
            tags: vec!["rust".into(), "vulkan".into()],
            transcript_status: "done".into(),
            transcript_model: Some("base-q5_1".into()),
            created_at: chrono::Utc::now().timestamp_millis(),
            chunk_count: 0,
            marker_count: 0,
            chunks: Vec::new(),
        };
        db.upsert_recording(&rec)?;
        db.save_transcript(&TranscriptRecord {
            id: "tr-1".into(),
            recording_id: rec.id.clone(),
            chunk_id: None,
            model_id: "base-q5_1".into(),
            language: "pt".into(),
            full_text: "[Falante 1] Gravador local rodando em Rust com Vulkan.".into(),
            segments: vec![TranscriptSegment {
                start: 0.4,
                end: 3.2,
                text: "Gravador local rodando em Rust com Vulkan.".into(),
                speaker: Some("Falante 1".into()),
            }],
            created_at: chrono::Utc::now().timestamp_millis(),
        })?;

        db.rename_speaker(&rec.id, "Falante 1", "Rodrigo")?;
        let hits = db.search_recordings(Some("Rodrigo"), None)?;
        if hits.len() != 1 || hits[0].id != rec.id {
            anyhow::bail!("Busca FTS5 após rename_speaker falhou.");
        }

        // 3. Waveform + Auto-chunk + Corte WAV
        let (peaks, dur) = audio_editor::compute_waveform_peaks(&hw, &wav_path, &paths.temp_dir, 100)?;
        if peaks.len() != 100 || dur < 5.5 {
            anyhow::bail!("Waveform inválida: len={}, dur={}", peaks.len(), dur);
        }
        let chunks = audio_editor::detect_speech_chunks_by_silence(&wav_path, -35.0, 0.8, 1.0)?;
        if chunks.len() < 2 {
            anyhow::bail!("Esperava >= 2 chunks por silêncio, obteve {}", chunks.len());
        }
        let cut_path = paths.chunks_dir.join("cut1.wav");
        let cut_bytes = audio_editor::cut_segment(&hw, &wav_path, &cut_path, chunks[0].0, chunks[0].1, "wav")?;
        if cut_bytes <= 44 {
            anyhow::bail!("Arquivo cortado inválido.");
        }

        // 3b. Teste de remover seleção e detectar silêncio das pontas
        let trimmed_path = paths.chunks_dir.join("removed.wav");
        let rem_bytes = audio_editor::remove_segment(&hw, &wav_path, &trimmed_path, 1.6, 2.8)?;
        if rem_bytes <= 44 || rem_bytes >= std::fs::metadata(&wav_path)?.len() {
            anyhow::bail!("remove_segment não reduziu o WAV como esperado: {rem_bytes}");
        }
        let bounds = audio_editor::detect_non_silence_bounds(&hw, &wav_path, &paths.temp_dir, -35.0)?;
        if bounds.is_none() {
            anyhow::bail!("detect_non_silence_bounds retornou None.");
        }

        // 3c. Teste de prune_missing_files (sincronização quando arquivo é removido no disco)
        let kept_pruned = db.prune_missing_files(None)?;
        if kept_pruned != 0 {
            anyhow::bail!("prune_missing_files removeu registro existente: {kept_pruned}");
        }
        let orphan_wav = paths.recordings_dir.join("orphan.wav");
        std::fs::copy(&wav_path, &orphan_wav)?;
        let mut orphan_rec = rec.clone();
        orphan_rec.id = "rec-orphan".into();
        orphan_rec.file_path = orphan_wav.to_string_lossy().to_string();
        db.upsert_recording(&orphan_rec)?;
        std::fs::remove_file(&orphan_wav)?;
        let removed_pruned = db.prune_missing_files(None)?;
        if removed_pruned != 1 {
            anyhow::bail!("Esperava prune_missing_files == 1 para arquivo apagado no disco, obteve {removed_pruned}");
        }

        // 4. Gravação real WASAPI (~1.2s) com faixas separadas _mic e _sys
        let devices = AudioRecorder::list_devices();
        let mut live_dur = 0.0;
        let mut live_bytes = 0u64;
        let mut mic_bytes = 0u64;
        let mut sys_bytes = 0u64;

        if !devices.is_empty() {
            let mut recorder = AudioRecorder::new();
            let live_wav = paths.recordings_dir.join("live.wav");
            let live_mic = paths.recordings_dir.join("live_mic.wav");
            let live_sys = paths.recordings_dir.join("live_sys.wav");
            recorder.start(
                "rec-live".into(),
                true,
                true,
                &live_wav,
                Some(&live_mic),
                Some(&live_sys),
                &AppSettings::default(),
                |_| {},
                |_| {},
            )?;
            std::thread::sleep(Duration::from_millis(1200));
            live_dur = recorder.stop();
            live_bytes = std::fs::metadata(&live_wav).map(|m| m.len()).unwrap_or(0);
            mic_bytes = std::fs::metadata(&live_mic).map(|m| m.len()).unwrap_or(0);
            sys_bytes = std::fs::metadata(&live_sys).map(|m| m.len()).unwrap_or(0);
            if live_dur < 1.0 || live_bytes < 150_000 {
                anyhow::bail!("Gravação WASAPI real falhou: dur={live_dur:.2}s bytes={live_bytes}");
            }
        }

        let report = serde_json::json!({
            "ok": true,
            "hardware": hw,
            "ftsHitsAfterRename": hits.len(),
            "waveformBuckets": peaks.len(),
            "sampleDuration": (dur * 100.0).round() / 100.0,
            "autoChunksCount": chunks.len(),
            "cutBytes": cut_bytes,
            "audioDevicesCount": devices.len(),
            "liveCaptureSeconds": (live_dur * 100.0).round() / 100.0,
            "liveCaptureBytes": live_bytes,
            "micTrackBytes": mic_bytes,
            "sysTrackBytes": sys_bytes,
        });
        println!("{}", serde_json::to_string_pretty(&report)?);
        Ok(())
    })();

    let _ = std::fs::remove_dir_all(&temp_root);
    res
}

fn generate_test_wav(path: &std::path::Path) -> anyhow::Result<()> {
    let sr = 48_000u32;
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: sr,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(path, spec)?;

    let mut write_tone = |seconds: f64, freq: f64, amp: f32| -> anyhow::Result<()> {
        let samples = (sr as f64 * seconds) as usize;
        for i in 0..samples {
            let v = ((2.0 * std::f64::consts::PI * freq * i as f64 / sr as f64).sin() as f32 * amp * 32767.0) as i16;
            writer.write_sample(v)?;
        }
        Ok(())
    };

    write_tone(1.5, 440.0, 0.35)?;
    write_tone(1.5, 440.0, 0.0)?;
    write_tone(1.5, 520.0, 0.35)?;
    write_tone(1.5, 440.0, 0.0)?;
    writer.finalize()?;
    Ok(())
}
