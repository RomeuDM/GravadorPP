pub mod asr_registry;
pub mod asr_utils;
pub mod audio_editor;
pub mod audio_preprocess;
pub mod audio_recorder;
pub mod cohere_engine;
pub mod database;
pub mod diarization;
pub mod hardware;
pub mod media_server;
pub mod model_manager;
pub mod models;
pub mod paths;
pub mod screen_recorder;
pub mod self_test;
pub mod sherpa_asr;
pub mod sherpa_capi;
pub mod updater;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use parking_lot::{Mutex, RwLock};
use sysinfo::{Pid, ProcessesToUpdate, System};
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, LogicalSize, Manager, Size, State, WindowEvent};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};
use tokio::sync::mpsc;

use asr_registry::{AsrManager, AsrRunOptions};
use asr_utils::ProgressCallback;
use audio_recorder::{AudioRecorder, RealtimeSpeechChunk};
use database::{build_full_text_from_segments, DatabaseService};
use models::{
    AppSettings, AudioDeviceItem, ChunkItem, ChunkPreview, DiarizationStatus, FolderItem,
    HardwareProfile, InitStateResponse, MarkerItem, MonitorInfo, RecordingDetailsResponse,
    RecordingItem, RecordingStatus, TranscriptRecord, TranscriptSegment, WhisperEngineStatus,
    WhisperModelInfo,
};
use paths::AppPaths;
use screen_recorder::ScreenRecorder;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x08000000;

#[derive(Debug, Clone)]
struct OfflineJob {
    recording_id: String,
    chunk_id: Option<String>,
    model_id: String,
    language: String,
    separate_speakers: bool,
}

#[derive(Debug, Default)]
struct ActiveRecordingMeta {
    state: String,
    mode: String,
    capture_mic: bool,
    capture_system: bool,
    capture_screen: bool,
    has_audio: bool,
    started_instant: Option<std::time::Instant>,
    folder_id: String,
    recording_id: Option<String>,
    created_at: i64,
    file_path: PathBuf,
    audio_path: PathBuf,
    mic_track_path: Option<PathBuf>,
    sys_track_path: Option<PathBuf>,
    raw_video_path: PathBuf,
    markers: Vec<MarkerItem>,
    last_realtime_text: String,
    last_realtime_speaker: String,
    realtime_segments: Vec<TranscriptSegment>,
}

pub struct AppState {
    pub paths: AppPaths,
    pub recordings_root: Arc<RwLock<PathBuf>>,
    pub hw: Arc<RwLock<HardwareProfile>>,
    pub devices_cache: Arc<RwLock<Vec<AudioDeviceItem>>>,
    pub db: Arc<DatabaseService>,
    pub asr: Arc<AsrManager>,
    audio: Mutex<AudioRecorder>,
    screen: Mutex<ScreenRecorder>,
    media_base_url: String,
    rec_meta: Mutex<ActiveRecordingMeta>,
    offline_tx: mpsc::UnboundedSender<OfflineJob>,
    realtime_tx: mpsc::Sender<RealtimeSpeechChunk>,
    cancel_tokens: Mutex<HashMap<String, Arc<AtomicBool>>>,
    pill_visible: Mutex<bool>,
    studio_visible: Mutex<bool>,
}

impl AppState {
    fn current_hw(&self) -> HardwareProfile {
        self.hw.read().clone()
    }

    fn build_status(&self) -> RecordingStatus {
        let meta = self.rec_meta.lock();
        let settings = self.db.get_settings();
        let elapsed = if matches!(meta.state.as_str(), "recording" | "paused") {
            if meta.has_audio {
                self.audio.lock().elapsed_seconds()
            } else {
                meta.started_instant.map(|t| t.elapsed().as_secs_f64()).unwrap_or(0.0)
            }
        } else {
            0.0
        };
        let is_pill = *self.pill_visible.lock();
        let is_studio = *self.studio_visible.lock();
        let mem_mb = current_process_ram_mb();
        let active_rec = matches!(meta.state.as_str(), "recording" | "paused" | "finalizing");

        RecordingStatus {
            state: meta.state.clone(),
            mode: if meta.mode.is_empty() {
                settings.default_mode
            } else {
                meta.mode.clone()
            },
            capture_mic: if active_rec { meta.capture_mic } else { settings.capture_mic },
            capture_system: if active_rec { meta.capture_system } else { settings.capture_system },
            capture_screen: if active_rec { meta.capture_screen } else { settings.capture_screen },
            active_recording_id: meta.recording_id.clone(),
            elapsed_seconds: elapsed,
            realtime_transcription_active: settings.realtime_transcription_enabled,
            is_pill_visible: is_pill,
            is_studio_visible: is_studio,
            is_invisible_mode: !is_pill && !is_studio,
            working_set_mb: mem_mb,
            last_realtime_text: meta.last_realtime_text.clone(),
            last_realtime_speaker: meta.last_realtime_speaker.clone(),
            marker_count: meta.markers.len(),
            media_base_url: self.media_base_url.clone(),
        }
    }

    fn broadcast_status(&self, app: &AppHandle) {
        let st = self.build_status();
        let _ = app.emit("status_update", &st);
    }
}

fn current_process_ram_mb() -> u64 {
    static CACHE: std::sync::OnceLock<Mutex<(std::time::Instant, u64)>> = std::sync::OnceLock::new();
    let lock = CACHE.get_or_init(|| Mutex::new((std::time::Instant::now(), 0)));
    let mut guard = lock.lock();
    if guard.0.elapsed() < Duration::from_secs(5) {
        return guard.1;
    }
    let mut sys = System::new();
    let pid = Pid::from_u32(std::process::id());
    sys.refresh_processes(ProcessesToUpdate::Some(&[pid]), true);
    let mb = sys.process(pid).map(|p| p.memory() / (1024 * 1024)).unwrap_or(guard.1);
    *guard = (std::time::Instant::now(), mb);
    mb
}

fn current_recordings_root(state: &AppState) -> PathBuf {
    state.recordings_root.read().clone()
}

fn active_recording_id(state: &AppState) -> Option<String> {
    state.rec_meta.lock().recording_id.clone()
}

fn sanitize_fs_name(name: &str) -> String {
    let clean: String = name
        .trim()
        .chars()
        .map(|c| if "<>:\"/\\|?*".contains(c) { '_' } else { c })
        .collect();
    if clean.is_empty() {
        "Pasta".to_string()
    } else {
        clean
    }
}

fn resolve_folder_dir(state: &AppState, folder_id: &str) -> PathBuf {
    let root = current_recordings_root(state);
    if folder_id == "folder-geral" || folder_id == "all" || folder_id.trim().is_empty() {
        return root;
    }
    if let Ok(Some(folder)) = state.db.get_folder(folder_id) {
        let sub = root.join(sanitize_fs_name(&folder.name));
        let _ = std::fs::create_dir_all(&sub);
        return sub;
    }
    root
}

fn move_file_across_dirs(src: &Path, dest_dir: &Path) -> anyhow::Result<PathBuf> {
    std::fs::create_dir_all(dest_dir)?;
    let stem = src
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("gravacao");
    let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("");
    let mut dest = if ext.is_empty() {
        dest_dir.join(stem)
    } else {
        dest_dir.join(format!("{stem}.{ext}"))
    };

    if src == dest {
        return Ok(dest);
    }

    let mut idx = 1usize;
    while dest.exists() {
        dest = if ext.is_empty() {
            dest_dir.join(format!("{stem}_{idx}"))
        } else {
            dest_dir.join(format!("{stem}_{idx}.{ext}"))
        };
        idx += 1;
    }

    if std::fs::rename(src, &dest).is_err() {
        std::fs::copy(src, &dest)?;
        let _ = std::fs::remove_file(src);
    }
    Ok(dest)
}

fn combined_engine_status(state: &AppState) -> WhisperEngineStatus {
    state.asr.get_status()
}

fn enumerate_monitors(app: &AppHandle) -> Vec<MonitorInfo> {
    let win_opt = app
        .get_webview_window("main")
        .or_else(|| app.get_webview_window("pill"));
    let Some(win) = win_opt else {
        return Vec::new();
    };
    let primary = win.primary_monitor().ok().flatten();
    let primary_pos = primary
        .as_ref()
        .map(|p| (p.position().x, p.position().y, p.size().width, p.size().height));

    let Ok(raw) = win.available_monitors() else {
        return Vec::new();
    };

    let mut list: Vec<MonitorInfo> = raw
        .into_iter()
        .enumerate()
        .map(|(raw_idx, m)| {
            let pos = m.position();
            let size = m.size();
            let is_primary = primary_pos == Some((pos.x, pos.y, size.width, size.height));
            let base_name = m
                .name()
                .map(|s| s.trim_start_matches("\\\\.\\").to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| format!("Monitor {}", raw_idx + 1));
            MonitorInfo {
                index: raw_idx,
                name: base_name,
                width: size.width,
                height: size.height,
                x: pos.x,
                y: pos.y,
                scale_factor: m.scale_factor(),
                is_primary,
            }
        })
        .collect();

    list.sort_by_key(|m| if m.is_primary { 0 } else { 1 });
    for (idx, m) in list.iter_mut().enumerate() {
        m.index = idx;
        m.name = format!(
            "Tela {} • {}×{}{}",
            idx + 1,
            m.width,
            m.height,
            if m.is_primary { " (Principal)" } else { "" }
        );
    }
    list
}

fn job_key(recording_id: &str, chunk_id: Option<&str>) -> String {
    match chunk_id {
        Some(cid) => format!("chunk:{cid}"),
        None => format!("rec:{recording_id}"),
    }
}

fn build_init_state_sync(
    app: &AppHandle,
    state: &AppState,
    sync_disk: bool,
) -> Result<InitStateResponse, String> {
    let root = current_recordings_root(state);
    if sync_disk {
        let hw = state.current_hw();
        let _ = state
            .db
            .sync_storage_folder(&hw, &root, active_recording_id(state).as_deref());
    }
    let folders = state
        .db
        .list_folders_for_root(Some(&root))
        .map_err(|e| e.to_string())?;
    let recordings = state
        .db
        .search_recordings_for_root(None, None, Some(&root))
        .map_err(|e| e.to_string())?;
    let devices = if sync_disk {
        let fresh = AudioRecorder::list_devices();
        *state.devices_cache.write() = fresh.clone();
        fresh
    } else {
        state.devices_cache.read().clone()
    };
    Ok(InitStateResponse {
        status: state.build_status(),
        whisper_engine: combined_engine_status(state),
        hardware: state.current_hw(),
        settings: state.db.get_settings(),
        devices,
        monitors: enumerate_monitors(app),
        folders,
        models: model_manager::catalog_models(&state.paths),
        diarization: diarization::get_diarization_status(&state.paths),
        recordings,
    })
}

#[tauri::command]
fn get_init_state(app: AppHandle, state: State<Arc<AppState>>) -> Result<InitStateResponse, String> {
    build_init_state_sync(&app, &state, false)
}

#[tauri::command]
fn list_monitors(app: AppHandle) -> Vec<MonitorInfo> {
    enumerate_monitors(&app)
}

#[tauri::command]
fn list_devices(state: State<Arc<AppState>>) -> Vec<AudioDeviceItem> {
    let fresh = AudioRecorder::list_devices();
    *state.devices_cache.write() = fresh.clone();
    fresh
}

fn derive_mode(mic: bool, sys: bool, screen: bool) -> String {
    if screen {
        "screen".into()
    } else if mic && sys {
        "mixed".into()
    } else if sys {
        "system".into()
    } else {
        "mic".into()
    }
}

#[tauri::command]
async fn start_recording(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    mode: Option<String>,
    folder_id: Option<String>,
    capture_mic: Option<bool>,
    capture_system: Option<bool>,
    capture_screen: Option<bool>,
) -> Result<RecordingStatus, String> {
    start_recording_impl(
        &app,
        &state,
        mode,
        folder_id,
        capture_mic,
        capture_system,
        capture_screen,
    )
    .map_err(|e| e.to_string())
}

