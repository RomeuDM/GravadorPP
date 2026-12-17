export interface HardwareProfile {
  cpuName: string;
  physicalCores: number;
  logicalProcessors: number;
  totalRamMb: number;
  gpus: string[];
  hasIntelGraphics: boolean;
  hasVulkan: boolean;
  ffmpegPath: string;
  hasFfmpeg: boolean;
  hasQsv: boolean;
  hasNvenc: boolean;
  hasAmf: boolean;
  hasDdagrab: boolean;
  hasEmbeddedWhisper: boolean;
  whisperBackend: string;
  recommendedVideoEncoder: string;
  recommendedScreenCapture: string;
  recommendedWhisperGpu: boolean;
  recommendedThreads: number;
}

export interface FolderItem {
  id: string;
  name: string;
  color: string;
  createdAt: number;
  recordingCount: number;
}

export interface RecordingItem {
  id: string;
  folderId: string;
  title: string;
  mode: 'mic' | 'system' | 'mixed' | 'screen';
  filePath: string;
  audioPath?: string | null;
  micTrackPath?: string | null;
  sysTrackPath?: string | null;
  relativeMediaUrl: string;
  relativeAudioUrl?: string | null;
  durationSeconds: number;
  sizeBytes: number;
  notes: string;
  tags: string[];
  transcriptStatus: 'none' | 'queued' | 'running' | 'done' | 'error';
  transcriptModel?: string | null;
  createdAt: number;
  chunkCount: number;
  markerCount: number;
  chunks: ChunkItem[];
}

export interface MarkerItem {
  id: string;
  recordingId: string;
  timeSeconds: number;
  label: string;
  createdAt: number;
}

export interface ChunkItem {
  id: string;
  recordingId: string;
  title: string;
  startSeconds: number;
  endSeconds: number;
  filePath: string;
  relativeMediaUrl: string;
  format: string;
  sizeBytes: number;
  transcriptStatus: string;
  transcriptText?: string | null;
  createdAt: number;
}

export interface TranscriptSegment {
  start: number;
  end: number;
  text: string;
  speaker?: string | null;
}

export interface TranscriptRecord {
  id: string;
  recordingId: string;
  chunkId?: string | null;
  modelId: string;
  language: string;
  fullText: string;
  segments: TranscriptSegment[];
  createdAt: number;
}

export interface SpeakerAlias {
  recordingId: string;
  rawSpeaker: string;
  displayName: string;
}

export interface ChunkPreview {
  startSeconds: number;
  endSeconds: number;
}

export interface TranscriptionProgress {
  recordingId: string;
  chunkId?: string | null;
  status: string;
  percent: number;
  stage?: string;
  message: string;
}

export interface MonitorInfo {
  index: number;
  name: string;
  width: number;
  height: number;
  x: number;
  y: number;
  scaleFactor: number;
  isPrimary: boolean;
}

export interface WhisperModelInfo {
  id: string;
  name: string;
  fileName: string;
  expectedSizeMb: number;
  estimatedRam: string;
  role: string;
  engine: string;
  family: string;
  badge: string;
  supportsRealtime: boolean;
  supportsOffline: boolean;
  supportsKeepWarm: boolean;
  languages: string;
  description: string;
  isDownloaded: boolean;
  actualSizeBytes: number;
}

export interface DiarizationStatus {
  isInstalled: boolean;
  binaryPath: string;
  segModelPath: string;
  embModelPath: string;
  expectedSizeMb: number;
}

export interface AudioDeviceItem {
  id: string;
  name: string;
  isDefault: boolean;
  flow: 'capture' | 'render';
}

export interface AppSettings {
  defaultMode: 'mic' | 'system' | 'mixed' | 'screen';
  captureMic: boolean;
  captureSystem: boolean;
  captureScreen: boolean;
  autoWarmupModel: boolean;
  micDeviceId?: string | null;
  loopbackDeviceId?: string | null;
  micGain: number;
  systemGain: number;
  autoNormalizeAsrAudio: boolean;
  selectedMonitorIndex: number;
  realtimeTranscriptionEnabled: boolean;
  separateSpeakersDefault: boolean;
  realtimeModelId: string;
  robustModelId: string;
  transcriptionLanguage: string;
  preferredVideoEncoder: string;
  preferredScreenCapture: string;
  whisperUseGpu: boolean;
  screenFps: number;
  pillX: number;
  pillY: number;
  defaultFolderId: string;
  recordingsRootDir?: string | null;
  asrTargetRms: number;
  asrMaxGain: number;
  asrHighpassHz: number;
  asrDecodingMethod: 'greedy_search' | 'modified_beam_search' | string;
  asrBeamSize: number;
  asrSpeechWindowMaxSec: number;
  asrThreads: number;
  asrHotwords: string;
  asrHotwordsScore: number;
  cohereUsePunct: boolean;
  cohereUseItn: boolean;
  diarizationThreshold: number;
  diarizationNumSpeakers: number;
}

export interface RecordingStatus {
  state: 'idle' | 'recording' | 'paused' | 'finalizing';
  mode: string;
  captureMic: boolean;
  captureSystem: boolean;
  captureScreen: boolean;
  activeRecordingId?: string | null;
  elapsedSeconds: number;
  realtimeTranscriptionActive: boolean;
  isPillVisible: boolean;
  isStudioVisible: boolean;
  isInvisibleMode: boolean;
  workingSetMb: number;
  lastRealtimeText: string;
  lastRealtimeSpeaker: string;
  markerCount: number;
  mediaBaseUrl: string;
}

export interface WhisperEngineStatus {
  state: 'stopped' | 'loading' | 'ready' | 'error';
  loadedModelId?: string | null;
  usingGpu: boolean;
  message: string;
}

export interface InitState {
  status: RecordingStatus;
  whisperEngine: WhisperEngineStatus;
  hardware: HardwareProfile;
  settings: AppSettings;
  devices: AudioDeviceItem[];
  monitors: MonitorInfo[];
  folders: FolderItem[];
  models: WhisperModelInfo[];
  diarization: DiarizationStatus;
  recordings: RecordingItem[];
}

export interface AppUpdateInfo {
  available: boolean;
  currentVersion: string;
  latestVersion?: string | null;
  notes?: string | null;
  isPortable: boolean;
  downloadPageUrl: string;
}

export interface AppUpdateProgress {
  stage: 'downloading' | 'installing';
  downloaded?: number;
  total?: number;
  percent: number;
}
