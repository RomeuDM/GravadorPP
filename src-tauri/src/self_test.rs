use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use parking_lot::RwLock;

use crate::asr_registry::{self, AsrRunOptions};
use crate::asr_utils;
use crate::audio_editor;
use crate::audio_preprocess::{self, PreprocessConfig};
use crate::audio_recorder::AudioRecorder;
use crate::cohere_engine;
use crate::database::DatabaseService;
use crate::diarization;
use crate::hardware::detect_hardware;
use crate::media_server;
use crate::model_manager;
use crate::models::{AppSettings, RecordingItem, TranscriptRecord, TranscriptSegment};
use crate::paths::AppPaths;
use crate::sherpa_asr;
use crate::sherpa_capi;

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

        // 3d. Teste anti-repetição, sync_storage_folder (subpastas), auto-chunk adaptativo e mel Cohere
        let loop_segs = vec![
            TranscriptSegment { start: 2295.0, end: 2300.0, text: "O que é que é a equipe?".into(), speaker: None },
            TranscriptSegment { start: 2325.0, end: 2330.0, text: "O que é que é a equipe?".into(), speaker: None },
            TranscriptSegment { start: 2355.0, end: 2360.0, text: "O que é que é a equipe?".into(), speaker: None },
            TranscriptSegment { start: 2385.0, end: 2390.0, text: "O que é que é a equipe?".into(), speaker: None },
        ];
        let dedup = asr_utils::deduplicate_repetitive_segments(loop_segs);
        if dedup.len() != 1 {
            anyhow::bail!("deduplicate_repetitive_segments falhou: esperava 1, obteve {}", dedup.len());
        }

        let adaptive = audio_editor::detect_speech_chunks_by_silence(&wav_path, 0.0, 0.8, 1.0)?;
        if adaptive.len() < 2 {
            anyhow::bail!("Auto-chunk adaptativo retornou {} trechos.", adaptive.len());
        }

        let custom_root = temp_root.join("custom_audios");
        let sub_dir = custom_root.join("Podcast");
        std::fs::create_dir_all(&sub_dir)?;
        std::fs::copy(&wav_path, custom_root.join("raiz.wav"))?;
        std::fs::copy(&wav_path, sub_dir.join("ep1.wav"))?;
        db.sync_storage_folder(&hw, &custom_root, None)?;
        let custom_folders = db.list_folders_for_root(Some(&custom_root))?;
        let has_pod = custom_folders.iter().any(|f| f.name == "Podcast" && f.recording_count == 1);
        let has_geral = custom_folders.iter().any(|f| f.id == "folder-geral" && f.recording_count == 1);
        if !has_pod || !has_geral {
            anyhow::bail!("sync_storage_folder não refletiu subpasta Podcast + Geral como esperado.");
        }

        // Teste 3d-bis: mover áudio da pasta padrão para pasta externa fora de data_root + servir via HTTP
        let ext_suffix = &uuid::Uuid::new_v4().simple().to_string()[..6];
        let ext_root = std::env::temp_dir().join(format!("GravadorPP_v2_ExtRoot_{ext_suffix}"));
        let forbidden_path = std::env::temp_dir().join(format!("GravadorPP_v2_Forbidden_{ext_suffix}.wav"));
        std::fs::create_dir_all(&ext_root)?;
        struct TempCleanup(std::path::PathBuf, std::path::PathBuf);
        impl Drop for TempCleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
                let _ = std::fs::remove_file(&self.1);
            }
        }
        let _ext_guard = TempCleanup(ext_root.clone(), forbidden_path.clone());

        let moved_wav = ext_root.join("sample.wav");
        if std::fs::rename(&wav_path, &moved_wav).is_err() {
            std::fs::copy(&wav_path, &moved_wav)?;
            std::fs::remove_file(&wav_path)?;
        }
        std::fs::copy(&moved_wav, &forbidden_path)?;

        db.sync_storage_folder(&hw, &ext_root, None)?;
        let moved_rec = db
            .get_recording(&rec.id)?
            .ok_or_else(|| anyhow::anyhow!("Gravação {} foi perdida ao mover para nova pasta!", rec.id))?;
        if moved_rec.title != rec.title {
            anyhow::bail!("Título não preservado após mover: {}", moved_rec.title);
        }
        if db.get_transcript(&rec.id, None)?.is_none() {
            anyhow::bail!("Transcrição não preservada após mover para pasta externa.");
        }
        if !moved_rec.relative_media_url.starts_with("/local-file?p=") {
            anyhow::bail!(
                "relative_media_url inesperado fora de data_root: {}",
                moved_rec.relative_media_url
            );
        }

        let rt = tokio::runtime::Runtime::new()?;
        rt.block_on(async {
            let port = media_server::start_media_server(
                paths.data_root.clone(),
                Arc::new(RwLock::new(ext_root.clone())),
            )
            .await?;

            let play_url = format!("http://127.0.0.1:{port}{}&v=12345", moved_rec.relative_media_url);
            let resp = reqwest::get(&play_url).await?;
            if resp.status() != reqwest::StatusCode::OK {
                anyhow::bail!("Media server retornou {} para {}", resp.status(), play_url);
            }
            let body = resp.bytes().await?;
            if body.len() as u64 != moved_rec.size_bytes {
                anyhow::bail!(
                    "Tamanho do áudio servido ({}) difere de size_bytes ({})",
                    body.len(),
                    moved_rec.size_bytes
                );
            }

            let forb_raw = forbidden_path.to_string_lossy();
            let encoded_forb = urlencoding::encode(&forb_raw);
            let forb_url = format!("http://127.0.0.1:{port}/local-file?p={encoded_forb}");
            let forb_resp = reqwest::get(&forb_url).await?;
            if forb_resp.status() != reqwest::StatusCode::FORBIDDEN {
                anyhow::bail!(
                    "Esperava 403 Forbidden fora das pastas autorizadas, obteve {}",
                    forb_resp.status()
                );
            }
            anyhow::Ok(())
        })?;

        let test_pcm = vec![0.05f32; 16_000];
        let (mel, mel_frames) = cohere_engine::compute_cohere_mel_128(&test_pcm);
        if mel_frames != 100 || mel.len() != 128 * mel_frames || mel.iter().any(|v| v.is_nan()) {
            anyhow::bail!("compute_cohere_mel_128 gerou saída inválida: frames={mel_frames}");
        }

        // 3e. Teste catálogo unificado de 5 modelos ONNX/Sherpa (sem Whisper), migração de DB, pré-processador customizado e diarização
        let catalog = model_manager::catalog_models(&paths);
        if catalog.iter().any(|m| m.engine == "whisper" || m.family == "whisper") {
            anyhow::bail!("Modelos Whisper descontinuados ainda presentes no catálogo!");
        }
        let mut seen_ids = HashSet::new();
        for m in &catalog {
            if !seen_ids.insert(m.id.clone()) {
                anyhow::bail!("ID duplicado no catálogo: {}", m.id);
            }
        }
        for req_id in [
            "nemotron-3.5-asr-streaming-0.6b-int8",
            "cohere-transcribe-2.0-nano-int8",
            "cohere-transcribe-2.0-2b-int8",
            "parakeet-tdt-0.6b-v3-int8",
            "parakeet-ultra-int8",
        ] {
            if !catalog.iter().any(|m| m.id == req_id) {
                anyhow::bail!("Modelo esperado ausente no catálogo: {req_id}");
            }
        }

        // Testa migração automática de settings legados com Whisper para modelos ONNX
        let legacy_settings = AppSettings {
            realtime_model_id: "base-q5_1".into(),
            robust_model_id: "large-v3-turbo-q5_0".into(),
            whisper_use_gpu: true,
            ..Default::default()
        };
        db.save_settings(&legacy_settings)?;
        let migrated = db.get_settings();
        if migrated.realtime_model_id != "nemotron-3.5-asr-streaming-0.6b-int8"
            || migrated.robust_model_id != "parakeet-tdt-0.6b-v3-int8"
            || migrated.whisper_use_gpu
        {
            anyhow::bail!(
                "Migração de configurações Whisper legadas falhou: rt={}, rob={}, gpu={}",
                migrated.realtime_model_id,
                migrated.robust_model_id,
                migrated.whisper_use_gpu
            );
        }

        let nemotron_spec = asr_registry::find_spec("nemotron-3.5-asr-streaming-0.6b-int8")
            .ok_or_else(|| anyhow::anyhow!("Nemotron 3.5 ausente em ASR_CATALOG"))?;
        if !nemotron_spec.supports_realtime || !nemotron_spec.supports_keep_warm {
            anyhow::bail!("Nemotron 3.5 deveria suportar realtime e keep_warm.");
        }

        // Pré-processador: sinal baixo deve receber boost controlado sem clipar; silêncio não deve amplificar; config customizada respeitada
        let mut quiet_tone: Vec<f32> = (0..16_000)
            .map(|i| (2.0 * std::f32::consts::PI * 300.0 * i as f32 / 16_000.0).sin() * 0.015)
            .collect();
        let stats_quiet = audio_preprocess::preprocess_pcm_16k_for_asr(&mut quiet_tone, true);
        let max_after = quiet_tone.iter().fold(0.0f32, |a, &x| a.max(x.abs()));
        if stats_quiet.applied_gain <= 2.0 || max_after > 0.98 || stats_quiet.rms_after <= stats_quiet.rms_before {
            anyhow::bail!("preprocess_pcm_16k_for_asr não normalizou áudio baixo como esperado: gain={}, rms_before={}, rms_after={}, peak={}",
                stats_quiet.applied_gain, stats_quiet.rms_before, stats_quiet.rms_after, max_after);
        }
        let mut custom_tone: Vec<f32> = (0..16_000)
            .map(|i| (2.0 * std::f32::consts::PI * 220.0 * i as f32 / 16_000.0).sin() * 0.01)
            .collect();
        let custom_cfg = PreprocessConfig {
            auto_normalize: true,
            target_rms: 0.22,
            max_gain: 4.0,
            highpass_hz: 0.0,
        };
        let stats_custom = audio_preprocess::preprocess_pcm_16k_with_config(&mut custom_tone, &custom_cfg);
        if (stats_custom.applied_gain - 4.0).abs() > 0.05 {
            anyhow::bail!("preprocess_pcm_16k_with_config não respeitou max_gain=4.0: {}", stats_custom.applied_gain);
        }
        let mut pure_silence: Vec<f32> = vec![0.0001f32; 8_000];
        let stats_sil = audio_preprocess::preprocess_pcm_16k_for_asr(&mut pure_silence, true);
        if (stats_sil.applied_gain - 1.0).abs() > 0.01 {
            anyhow::bail!("preprocess_pcm_16k_for_asr amplificou silêncio puro: {}", stats_sil.applied_gain);
        }

        // Parser de diarização + fallback próximo
        let spans = diarization::parse_diarization_output(
            "0.50 -- 4.20 speaker_00\n4.35 -- 8.10 speaker_01\n",
        );
        if spans.len() != 2 || spans[0].speaker != "Falante 1" || spans[1].speaker != "Falante 2" {
            anyhow::bail!("parse_diarization_output falhou: {spans:?}");
        }
        let mut segs_test = vec![
            TranscriptSegment { start: 0.7, end: 3.9, text: "Oi".into(), speaker: None },
            TranscriptSegment { start: 8.3, end: 8.8, text: "Tudo bem".into(), speaker: None },
        ];
        diarization::assign_speakers_to_segments(&mut segs_test, &spans, None);
        if segs_test[0].speaker.as_deref() != Some("Falante 1")
            || segs_test[1].speaker.as_deref() != Some("Falante 2")
        {
            anyhow::bail!("assign_speakers_to_segments falhou: {segs_test:?}");
        }

        // 3f. Hardware cache rápido + geração de legenda .srt sidecar ao lado do áudio
        let hw_cache_file = paths.data_root.join("hw_test_cache.json");
        let (fast_hw, from_cache_before) = crate::hardware::load_cached_or_fast_hardware(&hw_cache_file);
        if from_cache_before || fast_hw.logical_processors == 0 {
            anyhow::bail!("load_cached_or_fast_hardware inicial inesperado: cached={from_cache_before}");
        }
        crate::hardware::save_hardware_cache(&hw_cache_file, &hw);
        let (cached_hw, from_cache_after) = crate::hardware::load_cached_or_fast_hardware(&hw_cache_file);
        if !from_cache_after || cached_hw.cpu_name != hw.cpu_name {
            anyhow::bail!("save_hardware_cache / reload falhou: cached={from_cache_after}");
        }

        let srt_rec = TranscriptRecord {
            id: "tr-srt-test".into(),
            recording_id: rec.id.clone(),
            chunk_id: None,
            model_id: "parakeet-tdt-0.6b-v3-int8".into(),
            language: "pt".into(),
            full_text: "Oi Tudo bem".into(),
            segments: segs_test.clone(),
            created_at: 1_700_000_000_000,
        };
        crate::write_sidecar_subtitle(&moved_wav, &srt_rec);
        let sidecar_srt = crate::sidecar_srt_path(&moved_wav);
        let srt_body = std::fs::read_to_string(&sidecar_srt)
            .map_err(|e| anyhow::anyhow!("Falha ao ler legenda .srt sidecar: {e}"))?;
        if !srt_body.contains("00:00:00,700 --> 00:00:03,900")
            || !srt_body.contains("[Falante 1] Oi")
            || !srt_body.contains("[Falante 2] Tudo bem")
        {
            anyhow::bail!("Conteúdo da legenda .srt sidecar inválido:\n{srt_body}");
        }

        // Probe opcional da Sherpa C-API no ambiente do usuário + inferência ao vivo do Nemotron 3.5 (se instalado)
        let user_paths = AppPaths::new();
        let sherpa_capi_ver = sherpa_capi::probe_capi_version(&user_paths);
        if let Some(ref v) = sherpa_capi_ver {
            if !v.starts_with("2.0.") {
                anyhow::bail!("Versão inesperada de sherpa-onnx-c-api.dll: {v}");
            }
        }
        let mut nemotron_sample_text: Option<String> = None;
        let nemotron_wav = user_paths
            .models_dir
            .join("sherpa-onnx-nemotron-3.5-asr-streaming-0.6b-560ms-int8-2026-06-11")
            .join("test_wavs")
            .join("es.wav");
        if sherpa_capi_ver.is_some() && nemotron_wav.exists() {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()?;
            let spec = nemotron_spec;
            let mdir = user_paths.models_dir.join(spec.file_name);
            let txt_res = rt.block_on(async {
                let mut pcm =
                    asr_utils::load_audio_as_16k_mono_f32(&hw, &paths.temp_dir, &nemotron_wav)
                        .await?;
                audio_preprocess::preprocess_pcm_16k_for_asr(&mut pcm, true);
                let eng = sherpa_capi::SherpaEngine::new(hw.clone());
                let segs = eng
                    .transcribe_pcm_f32_with_control(
                        &user_paths,
                        spec,
                        &mdir,
                        pcm,
                        "es",
                        &AsrRunOptions::default(),
                        std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
                        std::sync::Arc::new(|_, _| {}),
                    )
                    .await?;
                eng.stop();
                let joined = segs
                    .into_iter()
                    .map(|s| s.text)
                    .collect::<Vec<_>>()
                    .join(" ");
                anyhow::Ok(joined)
            })?;
            let low = txt_res.to_lowercase();
            if txt_res.trim().is_empty()
                || !low.contains("pregunt")
                || !low.contains("país")
            {
                anyhow::bail!("Nemotron 3.5 C-API retornou texto inesperado: '{txt_res}'");
            }
            nemotron_sample_text = Some(txt_res);
        }

        let parsed_sherpa = sherpa_asr::parse_sherpa_stdout_json_lines(
            "log line ignore\n{\"text\":\" Olá equipe \"}\n{\"text\":\"Teste Parakeet\"}\n",
        );
        if parsed_sherpa != vec!["Olá equipe".to_string(), "Teste Parakeet".to_string()] {
            anyhow::bail!("parse_sherpa_stdout_json_lines retornou saída inesperada: {parsed_sherpa:?}");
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
            "sherpaCapiVersion": sherpa_capi_ver,
            "nemotronSampleText": nemotron_sample_text,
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