fn start_recording_impl(
    app: &AppHandle,
    state: &Arc<AppState>,
    mode_opt: Option<String>,
    folder_opt: Option<String>,
    cap_mic_opt: Option<bool>,
    cap_sys_opt: Option<bool>,
    cap_scr_opt: Option<bool>,
) -> anyhow::Result<RecordingStatus> {
    let settings = state.db.get_settings();
    let (cap_mic, cap_sys, cap_scr) = if cap_mic_opt.is_some() || cap_sys_opt.is_some() || cap_scr_opt.is_some() {
        (
            cap_mic_opt.unwrap_or(settings.capture_mic),
            cap_sys_opt.unwrap_or(settings.capture_system),
            cap_scr_opt.unwrap_or(settings.capture_screen),
        )
    } else if let Some(ref m) = mode_opt {
        match m.as_str() {
            "mic" => (true, false, false),
            "system" => (false, true, false),
            "screen" => (settings.capture_mic || !settings.capture_system, settings.capture_system, true),
            _ => (true, true, false),
        }
    } else {
        (settings.capture_mic, settings.capture_system, settings.capture_screen)
    };

    if !cap_mic && !cap_sys && !cap_scr {
        anyhow::bail!("Selecione pelo menos uma fonte (Microfone, Sistema ou Tela).");
    }

    let mode = derive_mode(cap_mic, cap_sys, cap_scr);
    let has_audio = cap_mic || cap_sys;
    let folder_id = folder_opt
        .filter(|s| !s.trim().is_empty() && s != "all")
        .unwrap_or_else(|| settings.default_folder_id.clone());

    let rec_id = format!(
        "rec-{}-{}",
        chrono::Local::now().format("%Y%m%d-%H%M%S"),
        &uuid::Uuid::new_v4().simple().to_string()[..4]
    );
    let created_at = chrono::Utc::now().timestamp_millis();

    let target_dir = resolve_folder_dir(state, &folder_id);
    let _ = std::fs::create_dir_all(&target_dir);
    let _ = std::fs::create_dir_all(&state.paths.tracks_dir);

    let (file_path, audio_path, raw_video_path) = if cap_scr {
        (
            target_dir.join(format!("{rec_id}.mp4")),
            state.paths.tracks_dir.join(format!("{rec_id}_audio.wav")),
            state.paths.temp_dir.join(format!("{rec_id}_raw.mp4")),
        )
    } else {
        let wav = target_dir.join(format!("{rec_id}.wav"));
        (wav.clone(), wav, PathBuf::new())
    };

    let (mic_track_path, sys_track_path) = if cap_mic && cap_sys {
        (
            Some(state.paths.tracks_dir.join(format!("{rec_id}_mic.wav"))),
            Some(state.paths.tracks_dir.join(format!("{rec_id}_sys.wav"))),
        )
    } else {
        (None, None)
    };

    {
        let meta = state.rec_meta.lock();
        if meta.state != "idle" && !meta.state.is_empty() {
            anyhow::bail!("Já existe uma gravação em andamento.");
        }
    }

    if cap_scr {
        let monitors = enumerate_monitors(app);
        let mon = monitors
            .iter()
            .find(|m| m.index == settings.selected_monitor_index)
            .or_else(|| monitors.first());
        state
            .screen
            .lock()
            .start(raw_video_path.clone(), &settings, mon)?;
    }

    if has_audio {
        let app_lvl = app.clone();
        let rt_tx = state.realtime_tx.clone();
        state.audio.lock().start(
            rec_id.clone(),
            cap_mic,
            cap_sys,
            &audio_path,
            mic_track_path.as_deref(),
            sys_track_path.as_deref(),
            &settings,
            move |level| {
                let _ = app_lvl.emit("audio_level", serde_json::json!({ "level": level }));
            },
            move |chunk| {
                let _ = rt_tx.try_send(chunk);
            },
        )?;
    }

    {
        let mut meta = state.rec_meta.lock();
        meta.state = "recording".into();
        meta.mode = mode;
        meta.capture_mic = cap_mic;
        meta.capture_system = cap_sys;
        meta.capture_screen = cap_scr;
        meta.has_audio = has_audio;
        meta.started_instant = Some(std::time::Instant::now());
        meta.folder_id = folder_id;
        meta.recording_id = Some(rec_id);
        meta.created_at = created_at;
        meta.file_path = file_path;
        meta.audio_path = audio_path;
        meta.mic_track_path = mic_track_path;
        meta.sys_track_path = sys_track_path;
        meta.raw_video_path = raw_video_path;
        meta.markers.clear();
        meta.last_realtime_text.clear();
        meta.last_realtime_speaker.clear();
        meta.realtime_segments.clear();
    }

    // Pré-aquece o modelo de tempo real escolhido (Nemotron 3.5) se estiver ativo
    if settings.realtime_transcription_enabled {
        if let Some(m) =
            model_manager::resolve_realtime_model(&state.paths, &settings.realtime_model_id)
        {
            let asr = state.asr.clone();
            let paths_c = state.paths.clone();
            let app_w = app.clone();
            let lang = settings.transcription_language.clone();
            let opts = AsrRunOptions::from_settings(&settings);
            let _ = app.emit(
                "whisper_engine_status",
                WhisperEngineStatus {
                    state: "loading".into(),
                    loaded_model_id: Some(m.id.clone()),
                    using_gpu: false,
                    message: format!("Carregando {}...", m.name),
                },
            );
            tauri::async_runtime::spawn(async move {
                let _ = asr.load_model(&paths_c, &m.id, &lang, &opts).await;
                let _ = app_w.emit("whisper_engine_status", asr.get_status());
            });
        }
    }

    state.broadcast_status(app);
    Ok(state.build_status())
}

#[tauri::command]
async fn stop_recording(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<Option<RecordingItem>, String> {
    stop_recording_impl(&app, &state).await.map_err(|e| e.to_string())
}

async fn stop_recording_impl(
    app: &AppHandle,
    state: &Arc<AppState>,
) -> anyhow::Result<Option<RecordingItem>> {
    let (mode, has_audio, cap_scr, started_inst, folder_id, rec_id, created_at, file_path, audio_path, mic_track, sys_track, markers, rt_segments) = {
        let mut meta = state.rec_meta.lock();
        if !matches!(meta.state.as_str(), "recording" | "paused") {
            return Ok(None);
        }
        meta.state = "finalizing".into();
        (
            meta.mode.clone(),
            meta.has_audio,
            meta.capture_screen,
            meta.started_instant,
            meta.folder_id.clone(),
            meta.recording_id.clone().unwrap_or_default(),
            meta.created_at,
            meta.file_path.clone(),
            meta.audio_path.clone(),
            meta.mic_track_path.clone(),
            meta.sys_track_path.clone(),
            meta.markers.clone(),
            meta.realtime_segments.clone(),
        )
    };
    state.broadcast_status(app);

    let duration = if has_audio {
        let st_audio = state.clone();
        tokio::task::spawn_blocking(move || st_audio.audio.lock().stop()).await?
    } else {
        started_inst.map(|t| t.elapsed().as_secs_f64()).unwrap_or(0.0)
    };

    if cap_scr {
        let st_scr = state.clone();
        let ap_opt = if has_audio { Some(audio_path.clone()) } else { None };
        let fp = file_path.clone();
        tokio::task::spawn_blocking(move || st_scr.screen.lock().stop_and_mux(ap_opt.as_deref(), &fp))
            .await??;
    }

    let size_bytes = std::fs::metadata(&file_path).map(|m| m.len()).unwrap_or(0);
    let mode_label = match mode.as_str() {
        "mic" => "Microfone",
        "system" => "Sistema",
        "screen" => "Tela + Áudio",
        _ => "Misto",
    };
    let settings = state.db.get_settings();
    let has_rt = !rt_segments.is_empty();

    let rec = RecordingItem {
        id: rec_id.clone(),
        folder_id,
        title: format!(
            "{} {}",
            mode_label,
            chrono::Local::now().format("%d/%m %H:%M")
        ),
        mode: mode.clone(),
        file_path: file_path.to_string_lossy().to_string(),
        audio_path: if mode == "screen" {
            Some(audio_path.to_string_lossy().to_string())
        } else {
            None
        },
        mic_track_path: mic_track
            .filter(|p| p.exists())
            .map(|p| p.to_string_lossy().to_string()),
        sys_track_path: sys_track
            .filter(|p| p.exists())
            .map(|p| p.to_string_lossy().to_string()),
        relative_media_url: state.paths.to_relative_media_url(&file_path),
        relative_audio_url: if mode == "screen" {
            Some(state.paths.to_relative_media_url(&audio_path))
        } else {
            None
        },
        duration_seconds: (duration * 100.0).round() / 100.0,
        size_bytes,
        notes: String::new(),
        tags: Vec::new(),
        transcript_status: if has_rt { "done".into() } else { "none".into() },
        transcript_model: if has_rt {
            Some(settings.realtime_model_id.clone())
        } else {
            None
        },
        created_at,
        chunk_count: 0,
        marker_count: markers.len() as i64,
        chunks: Vec::new(),
    };

    state.db.upsert_recording(&rec)?;
    for m in markers {
        let _ = state.db.add_marker(&rec.id, m.time_seconds, &m.label);
    }

    if has_rt {
        let full_text = build_full_text_from_segments(&rt_segments);
        let tr_record = TranscriptRecord {
            id: format!("tr-{}", &uuid::Uuid::new_v4().simple().to_string()[..10]),
            recording_id: rec.id.clone(),
            chunk_id: None,
            model_id: settings.realtime_model_id,
            language: settings.transcription_language,
            full_text,
            segments: rt_segments,
            created_at: chrono::Utc::now().timestamp_millis(),
        };
        if state.db.save_transcript(&tr_record).is_ok() {
            write_sidecar_subtitle(Path::new(&rec.file_path), &tr_record);
        }
    }

    {
        let mut meta = state.rec_meta.lock();
        meta.state = "idle".into();
        meta.recording_id = None;
        meta.markers.clear();
        meta.last_realtime_text.clear();
        meta.last_realtime_speaker.clear();
        meta.realtime_segments.clear();
    }

    state.broadcast_status(app);
    let _ = app.emit("recordings_changed", &rec);
    Ok(Some(rec))
}

#[tauri::command]
fn pause_recording(app: AppHandle, state: State<Arc<AppState>>) -> RecordingStatus {
    pause_recording_impl(&app, &state)
}

fn pause_recording_impl(app: &AppHandle, state: &Arc<AppState>) -> RecordingStatus {
    {
        let mut meta = state.rec_meta.lock();
        if meta.state == "recording" {
            state.audio.lock().set_paused(true);
            meta.state = "paused".into();
        } else if meta.state == "paused" {
            state.audio.lock().set_paused(false);
            meta.state = "recording".into();
        }
    }
    state.broadcast_status(app);
    state.build_status()
}

#[tauri::command]
fn set_realtime_enabled(
    app: AppHandle,
    state: State<Arc<AppState>>,
    enabled: bool,
) -> Result<RecordingStatus, String> {
    let mut s = state.db.get_settings();
    s.realtime_transcription_enabled = enabled;
    state.db.save_settings(&s).map_err(|e| e.to_string())?;
    state.audio.lock().set_realtime_enabled(enabled);
    state.broadcast_status(&app);
    Ok(state.build_status())
}

#[tauri::command]
fn add_marker(
    app: AppHandle,
    state: State<Arc<AppState>>,
    label: Option<String>,
) -> Option<MarkerItem> {
    add_marker_impl(&app, &state, label)
}

fn add_marker_impl(
    app: &AppHandle,
    state: &Arc<AppState>,
    label: Option<String>,
) -> Option<MarkerItem> {
    let marker = {
        let mut meta = state.rec_meta.lock();
        if !matches!(meta.state.as_str(), "recording" | "paused") {
            return None;
        }
        let rec_id = meta.recording_id.clone()?;
        let elapsed = if meta.has_audio {
            state.audio.lock().elapsed_seconds()
        } else {
            meta.started_instant
                .map(|inst| inst.elapsed().as_secs_f64())
                .unwrap_or(0.0)
        };
        let t = (elapsed * 100.0).round() / 100.0;
        let mrk = MarkerItem {
            id: format!("tmp-{}", meta.markers.len() + 1),
            recording_id: rec_id,
            time_seconds: t,
            label: label
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| format!("Momento #{}", meta.markers.len() + 1)),
            created_at: chrono::Utc::now().timestamp_millis(),
        };
        meta.markers.push(mrk.clone());
        mrk
    };
    state.broadcast_status(app);
    Some(marker)
}

#[tauri::command]
fn add_marker_at(
    app: AppHandle,
    state: State<Arc<AppState>>,
    recording_id: String,
    time_seconds: f64,
    label: Option<String>,
) -> Result<MarkerItem, String> {
    let existing_cnt = state
        .db
        .list_markers(&recording_id)
        .map(|v| v.len())
        .unwrap_or(0);
    let final_label = label
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| format!("Momento #{}", existing_cnt + 1));
    let marker = state
        .db
        .add_marker(&recording_id, time_seconds, &final_label)
        .map_err(|e| e.to_string())?;
    let _ = app.emit("recordings_changed", ());
    Ok(marker)
}

#[tauri::command]
fn rename_marker(
    app: AppHandle,
    state: State<Arc<AppState>>,
    marker_id: String,
    label: String,
) -> Result<(), String> {
    state
        .db
        .rename_marker(&marker_id, &label)
        .map_err(|e| e.to_string())?;
    let _ = app.emit("recordings_changed", ());
    Ok(())
}

