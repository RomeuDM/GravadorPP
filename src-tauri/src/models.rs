use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HardwareProfile {
    pub cpu_name: String,
    pub physical_cores: usize,
    pub logical_processors: usize,
    pub total_ram_mb: u64,
    pub gpus: Vec<String>,
    pub has_intel_graphics: bool,
    pub has_vulkan: bool,
    pub ffmpeg_path: String,
    pub has_ffmpeg: bool,
    pub has_qsv: bool,
    pub has_nvenc: bool,
    pub has_amf: bool,
    pub has_ddagrab: bool,
    pub has_embedded_whisper: bool,
    pub whisper_backend: String,
    pub recommended_video_encoder: String,
    pub recommended_screen_capture: String,
    pub recommended_whisper_gpu: bool,
    pub recommended_threads: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderItem {
    pub id: String,
    pub name: String,
    pub color: String,
    pub created_at: i64,
    pub recording_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordingItem {
    pub id: String,
    pub folder_id: String,
    pub title: String,
    pub mode: String, // mic | system | mixed | screen
    pub file_path: String,
    pub audio_path: Option<String>,
    pub mic_track_path: Option<String>,
    pub sys_track_path: Option<String>,
    pub relative_media_url: String,
    pub relative_audio_url: Option<String>,
    pub duration_seconds: f64,
    pub size_bytes: u64,
    pub notes: String,
    pub tags: Vec<String>,
    pub transcript_status: String, // none | queued | running | done | error
    pub transcript_model: Option<String>,
    pub created_at: i64,
    pub chunk_count: i64,
    pub marker_count: i64,
    #[serde(default)]
    pub chunks: Vec<ChunkItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MarkerItem {
    pub id: String,
    pub recording_id: String,
    pub time_seconds: f64,
    pub label: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChunkItem {
    pub id: String,
    pub recording_id: String,
    pub title: String,
    pub start_seconds: f64,
    pub end_seconds: f64,
    pub file_path: String,
    pub relative_media_url: String,
    pub format: String,
    pub size_bytes: u64,
    pub transcript_status: String,
    pub transcript_text: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranscriptSegment {
    pub start: f64,
    pub end: f64,
    pub text: String,
    #[serde(default)]
    pub speaker: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranscriptRecord {
    pub id: String,
    pub recording_id: String,
    pub chunk_id: Option<String>,
    pub model_id: String,
    pub language: String,
    pub full_text: String,
    pub segments: Vec<TranscriptSegment>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpeakerAlias {
    pub recording_id: String,
    pub raw_speaker: String,
    pub display_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WhisperModelInfo {
    pub id: String,
    pub name: String,
    pub file_name: String,
    pub download_url: String,
    pub expected_size_mb: u64,
    pub estimated_ram: String,
    pub role: String,
    pub description: String,
    pub is_downloaded: bool,
    pub actual_size_bytes: u64,
    pub local_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiarizationStatus {
    pub is_installed: bool,
    pub binary_path: String,
    pub seg_model_path: String,
    pub emb_model_path: String,
    pub expected_size_mb: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioDeviceItem {
    pub id: String,
    pub name: String,
    pub is_default: bool,
    pub flow: String, // capture | render
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub default_mode: String,
    #[serde(default = "default_true")]
    pub capture_mic: bool,
    #[serde(default = "default_true")]
    pub capture_system: bool,
    #[serde(default)]
    pub capture_screen: bool,
    #[serde(default)]
    pub auto_warmup_model: bool,
    pub mic_device_id: Option<String>,
    pub loopback_device_id: Option<String>,
    pub mic_gain: f32,
    pub system_gain: f32,
    pub realtime_transcription_enabled: bool,
    pub separate_speakers_default: bool,
    pub realtime_model_id: String,
    pub robust_model_id: String,
    pub transcription_language: String,
    pub preferred_video_encoder: String,
    pub preferred_screen_capture: String,
    pub whisper_use_gpu: bool,
    pub screen_fps: u32,
    pub pill_x: i32,
    pub pill_y: i32,
    pub default_folder_id: String,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            default_mode: "mixed".into(),
            capture_mic: true,
            capture_system: true,
            capture_screen: false,
            auto_warmup_model: false,
            mic_device_id: None,
            loopback_device_id: None,
            mic_gain: 1.0,
            system_gain: 1.0,
            realtime_transcription_enabled: false,
            separate_speakers_default: true,
            realtime_model_id: "base-q5_1".into(),
            robust_model_id: "large-v3-turbo-q5_0".into(),
            transcription_language: "pt".into(),
            preferred_video_encoder: "auto".into(),
            preferred_screen_capture: "auto".into(),
            whisper_use_gpu: true,
            screen_fps: 24,
            pill_x: -1,
            pill_y: 20,
            default_folder_id: "folder-geral".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordingStatus {
    pub state: String, // idle | recording | paused | finalizing
    pub mode: String,
    pub capture_mic: bool,
    pub capture_system: bool,
    pub capture_screen: bool,
    pub active_recording_id: Option<String>,
    pub elapsed_seconds: f64,
    pub realtime_transcription_active: bool,
    pub is_pill_visible: bool,
    pub is_studio_visible: bool,
    pub is_invisible_mode: bool,
    pub working_set_mb: u64,
    pub last_realtime_text: String,
    pub last_realtime_speaker: String,
    pub marker_count: usize,
    pub media_base_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WhisperEngineStatus {
    pub state: String, // stopped | loading | ready | error
    pub loaded_model_id: Option<String>,
    pub using_gpu: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordingDetailsResponse {
    pub recording: RecordingItem,
    pub markers: Vec<MarkerItem>,
    pub chunks: Vec<ChunkItem>,
    pub transcript: Option<TranscriptRecord>,
    pub speaker_aliases: Vec<SpeakerAlias>,
    pub can_undo: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InitStateResponse {
    pub status: RecordingStatus,
    pub whisper_engine: WhisperEngineStatus,
    pub hardware: HardwareProfile,
    pub settings: AppSettings,
    pub devices: Vec<AudioDeviceItem>,
    pub folders: Vec<FolderItem>,
    pub models: Vec<WhisperModelInfo>,
    pub diarization: DiarizationStatus,
    pub recordings: Vec<RecordingItem>,
}
