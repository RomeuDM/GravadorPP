import React, { Suspense, useEffect, useMemo, useRef, useState } from 'react';
import {
  ChevronRight,
  Copy,
  Download,
  ExternalLink,
  Folder,
  FolderOpen,
  FolderPlus,
  GripVertical,
  Layers,
  Mic,
  Monitor,
  RefreshCw,
  Scissors,
  Search,
  Tag,
  Trash2,
  Undo2,
  Volume2,
  X,
} from 'lucide-react';
import {
  AppSettings,
  AppUpdateInfo,
  AppUpdateProgress,
  AudioDeviceItem,
  ChunkItem,
  ChunkPreview,
  DiarizationStatus,
  FolderItem,
  HardwareProfile,
  InitState,
  MarkerItem,
  RecordingItem,
  RecordingStatus,
  TranscriptRecord,
  TranscriptionProgress,
  WhisperEngineStatus,
  WhisperModelInfo,
} from './types';
import { bridge, formatBytes, formatDuration } from './bridge';
import { RecorderBar } from './components/RecorderBar';
import { WaveformEditor } from './components/WaveformEditor';
import { TranscriptPanel } from './components/TranscriptPanel';
import { ChunksPanel } from './components/ChunksPanel';
import { BottomDock } from './components/BottomDock';

const SettingsModal = React.lazy(() =>
  import('./components/SettingsModal').then((m) => ({ default: m.SettingsModal }))
);

const SPEEDS = [1, 1.25, 1.5, 2] as const;
const WIDE_BREAKPOINT = 1040;
const FOLDER_COLORS = [
  '#6366f1',
  '#10b981',
  '#f59e0b',
  '#f43f5e',
  '#06b6d4',
  '#a855f7',
  '#ec4899',
  '#3b82f6',
] as const;