#[tauri::command]
fn delete_marker(app: AppHandle, state: State<Arc<AppState>>, marker_id: String) -> Result<(), String> {
    state.db.delete_marker(&marker_id).map_err(|e| e.to_string())?;
    let _ = app.emit("recordings_changed", ());
    Ok(())
}

#[tauri::command]
fn switch_to_pill(app: AppHandle, state: State<Arc<AppState>>) {
    show_pill_only(&app, &state);
}

#[tauri::command]
fn enter_invisible(app: AppHandle, state: State<Arc<AppState>>) {
    enter_invisible_impl(&app, &state);
}

#[tauri::command]
fn open_studio(app: AppHandle, state: State<Arc<AppState>>) {
    show_studio_impl(&app, &state);
}

#[tauri::command]
fn resize_pill(
    app: AppHandle,
    expanded: Option<bool>,
    width: Option<f64>,
    height: Option<f64>,
) {
    if let Some(w) = app.get_webview_window("pill") {
        let target_w = width.unwrap_or(492.0).clamp(400.0, 720.0);
        let target_h = height
            .unwrap_or_else(|| if expanded.unwrap_or(false) { 88.0 } else { 54.0 })
            .clamp(50.0, 420.0);
        let _ = w.set_size(Size::Logical(LogicalSize {
            width: target_w,
            height: target_h,
        }));
    }
}

#[tauri::command]
fn set_capture_toggles(
    app: AppHandle,
    state: State<Arc<AppState>>,
    capture_mic: bool,
    capture_system: bool,
    capture_screen: bool,
) -> Result<AppSettings, String> {
    if !capture_mic && !capture_system && !capture_screen {
        return Err("Pelo menos uma fonte de gravação deve permanecer ativa.".into());
    }
    let mut s = state.db.get_settings();
    s.capture_mic = capture_mic;
    s.capture_system = capture_system;
    s.capture_screen = capture_screen;
    s.default_mode = derive_mode(capture_mic, capture_system, capture_screen);
    state.db.save_settings(&s).map_err(|e| e.to_string())?;
    state.broadcast_status(&app);
    let _ = app.emit("settings_updated", &s);
    Ok(s)
}

#[tauri::command]
fn unload_whisper(app: AppHandle, state: State<Arc<AppState>>) -> WhisperEngineStatus {
    state.asr.unload_all();
    let st = combined_engine_status(&state);
    let _ = app.emit("whisper_engine_status", &st);
    st
}

fn show_studio_impl(app: &AppHandle, state: &Arc<AppState>) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
        *state.studio_visible.lock() = true;
    }
    state.broadcast_status(app);
}

fn show_pill_only(app: &AppHandle, state: &Arc<AppState>) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.hide();
        *state.studio_visible.lock() = false;
    }
    if let Some(p) = app.get_webview_window("pill") {
        let _ = p.show();
        *state.pill_visible.lock() = true;
    }
    state.broadcast_status(app);
}

fn enter_invisible_impl(app: &AppHandle, state: &Arc<AppState>) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.hide();
        *state.studio_visible.lock() = false;
    }
    if let Some(p) = app.get_webview_window("pill") {
        let _ = p.hide();
        *state.pill_visible.lock() = false;
    }
    state.broadcast_status(app);
}

fn toggle_pill_impl(app: &AppHandle, state: &Arc<AppState>) {
    let vis = *state.pill_visible.lock();
    if let Some(p) = app.get_webview_window("pill") {
        if vis {
            let _ = p.hide();
            *state.pill_visible.lock() = false;
        } else {
            let _ = p.show();
            *state.pill_visible.lock() = true;
        }
    }
    state.broadcast_status(app);
}

fn toggle_invisible_impl(app: &AppHandle, state: &Arc<AppState>) {
    let pill = *state.pill_visible.lock();
    let studio = *state.studio_visible.lock();
    if pill || studio {
        enter_invisible_impl(app, state);
    } else if let Some(p) = app.get_webview_window("pill") {
        let _ = p.show();
        *state.pill_visible.lock() = true;
        state.broadcast_status(app);
    }
}