export default function App() {
  const [init, setInit] = useState<InitState | null>(null);
  const [status, setStatus] = useState<RecordingStatus | null>(null);
  const [whisperEngine, setWhisperEngine] = useState<WhisperEngineStatus | null>(null);
  const [audioLevel, setAudioLevel] = useState(0);

  const [sidebarOpen, setSidebarOpen] = useState<boolean>(() =>
    typeof window !== 'undefined' ? window.innerWidth >= WIDE_BREAKPOINT : true
  );
  const [transcriptOpen, setTranscriptOpen] = useState<boolean>(() =>
    typeof window !== 'undefined' ? window.innerWidth >= WIDE_BREAKPOINT : true
  );
  const wasWideRef = useRef<boolean>(
    typeof window !== 'undefined' ? window.innerWidth >= WIDE_BREAKPOINT : true
  );

  const [activeFolderId, setActiveFolderId] = useState<string>('all');
  const [dragOverFolderId, setDragOverFolderId] = useState<string | null>(null);
  const [dragState, setDragState] = useState<{
    recId: string;
    title: string;
    filePath: string;
    sourceFolderId: string;
    pointerId: number;
    captureEl: HTMLElement;
    startX: number;
    startY: number;
    x: number;
    y: number;
    active: boolean;
  } | null>(null);
  const promotedExternalRef = useRef(false);

  const [contextMenu, setContextMenu] = useState<{
    rec: RecordingItem;
    x: number;
    y: number;
  } | null>(null);

  const [searchQuery, setSearchQuery] = useState('');
  const [recordings, setRecordings] = useState<RecordingItem[]>([]);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [selectionRequest, setSelectionRequest] = useState<{
    recordingId: string;
    start: number;
    end: number;
    key: number;
  } | null>(null);

  const selectedIdRef = useRef<string | null>(null);
  const activeFolderIdRef = useRef<string>('all');
  const searchQueryRef = useRef<string>('');
  const justDraggedRef = useRef<boolean>(false);
  const refreshSeqRef = useRef<number>(0);
  const detailsSeqRef = useRef<number>(0);

  selectedIdRef.current = selectedId;
  activeFolderIdRef.current = activeFolderId;
  searchQueryRef.current = searchQuery;

  const [details, setDetails] = useState<{
    recording: RecordingItem;
    markers: MarkerItem[];
    chunks: ChunkItem[];
    transcript: TranscriptRecord | null;
    canUndo: boolean;
  } | null>(null);

  const [chunksDrawerOpen, setChunksDrawerOpen] = useState(false);
  const [showMetaFields, setShowMetaFields] = useState(false);
  const [previewIntervals, setPreviewIntervals] = useState<ChunkPreview[]>([]);
  const [previewSensitivity, setPreviewSensitivity] = useState<
    'conservative' | 'balanced' | 'sensitive'
  >('balanced');

  const [editTitle, setEditTitle] = useState('');
  const [editNotes, setEditNotes] = useState('');
  const [editTags, setEditTags] = useState('');
  const [editFolderId, setEditFolderId] = useState('');
  const [seekSec, setSeekSec] = useState<number | null>(null);

  // Estado sincronizado entre WaveformEditor, TranscriptPanel e BottomDock
  const [playbackState, setPlaybackState] = useState<{
    currentTime: number;
    duration: number;
    isPlaying: boolean;
  }>({ currentTime: 0, duration: 0, isPlaying: false });
  const [speedIdx, setSpeedIdx] = useState(0);
  const [playbackBoost, setPlaybackBoost] = useState<number>(() => {
    try {
      const saved = Number(localStorage.getItem('gpp_playback_boost'));
      return Number.isFinite(saved) && saved >= 1 && saved <= 4 ? saved : 1.0;
    } catch {
      return 1.0;
    }
  });
  const [transportAction, setTransportAction] = useState<{
    type: 'togglePlay' | 'restart' | 'addMarker';
    key: number;
  } | null>(null);

  const [realtimeLiveText, setRealtimeLiveText] = useState('');
  const [transcriptionProgress, setTranscriptionProgress] = useState<
    Record<string, TranscriptionProgress>
  >({});
  const [downloadProgress, setDownloadProgress] = useState<
    Record<string, { percent: number; error?: string }>
  >({});
  const [diarizationProgress, setDiarizationProgress] = useState<{
    percent: number;
    message?: string;
    error?: string;
    done?: boolean;
  }>();

  const [newFolderName, setNewFolderName] = useState('');
  const [newFolderColor, setNewFolderColor] = useState<string>(FOLDER_COLORS[0]);
  const [showNewFolder, setShowNewFolder] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [modelActionPending, setModelActionPending] = useState(false);
  const [errorBanner, setErrorBanner] = useState<string | null>(null);
  const [toast, setToast] = useState<{ msg: string; undoRecId?: string } | null>(null);
  const [updateInfo, setUpdateInfo] = useState<AppUpdateInfo | null>(null);
  const [updateDismissed, setUpdateDismissed] = useState(false);
  const [updateProgress, setUpdateProgress] = useState<AppUpdateProgress | null>(null);
  const [updateBusy, setUpdateBusy] = useState(false);

  function showToast(msg: string, undoRecId?: string) {
    setToast({ msg, undoRecId });
    setTimeout(() => {
      setToast((curr) => (curr?.msg === msg ? null : curr));
    }, 4500);
  }

  useEffect(() => {
    try {
      localStorage.setItem('gpp_playback_boost', String(playbackBoost));
    } catch {
      // ignora
    }
  }, [playbackBoost]);

  // Responsivo automático: retrai painéis em janela pequena (<1040px), abre em janela larga
  useEffect(() => {
    const onResize = () => {
      const isWide = window.innerWidth >= WIDE_BREAKPOINT;
      if (isWide !== wasWideRef.current) {
        wasWideRef.current = isWide;
        setSidebarOpen(isWide);
        setTranscriptOpen(isWide);
      }
    };
    window.addEventListener('resize', onResize);
    return () => window.removeEventListener('resize', onResize);
  }, []);

  // Atalho Espaço para Play/Pause fora de campos de texto
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.code !== 'Space') return;
      const tag = (e.target as HTMLElement)?.tagName;
      if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT' || tag === 'BUTTON') return;
      if (status?.state !== 'idle' || !selectedIdRef.current) return;
      e.preventDefault();
      setTransportAction({ type: 'togglePlay', key: Date.now() });
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [status?.state]);

  useEffect(() => {
    bridge
      .call<InitState>('get_init_state')
      .then((data) => {
        setInit(data);
        setStatus(data.status);
        setWhisperEngine(data.whisperEngine);
        setRecordings(data.recordings);
        if (data.recordings.length > 0 && !selectedIdRef.current) {
          selectedIdRef.current = data.recordings[0].id;
          setSelectedId(data.recordings[0].id);
        }
      })
      .catch((err) => setErrorBanner(String(err)));

    const unsubs = [
      bridge.on('status_update', (st: RecordingStatus) => {
        setStatus(st);
        if (st.state === 'idle') setRealtimeLiveText('');
      }),
      bridge.on('settings_updated', (s: AppSettings) => {
        setInit((prev) => (prev ? { ...prev, settings: s } : prev));
      }),
      bridge.on('devices_updated', (devices: AudioDeviceItem[]) => {
        setInit((prev) => (prev ? { ...prev, devices } : prev));
      }),
      bridge.on('hardware_updated', (hardware: HardwareProfile) => {
        setInit((prev) => (prev ? { ...prev, hardware } : prev));
      }),
      bridge.on('whisper_engine_status', (ws: WhisperEngineStatus) => {
        setWhisperEngine(ws);
      }),
      bridge.on('audio_level', (d: { level: number }) => setAudioLevel(d.level)),
      bridge.on('realtime_transcript', (d: { fullText: string }) => {
        setRealtimeLiveText(d.fullText);
      }),
      bridge.on('recordings_changed', () => {
        refreshList();
      }),
      bridge.on('transcription_progress', (d: TranscriptionProgress) => {
        const key = d.chunkId ? `chunk:${d.chunkId}` : `rec:${d.recordingId}`;
        setTranscriptionProgress((prev) => ({
          ...prev,
          [key]: {
            recordingId: d.recordingId,
            chunkId: d.chunkId,
            status: d.status,
            percent: d.percent ?? 0,
            stage: d.stage,
            message: d.message,
          },
        }));
        if (d.status === 'done' || d.status === 'cancelled' || d.status === 'error') {
          refreshList();
        }
      }),
      bridge.on(
        'download_progress',
        (d: {
          modelId: string;
          percent: number;
          error?: string;
          done?: boolean;
          models?: WhisperModelInfo[];
        }) => {
          setDownloadProgress((prev) => ({
            ...prev,
            [d.modelId]: { percent: d.percent, error: d.error },
          }));
          if (d.models) {
            setInit((prev) => (prev ? { ...prev, models: d.models! } : prev));
          }
        }
      ),
      bridge.on(
        'diarization_progress',
        (d: {
          percent: number;
          message?: string;
          error?: string;
          done?: boolean;
          diarization?: DiarizationStatus;
        }) => {
          setDiarizationProgress(d);
          if (d.diarization) {
            setInit((prev) => (prev ? { ...prev, diarization: d.diarization! } : prev));
          }
        }
      ),
      bridge.on('app_update_available', (info: AppUpdateInfo) => {
        if (info?.available) {
          setUpdateInfo(info);
          setUpdateDismissed(false);
        }
      }),
      bridge.on('app_update_progress', (prog: AppUpdateProgress) => {
        setUpdateProgress(prog);
      }),
    ];

    return () => unsubs.forEach((u) => u());
  }, []);

  useEffect(() => {
    if (!init) return;
    refreshList();
  }, [activeFolderId]);

  useEffect(() => {
    if (!init) return;
    const t = setTimeout(() => {
      refreshList();
    }, 150);
    return () => clearTimeout(t);
  }, [searchQuery]);

  useEffect(() => {
    const onFocus = () => {
      refreshList();
    };
    const closeCtx = () => setContextMenu(null);
    window.addEventListener('focus', onFocus);
    window.addEventListener('click', closeCtx);
    return () => {
      window.removeEventListener('focus', onFocus);
      window.removeEventListener('click', closeCtx);
    };
  }, []);

  useEffect(() => {
    setPreviewIntervals([]);
    setChunksDrawerOpen(false);
    setShowMetaFields(false);
    if (!selectedId) {
      setDetails(null);
      return;
    }
    loadDetails(selectedId);
  }, [selectedId]);

  // Drag Unificado em 2 Fases (Pastas internas dentro da janela -> start_file_drag ao sair)
  useEffect(() => {
    if (!dragState) return;
    promotedExternalRef.current = false;

    const promoteToExternalDrag = () => {
      if (promotedExternalRef.current) return;
      promotedExternalRef.current = true;
      document.body.style.userSelect = '';
      try {
        if (dragState.captureEl.hasPointerCapture?.(dragState.pointerId)) {
          dragState.captureEl.releasePointerCapture(dragState.pointerId);
        }
      } catch {
        // ignora
      }
      const path = dragState.filePath;
      setDragState(null);
      setDragOverFolderId(null);
      bridge.call('start_file_drag', { path }).catch(() => {});
    };

    const handleMove = (e: PointerEvent) => {
      if (promotedExternalRef.current) return;
      const dist = Math.hypot(e.clientX - dragState.startX, e.clientY - dragState.startY);
      const isActive = dragState.active || dist >= 6;

      if (isActive && !dragState.active) {
        document.body.style.userSelect = 'none';
        try {
          dragState.captureEl.setPointerCapture(dragState.pointerId);
        } catch {
          // fallback sem capture
        }
      }

      if (isActive) {
        const outsideWindow =
          e.clientX <= 2 ||
          e.clientX >= window.innerWidth - 2 ||
          e.clientY <= 2 ||
          e.clientY >= window.innerHeight - 2;
        if (outsideWindow && (e.buttons & 1) === 1) {
          promoteToExternalDrag();
          return;
        }
      }

      const els = document.elementsFromPoint(e.clientX, e.clientY);
      let hitFolderId: string | null = null;
      for (const el of els) {
        const dropEl = (el as HTMLElement).closest?.('[data-folder-drop-id]') as HTMLElement | null;
        if (dropEl) {
          hitFolderId = dropEl.getAttribute('data-folder-drop-id');
          break;
        }
      }
      setDragOverFolderId(isActive ? hitFolderId : null);
      setDragState((prev) =>
        prev ? { ...prev, x: e.clientX, y: e.clientY, active: isActive } : null
      );
    };

    const handleUp = (e: PointerEvent) => {
      if (promotedExternalRef.current) return;
      document.body.style.userSelect = '';
      try {
        if (dragState.captureEl.hasPointerCapture?.(dragState.pointerId)) {
          dragState.captureEl.releasePointerCapture(dragState.pointerId);
        }
      } catch {
        // ignora
      }

      const els = document.elementsFromPoint(e.clientX, e.clientY);
      let targetFolderId: string | null = null;
      for (const el of els) {
        const dropEl = (el as HTMLElement).closest?.('[data-folder-drop-id]') as HTMLElement | null;
        if (dropEl) {
          targetFolderId = dropEl.getAttribute('data-folder-drop-id');
          break;
        }
      }

      if (dragState.active) {
        justDraggedRef.current = true;
        setTimeout(() => {
          justDraggedRef.current = false;
        }, 60);

        if (targetFolderId && targetFolderId !== dragState.sourceFolderId) {
          handleMoveToFolder(dragState.recId, targetFolderId);
        }
      }
      setDragState(null);
      setDragOverFolderId(null);
    };

    const handleBlur = () => {
      if (dragState.active) {
        promoteToExternalDrag();
      }
    };

    window.addEventListener('pointermove', handleMove);
    window.addEventListener('pointerup', handleUp);
    window.addEventListener('blur', handleBlur);
    return () => {
      document.body.style.userSelect = '';
      window.removeEventListener('pointermove', handleMove);
      window.removeEventListener('pointerup', handleUp);
      window.removeEventListener('blur', handleBlur);
    };
  }, [dragState]);

  async function refreshList(preferredSelectedId?: string) {
    const seq = ++refreshSeqRef.current;
    const query = searchQueryRef.current;
    const folderId = activeFolderIdRef.current;
    const targetId = preferredSelectedId ?? selectedIdRef.current;

    const [list, folders] = await Promise.all([
      bridge.call<RecordingItem[]>('list_recordings', {
        query,
        folderId,
      }),
      bridge.call<FolderItem[]>('list_folders').catch(() => null),
    ]);
    if (seq !== refreshSeqRef.current) return;

    setRecordings(list);
    if (folders) {
      setInit((prev) => (prev ? { ...prev, folders } : prev));
    }

    if (targetId && list.some((r) => r.id === targetId)) {
      if (selectedIdRef.current !== targetId) {
        selectedIdRef.current = targetId;
        setSelectedId(targetId);
      } else {
        loadDetails(targetId);
      }
    } else if (list.length > 0) {
      selectedIdRef.current = list[0].id;
      setSelectedId(list[0].id);
    } else {
      selectedIdRef.current = null;
      setSelectedId(null);
      setDetails(null);
    }
  }

  async function loadDetails(recordingId: string) {
    const seq = ++detailsSeqRef.current;
    try {
      const res = await bridge.call<typeof details>('get_recording_details', { recordingId });
      if (seq !== detailsSeqRef.current) return;
      if (res) {
        setDetails(res);
        setEditTitle(res.recording.title);
        setEditNotes(res.recording.notes);
        setEditTags(res.recording.tags.join(', '));
        setEditFolderId(res.recording.folderId);
      }
    } catch {
      if (seq === detailsSeqRef.current) {
        setDetails(null);
      }
    }
  }

  async function handleToggleSource(source: 'mic' | 'system' | 'screen') {
    if (!status) return;
    const nextMic = source === 'mic' ? !status.captureMic : status.captureMic;
    const nextSys = source === 'system' ? !status.captureSystem : status.captureSystem;
    const nextScr = source === 'screen' ? !status.captureScreen : status.captureScreen;
    if (!nextMic && !nextSys && !nextScr) {
      showToast('Mantenha pelo menos uma fonte ativada.');
      return;
    }
    await bridge.call('set_capture_toggles', {
      captureMic: nextMic,
      captureSystem: nextSys,
      captureScreen: nextScr,
    });
  }

  async function handleStartRecording() {
    try {
      setErrorBanner(null);
      const folder = activeFolderId === 'all' ? 'folder-geral' : activeFolderId;
      await bridge.call('start_recording', { folderId: folder });
    } catch (err: any) {
      setErrorBanner(String(err));
    }
  }

  async function handleStopRecording() {
    const rec = await bridge.call<RecordingItem | null>('stop_recording');
    if (rec) {
      selectedIdRef.current = rec.id;
      setSelectedId(rec.id);
      await refreshList(rec.id);
    } else {
      await refreshList();
    }
  }

  async function handleSaveMetadata() {
    if (!details) return;
    await bridge.call('update_recording', {
      recordingId: details.recording.id,
      title: editTitle,
      folderId: editFolderId,
      notes: editNotes,
      tags: editTags
        .split(',')
        .map((t) => t.trim())
        .filter(Boolean),
    });
    await refreshList(details.recording.id);
  }

  async function handleMoveToFolder(recordingId: string, folderId: string) {
    await bridge.call('update_recording', { recordingId, folderId });
    const folderName = init?.folders.find((f) => f.id === folderId)?.name || 'pasta';
    showToast(`Movido para "${folderName}"`);
    await refreshList(recordingId);
  }

  async function handleDeleteRecording(id: string) {
    if (selectedIdRef.current === id) {
      selectedIdRef.current = null;
      setSelectedId(null);
      setDetails(null);
    }
    await bridge.call('delete_recording', { recordingId: id });
    await refreshList();
  }

  function handleStartCardDrag(e: React.PointerEvent<HTMLDivElement>, rec: RecordingItem) {
    if (e.button !== 0) return;
    if ((e.target as HTMLElement).closest('button, input, select, a')) return;
    setDragState({
      recId: rec.id,
      title: rec.title,
      filePath: rec.filePath,
      sourceFolderId: rec.folderId,
      pointerId: e.pointerId,
      captureEl: e.currentTarget,
      startX: e.clientX,
      startY: e.clientY,
      x: e.clientX,
      y: e.clientY,
      active: false,
    });
  }

  async function handleCreateFolder() {
    if (!newFolderName.trim()) return;
    const f = await bridge.call<FolderItem>('create_folder', {
      name: newFolderName.trim(),
      color: newFolderColor,
    });
    setNewFolderName('');
    setShowNewFolder(false);
    setInit((prev) =>
      prev
        ? {
            ...prev,
            folders: prev.folders.some((x) => x.id === f.id)
              ? prev.folders
              : [...prev.folders, f],
          }
        : prev
    );
  }

  async function handleDeleteFolder(folderId: string) {
    const next = await bridge.call<InitState['folders']>('delete_folder', { folderId });
    if (activeFolderIdRef.current === folderId) {
      activeFolderIdRef.current = 'all';
      setActiveFolderId('all');
    }
    setInit((prev) => (prev ? { ...prev, folders: next } : prev));
    await refreshList();
  }

  async function handleSelectRootDir() {
    const res = await bridge.call<InitState | null>('select_recordings_root_dir');
    if (res) {
      setInit(res);
      setRecordings(res.recordings);
      activeFolderIdRef.current = 'all';
      setActiveFolderId('all');
      const nextSel = res.recordings[0]?.id ?? null;
      selectedIdRef.current = nextSel;
      setSelectedId(nextSel);
      if (nextSel) {
        loadDetails(nextSel);
      } else {
        setDetails(null);
      }
      showToast('Pasta raiz sincronizada com suas subpastas!');
    }
  }

  async function handleResetRootDir() {
    const res = await bridge.call<InitState>('reset_recordings_root_dir');
    setInit(res);
    setRecordings(res.recordings);
    activeFolderIdRef.current = 'all';
    setActiveFolderId('all');
    const nextSel = res.recordings[0]?.id ?? null;
    selectedIdRef.current = nextSel;
    setSelectedId(nextSel);
    if (nextSel) {
      loadDetails(nextSel);
    } else {
      setDetails(null);
    }
    showToast('Pasta padrão restaurada.');
  }

  async function handleSaveSettings(updated: AppSettings) {
    const saved = await bridge.call<AppSettings>('update_settings', { settings: updated });
    setInit((prev) => (prev ? { ...prev, settings: saved } : prev));
  }

  async function handleExportRecording(rec: RecordingItem) {
    const savedPath = await bridge.call<string | null>('export_media_file', {
      sourcePath: rec.filePath,
      suggestedName: rec.title,
    });
    if (savedPath) showToast(`Salvo em: ${savedPath}`);
  }

  async function handleCopyRecordingFile(rec: RecordingItem) {
    await bridge.call('copy_file_to_clipboard', { path: rec.filePath });
    showToast('Arquivo copiado! Cole com Ctrl+V em qualquer pasta ou app.');
  }

  async function handlePreviewAutoChunks(
    sens: 'conservative' | 'balanced' | 'sensitive' = previewSensitivity
  ) {
    if (!details) return;
    setPreviewSensitivity(sens);
    const minSilenceSeconds = sens === 'conservative' ? 3.5 : sens === 'sensitive' ? 1.5 : 2.5;
    const minChunkSeconds = sens === 'conservative' ? 10.0 : sens === 'sensitive' ? 5.0 : 8.0;
    try {
      const ivs = await bridge.call<ChunkPreview[]>('preview_auto_chunks', {
        recordingId: details.recording.id,
        minSilenceSeconds,
        minChunkSeconds,
      });
      setPreviewIntervals(ivs);
      if (ivs.length === 0) {
        showToast('Nenhum trecho separado detectado neste áudio.');
      }
    } catch (err: any) {
      setErrorBanner(String(err));
    }
  }

  async function handleConfirmPreview() {
    if (!details || previewIntervals.length === 0) return;
    const rid = details.recording.id;
    await bridge.call('apply_auto_chunks', {
      recordingId: rid,
      intervals: previewIntervals,
    });
    const createdLen = previewIntervals.length;
    setPreviewIntervals([]);
    setChunksDrawerOpen(true);
    await refreshList(rid);
    showToast(`${createdLen} recortes criados.`);
  }

  async function handleInstallUpdate() {
    if (!updateInfo?.available) return;
    if (updateInfo.isPortable) {
      await bridge.call('open_releases_page').catch(() => {});
      return;
    }
    setUpdateBusy(true);
    try {
      await bridge.call('install_app_update');
    } catch (err: any) {
      setErrorBanner(String(err));
      setUpdateBusy(false);
      setUpdateProgress(null);
    }
  }

  const hasRealtimeModel = useMemo(
    () => Boolean(init?.models.some((m) => m.supportsRealtime && m.isDownloaded)),
    [init?.models]
  );

  const firstDownloadedModelId = useMemo(
    () =>
      init?.models.find((m) => m.id === init.settings.robustModelId && m.isDownloaded)?.id ||
      init?.models.find((m) => m.id === init.settings.realtimeModelId && m.isDownloaded)?.id ||
      init?.models.find((m) => m.isDownloaded)?.id,
    [init?.models, init?.settings.robustModelId, init?.settings.realtimeModelId]
  );

  const totalRecordingsCount = useMemo(
    () => init?.folders.reduce((acc, f) => acc + f.recordingCount, 0) ?? recordings.length,
    [init?.folders, recordings.length]
  );

  const isModelExecuting = useMemo(
    () =>
      Object.values(transcriptionProgress).some(
        (p) => p.status === 'queued' || p.status === 'running' || p.status === 'cancelling'
      ),
    [transcriptionProgress]
  );

  if (!init || !status || !whisperEngine) {
    return (
      <div className="h-screen bg-[#0B0D12] text-slate-300 flex items-center justify-center text-sm">
        Carregando GravadorPP Studio...
      </div>
    );
  }

  const rootDisplayName = init.settings.recordingsRootDir
    ? init.settings.recordingsRootDir.split(/[/\\]/).filter(Boolean).pop() ||
      init.settings.recordingsRootDir
    : 'Padrão';

  const activeTranscriptProgress = details
    ? transcriptionProgress[`rec:${details.recording.id}`]
    : undefined;
  const activeTranscriptPct =
    activeTranscriptProgress &&
    (activeTranscriptProgress.status === 'queued' ||
      activeTranscriptProgress.status === 'running')
      ? activeTranscriptProgress.percent
      : undefined;

  return (
    <div className="h-screen flex flex-col bg-[#0B0D12] text-slate-100 overflow-hidden">
      {/* Header fino de contexto */}
      <RecorderBar
        status={status}
        whisperEngine={whisperEngine}
        firstDownloadedModelId={firstDownloadedModelId}
        isModelBusy={modelActionPending}
        isModelExecuting={isModelExecuting}
        sidebarOpen={sidebarOpen}
        transcriptOpen={transcriptOpen}
        selectedRecording={details?.recording ?? null}
        editTitle={editTitle}
        editFolderId={editFolderId}
        folders={init.folders}
        chunksCount={details?.chunks.length ?? 0}
        transcriptProgressPct={activeTranscriptPct}
        onToggleSidebar={() => setSidebarOpen((v) => !v)}
        onToggleTranscript={() => setTranscriptOpen((v) => !v)}
        onChangeTitle={setEditTitle}
        onCommitTitle={handleSaveMetadata}
        onMoveFolder={(fid) => {
          if (!details) return;
          setEditFolderId(fid);
          handleMoveToFolder(details.recording.id, fid);
        }}
        onToggleTagsNotes={() => setShowMetaFields((v) => !v)}
        onToggleChunksDrawer={() => setChunksDrawerOpen((v) => !v)}
        onExportRecording={() => details && handleExportRecording(details.recording)}
        onCopyRecordingFile={() => details && handleCopyRecordingFile(details.recording)}
        onOpenInExplorer={() =>
          details &&
          bridge.call('open_folder_in_explorer', { path: details.recording.filePath })
        }
        onDeleteRecording={() => details && handleDeleteRecording(details.recording.id)}
        onLoadModel={async () => {
          if (!firstDownloadedModelId) return;
          setModelActionPending(true);
          try {
            await bridge.call('warmup_whisper', { modelId: firstDownloadedModelId });
          } catch (err: any) {
            setErrorBanner(String(err));
          } finally {
            setModelActionPending(false);
          }
        }}
        onUnloadModel={async () => {
          setModelActionPending(true);
          try {
            await bridge.call('unload_whisper');
          } finally {
            setModelActionPending(false);
          }
        }}
        onOpenSettings={() => setSettingsOpen(true)}
        onSwitchToPill={() => bridge.call('switch_to_pill')}
        onEnterInvisible={() => bridge.call('enter_invisible')}
      />

      {errorBanner && (
        <div className="bg-rose-500/15 border-b border-rose-500/30 px-4 py-1.5 text-xs text-rose-200 flex justify-between shrink-0">
          <span>{errorBanner}</span>
          <button onClick={() => setErrorBanner(null)} className="underline cursor-pointer">
            Fechar
          </button>
        </div>
      )}

      {updateInfo?.available && !updateDismissed && (
        <div className="bg-indigo-500/15 border-b border-indigo-500/30 px-4 py-1.5 text-xs text-indigo-100 flex flex-wrap items-center justify-between gap-2 shrink-0">
          <div className="flex items-center gap-2 min-w-0">
            <span className="w-2 h-2 rounded-full bg-indigo-400 shrink-0" />
            <span className="truncate">
              Nova versão <strong>v{updateInfo.latestVersion}</strong> disponível (atual: v
              {updateInfo.currentVersion})
            </span>
          </div>
          <div className="flex items-center gap-2 shrink-0">
            {updateBusy ? (
              <span className="font-mono text-[11px] text-indigo-200">
                {updateProgress?.stage === 'installing'
                  ? 'Instalando e reiniciando...'
                  : `Baixando... ${updateProgress?.percent ?? 0}%`}
              </span>
            ) : (
              <>
                <button
                  type="button"
                  onClick={handleInstallUpdate}
                  className="px-2.5 py-1 rounded-md bg-indigo-600 hover:bg-indigo-500 text-white font-medium cursor-pointer transition"
                >
                  {updateInfo.isPortable ? 'Baixar nova versão' : 'Atualizar agora'}
                </button>
                <button
                  type="button"
                  onClick={() => setUpdateDismissed(true)}
                  title="Fechar aviso"
                  className="p-1 rounded hover:bg-white/10 text-indigo-300 cursor-pointer"
                >
                  <X className="w-3.5 h-3.5" />
                </button>
              </>
            )}
          </div>
        </div>
      )}

      {/* Corpo principal em 3 zonas: Biblioteca (Esquerda) + Palco Central + Transcrição Retrátil (Direita) */}
      <div className="flex-1 flex min-h-0 relative overflow-hidden">
        {/* ZONA ESQUERDA: Biblioteca enxuta */}
        {sidebarOpen && (
          <aside className="max-lg:absolute max-lg:inset-y-0 max-lg:left-0 max-lg:z-20 max-lg:shadow-2xl w-64 sm:w-72 border-r border-white/[0.06] bg-[#0D1017] flex flex-col min-h-0 shrink-0">
            <div className="p-2.5 border-b border-white/[0.06] space-y-2 bg-[#0E1118]">
              <div className="relative">
                <Search className="w-3.5 h-3.5 text-slate-500 absolute left-2.5 top-2" />
                <input
                  type="text"
                  value={searchQuery}
                  onChange={(e) => setSearchQuery(e.target.value)}
                  placeholder="Buscar áudio, pessoa ou fala..."
                  className="w-full bg-[#0B0D12] border border-white/[0.06] rounded-lg pl-8 pr-2.5 py-1 text-xs text-slate-200 placeholder:text-slate-500 focus:outline-none focus:border-indigo-500"
                />
              </div>

              <div className="flex items-center justify-between gap-1 text-[11px]">
                <span className="font-semibold text-slate-500 uppercase tracking-wider truncate">
                  {rootDisplayName}
                </span>
                <div className="flex items-center gap-0.5 shrink-0">
                  <button
                    onClick={handleSelectRootDir}
                    title="Selecionar pasta raiz dos áudios (reflete subpastas)"
                    className="p-1 rounded hover:bg-white/[0.06] text-slate-400 hover:text-indigo-300 cursor-pointer"
                  >
                    <FolderOpen className="w-3.5 h-3.5" />
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      setShowNewFolder((v) => {
                        if (v) setNewFolderName('');
                        return !v;
                      });
                    }}
                    title={showNewFolder ? 'Fechar nova subpasta' : 'Nova subpasta'}
                    className={`p-1 rounded hover:bg-white/[0.06] cursor-pointer ${
                      showNewFolder
                        ? 'text-indigo-300 bg-indigo-500/15'
                        : 'text-slate-400 hover:text-slate-100'
                    }`}
                  >
                    <FolderPlus className="w-3.5 h-3.5" />
                  </button>
                  <button
                    onClick={() => refreshList()}
                    title="Sincronizar pasta e subpastas"
                    className="p-1 rounded hover:bg-white/[0.06] text-slate-400 hover:text-slate-100 cursor-pointer"
                  >
                    <RefreshCw className="w-3.5 h-3.5" />
                  </button>
                </div>
              </div>

              {showNewFolder && (
                <div className="bg-[#0B0D12] border border-white/[0.08] rounded-xl p-2 space-y-2">
                  <div className="flex items-center gap-1">
                    <input
                      autoFocus
                      type="text"
                      value={newFolderName}
                      onChange={(e) => setNewFolderName(e.target.value)}
                      onKeyDown={(e) => {
                        if (e.key === 'Enter') handleCreateFolder();
                        if (e.key === 'Escape') {
                          setShowNewFolder(false);
                          setNewFolderName('');
                        }
                      }}
                      placeholder="Nome da subpasta"
                      className="flex-1 min-w-0 bg-[#111520] border border-white/[0.08] rounded-lg px-2 py-1 text-xs text-slate-100 focus:outline-none focus:border-indigo-500"
                    />
                    <button
                      type="button"
                      onClick={handleCreateFolder}
                      disabled={!newFolderName.trim()}
                      className="px-2 py-1 rounded-lg bg-indigo-600 hover:bg-indigo-500 disabled:opacity-40 text-xs text-white font-medium cursor-pointer"
                    >
                      OK
                    </button>
                    <button
                      type="button"
                      onClick={() => {
                        setShowNewFolder(false);
                        setNewFolderName('');
                      }}
                      title="Cancelar"
                      className="p-1 rounded-lg hover:bg-white/[0.06] text-slate-400 hover:text-slate-100 cursor-pointer"
                    >
                      <X className="w-3.5 h-3.5" />
                    </button>
                  </div>

                  <div className="flex items-center justify-between gap-1.5">
                    <div className="flex items-center gap-1.5 flex-wrap">
                      {FOLDER_COLORS.map((c) => {
                        const active = newFolderColor.toLowerCase() === c.toLowerCase();
                        return (
                          <button
                            key={c}
                            type="button"
                            onClick={() => setNewFolderColor(c)}
                            title={`Cor ${c}`}
                            className={`w-4 h-4 rounded-full cursor-pointer transition ${
                              active ? 'ring-2 ring-white/90 scale-110' : 'opacity-80 hover:opacity-100'
                            }`}
                            style={{ backgroundColor: c }}
                          />
                        );
                      })}
                    </div>

                    <label
                      title="Escolher cor personalizada"
                      className="relative w-5 h-5 rounded-full border border-white/25 cursor-pointer overflow-hidden shrink-0 flex items-center justify-center"
                      style={{ backgroundColor: newFolderColor }}
                    >
                      <input
                        type="color"
                        value={newFolderColor}
                        onChange={(e) => setNewFolderColor(e.target.value)}
                        className="absolute inset-0 opacity-0 cursor-pointer w-full h-full"
                      />
                    </label>
                  </div>
                </div>
              )}

              {/* Chips compactos de pastas (alvos de drop interno) */}
              <div className="flex flex-wrap gap-1 max-h-20 overflow-y-auto">
                <button
                  onClick={() => {
                    activeFolderIdRef.current = 'all';
                    setActiveFolderId('all');
                  }}
                  className={`inline-flex items-center gap-1 px-2 py-0.5 rounded-md text-[11px] transition cursor-pointer ${
                    activeFolderId === 'all'
                      ? 'bg-indigo-600/25 text-indigo-200 border border-indigo-500/40 font-medium'
                      : 'bg-[#0B0D12] text-slate-400 border border-white/[0.06] hover:text-slate-200'
                  }`}
                >
                  <Folder className="w-3 h-3" />
                  <span>Todas</span>
                  <span className="font-mono text-[10px] opacity-70">{totalRecordingsCount}</span>
                </button>

                {init.folders.map((f) => {
                  const isDropTarget = Boolean(dragState?.active && dragOverFolderId === f.id);
                  return (
                    <div
                      key={f.id}
                      data-folder-drop-id={f.id}
                      className={`group inline-flex items-center gap-1 px-2 py-0.5 rounded-md text-[11px] transition ${
                        isDropTarget
                          ? 'bg-indigo-500/35 border border-indigo-400 text-white shadow-lg shadow-indigo-500/20 scale-[1.03]'
                          : activeFolderId === f.id
                            ? 'bg-indigo-600/25 text-indigo-200 border border-indigo-500/40 font-medium'
                            : 'bg-[#0B0D12] text-slate-400 border border-white/[0.06] hover:text-slate-200'
                      }`}
                    >
                      <button
                        onClick={() => {
                          activeFolderIdRef.current = f.id;
                          setActiveFolderId(f.id);
                        }}
                        className="inline-flex items-center gap-1 cursor-pointer"
                      >
                        <span
                          className="w-1.5 h-1.5 rounded-full shrink-0"
                          style={{ backgroundColor: f.color }}
                        />
                        <span className="max-w-[96px] truncate">{f.name}</span>
                        <span className="font-mono text-[10px] opacity-70">{f.recordingCount}</span>
                      </button>
                      {f.id !== 'folder-geral' && (
                        <button
                          onClick={() => handleDeleteFolder(f.id)}
                          title="Excluir pasta"
                          className="opacity-0 group-hover:opacity-100 text-slate-500 hover:text-rose-400 cursor-pointer"
                        >
                          <Trash2 className="w-2.5 h-2.5" />
                        </button>
                      )}
                    </div>
                  );
                })}
              </div>
            </div>

            {/* Lista minimalista estilo Gravador do Windows (2 linhas, sem ruído visual) */}
            <div className="flex-1 overflow-y-auto p-2 space-y-1">
              {recordings.length === 0 ? (
                <div className="text-xs text-slate-500 text-center py-12 px-4">
                  Nenhuma gravação nesta pasta.
                </div>
              ) : (
                recordings.map((r) => {
                  const selected = selectedId === r.id;
                  const isDragging = dragState?.active && dragState.recId === r.id;
                  const folder = init.folders.find((f) => f.id === r.folderId);
                  const prog = transcriptionProgress[`rec:${r.id}`];
                  const isRecBusy =
                    prog?.status === 'queued' ||
                    prog?.status === 'running' ||
                    r.transcriptStatus === 'queued' ||
                    r.transcriptStatus === 'running';

                  const ModeIcon =
                    r.mode === 'mic'
                      ? Mic
                      : r.mode === 'system'
                        ? Volume2
                        : r.mode === 'screen'
                          ? Monitor
                          : Layers;

                  return (
                    <div
                      key={r.id}
                      onPointerDown={(e) => handleStartCardDrag(e, r)}
                      onContextMenu={(e) => {
                        e.preventDefault();
                        selectedIdRef.current = r.id;
                        setSelectedId(r.id);
                        setContextMenu({
                          rec: r,
                          x: Math.min(window.innerWidth - 220, e.clientX),
                          y: Math.min(window.innerHeight - 220, e.clientY),
                        });
                      }}
                      onClick={() => {
                        if (justDraggedRef.current) return;
                        selectedIdRef.current = r.id;
                        setSelectedId(r.id);
                      }}
                      className={`group relative rounded-xl px-2.5 py-2 transition cursor-pointer select-none border ${
                        selected
                          ? 'bg-[#151A27] border-indigo-500/40'
                          : 'bg-transparent border-transparent hover:bg-[#11151F]'
                      } ${isDragging ? 'opacity-45 ring-1 ring-indigo-400/50' : ''}`}
                    >
                      {selected && (
                        <span
                          className="absolute left-0 top-2 bottom-2 w-1 rounded-r"
                          style={{ backgroundColor: folder?.color || '#6366f1' }}
                        />
                      )}

                      <div className="flex items-center justify-between gap-1.5">
                        <div className="flex items-center gap-1.5 min-w-0">
                          <GripVertical
                            className="w-3 h-3 text-slate-500 opacity-0 group-hover:opacity-60 shrink-0 transition"
                          />
                          <ModeIcon className="w-3.5 h-3.5 text-indigo-400 shrink-0" />
                          <span className="text-xs font-semibold text-slate-100 truncate">
                            {r.title}
                          </span>
                        </div>
                        <span className="font-mono text-[11px] text-slate-400 shrink-0">
                          {formatDuration(r.durationSeconds)}
                        </span>
                      </div>

                      <div className="flex items-center justify-between mt-1 pl-4 text-[11px] text-slate-500">
                        <div className="flex items-center gap-1.5 min-w-0">
                          <span>{formatBytes(r.sizeBytes)}</span>
                          {activeFolderId === 'all' && folder && (
                            <span className="inline-flex items-center gap-1 text-[10px] text-slate-400 truncate max-w-[90px]">
                              <span
                                className="w-1.5 h-1.5 rounded-full shrink-0"
                                style={{ backgroundColor: folder.color }}
                              />
                              <span className="truncate">{folder.name}</span>
                            </span>
                          )}
                        </div>

                        <div className="flex items-center gap-1.5 shrink-0">
                          {r.chunkCount > 0 && (
                            <span
                              title={`${r.chunkCount} recortes`}
                              className="text-[10px] text-slate-400 font-mono"
                            >
                              ✂{r.chunkCount}
                            </span>
                          )}
                          {isRecBusy ? (
                            <span className="text-[10px] text-indigo-300 font-mono">
                              {prog?.percent ?? 5}%
                            </span>
                          ) : (
                            r.transcriptStatus === 'done' && (
                              <span
                                title="Transcrição e .srt salvos"
                                className="w-2 h-2 rounded-full bg-emerald-400"
                              />
                            )
                          )}
                        </div>
                      </div>
                    </div>
                  );
                })
              )}
            </div>
          </aside>
        )}

        {/* ZONA CENTRAL: Palco amplo da onda sonora + vídeo sincronizado */}
        <main className="flex-1 min-w-0 flex flex-col bg-[#0B0D12] relative overflow-hidden">
          {/* Painéis sob demanda acionados via menu (...) */}
          {details && showMetaFields && (
            <div className="shrink-0 bg-[#10131B] border-b border-white/[0.06] px-4 py-2.5 flex flex-wrap items-center gap-2 text-xs">
              <div className="flex items-center gap-2 bg-[#0B0D12] border border-white/[0.06] rounded-lg px-2.5 py-1 flex-1 min-w-[180px]">
                <Tag className="w-3.5 h-3.5 text-slate-500 shrink-0" />
                <input
                  type="text"
                  value={editTags}
                  onChange={(e) => setEditTags(e.target.value)}
                  onBlur={handleSaveMetadata}
                  placeholder="Tags separadas por vírgula..."
                  className="w-full bg-transparent text-xs text-slate-200 placeholder:text-slate-600 focus:outline-none"
                />
              </div>
              <input
                type="text"
                value={editNotes}
                onChange={(e) => setEditNotes(e.target.value)}
                onBlur={handleSaveMetadata}
                placeholder="Notas rápidas (indexadas na busca)..."
                className="flex-1 min-w-[200px] bg-[#0B0D12] border border-white/[0.06] rounded-lg px-2.5 py-1 text-xs text-slate-200 placeholder:text-slate-600 focus:outline-none"
              />
              <button
                type="button"
                onClick={() => setShowMetaFields(false)}
                className="p-1 text-slate-400 hover:text-slate-100 cursor-pointer"
              >
                <X className="w-3.5 h-3.5" />
              </button>
            </div>
          )}

          {details && chunksDrawerOpen && (
            <div className="shrink-0 max-h-60 overflow-y-auto bg-[#10131B] border-b border-white/[0.06] px-4 py-3 space-y-2">
              <div className="flex items-center justify-between text-xs font-medium text-slate-200">
                <span className="flex items-center gap-1.5">
                  <Scissors className="w-3.5 h-3.5 text-emerald-400" />
                  <span>Recortes salvos ({details.chunks.length})</span>
                </span>
                <button
                  type="button"
                  onClick={() => setChunksDrawerOpen(false)}
                  className="p-1 text-slate-400 hover:text-slate-100 cursor-pointer"
                >
                  <X className="w-3.5 h-3.5" />
                </button>
              </div>
              {details.chunks.length > 0 ? (
                <ChunksPanel
                  mediaBaseUrl={status.mediaBaseUrl}
                  totalDuration={details.recording.durationSeconds}
                  chunks={details.chunks}
                  progressMap={transcriptionProgress}
                  onChanged={() => refreshList(details.recording.id)}
                  onTranscribeChunk={(chunkId) => {
                    bridge.call('transcribe_recording', {
                      recordingId: details.recording.id,
                      chunkId,
                      modelId: init.settings.robustModelId,
                    });
                  }}
                  onCancelChunkTranscription={(chunkId) => {
                    bridge.call('cancel_transcription', {
                      recordingId: details.recording.id,
                      chunkId,
                    });
                  }}
                  onSelectChunkRange={(chunk) => {
                    setSelectionRequest({
                      recordingId: details.recording.id,
                      start: chunk.startSeconds,
                      end: chunk.endSeconds,
                      key: Date.now(),
                    });
                  }}
                  onNotify={(msg) => showToast(msg)}
                />
              ) : (
                <p className="text-xs text-slate-500">
                  Arraste sobre a onda sonora para selecionar um trecho e criar recortes.
                </p>
              )}
            </div>
          )}

          <WaveformEditor
            mediaBaseUrl={status.mediaBaseUrl}
            recording={details?.recording ?? null}
            recordingStatus={status}
            audioLevel={audioLevel}
            realtimeLiveText={realtimeLiveText}
            markers={details?.markers ?? []}
            chunks={details?.chunks ?? []}
            previewIntervals={previewIntervals}
            previewSensitivity={previewSensitivity}
            canUndo={details?.canUndo ?? false}
            seekRequestSec={seekSec}
            selectionRequest={selectionRequest}
            playbackRate={SPEEDS[speedIdx]}
            playbackBoost={playbackBoost}
            transportAction={transportAction}
            onPlaybackStateChange={setPlaybackState}
            onClearSeek={() => setSeekSec(null)}
            onRecordingEdited={(msg, showUndo) => {
              if (details) {
                refreshList(details.recording.id);
                showToast(msg, showUndo ? details.recording.id : undefined);
              }
            }}
            onChunksChanged={() => {
              if (details) refreshList(details.recording.id);
              setChunksDrawerOpen(true);
            }}
            onPreviewAutoChunks={handlePreviewAutoChunks}
            onConfirmPreview={handleConfirmPreview}
            onCancelPreview={() => setPreviewIntervals([])}
            onMarkersChanged={() => details && loadDetails(details.recording.id)}
          />
        </main>

        {/* ZONA DIREITA: Painel retrátil de transcrição sincronizada */}
        {transcriptOpen && details && (
          <aside className="max-lg:absolute max-lg:inset-y-0 max-lg:right-0 max-lg:z-20 max-lg:shadow-2xl w-80 sm:w-96 border-l border-white/[0.06] bg-[#0D1017] flex flex-col min-h-0 shrink-0">
            <TranscriptPanel
              recording={details.recording}
              transcript={details.transcript}
              models={init.models}
              defaultRobustModelId={init.settings.robustModelId}
              separateSpeakersDefault={init.settings.separateSpeakersDefault}
              diarizationInstalled={init.diarization.isInstalled}
              progressInfo={transcriptionProgress[`rec:${details.recording.id}`]}
              currentTime={playbackState.currentTime}
              isPlaying={playbackState.isPlaying}
              onCancel={() =>
                bridge.call('cancel_transcription', {
                  recordingId: details.recording.id,
                })
              }
              onSeek={(s) => setSeekSec(s)}
              onOpenSettings={() => setSettingsOpen(true)}
              onTranscriptUpdated={() => loadDetails(details.recording.id)}
              onClose={() => setTranscriptOpen(false)}
            />
          </aside>
        )}
      </div>

      {/* DOCK INFERIOR UNIFICADO (Gravação + Reprodução) */}
      <BottomDock
        status={status}
        settings={init.settings}
        devices={init.devices}
        monitors={init.monitors || []}
        audioLevel={audioLevel}
        hasRealtimeModel={hasRealtimeModel}
        hasSelectedRecording={Boolean(details)}
        currentTime={playbackState.currentTime}
        duration={playbackState.duration || details?.recording.durationSeconds || 0}
        isPlaying={playbackState.isPlaying}
        playbackRate={SPEEDS[speedIdx]}
        playbackBoost={playbackBoost}
        markers={details?.markers ?? []}
        onToggleSource={handleToggleSource}
        onToggleRealtime={(en) => bridge.call('set_realtime_enabled', { enabled: en })}
        onStartRecording={handleStartRecording}
        onStopRecording={handleStopRecording}
        onPauseToggle={() => bridge.call('pause_recording')}
        onPlayPause={() => setTransportAction({ type: 'togglePlay', key: Date.now() })}
        onRestart={() => setTransportAction({ type: 'restart', key: Date.now() })}
        onCycleSpeed={() => setSpeedIdx((i) => (i + 1) % SPEEDS.length)}
        onChangeBoost={setPlaybackBoost}
        onAddMarker={() => {
          if (status.state === 'recording' || status.state === 'paused') {
            bridge.call('add_marker');
          } else {
            setTransportAction({ type: 'addMarker', key: Date.now() });
          }
        }}
        onJumpToMarker={(sec) => setSeekSec(sec)}
        onMarkersChanged={() => details && loadDetails(details.recording.id)}
        onSplitByMarkers={
          details
            ? async () => {
                await bridge.call('split_by_markers', { recordingId: details.recording.id });
                setChunksDrawerOpen(true);
                refreshList(details.recording.id);
                showToast('Recortes gerados pelos marcadores.');
              }
            : undefined
        }
        onUpdateSettings={handleSaveSettings}
        onRefreshDevices={async () => {
          const devices = await bridge.call<AudioDeviceItem[]>('list_devices').catch(() => []);
          setInit((prev) => (prev ? { ...prev, devices } : prev));
        }}
      />

      {/* Menu contextual clique direito na lista esquerda */}
      {contextMenu && (
        <div
          style={{ left: contextMenu.x, top: contextMenu.y }}
          onClick={(e) => e.stopPropagation()}
          className="fixed z-50 w-56 bg-[#111520] border border-white/10 rounded-xl p-1.5 shadow-2xl text-xs"
        >
          <button
            type="button"
            onClick={() => {
              const r = contextMenu.rec;
              setContextMenu(null);
              handleExportRecording(r);
            }}
            className="w-full flex items-center gap-2 px-2.5 py-2 rounded-lg hover:bg-white/[0.06] text-slate-200 text-left cursor-pointer"
          >
            <Download className="w-3.5 h-3.5 text-indigo-400" />
            <span>Exportar / Salvar como...</span>
          </button>
          <button
            type="button"
            onClick={() => {
              const r = contextMenu.rec;
              setContextMenu(null);
              handleCopyRecordingFile(r);
            }}
            className="w-full flex items-center gap-2 px-2.5 py-2 rounded-lg hover:bg-white/[0.06] text-slate-200 text-left cursor-pointer"
          >
            <Copy className="w-3.5 h-3.5 text-slate-400" />
            <span>Copiar arquivo (Ctrl+V)</span>
          </button>
          <button
            type="button"
            onClick={() => {
              const r = contextMenu.rec;
              setContextMenu(null);
              bridge.call('open_folder_in_explorer', { path: r.filePath });
            }}
            className="w-full flex items-center gap-2 px-2.5 py-2 rounded-lg hover:bg-white/[0.06] text-slate-200 text-left cursor-pointer"
          >
            <ExternalLink className="w-3.5 h-3.5 text-slate-400" />
            <span>Mostrar na pasta</span>
          </button>

          {init.folders.length > 1 && (
            <div className="px-2.5 py-1.5 flex items-center justify-between gap-2 text-slate-400">
              <span className="flex items-center gap-1.5">
                <ChevronRight className="w-3 h-3" />
                <span>Mover:</span>
              </span>
              <select
                value={contextMenu.rec.folderId}
                onChange={(e) => {
                  const fid = e.target.value;
                  const rid = contextMenu.rec.id;
                  setContextMenu(null);
                  handleMoveToFolder(rid, fid);
                }}
                className="bg-[#0B0D12] border border-white/[0.08] rounded px-1.5 py-0.5 text-[11px] text-slate-200 max-w-[115px]"
              >
                {init.folders.map((f) => (
                  <option key={f.id} value={f.id}>
                    {f.name}
                  </option>
                ))}
              </select>
            </div>
          )}

          <div className="my-1 border-t border-white/[0.06]" />
          <button
            type="button"
            onClick={() => {
              const id = contextMenu.rec.id;
              setContextMenu(null);
              handleDeleteRecording(id);
            }}
            className="w-full flex items-center gap-2 px-2.5 py-2 rounded-lg hover:bg-rose-500/15 text-rose-300 text-left cursor-pointer"
          >
            <Trash2 className="w-3.5 h-3.5" />
            <span>Excluir</span>
          </button>
        </div>
      )}

      {/* Fantasma visual durante drag interno para pastas */}
      {dragState?.active && (
        <div
          style={{ left: dragState.x + 12, top: dragState.y + 12 }}
          className="fixed z-50 pointer-events-none px-3 py-1.5 rounded-xl bg-[#181D2B]/95 border border-indigo-400/60 shadow-2xl text-xs text-slate-100 flex items-center gap-2"
        >
          <span className="font-medium truncate max-w-[180px]">{dragState.title}</span>
          {dragOverFolderId ? (
            <span className="px-1.5 py-0.5 rounded bg-indigo-500/30 text-indigo-200 text-[10px]">
              → {init.folders.find((f) => f.id === dragOverFolderId)?.name}
            </span>
          ) : (
            <span className="text-[10px] text-slate-400">Pasta ou fora da janela</span>
          )}
        </div>
      )}

      {/* Toast flutuante */}
      {toast && (
        <div className="fixed bottom-28 right-4 z-50 bg-[#181D2B] border border-white/10 text-slate-100 text-xs px-4 py-2.5 rounded-xl shadow-2xl flex items-center gap-3">
          <span>{toast.msg}</span>
          {toast.undoRecId && (
            <button
              onClick={async () => {
                const rid = toast.undoRecId!;
                setToast(null);
                await bridge.call('undo_last_edit', { recordingId: rid });
                await refreshList(rid);
                showToast('Edição desfeita.');
              }}
              className="inline-flex items-center gap-1 px-2 py-1 rounded bg-amber-500/20 text-amber-300 hover:bg-amber-500/30 font-medium cursor-pointer"
            >
              <Undo2 className="w-3 h-3" />
              <span>Desfazer</span>
            </button>
          )}
        </div>
      )}

      {settingsOpen && (
        <Suspense fallback={null}>
          <SettingsModal
            open={settingsOpen}
            onClose={() => setSettingsOpen(false)}
            settings={init.settings}
            hardware={init.hardware}
            whisperEngine={whisperEngine}
            devices={init.devices}
            monitors={init.monitors || []}
            models={init.models}
            diarization={init.diarization}
            downloadProgress={downloadProgress}
            diarizationProgress={diarizationProgress}
            onSaveSettings={handleSaveSettings}
            onModelsUpdated={(models) =>
              setInit((prev) => (prev ? { ...prev, models } : prev))
            }
            onSelectRootDir={handleSelectRootDir}
            onResetRootDir={handleResetRootDir}
          />
        </Suspense>
      )}
    </div>
  );
}