#[tauri::command]
fn list_recordings(
    state: State<Arc<AppState>>,
    query: Option<String>,
    folder_id: Option<String>,
) -> Result<Vec<RecordingItem>, String> {
    let root = current_recordings_root(&state);
    let hw = state.current_hw();
    let _ = state
        .db
        .sync_storage_folder(&hw, &root, active_recording_id(&state).as_deref());
    state
        .db
        .search_recordings_for_root(query.as_deref(), folder_id.as_deref(), Some(&root))
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn list_folders(state: State<Arc<AppState>>) -> Result<Vec<FolderItem>, String> {
    let root = current_recordings_root(&state);
    let hw = state.current_hw();
    let _ = state
        .db
        .sync_storage_folder(&hw, &root, active_recording_id(&state).as_deref());
    state
        .db
        .list_folders_for_root(Some(&root))
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn select_recordings_root_dir(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<Option<InitStateResponse>, String> {
    let current = current_recordings_root(&state);
    let picked = tokio::task::spawn_blocking(move || {
        rfd::FileDialog::new()
            .set_directory(&current)
            .pick_folder()
    })
    .await
    .map_err(|e| e.to_string())?;

    let Some(dir) = picked else {
        return Ok(None);
    };
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;

    let mut settings = state.db.get_settings();
    settings.recordings_root_dir = Some(dir.to_string_lossy().to_string());
    state.db.save_settings(&settings).map_err(|e| e.to_string())?;
    *state.recordings_root.write() = dir;

    let init = build_init_state_sync(&app, &state, true)?;
    let _ = app.emit("settings_updated", &settings);
    let _ = app.emit("recordings_changed", ());
    Ok(Some(init))
}

#[tauri::command]
fn reset_recordings_root_dir(
    app: AppHandle,
    state: State<Arc<AppState>>,
) -> Result<InitStateResponse, String> {
    let mut settings = state.db.get_settings();
    settings.recordings_root_dir = None;
    state.db.save_settings(&settings).map_err(|e| e.to_string())?;
    *state.recordings_root.write() = state.paths.recordings_dir.clone();

    let init = build_init_state_sync(&app, &state, true)?;
    let _ = app.emit("settings_updated", &settings);
    let _ = app.emit("recordings_changed", ());
    Ok(init)
}

#[tauri::command]
fn get_recording_details(
    state: State<Arc<AppState>>,
    recording_id: String,
) -> Result<RecordingDetailsResponse, String> {
    let rec = state
        .db
        .get_recording(&recording_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "Gravação não encontrada.".to_string())?;
    let can_undo = state
        .paths
        .temp_dir
        .join(format!("{recording_id}.undo.bak"))
        .exists();
    Ok(RecordingDetailsResponse {
        recording: rec,
        markers: state.db.list_markers(&recording_id).map_err(|e| e.to_string())?,
        chunks: state.db.list_chunks(&recording_id).map_err(|e| e.to_string())?,
        transcript: state
            .db
            .get_transcript(&recording_id, None)
            .map_err(|e| e.to_string())?,
        speaker_aliases: state
            .db
            .list_speaker_aliases(&recording_id)
            .map_err(|e| e.to_string())?,
        can_undo,
    })
}

#[tauri::command]
fn update_recording(
    app: AppHandle,
    state: State<Arc<AppState>>,
    recording_id: String,
    title: Option<String>,
    folder_id: Option<String>,
    notes: Option<String>,
    tags: Option<Vec<String>>,
) -> Result<RecordingItem, String> {
    let mut rec = state
        .db
        .get_recording(&recording_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "Gravação não encontrada.".to_string())?;

    if let Some(t) = title {
        if !t.trim().is_empty() {
            rec.title = t.trim().to_string();
        }
    }
    if let Some(f) = folder_id {
        let trimmed = f.trim().to_string();
        if !trimmed.is_empty() && trimmed != rec.folder_id {
            let target_dir = resolve_folder_dir(&state, &trimmed);
            let old_path = PathBuf::from(&rec.file_path);
            if old_path.exists() {
                let moved = move_file_across_dirs(&old_path, &target_dir).map_err(|e| e.to_string())?;
                let old_srt = sidecar_srt_path(&old_path);
                if old_srt.exists() {
                    let new_srt = sidecar_srt_path(&moved);
                    if std::fs::rename(&old_srt, &new_srt).is_err() {
                        let _ = std::fs::copy(&old_srt, &new_srt);
                        let _ = std::fs::remove_file(&old_srt);
                    }
                }
                rec.file_path = moved.to_string_lossy().to_string();
                rec.relative_media_url = state.paths.to_relative_media_url(&moved);
            }
            rec.folder_id = trimmed;
            state
                .db
                .update_recording_location(&rec.id, &rec.folder_id, &rec.file_path)
                .map_err(|e| e.to_string())?;
        }
    }
    if let Some(n) = notes {
        rec.notes = n;
    }
    if let Some(tg) = tags {
        rec.tags = tg
            .into_iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
    }

    state.db.upsert_recording(&rec).map_err(|e| e.to_string())?;
    let _ = app.emit("recordings_changed", &rec);
    Ok(rec)
}

#[tauri::command]
fn delete_recording(
    app: AppHandle,
    state: State<Arc<AppState>>,
    recording_id: String,
) -> Result<(), String> {
    state
        .db
        .delete_recording(&recording_id)
        .map_err(|e| e.to_string())?;
    let _ = app.emit("recordings_changed", ());
    Ok(())
}

#[tauri::command]
fn create_folder(
    state: State<Arc<AppState>>,
    name: String,
    color: Option<String>,
) -> Result<FolderItem, String> {
    let clean = sanitize_fs_name(&name);
    let root = current_recordings_root(&state);
    let dir_path = root.join(&clean);
    std::fs::create_dir_all(&dir_path).map_err(|e| e.to_string())?;

    if let Ok(existing) = state.db.list_folders_for_root(Some(&root)) {
        if let Some(f) = existing
            .into_iter()
            .find(|f| f.name.eq_ignore_ascii_case(&clean))
        {
            return Ok(f);
        }
    }
    state
        .db
        .create_folder(&clean, color.as_deref().unwrap_or("#6366f1"))
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_folder(state: State<Arc<AppState>>, folder_id: String) -> Result<Vec<FolderItem>, String> {
    let root = current_recordings_root(&state);
    if folder_id != "folder-geral" {
        if let Ok(Some(folder)) = state.db.get_folder(&folder_id) {
            if let Ok(recs) = state
                .db
                .search_recordings_for_root(None, Some(&folder_id), Some(&root))
            {
                for r in recs {
                    let p = PathBuf::from(&r.file_path);
                    if p.exists() {
                        if let Ok(moved) = move_file_across_dirs(&p, &root) {
                            let _ = state.db.update_recording_location(
                                &r.id,
                                "folder-geral",
                                &moved.to_string_lossy(),
                            );
                        }
                    }
                }
            }
            let sub = root.join(sanitize_fs_name(&folder.name));
            if sub.exists() {
                let _ = std::fs::remove_dir(&sub);
            }
        }
    }
    state.db.delete_folder(&folder_id).map_err(|e| e.to_string())?;
    state
        .db
        .list_folders_for_root(Some(&root))
        .map_err(|e| e.to_string())
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct CachedWaveform {
    size_bytes: u64,
    mtime_ms: u128,
    duration_seconds: f64,
    peaks: Vec<f32>,
}

fn file_size_and_mtime_ms(path: &Path) -> (u64, u128) {
    match std::fs::metadata(path) {
        Ok(meta) => {
            let size = meta.len();
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_millis())
                .unwrap_or(0);
            (size, mtime)
        }
        Err(_) => (0, 0),
    }
}

#[tauri::command]
async fn get_waveform(
    state: State<'_, Arc<AppState>>,
    recording_id: String,
) -> Result<serde_json::Value, String> {
    let rec = state
        .db
        .get_recording(&recording_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "Gravação não encontrada.".to_string())?;

    let target = rec
        .audio_path
        .filter(|p| Path::new(p).exists())
        .unwrap_or(rec.file_path);

    let cache_dir = state.paths.data_root.join("cache").join("waveforms");
    let cache_file = cache_dir.join(format!("{recording_id}.json"));
    let (size_bytes, mtime_ms) = file_size_and_mtime_ms(Path::new(&target));

    if size_bytes > 0 {
        if let Ok(raw) = std::fs::read_to_string(&cache_file) {
            if let Ok(cached) = serde_json::from_str::<CachedWaveform>(&raw) {
                if cached.size_bytes == size_bytes
                    && cached.mtime_ms == mtime_ms
                    && !cached.peaks.is_empty()
                {
                    return Ok(serde_json::json!({
                        "peaks": cached.peaks,
                        "durationSeconds": cached.duration_seconds
                    }));
                }
            }
        }
    }

    let hw = state.current_hw();
    let tmp = state.paths.temp_dir.clone();
    let target_clone = target.clone();
    let (peaks, dur) = tokio::task::spawn_blocking(move || {
        audio_editor::compute_waveform_peaks(&hw, Path::new(&target_clone), &tmp, 420)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;

    if !peaks.is_empty() {
        let _ = std::fs::create_dir_all(&cache_dir);
        let entry = CachedWaveform {
            size_bytes,
            mtime_ms,
            duration_seconds: dur,
            peaks: peaks.clone(),
        };
        if let Ok(json) = serde_json::to_string(&entry) {
            let _ = std::fs::write(&cache_file, json);
        }
    }

    Ok(serde_json::json!({ "peaks": peaks, "durationSeconds": dur }))
}

#[tauri::command]
async fn cut_chunk(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    recording_id: String,
    start_seconds: f64,
    end_seconds: f64,
    format: Option<String>,
    title: Option<String>,
) -> Result<ChunkItem, String> {
    let rec = state
        .db
        .get_recording(&recording_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "Gravação não encontrada.".to_string())?;

    let fmt = format.unwrap_or_else(|| "wav".into());
    let src = if fmt == "mp4" && Path::new(&rec.file_path).exists() {
        rec.file_path.clone()
    } else {
        rec.audio_path
            .filter(|p| Path::new(p).exists())
            .unwrap_or(rec.file_path)
    };

    let chunk_id = format!("chk-{}", &uuid::Uuid::new_v4().simple().to_string()[..10]);
    let out_path = state.paths.chunks_dir.join(format!("{chunk_id}.{fmt}"));
    let hw = state.current_hw();
    let out_clone = out_path.clone();
    let fmt_clone = fmt.clone();

    let size = tokio::task::spawn_blocking(move || {
        audio_editor::cut_segment(&hw, Path::new(&src), &out_clone, start_seconds, end_seconds, &fmt_clone)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;

    let chunk = ChunkItem {
        id: chunk_id,
        recording_id,
        title: title
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| format!("Chunk {start_seconds:.1}s - {end_seconds:.1}s")),
        start_seconds: (start_seconds * 100.0).round() / 100.0,
        end_seconds: (end_seconds * 100.0).round() / 100.0,
        file_path: out_path.to_string_lossy().to_string(),
        relative_media_url: state.paths.to_relative_media_url(&out_path),
        format: fmt,
        size_bytes: size,
        transcript_status: "none".into(),
        transcript_text: None,
        created_at: chrono::Utc::now().timestamp_millis(),
    };
    state.db.add_chunk(&chunk).map_err(|e| e.to_string())?;
    let _ = app.emit("recordings_changed", ());
    Ok(chunk)
}

#[tauri::command]
async fn preview_auto_chunks(
    state: State<'_, Arc<AppState>>,
    recording_id: String,
    min_silence_seconds: Option<f64>,
    min_chunk_seconds: Option<f64>,
) -> Result<Vec<ChunkPreview>, String> {
    let rec = state
        .db
        .get_recording(&recording_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "Gravação não encontrada.".to_string())?;

    let src = rec
        .audio_path
        .filter(|p| Path::new(p).exists())
        .unwrap_or(rec.file_path);

    let min_sil = min_silence_seconds.unwrap_or(2.5);
    let min_chk = min_chunk_seconds.unwrap_or(8.0);
    let hw = state.current_hw();
    let tmp_dir = state.paths.temp_dir.clone();

    let intervals = tokio::task::spawn_blocking(move || -> anyhow::Result<Vec<(f64, f64)>> {
        let src_p = Path::new(&src);
        let ext = src_p
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if ext == "wav" {
            return audio_editor::detect_speech_chunks_by_silence(src_p, 0.0, min_sil, min_chk);
        }
        if !hw.has_ffmpeg {
            anyhow::bail!("FFmpeg necessário para analisar este formato.");
        }
        let tmp_wav = tmp_dir.join(format!("chk_prev_{}.wav", uuid::Uuid::new_v4().simple()));
        let mut cmd = Command::new(&hw.ffmpeg_path);
        cmd.args([
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-i",
            &src,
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
        let ok = cmd.status().map(|s| s.success()).unwrap_or(false);
        let res = if ok && tmp_wav.exists() {
            audio_editor::detect_speech_chunks_by_silence(&tmp_wav, 0.0, min_sil, min_chk)
        } else {
            Ok(Vec::new())
        };
        let _ = std::fs::remove_file(&tmp_wav);
        res
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;

    Ok(intervals
        .into_iter()
        .map(|(start_seconds, end_seconds)| ChunkPreview {
            start_seconds,
            end_seconds,
        })
        .collect())
}

#[tauri::command]
async fn apply_auto_chunks(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    recording_id: String,
    intervals: Vec<ChunkPreview>,
) -> Result<Vec<ChunkItem>, String> {
    let rec = state
        .db
        .get_recording(&recording_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "Gravação não encontrada.".to_string())?;

    let src = rec
        .audio_path
        .filter(|p| Path::new(p).exists())
        .unwrap_or(rec.file_path);

    let mut created = Vec::new();
    for (idx, iv) in intervals.into_iter().take(40).enumerate() {
        if iv.end_seconds <= iv.start_seconds + 0.3 {
            continue;
        }
        let chunk_id = format!("chk-{}", &uuid::Uuid::new_v4().simple().to_string()[..10]);
        let out_path = state.paths.chunks_dir.join(format!("{chunk_id}.wav"));
        let hw = state.current_hw();
        let src_i = src.clone();
        let out_c = out_path.clone();
        let s = iv.start_seconds;
        let e = iv.end_seconds;

        let size = tokio::task::spawn_blocking(move || {
            audio_editor::cut_segment(&hw, Path::new(&src_i), &out_c, s, e, "wav")
        })
        .await
        .map_err(|err| err.to_string())?
        .map_err(|err| err.to_string())?;

        let chunk = ChunkItem {
            id: chunk_id,
            recording_id: recording_id.clone(),
            title: format!("Recorte #{}", idx + 1),
            start_seconds: s,
            end_seconds: e,
            file_path: out_path.to_string_lossy().to_string(),
            relative_media_url: state.paths.to_relative_media_url(&out_path),
            format: "wav".into(),
            size_bytes: size,
            transcript_status: "none".into(),
            transcript_text: None,
            created_at: chrono::Utc::now().timestamp_millis(),
        };
        state.db.add_chunk(&chunk).map_err(|err| err.to_string())?;
        created.push(chunk);
    }

    let _ = app.emit("recordings_changed", ());
    Ok(created)
}

#[tauri::command]
async fn auto_chunk_silence(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    recording_id: String,
    threshold_db: Option<f64>,
    min_silence_seconds: Option<f64>,
) -> Result<Vec<ChunkItem>, String> {
    let previews = preview_auto_chunks(
        state.clone(),
        recording_id.clone(),
        Some(min_silence_seconds.unwrap_or(2.5)),
        Some(8.0),
    )
    .await?;
    let _ = threshold_db;
    apply_auto_chunks(app, state, recording_id, previews).await
}

#[tauri::command]
async fn split_by_markers(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    recording_id: String,
) -> Result<Vec<ChunkItem>, String> {
    let rec = state
        .db
        .get_recording(&recording_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "Gravação não encontrada.".to_string())?;
    let markers = state.db.list_markers(&recording_id).map_err(|e| e.to_string())?;
    if markers.is_empty() {
        return Err("Adicione pelo menos 1 marcador antes de dividir.".into());
    }

    let src = rec
        .audio_path
        .filter(|p| Path::new(p).exists())
        .unwrap_or(rec.file_path);

    let mut points = vec![(0.0, "Início".to_string())];
    for m in markers {
        points.push((m.time_seconds, m.label));
    }
    points.push((rec.duration_seconds, "Fim".to_string()));

    let mut created = Vec::new();
    for i in 0..points.len().saturating_sub(1) {
        let s = points[i].0;
        let e = points[i + 1].0;
        if e - s < 0.3 {
            continue;
        }
        let chunk_id = format!("chk-{}", &uuid::Uuid::new_v4().simple().to_string()[..10]);
        let out_path = state.paths.chunks_dir.join(format!("{chunk_id}.wav"));
        let hw = state.current_hw();
        let src_i = src.clone();
        let out_c = out_path.clone();

        let size = tokio::task::spawn_blocking(move || {
            audio_editor::cut_segment(&hw, Path::new(&src_i), &out_c, s, e, "wav")
        })
        .await
        .map_err(|err| err.to_string())?
        .map_err(|err| err.to_string())?;

        let chunk = ChunkItem {
            id: chunk_id,
            recording_id: recording_id.clone(),
            title: format!("{}. {}", i + 1, points[i].1),
            start_seconds: (s * 100.0).round() / 100.0,
            end_seconds: (e * 100.0).round() / 100.0,
            file_path: out_path.to_string_lossy().to_string(),
            relative_media_url: state.paths.to_relative_media_url(&out_path),
            format: "wav".into(),
            size_bytes: size,
            transcript_status: "none".into(),
            transcript_text: None,
            created_at: chrono::Utc::now().timestamp_millis(),
        };
        state.db.add_chunk(&chunk).map_err(|err| err.to_string())?;
        created.push(chunk);
    }

    let _ = app.emit("recordings_changed", ());
    Ok(created)
}

#[tauri::command]
fn delete_chunk(app: AppHandle, state: State<Arc<AppState>>, chunk_id: String) -> Result<(), String> {
    state.db.delete_chunk(&chunk_id).map_err(|e| e.to_string())?;
    let _ = app.emit("recordings_changed", ());
    Ok(())
}

#[tauri::command]
fn list_models(state: State<Arc<AppState>>) -> Vec<WhisperModelInfo> {
    model_manager::catalog_models(&state.paths)
}

#[tauri::command]
fn download_model(app: AppHandle, state: State<Arc<AppState>>, model_id: String) -> Result<(), String> {
    let models = model_manager::catalog_models(&state.paths);
    let model = models
        .into_iter()
        .find(|m| m.id == model_id)
        .ok_or_else(|| format!("Modelo desconhecido: {model_id}"))?;

    let paths = state.paths.clone();
    tauri::async_runtime::spawn(async move {
        let app_prog = app.clone();
        let mid = model.id.clone();
        let res = model_manager::download_model_by_id(&paths, &model, move |pct, dl, total| {
            let _ = app_prog.emit(
                "download_progress",
                serde_json::json!({
                    "modelId": mid,
                    "percent": (pct * 10.0).round() / 10.0,
                    "downloadedBytes": dl,
                    "totalBytes": total,
                    "done": false
                }),
            );
        })
        .await;

        match res {
            Ok(_) => {
                let _ = app.emit(
                    "download_progress",
                    serde_json::json!({
                        "modelId": model.id,
                        "percent": 100.0,
                        "done": true,
                        "models": model_manager::catalog_models(&paths)
                    }),
                );
            }
            Err(e) => {
                let _ = app.emit(
                    "download_progress",
                    serde_json::json!({
                        "modelId": model.id,
                        "error": e.to_string(),
                        "done": true
                    }),
                );
            }
        }
    });
    Ok(())
}

#[tauri::command]
fn delete_model(
    app: AppHandle,
    state: State<Arc<AppState>>,
    model_id: String,
) -> Vec<WhisperModelInfo> {
    state.asr.unload_if_matches(&model_id);
    let models = model_manager::catalog_models(&state.paths);
    if let Some(m) = models.into_iter().find(|m| m.id == model_id) {
        let p = Path::new(&m.local_path);
        if p.is_dir() {
            let _ = std::fs::remove_dir_all(p);
        } else {
            let _ = std::fs::remove_file(p);
        }
    }
    let _ = app.emit("whisper_engine_status", combined_engine_status(&state));
    model_manager::catalog_models(&state.paths)
}

#[tauri::command]
fn install_diarization(app: AppHandle, state: State<Arc<AppState>>) -> Result<(), String> {
    let paths = state.paths.clone();
    tauri::async_runtime::spawn(async move {
        let app_p = app.clone();
        let res = model_manager::install_diarization_bundle(&paths, move |pct, msg| {
            let _ = app_p.emit(
                "diarization_progress",
                serde_json::json!({
                    "percent": (pct * 10.0).round() / 10.0,
                    "message": msg,
                    "done": false
                }),
            );
        })
        .await;

        match res {
            Ok(_) => {
                let _ = app.emit(
                    "diarization_progress",
                    serde_json::json!({
                        "percent": 100.0,
                        "message": "Diarização instalada!",
                        "done": true,
                        "diarization": diarization::get_diarization_status(&paths)
                    }),
                );
            }
            Err(e) => {
                let _ = app.emit(
                    "diarization_progress",
                    serde_json::json!({
                        "error": e.to_string(),
                        "done": true
                    }),
                );
            }
        }
    });
    Ok(())
}

#[tauri::command]
async fn warmup_whisper(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    model_id: String,
) -> Result<WhisperEngineStatus, String> {
    let settings = state.db.get_settings();
    let m = model_manager::resolve_model(&state.paths, &model_id, None)
        .ok_or_else(|| "Modelo não baixado ainda.".to_string())?;
    let opts = AsrRunOptions::from_settings(&settings);

    let _ = app.emit(
        "whisper_engine_status",
        WhisperEngineStatus {
            state: "loading".into(),
            loaded_model_id: Some(m.id.clone()),
            using_gpu: false,
            message: format!("Carregando {} na RAM...", m.name),
        },
    );

    let res = state
        .asr
        .load_model(&state.paths, &m.id, &settings.transcription_language, &opts)
        .await;

    let st = combined_engine_status(&state);
    let _ = app.emit("whisper_engine_status", &st);
    res.map_err(|e| e.to_string())
}

#[tauri::command]
fn transcribe_recording(
    app: AppHandle,
    state: State<Arc<AppState>>,
    recording_id: String,
    chunk_id: Option<String>,
    model_id: Option<String>,
    language: Option<String>,
    separate_speakers: Option<bool>,
) -> Result<(), String> {
    let settings = state.db.get_settings();
    let mid = model_id.unwrap_or_else(|| settings.robust_model_id.clone());
    let lang = language.unwrap_or_else(|| settings.transcription_language.clone());
    let sep = separate_speakers.unwrap_or(settings.separate_speakers_default);

    let key = job_key(&recording_id, chunk_id.as_deref());
    let cancel_flag = Arc::new(AtomicBool::new(false));
    state.cancel_tokens.lock().insert(key, cancel_flag);

    if let Some(cid) = &chunk_id {
        let _ = state.db.update_chunk_transcript(cid, "queued", None);
    } else {
        let _ = state
            .db
            .update_recording_transcript_status(&recording_id, "queued", Some(&mid));
    }

    let _ = app.emit(
        "transcription_progress",
        serde_json::json!({
            "recordingId": recording_id,
            "chunkId": chunk_id,
            "status": "queued",
            "percent": 0,
            "stage": "queued",
            "message": "Na fila de transcrição..."
        }),
    );

    state
        .offline_tx
        .send(OfflineJob {
            recording_id,
            chunk_id,
            model_id: mid,
            language: lang,
            separate_speakers: sep,
        })
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn cancel_transcription(
    app: AppHandle,
    state: State<Arc<AppState>>,
    recording_id: String,
    chunk_id: Option<String>,
) -> Result<(), String> {
    let key = job_key(&recording_id, chunk_id.as_deref());
    if let Some(flag) = state.cancel_tokens.lock().get(&key) {
        flag.store(true, Ordering::Relaxed);
    }
    let _ = app.emit(
        "transcription_progress",
        serde_json::json!({
            "recordingId": recording_id,
            "chunkId": chunk_id,
            "status": "cancelling",
            "percent": 0,
            "stage": "cancelling",
            "message": "Cancelando transcrição..."
        }),
    );
    Ok(())
}

#[tauri::command]
fn rename_speaker(
    app: AppHandle,
    state: State<Arc<AppState>>,
    recording_id: String,
    old_name: String,
    new_name: String,
) -> Result<Option<TranscriptRecord>, String> {
    let res = state
        .db
        .rename_speaker(&recording_id, &old_name, &new_name)
        .map_err(|e| e.to_string())?;
    if let Some(ref updated_tr) = res {
        if let Ok(Some(rec)) = state.db.get_recording(&recording_id) {
            write_sidecar_subtitle(Path::new(&rec.file_path), updated_tr);
        }
    }
    let _ = app.emit("recordings_changed", ());
    Ok(res)
}

#[tauri::command]
fn export_transcript(
    state: State<Arc<AppState>>,
    recording_id: String,
    format: String,
) -> Result<serde_json::Value, String> {
    let rec = state
        .db
        .get_recording(&recording_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "Gravação não encontrada.".to_string())?;
    let tr = state
        .db
        .get_transcript(&recording_id, None)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "Esta gravação ainda não possui transcrição.".to_string())?;

    let content = match format.to_ascii_lowercase().as_str() {
        "srt" => format_transcript_srt(&tr),
        "md" => {
            let body = tr
                .segments
                .iter()
                .map(|s| {
                    let sp = s
                        .speaker
                        .as_ref()
                        .map(|x| format!(" **{x}:**"))
                        .unwrap_or_default();
                    format!("**[{}]**{} {}", fmt_clock(s.start), sp, s.text)
                })
                .collect::<Vec<_>>()
                .join("\n\n");
            format!(
                "# {}\n\n_Modelo: {} | Idioma: {}_\n\n{}",
                rec.title, tr.model_id, tr.language, body
            )
        }
        _ => tr
            .segments
            .iter()
            .map(|s| {
                let sp = s
                    .speaker
                    .as_ref()
                    .map(|x| format!("[{x}] "))
                    .unwrap_or_default();
                format!("[{}] {}{}", fmt_clock(s.start), sp, s.text)
            })
            .collect::<Vec<_>>()
            .join("\n"),
    };

    let safe_title: String = rec
        .title
        .chars()
        .map(|c| if "<>:\"/\\|?*".contains(c) { '_' } else { c })
        .collect();
    let suffix = &recording_id[recording_id.len().saturating_sub(4)..];
    let target_dir = Path::new(&rec.file_path)
        .parent()
        .filter(|p| p.exists())
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| current_recordings_root(&state));
    let out_path = target_dir.join(format!("{safe_title}_{suffix}.{format}"));
    std::fs::write(&out_path, &content).map_err(|e| e.to_string())?;

    Ok(serde_json::json!({
        "path": out_path.to_string_lossy(),
        "content": content
    }))
}

#[tauri::command]
fn update_settings(
    app: AppHandle,
    state: State<Arc<AppState>>,
    settings: AppSettings,
) -> Result<AppSettings, String> {
    state.db.save_settings(&settings).map_err(|e| e.to_string())?;
    let next_root = settings
        .recordings_root_dir
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
        .unwrap_or_else(|| state.paths.recordings_dir.clone());
    let root_changed = *state.recordings_root.read() != next_root;
    if root_changed {
        *state.recordings_root.write() = next_root;
    }
    {
        let audio = state.audio.lock();
        audio.set_realtime_enabled(settings.realtime_transcription_enabled);
        audio.set_gains(settings.mic_gain, settings.system_gain);
    }
    state.broadcast_status(&app);
    let _ = app.emit("settings_updated", &settings);
    if root_changed {
        let _ = app.emit("recordings_changed", ());
    }
    Ok(settings)
}

#[tauri::command]
fn open_folder_in_explorer(state: State<Arc<AppState>>, path: Option<String>) {
    let target = path
        .map(PathBuf::from)
        .map(|p| if p.is_file() { p.parent().unwrap_or(&p).to_path_buf() } else { p })
        .filter(|p| p.exists())
        .unwrap_or_else(|| current_recordings_root(&state));
    let _ = Command::new("explorer.exe").arg(target).spawn();
}

#[tauri::command]
fn rename_chunk(
    app: AppHandle,
    state: State<Arc<AppState>>,
    chunk_id: String,
    title: String,
) -> Result<(), String> {
    state
        .db
        .rename_chunk(&chunk_id, &title)
        .map_err(|e| e.to_string())?;
    let _ = app.emit("recordings_changed", ());
    Ok(())
}

fn backup_recording_for_undo(paths: &AppPaths, rec: &RecordingItem) -> anyhow::Result<()> {
    let bak_main = paths.temp_dir.join(format!("{}.undo.bak", rec.id));
    if Path::new(&rec.file_path).exists() {
        std::fs::copy(&rec.file_path, &bak_main)?;
    }
    if let Some(ref ap) = rec.audio_path {
        if Path::new(ap).exists() && ap != &rec.file_path {
            std::fs::copy(ap, paths.temp_dir.join(format!("{}.audio.bak", rec.id)))?;
        }
    }
    if let Some(ref mp) = rec.mic_track_path {
        if Path::new(mp).exists() {
            std::fs::copy(mp, paths.temp_dir.join(format!("{}.mic.bak", rec.id)))?;
        }
    }
    if let Some(ref sp) = rec.sys_track_path {
        if Path::new(sp).exists() {
            std::fs::copy(sp, paths.temp_dir.join(format!("{}.sys.bak", rec.id)))?;
        }
    }
    Ok(())
}

fn replace_file_preserving_path(
    hw: &HardwareProfile,
    temp_dir: &Path,
    target_path: &Path,
    start_sec: f64,
    end_sec: f64,
    keep_selection: bool,
) -> anyhow::Result<()> {
    if !target_path.exists() {
        return Ok(());
    }
    let ext = target_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("wav")
        .to_string();
    let tmp_out = temp_dir.join(format!("edit_{}.{}", uuid::Uuid::new_v4().simple(), ext));
    if keep_selection {
        audio_editor::cut_segment(hw, target_path, &tmp_out, start_sec, end_sec, &ext)?;
    } else {
        audio_editor::remove_segment(hw, target_path, &tmp_out, start_sec, end_sec)?;
    }
    std::fs::rename(&tmp_out, target_path)?;
    Ok(())
}

fn apply_recording_edit_sync(
    state: &Arc<AppState>,
    recording_id: &str,
    start_seconds: f64,
    end_seconds: f64,
    keep_selection: bool,
) -> anyhow::Result<RecordingItem> {
    let mut rec = state
        .db
        .get_recording(recording_id)?
        .ok_or_else(|| anyhow::anyhow!("Gravação não encontrada."))?;

    backup_recording_for_undo(&state.paths, &rec)?;

    let hw = state.current_hw();
    replace_file_preserving_path(
        &hw,
        &state.paths.temp_dir,
        Path::new(&rec.file_path),
        start_seconds,
        end_seconds,
        keep_selection,
    )?;

    if let Some(ref ap) = rec.audio_path {
        if ap != &rec.file_path {
            let _ = replace_file_preserving_path(
                &hw,
                &state.paths.temp_dir,
                Path::new(ap),
                start_seconds,
                end_seconds,
                keep_selection,
            );
        }
    }
    if let Some(ref mp) = rec.mic_track_path {
        let _ = replace_file_preserving_path(
            &hw,
            &state.paths.temp_dir,
            Path::new(mp),
            start_seconds,
            end_seconds,
            keep_selection,
        );
    }
    if let Some(ref sp) = rec.sys_track_path {
        let _ = replace_file_preserving_path(
            &hw,
            &state.paths.temp_dir,
            Path::new(sp),
            start_seconds,
            end_seconds,
            keep_selection,
        );
    }

    let dur_src = rec
        .audio_path
        .as_deref()
        .filter(|p| Path::new(p).exists())
        .unwrap_or(&rec.file_path);
    rec.duration_seconds =
        audio_editor::media_duration_seconds(&hw, Path::new(dur_src), &state.paths.temp_dir);
    rec.size_bytes = std::fs::metadata(&rec.file_path).map(|m| m.len()).unwrap_or(0);
    state.db.upsert_recording(&rec)?;
    Ok(rec)
}

#[tauri::command]
async fn trim_recording(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    recording_id: String,
    start_seconds: f64,
    end_seconds: f64,
) -> Result<RecordingItem, String> {
    let st = state.inner().clone();
    let rec = tokio::task::spawn_blocking(move || {
        apply_recording_edit_sync(&st, &recording_id, start_seconds, end_seconds, true)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;

    let _ = app.emit("recordings_changed", &rec);
    Ok(rec)
}

#[tauri::command]
async fn cut_out_recording(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    recording_id: String,
    start_seconds: f64,
    end_seconds: f64,
) -> Result<RecordingItem, String> {
    let st = state.inner().clone();
    let rec = tokio::task::spawn_blocking(move || {
        apply_recording_edit_sync(&st, &recording_id, start_seconds, end_seconds, false)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;

    let _ = app.emit("recordings_changed", &rec);
    Ok(rec)
}

#[tauri::command]
async fn trim_silence_edges(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    recording_id: String,
    threshold_db: Option<f64>,
) -> Result<RecordingItem, String> {
    let st = state.inner().clone();
    let thr = threshold_db.unwrap_or(-38.0);
    let rec = tokio::task::spawn_blocking(move || -> anyhow::Result<RecordingItem> {
        let rec_curr = st
            .db
            .get_recording(&recording_id)?
            .ok_or_else(|| anyhow::anyhow!("Gravação não encontrada."))?;
        let src = rec_curr
            .audio_path
            .as_deref()
            .filter(|p| Path::new(p).exists())
            .unwrap_or(&rec_curr.file_path);
        let hw = st.current_hw();
        let bounds = audio_editor::detect_non_silence_bounds(
            &hw,
            Path::new(src),
            &st.paths.temp_dir,
            thr,
        )?;
        let Some((s, e)) = bounds else {
            return Ok(rec_curr);
        };
        if s <= 0.15 && e >= rec_curr.duration_seconds - 0.15 {
            return Ok(rec_curr);
        }
        apply_recording_edit_sync(&st, &recording_id, s, e, true)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;

    let _ = app.emit("recordings_changed", &rec);
    Ok(rec)
}

#[tauri::command]
async fn undo_last_edit(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    recording_id: String,
) -> Result<RecordingItem, String> {
    let st = state.inner().clone();
    let rec = tokio::task::spawn_blocking(move || -> anyhow::Result<RecordingItem> {
        let mut rec = st
            .db
            .get_recording(&recording_id)?
            .ok_or_else(|| anyhow::anyhow!("Gravação não encontrada."))?;
        let bak_main = st.paths.temp_dir.join(format!("{recording_id}.undo.bak"));
        if !bak_main.exists() {
            anyhow::bail!("Nada para desfazer.");
        }
        std::fs::copy(&bak_main, &rec.file_path)?;
        let _ = std::fs::remove_file(&bak_main);

        let bak_audio = st.paths.temp_dir.join(format!("{recording_id}.audio.bak"));
        if bak_audio.exists() {
            if let Some(ref ap) = rec.audio_path {
                let _ = std::fs::copy(&bak_audio, ap);
            }
            let _ = std::fs::remove_file(&bak_audio);
        }
        let bak_mic = st.paths.temp_dir.join(format!("{recording_id}.mic.bak"));
        if bak_mic.exists() {
            if let Some(ref mp) = rec.mic_track_path {
                let _ = std::fs::copy(&bak_mic, mp);
            }
            let _ = std::fs::remove_file(&bak_mic);
        }
        let bak_sys = st.paths.temp_dir.join(format!("{recording_id}.sys.bak"));
        if bak_sys.exists() {
            if let Some(ref sp) = rec.sys_track_path {
                let _ = std::fs::copy(&bak_sys, sp);
            }
            let _ = std::fs::remove_file(&bak_sys);
        }

        let dur_src = rec
            .audio_path
            .as_deref()
            .filter(|p| Path::new(p).exists())
            .unwrap_or(&rec.file_path);
        let hw = st.current_hw();
        rec.duration_seconds =
            audio_editor::media_duration_seconds(&hw, Path::new(dur_src), &st.paths.temp_dir);
        rec.size_bytes = std::fs::metadata(&rec.file_path).map(|m| m.len()).unwrap_or(0);
        st.db.upsert_recording(&rec)?;
        Ok(rec)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;

    let _ = app.emit("recordings_changed", &rec);
    Ok(rec)
}

#[tauri::command]
fn start_file_drag(window: tauri::WebviewWindow, path: String) -> Result<(), String> {
    let target = PathBuf::from(&path);
    if !target.exists() {
        return Err("Arquivo não encontrado para arrastar.".into());
    }
    let abs = std::fs::canonicalize(&target).unwrap_or(target);
    let win_clone = window.clone();
    window
        .run_on_main_thread(move || {
            let item = drag::DragItem::Files(vec![abs]);
            let preview = drag::Image::Raw(include_bytes!("../icons/icon.png").to_vec());
            let _ = drag::start_drag(&win_clone, item, preview, |_, _| {}, drag::Options::default());
        })
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn export_media_file(
    state: State<'_, Arc<AppState>>,
    source_path: String,
    suggested_name: String,
    format: Option<String>,
) -> Result<Option<String>, String> {
    let src = PathBuf::from(&source_path);
    if !src.exists() {
        return Err("Arquivo de origem não encontrado.".into());
    }
    let src_ext = src
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("wav")
        .to_ascii_lowercase();
    let target_fmt = format
        .unwrap_or_else(|| src_ext.clone())
        .to_ascii_lowercase();

    let clean_name: String = suggested_name
        .chars()
        .map(|c| if "<>:\"/\\|?*".contains(c) { '_' } else { c })
        .collect();
    let default_file = if clean_name.to_ascii_lowercase().ends_with(&format!(".{target_fmt}")) {
        clean_name
    } else {
        format!("{clean_name}.{target_fmt}")
    };

    let hw = state.current_hw();
    let res = tokio::task::spawn_blocking(move || -> anyhow::Result<Option<String>> {
        let Some(dest) = rfd::FileDialog::new()
            .set_file_name(&default_file)
            .add_filter(&target_fmt.to_uppercase(), &[target_fmt.as_str()])
            .save_file()
        else {
            return Ok(None);
        };

        if src_ext == target_fmt {
            std::fs::copy(&src, &dest)?;
        } else {
            if !hw.has_ffmpeg {
                anyhow::bail!("FFmpeg necessário para converter para {target_fmt}.");
            }
            let codec_args: Vec<&str> = match target_fmt.as_str() {
                "mp3" => vec!["-vn", "-c:a", "libmp3lame", "-b:a", "192k"],
                "opus" => vec!["-vn", "-c:a", "libopus", "-b:a", "96k"],
                "mp4" => vec!["-c", "copy"],
                _ => vec!["-vn", "-c:a", "pcm_s16le"],
            };
            let mut cmd = Command::new(&hw.ffmpeg_path);
            cmd.args(["-y", "-hide_banner", "-loglevel", "error", "-i", &src.to_string_lossy()]);
            cmd.args(&codec_args);
            cmd.arg(dest.to_string_lossy().as_ref());
            #[cfg(target_os = "windows")]
            cmd.creation_flags(CREATE_NO_WINDOW);
            let out = cmd.output()?;
            if !out.status.success() {
                anyhow::bail!("Erro na exportação: {}", String::from_utf8_lossy(&out.stderr));
            }
        }
        Ok(Some(dest.to_string_lossy().to_string()))
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;

    Ok(res)
}

#[tauri::command]
fn copy_file_to_clipboard(path: String) -> Result<(), String> {
    let target = PathBuf::from(&path);
    if !target.exists() {
        return Err("Arquivo não encontrado.".into());
    }
    let ps_exe = if Path::new(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe").exists() {
        r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe"
    } else {
        "powershell"
    };
    let escaped = target.to_string_lossy().replace('\'', "''");
    let mut cmd = Command::new(ps_exe);
    cmd.args([
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        &format!("Set-Clipboard -LiteralPath '{escaped}'"),
    ]);
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);
    let out = cmd.output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).to_string());
    }
    Ok(())
}

#[tauri::command]
fn get_diarization_status_cmd(state: State<Arc<AppState>>) -> DiarizationStatus {
    diarization::get_diarization_status(&state.paths)
}

#[tauri::command]
async fn check_app_update(
    app: AppHandle,
    upd_state: State<'_, updater::UpdaterState>,
) -> Result<updater::AppUpdateInfo, String> {
    updater::check_for_update(&app, &upd_state).await
}

#[tauri::command]
async fn install_app_update(
    app: AppHandle,
    upd_state: State<'_, updater::UpdaterState>,
) -> Result<(), String> {
    updater::download_and_install_pending(&app, &upd_state).await
}

#[tauri::command]
fn open_releases_page() -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        let mut cmd = Command::new("cmd");
        cmd.args(["/C", "start", "", updater::RELEASES_PAGE_URL]);
        cmd.creation_flags(CREATE_NO_WINDOW);
        cmd.spawn().map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn fmt_srt(sec: f64) -> String {
    let ms_total = (sec.max(0.0) * 1000.0).round() as u64;
    let h = ms_total / 3_600_000;
    let m = (ms_total % 3_600_000) / 60_000;
    let s = (ms_total % 60_000) / 1000;
    let ms = ms_total % 1000;
    format!("{h:02}:{m:02}:{s:02},{ms:03}")
}

pub(crate) fn sidecar_srt_path(media_path: &Path) -> PathBuf {
    media_path.with_extension("srt")
}

pub(crate) fn format_transcript_srt(tr: &TranscriptRecord) -> String {
    if !tr.segments.is_empty() {
        return tr
            .segments
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let prefix = s
                    .speaker
                    .as_ref()
                    .map(|sp| format!("[{sp}] "))
                    .unwrap_or_default();
                let end = if s.end > s.start { s.end } else { s.start + 1.0 };
                format!(
                    "{}\n{} --> {}\n{}{}",
                    i + 1,
                    fmt_srt(s.start),
                    fmt_srt(end),
                    prefix,
                    s.text.trim()
                )
            })
            .collect::<Vec<_>>()
            .join("\n\n");
    }
    let trimmed = tr.full_text.trim();
    if trimmed.is_empty() {
        String::new()
    } else {
        format!("1\n00:00:00,000 --> 00:00:05,000\n{trimmed}")
    }
}

pub(crate) fn write_sidecar_subtitle(media_path: &Path, tr: &TranscriptRecord) {
    if media_path.as_os_str().is_empty() {
        return;
    }
    let Some(parent) = media_path.parent() else {
        return;
    };
    if !parent.exists() {
        return;
    }
    let content = format_transcript_srt(tr);
    if content.trim().is_empty() {
        return;
    }
    let _ = std::fs::write(sidecar_srt_path(media_path), content);
}

fn fmt_clock(sec: f64) -> String {
    let s_tot = sec.max(0.0) as u64;
    let h = s_tot / 3600;
    let m = (s_tot % 3600) / 60;
    let s = s_tot % 60;
    if h > 0 {
        format!("{h:02}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_asr_for_file(
    state: &Arc<AppState>,
    model: &WhisperModelInfo,
    opts: &AsrRunOptions,
    input_path: &Path,
    language: &str,
    cancel: Arc<AtomicBool>,
    on_progress: ProgressCallback,
) -> anyhow::Result<Vec<TranscriptSegment>> {
    let hw = state.current_hw();
    state
        .asr
        .transcribe_file(
            &state.paths,
            &hw,
            &model.id,
            input_path,
            language,
            opts,
            cancel,
            on_progress,
        )
        .await
}

async fn process_offline_job(
    app: &AppHandle,
    state: &Arc<AppState>,
    job: OfflineJob,
    cancel: Arc<AtomicBool>,
) -> anyhow::Result<()> {
    if cancel.load(Ordering::Relaxed) {
        anyhow::bail!("CANCELLED");
    }

    let settings = state.db.get_settings();
    let asr_opts = AsrRunOptions::from_settings(&settings);

    let model = model_manager::resolve_model(&state.paths, &job.model_id, Some("robust"))
        .ok_or_else(|| anyhow::anyhow!("Nenhum modelo baixado. Baixe um modelo nas Configurações."))?;

    if state.asr.get_status().loaded_model_id.as_deref() != Some(model.id.as_str()) {
        let _ = app.emit(
            "whisper_engine_status",
            WhisperEngineStatus {
                state: "loading".into(),
                loaded_model_id: Some(model.id.clone()),
                using_gpu: false,
                message: format!("Carregando {}...", model.name),
            },
        );
    }

    if let Some(cid) = &job.chunk_id {
        state.db.update_chunk_transcript(cid, "running", None)?;
    } else {
        state
            .db
            .update_recording_transcript_status(&job.recording_id, "running", Some(&model.id))?;
    }

    let emit_progress = |pct: u8, stage: &str, msg: String| {
        let _ = app.emit(
            "transcription_progress",
            serde_json::json!({
                "recordingId": job.recording_id,
                "chunkId": job.chunk_id,
                "status": "running",
                "percent": pct,
                "stage": stage,
                "message": msg
            }),
        );
    };

    emit_progress(2, "loading", format!("Iniciando com {}...", model.name));

    let make_cb = |scale_min: f64, scale_max: f64, stage_name: &'static str| -> ProgressCallback {
        let app_c = app.clone();
        let rid = job.recording_id.clone();
        let cid = job.chunk_id.clone();
        Arc::new(move |pct: u8, msg: String| {
            let mapped = (scale_min + (pct as f64 / 100.0) * (scale_max - scale_min))
                .round()
                .clamp(1.0, 99.0) as u8;
            let _ = app_c.emit(
                "transcription_progress",
                serde_json::json!({
                    "recordingId": rid,
                    "chunkId": cid,
                    "status": "running",
                    "percent": mapped,
                    "stage": stage_name,
                    "message": msg
                }),
            );
        })
    };

    let mut segments: Vec<TranscriptSegment> = if let Some(cid) = &job.chunk_id {
        let chunk = state
            .db
            .list_chunks(&job.recording_id)?
            .into_iter()
            .find(|c| &c.id == cid)
            .ok_or_else(|| anyhow::anyhow!("Recorte não encontrado."))?;
        run_asr_for_file(
            state,
            &model,
            &asr_opts,
            Path::new(&chunk.file_path),
            &job.language,
            cancel.clone(),
            make_cb(4.0, 96.0, "transcribing"),
        )
        .await?
    } else {
        let rec = state
            .db
            .get_recording(&job.recording_id)?
            .ok_or_else(|| anyhow::anyhow!("Gravação não encontrada."))?;

        let mic_ok = rec
            .mic_track_path
            .as_ref()
            .map(|p| Path::new(p).exists())
            .unwrap_or(false);
        let sys_ok = rec
            .sys_track_path
            .as_ref()
            .map(|p| Path::new(p).exists())
            .unwrap_or(false);

        let diar_status = diarization::get_diarization_status(&state.paths);

        if job.separate_speakers && mic_ok && sys_ok {
            let mic_p = PathBuf::from(rec.mic_track_path.unwrap());
            let sys_p = PathBuf::from(rec.sys_track_path.unwrap());

            emit_progress(5, "mic", "Transcrevendo faixa Você (microfone)...".into());
            let mut mic_segs = run_asr_for_file(
                state,
                &model,
                &asr_opts,
                &mic_p,
                &job.language,
                cancel.clone(),
                make_cb(5.0, 48.0, "mic"),
            )
            .await?;
            for s in &mut mic_segs {
                s.speaker = Some("Você".into());
            }

            if cancel.load(Ordering::Relaxed) {
                anyhow::bail!("CANCELLED");
            }

            emit_progress(50, "system", "Transcrevendo faixa Sistema...".into());
            let mut sys_segs = run_asr_for_file(
                state,
                &model,
                &asr_opts,
                &sys_p,
                &job.language,
                cancel.clone(),
                make_cb(50.0, 90.0, "system"),
            )
            .await?;

            if cancel.load(Ordering::Relaxed) {
                anyhow::bail!("CANCELLED");
            }

            if diar_status.is_installed && !sys_segs.is_empty() {
                emit_progress(92, "diarization", "Separando locutores (Sherpa-ONNX)...".into());
                let hw = state.current_hw();
                match diarization::run_diarization_with_control(
                    &state.paths,
                    &hw,
                    &sys_p,
                    &asr_opts.preprocess,
                    settings.diarization_threshold,
                    settings.diarization_num_speakers,
                    settings.asr_threads,
                    cancel.clone(),
                )
                .await
                {
                    Ok(spans) => {
                        diarization::assign_speakers_to_segments(&mut sys_segs, &spans, None);
                    }
                    Err(e) => {
                        if e.to_string().contains("CANCELLED") || cancel.load(Ordering::Relaxed) {
                            anyhow::bail!("CANCELLED");
                        }
                        eprintln!("Aviso na diarização (faixa Sistema): {e}");
                        emit_progress(
                            94,
                            "diarization_warn",
                            format!("Diarização ignorada nesta faixa: {e}"),
                        );
                    }
                }
            }
            for s in &mut sys_segs {
                if s.speaker.is_none() {
                    s.speaker = Some("Sistema".into());
                }
            }

            mic_segs.extend(sys_segs);
            mic_segs.sort_by(|a, b| a.start.partial_cmp(&b.start).unwrap_or(std::cmp::Ordering::Equal));
            mic_segs
        } else {
            let main_input = rec
                .audio_path
                .filter(|p| Path::new(p).exists())
                .unwrap_or(rec.file_path);
            let mut segs = run_asr_for_file(
                state,
                &model,
                &asr_opts,
                Path::new(&main_input),
                &job.language,
                cancel.clone(),
                make_cb(4.0, 88.0, "transcribing"),
            )
            .await?;

            if cancel.load(Ordering::Relaxed) {
                anyhow::bail!("CANCELLED");
            }

            if job.separate_speakers && diar_status.is_installed && !segs.is_empty() {
                emit_progress(90, "diarization", "Separando locutores (Sherpa-ONNX)...".into());
                let hw = state.current_hw();
                match diarization::run_diarization_with_control(
                    &state.paths,
                    &hw,
                    Path::new(&main_input),
                    &asr_opts.preprocess,
                    settings.diarization_threshold,
                    settings.diarization_num_speakers,
                    settings.asr_threads,
                    cancel.clone(),
                )
                .await
                {
                    Ok(spans) => {
                        diarization::assign_speakers_to_segments(&mut segs, &spans, None);
                    }
                    Err(e) => {
                        if e.to_string().contains("CANCELLED") || cancel.load(Ordering::Relaxed) {
                            anyhow::bail!("CANCELLED");
                        }
                        eprintln!("Aviso na diarização (faixa única): {e}");
                        emit_progress(
                            94,
                            "diarization_warn",
                            format!("Diarização não conseguiu separar locutores: {e}"),
                        );
                    }
                }
            }
            segs
        }
    };

    if job.chunk_id.is_none() {
        if let Ok(aliases) = state.db.list_speaker_aliases(&job.recording_id) {
            for s in &mut segments {
                if let Some(sp) = &s.speaker {
                    if let Some(al) = aliases.iter().find(|a| &a.raw_speaker == sp) {
                        s.speaker = Some(al.display_name.clone());
                    }
                }
            }
        }
    }

    let full_text = build_full_text_from_segments(&segments);
    let tr_record = TranscriptRecord {
        id: format!("tr-{}", &uuid::Uuid::new_v4().simple().to_string()[..10]),
        recording_id: job.recording_id.clone(),
        chunk_id: job.chunk_id.clone(),
        model_id: model.id,
        language: job.language,
        full_text,
        segments,
        created_at: chrono::Utc::now().timestamp_millis(),
    };
    state.db.save_transcript(&tr_record)?;

    if let Some(cid) = &job.chunk_id {
        if let Ok(Some(chunk)) = state
            .db
            .list_chunks(&job.recording_id)
            .map(|v| v.into_iter().find(|c| &c.id == cid))
        {
            write_sidecar_subtitle(Path::new(&chunk.file_path), &tr_record);
        }
    } else if let Ok(Some(rec)) = state.db.get_recording(&job.recording_id) {
        write_sidecar_subtitle(Path::new(&rec.file_path), &tr_record);
    }

    let _ = app.emit("whisper_engine_status", combined_engine_status(state));
    let _ = app.emit(
        "transcription_progress",
        serde_json::json!({
            "recordingId": job.recording_id,
            "chunkId": job.chunk_id,
            "status": "done",
            "percent": 100,
            "stage": "done",
            "message": "Transcrição concluída"
        }),
    );
    let _ = app.emit("recordings_changed", ());
    Ok(())
}

fn setup_tray(app: &AppHandle, state: &Arc<AppState>) -> anyhow::Result<()> {
    let open_i = MenuItem::with_id(app, "open_studio", "Abrir GravadorPP Studio", true, None::<&str>)?;
    let pill_i = MenuItem::with_id(app, "toggle_pill", "Mostrar / Ocultar Pílula", true, None::<&str>)?;
    let inv_i = MenuItem::with_id(app, "invisible", "Modo Invisível (só bandeja)", true, None::<&str>)?;
    let sep1 = PredefinedMenuItem::separator(app)?;
    let rec_i = MenuItem::with_id(app, "toggle_rec", "Iniciar / Parar Gravação (Ctrl+Shift+R)", true, None::<&str>)?;
    let pause_i = MenuItem::with_id(app, "toggle_pause", "Pausar / Retomar (Ctrl+Shift+P)", true, None::<&str>)?;
    let mrk_i = MenuItem::with_id(app, "add_marker", "Marcar Momento (Ctrl+Shift+M)", true, None::<&str>)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let quit_i = MenuItem::with_id(app, "quit", "Sair do GravadorPP", true, None::<&str>)?;

    let menu = Menu::with_items(
        app,
        &[&open_i, &pill_i, &inv_i, &sep1, &rec_i, &pause_i, &mrk_i, &sep2, &quit_i],
    )?;

    let icon = Image::from_bytes(include_bytes!("../icons/icon.png"))?;
    let st_menu = state.clone();
    let st_click = state.clone();

    TrayIconBuilder::with_id("main-tray")
        .icon(icon)
        .tooltip("GravadorPP — 100% Local")
        .menu(&menu)
        .on_menu_event(move |app, event| match event.id.as_ref() {
            "open_studio" => show_studio_impl(app, &st_menu),
            "toggle_pill" => toggle_pill_impl(app, &st_menu),
            "invisible" => enter_invisible_impl(app, &st_menu),
            "toggle_rec" => {
                let app_c = app.clone();
                let st_c = st_menu.clone();
                tauri::async_runtime::spawn(async move {
                    let is_active = matches!(
                        st_c.rec_meta.lock().state.as_str(),
                        "recording" | "paused"
                    );
                    if is_active {
                        let _ = stop_recording_impl(&app_c, &st_c).await;
                    } else {
                        let _ = start_recording_impl(&app_c, &st_c, None, None, None, None, None);
                    }
                });
            }
            "toggle_pause" => {
                pause_recording_impl(app, &st_menu);
            }
            "add_marker" => {
                add_marker_impl(app, &st_menu, None);
            }
            "quit" => {
                st_menu.asr.unload_all();
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(move |tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                toggle_pill_impl(tray.app_handle(), &st_click);
            } else if let TrayIconEvent::DoubleClick {
                button: MouseButton::Left,
                ..
            } = event
            {
                show_studio_impl(tray.app_handle(), &st_click);
            }
        })
        .build(app)?;

    Ok(())
}

fn setup_hotkeys(app: &AppHandle, state: &Arc<AppState>) {
    let s_rec = Shortcut::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::KeyR);
    let s_pause = Shortcut::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::KeyP);
    let s_mark = Shortcut::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::KeyM);
    let s_hide = Shortcut::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::KeyH);

    let st = state.clone();
    let _ = app.plugin(
        tauri_plugin_global_shortcut::Builder::new()
            .with_handler(move |app, shortcut, event| {
                if event.state() != ShortcutState::Pressed {
                    return;
                }
                if shortcut == &s_rec {
                    let app_c = app.clone();
                    let st_c = st.clone();
                    tauri::async_runtime::spawn(async move {
                        let is_active = matches!(
                            st_c.rec_meta.lock().state.as_str(),
                            "recording" | "paused"
                        );
                        if is_active {
                            let _ = stop_recording_impl(&app_c, &st_c).await;
                        } else {
                            let _ = start_recording_impl(&app_c, &st_c, None, None, None, None, None);
                        }
                    });
                } else if shortcut == &s_pause {
                    pause_recording_impl(app, &st);
                } else if shortcut == &s_mark {
                    add_marker_impl(app, &st, None);
                } else if shortcut == &s_hide {
                    toggle_invisible_impl(app, &st);
                }
            })
            .build(),
    );

    let gs = app.global_shortcut();
    let _ = gs.register(s_rec);
    let _ = gs.register(s_pause);
    let _ = gs.register(s_mark);
    let _ = gs.register(s_hide);
}

#[cfg(target_os = "windows")]
extern "system" {
    fn AttachConsole(dw_process_id: u32) -> i32;
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a.eq_ignore_ascii_case("--self-test")) {
        #[cfg(target_os = "windows")]
        unsafe {
            AttachConsole(u32::MAX);
        }
        match self_test::run_self_test() {
            Ok(_) => std::process::exit(0),
            Err(e) => {
                eprintln!("SELF-TEST FAILED: {e}");
                std::process::exit(1);
            }
        }
    }

    let start_invisible = args
        .iter()
        .any(|a| a.eq_ignore_ascii_case("--invisible") || a.eq_ignore_ascii_case("--tray"));
    let start_pill = args.iter().any(|a| a.eq_ignore_ascii_case("--pill"));

    let paths = AppPaths::new();
    paths.ensure_dirs().expect("Falha ao criar diretórios locais");
    let hw_cache_path = paths.data_root.join("hardware_cache.json");
    let (initial_hw, hw_from_cache) = hardware::load_cached_or_fast_hardware(&hw_cache_path);
    let hw_lock = Arc::new(RwLock::new(initial_hw.clone()));
    let devices_cache = Arc::new(RwLock::new(Vec::new()));
    let db = Arc::new(DatabaseService::new(paths.clone()).expect("Falha ao abrir SQLite"));
    let initial_settings = db.get_settings();
    let initial_root = initial_settings
        .recordings_root_dir
        .as_deref()
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| paths.recordings_dir.clone());
    let _ = std::fs::create_dir_all(&initial_root);
    let recordings_root = Arc::new(RwLock::new(initial_root));
    let asr = Arc::new(AsrManager::new(initial_hw.clone()));

    let media_port = tauri::async_runtime::block_on(media_server::start_media_server(
        paths.data_root.clone(),
        recordings_root.clone(),
    ))
    .expect("Falha ao iniciar servidor de mídia local");
    let media_base_url = format!("http://127.0.0.1:{media_port}");

    let (offline_tx, mut offline_rx) = mpsc::unbounded_channel::<OfflineJob>();
    let (realtime_tx, mut realtime_rx) = mpsc::channel::<RealtimeSpeechChunk>(4);

    let state = Arc::new(AppState {
        paths,
        recordings_root,
        hw: hw_lock,
        devices_cache,
        db,
        asr,
        audio: Mutex::new(AudioRecorder::new()),
        screen: Mutex::new(ScreenRecorder::new(initial_hw)),
        media_base_url,
        rec_meta: Mutex::new(ActiveRecordingMeta {
            state: "idle".into(),
            ..Default::default()
        }),
        offline_tx,
        realtime_tx,
        cancel_tokens: Mutex::new(HashMap::new()),
        pill_visible: Mutex::new(!start_invisible),
        studio_visible: Mutex::new(!start_invisible && !start_pill),
    });

    let state_setup = state.clone();
    let state_single = state.clone();

    tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_single_instance::init(move |app, args, _cwd| {
            if args.iter().any(|a| a.eq_ignore_ascii_case("--invisible")) {
                enter_invisible_impl(app, &state_single);
            } else if args.iter().any(|a| a.eq_ignore_ascii_case("--pill")) {
                show_pill_only(app, &state_single);
            } else {
                show_studio_impl(app, &state_single);
            }
        }))
        .manage(state.clone())
        .manage(updater::UpdaterState::default())
        .setup(move |app| {
            let handle = app.handle().clone();

            if start_invisible {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.hide();
                }
                if let Some(p) = app.get_webview_window("pill") {
                    let _ = p.hide();
                }
            } else if start_pill {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.hide();
                }
            }

            // Posiciona a pílula no topo-centro na primeira execução
            if let Some(p) = app.get_webview_window("pill") {
                if let Ok(Some(mon)) = p.primary_monitor() {
                    let mw = mon.size().width as i32;
                    let scale = mon.scale_factor();
                    let pill_px = (492.0 * scale) as i32;
                    let x = (mw - pill_px) / 2;
                    let y = (18.0 * scale) as i32;
                    let _ = p.set_position(tauri::Position::Physical(tauri::PhysicalPosition { x, y }));
                }
            }

            let _ = setup_tray(&handle, &state_setup);
            setup_hotkeys(&handle, &state_setup);

            // Inicialização pesada em background após a janela aparecer (cold-start instantâneo)
            let st_boot = state_setup.clone();
            let app_boot = handle.clone();
            let hw_cache_boot = hw_cache_path.clone();
            tauri::async_runtime::spawn(async move {
                let st_devs = st_boot.clone();
                let app_devs = app_boot.clone();
                let _ = tokio::task::spawn_blocking(move || {
                    let devices = AudioRecorder::list_devices();
                    *st_devs.devices_cache.write() = devices.clone();
                    let _ = app_devs.emit("devices_updated", &devices);

                    let root = current_recordings_root(&st_devs);
                    let hw_snap = st_devs.current_hw();
                    if st_devs
                        .db
                        .sync_storage_folder(
                            &hw_snap,
                            &root,
                            active_recording_id(&st_devs).as_deref(),
                        )
                        .is_ok()
                    {
                        let _ = app_devs.emit("recordings_changed", ());
                    }
                })
                .await;

                if !hw_from_cache {
                    tokio::time::sleep(Duration::from_millis(250)).await;
                } else {
                    tokio::time::sleep(Duration::from_millis(1500)).await;
                }
                let st_hw = st_boot.clone();
                let app_hw = app_boot.clone();
                let _ = tokio::task::spawn_blocking(move || {
                    let fresh_hw = hardware::detect_hardware();
                    hardware::save_hardware_cache(&hw_cache_boot, &fresh_hw);
                    *st_hw.hw.write() = fresh_hw.clone();
                    st_hw.screen.lock().update_hw(fresh_hw.clone());
                    let _ = app_hw.emit("hardware_updated", &fresh_hw);
                })
                .await;

                // Verifica atualizações silenciosamente após o boot (sem travar startup)
                tokio::time::sleep(Duration::from_millis(1200)).await;
                let upd_state = app_boot.state::<updater::UpdaterState>();
                if let Ok(info) = updater::check_for_update(&app_boot, &upd_state).await {
                    if info.available {
                        let _ = app_boot.emit("app_update_available", &info);
                    }
                }
            });

            // Worker offline
            let st_off = state_setup.clone();
            let app_off = handle.clone();
            tauri::async_runtime::spawn(async move {
                while let Some(job) = offline_rx.recv().await {
                    let key = job_key(&job.recording_id, job.chunk_id.as_deref());
                    let cancel = {
                        let mut map = st_off.cancel_tokens.lock();
                        map.entry(key.clone())
                            .or_insert_with(|| Arc::new(AtomicBool::new(false)))
                            .clone()
                    };

                    let res = process_offline_job(&app_off, &st_off, job.clone(), cancel.clone()).await;
                    st_off.cancel_tokens.lock().remove(&key);
                    let _ = app_off.emit("whisper_engine_status", combined_engine_status(&st_off));

                    if let Err(err) = res {
                        let msg = err.to_string();
                        if msg.contains("CANCELLED") || cancel.load(Ordering::Relaxed) {
                            if let Some(cid) = &job.chunk_id {
                                let has_old = st_off
                                    .db
                                    .list_chunks(&job.recording_id)
                                    .ok()
                                    .and_then(|v| v.into_iter().find(|c| &c.id == cid))
                                    .and_then(|c| c.transcript_text)
                                    .is_some();
                                let restore = if has_old { "done" } else { "none" };
                                let _ = st_off.db.update_chunk_transcript(cid, restore, None);
                            } else {
                                let has_old = st_off
                                    .db
                                    .get_transcript(&job.recording_id, None)
                                    .ok()
                                    .flatten()
                                    .is_some();
                                let restore = if has_old { "done" } else { "none" };
                                let _ = st_off.db.update_recording_transcript_status(
                                    &job.recording_id,
                                    restore,
                                    None,
                                );
                            }
                            let _ = app_off.emit(
                                "transcription_progress",
                                serde_json::json!({
                                    "recordingId": job.recording_id,
                                    "chunkId": job.chunk_id,
                                    "status": "cancelled",
                                    "percent": 0,
                                    "stage": "cancelled",
                                    "message": "Transcrição cancelada."
                                }),
                            );
                            let _ = app_off.emit("recordings_changed", ());
                        } else {
                            if let Some(cid) = &job.chunk_id {
                                let _ = st_off.db.update_chunk_transcript(cid, "error", Some(&msg));
                            } else {
                                let _ = st_off.db.update_recording_transcript_status(
                                    &job.recording_id,
                                    "error",
                                    Some(&job.model_id),
                                );
                            }
                            let _ = app_off.emit(
                                "transcription_progress",
                                serde_json::json!({
                                    "recordingId": job.recording_id,
                                    "chunkId": job.chunk_id,
                                    "status": "error",
                                    "percent": 0,
                                    "stage": "error",
                                    "message": msg
                                }),
                            );
                        }
                    }
                }
            });

            // Worker tempo real unificado (Nemotron 3.5 quente na RAM)
            let st_rt = state_setup.clone();
            let app_rt = handle.clone();
            tauri::async_runtime::spawn(async move {
                while let Some(chunk) = realtime_rx.recv().await {
                    let settings = st_rt.db.get_settings();
                    if let Some(m) = model_manager::resolve_realtime_model(
                        &st_rt.paths,
                        &settings.realtime_model_id,
                    ) {
                        let opts = AsrRunOptions::from_settings(&settings);
                        if let Ok(segs) = st_rt
                            .asr
                            .transcribe_realtime_pcm(
                                &st_rt.paths,
                                &m.id,
                                chunk.samples_16k,
                                &settings.transcription_language,
                                &opts,
                            )
                            .await
                        {
                            let joined = segs
                                .iter()
                                .map(|s| s.text.trim())
                                .filter(|t| !t.is_empty())
                                .collect::<Vec<_>>()
                                .join(" ");

                            if !joined.is_empty() {
                                let full_rt = {
                                    let mut meta = st_rt.rec_meta.lock();
                                    if meta.recording_id.as_deref() == Some(&chunk.recording_id) {
                                        meta.last_realtime_text = joined.clone();
                                        meta.last_realtime_speaker = chunk.speaker.clone().unwrap_or_default();
                                        meta.realtime_segments.push(TranscriptSegment {
                                            start: (chunk.offset_seconds * 100.0).round() / 100.0,
                                            end: ((chunk.offset_seconds + 4.0) * 100.0).round() / 100.0,
                                            text: joined.clone(),
                                            speaker: chunk.speaker.clone(),
                                        });
                                        build_full_text_from_segments(&meta.realtime_segments)
                                    } else {
                                        String::new()
                                    }
                                };

                                if !full_rt.is_empty() {
                                    let _ = app_rt.emit(
                                        "realtime_transcript",
                                        serde_json::json!({
                                            "recordingId": chunk.recording_id,
                                            "speaker": chunk.speaker,
                                            "text": joined,
                                            "fullText": full_rt
                                        }),
                                    );
                                    st_rt.broadcast_status(&app_rt);
                                }
                            }
                        }
                    }
                }
            });

            // Loop periódico de status (500ms)
            let st_tick = state_setup.clone();
            let app_tick = handle.clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    tokio::time::sleep(Duration::from_millis(500)).await;
                    st_tick.broadcast_status(&app_tick);
                }
            });

            // Pré-aquecimento automático opcional do modelo ASR escolhido (qualquer engine)
            let st_warm = state_setup.clone();
            let app_warm = handle.clone();
            tauri::async_runtime::spawn(async move {
                let settings = st_warm.db.get_settings();
                if !settings.auto_warmup_model {
                    return;
                }
                let m_opt = if settings.realtime_transcription_enabled {
                    model_manager::resolve_realtime_model(
                        &st_warm.paths,
                        &settings.realtime_model_id,
                    )
                } else {
                    model_manager::resolve_model(&st_warm.paths, &settings.robust_model_id, None)
                };
                if let Some(m) = m_opt {
                    let opts = AsrRunOptions::from_settings(&settings);
                    let _ = app_warm.emit(
                        "whisper_engine_status",
                        WhisperEngineStatus {
                            state: "loading".into(),
                            loaded_model_id: Some(m.id.clone()),
                            using_gpu: false,
                            message: format!("Carregando {}...", m.name),
                        },
                    );
                    let _ = st_warm
                        .asr
                        .load_model(
                            &st_warm.paths,
                            &m.id,
                            &settings.transcription_language,
                            &opts,
                        )
                        .await;
                    let _ = app_warm.emit("whisper_engine_status", combined_engine_status(&st_warm));
                }
            });

            Ok(())
        })
        .on_window_event(move |window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "main" {
                    // Mantém janela quente na RAM ao ocultar
                    api.prevent_close();
                    let _ = window.hide();
                    *state.studio_visible.lock() = false;
                    state.broadcast_status(window.app_handle());
                } else if window.label() == "pill" {
                    api.prevent_close();
                    let _ = window.hide();
                    *state.pill_visible.lock() = false;
                    state.broadcast_status(window.app_handle());
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_init_state,
            list_monitors,
            list_devices,
            start_recording,
            stop_recording,
            pause_recording,
            set_realtime_enabled,
            add_marker,
            add_marker_at,
            rename_marker,
            delete_marker,
            switch_to_pill,
            enter_invisible,
            open_studio,
            resize_pill,
            set_capture_toggles,
            unload_whisper,
            list_recordings,
            get_recording_details,
            update_recording,
            delete_recording,
            create_folder,
            delete_folder,
            list_folders,
            select_recordings_root_dir,
            reset_recordings_root_dir,
            get_waveform,
            cut_chunk,
            preview_auto_chunks,
            apply_auto_chunks,
            auto_chunk_silence,
            split_by_markers,
            delete_chunk,
            rename_chunk,
            trim_recording,
            cut_out_recording,
            trim_silence_edges,
            undo_last_edit,
            start_file_drag,
            export_media_file,
            copy_file_to_clipboard,
            list_models,
            download_model,
            delete_model,
            install_diarization,
            warmup_whisper,
            transcribe_recording,
            cancel_transcription,
            rename_speaker,
            export_transcript,
            update_settings,
            open_folder_in_explorer,
            get_diarization_status_cmd,
            check_app_update,
            install_app_update,
            open_releases_page
        ])
        .run(tauri::generate_context!())
        .expect("Erro ao executar GravadorPP");
}
