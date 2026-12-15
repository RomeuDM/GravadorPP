import React, { useEffect, useMemo, useRef, useState } from 'react';
import {
  Folder,
  FolderOpen,
  FolderPlus,
  Search,
  Trash2,
  ExternalLink,
  Monitor,
  Sparkles,
  Tag,
  GripVertical,
  Download,
  Copy,
  Scissors,
  ChevronDown,
  ChevronRight,
  RefreshCw,
  Undo2,
  Mic,
  Volume2,
  Layers,
} from 'lucide-react';
import {
  AppSettings,
  ChunkItem,
  ChunkPreview,
  DiarizationStatus,
  FolderItem,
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
import { SettingsModal } from './components/SettingsModal';

export default function App() {
  const [init, setInit] = useState<InitState | null>(null);
  const [status, setStatus] = useState<RecordingStatus | null>(null);
  const [whisperEngine, setWhisperEngine] = useState<WhisperEngineStatus | null>(null);
  const [audioLevel, setAudioLevel] = useState(0);

  const [activeFolderId, setActiveFolderId] = useState<string>('all');
  const [dragOverFolderId, setDragOverFolderId] = useState<string | null>(null);
  const [dragState, setDragState] = useState<{
    recId: string;
    title: string;
    sourceFolderId: string;
    startX: number;
    startY: number;
    x: number;
    y: number;
    active: boolean;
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
  const [showNewFolder, setShowNewFolder] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [modelActionPending, setModelActionPending] = useState(false);
  const [errorBanner, setErrorBanner] = useState<string | null>(null);
  const [toast, setToast] = useState<{ msg: string; undoRecId?: string } | null>(null);

  function showToast(msg: string, undoRecId?: string) {
    setToast({ msg, undoRecId });
    setTimeout(() => {
      setToast((curr) => (curr?.msg === msg ? null : curr));
    }, 4500);
  }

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
    window.addEventListener('focus', onFocus);
    return () => window.removeEventListener('focus', onFocus);
  }, []);

  useEffect(() => {
    setPreviewIntervals([]);
    setChunksDrawerOpen(false);
    if (!selectedId) {
      setDetails(null);
      return;
    }
    loadDetails(selectedId);
  }, [selectedId]);

  useEffect(() => {
    if (!dragState) return;

    const handleMove = (e: PointerEvent) => {
      const dist = Math.hypot(e.clientX - dragState.startX, e.clientY - dragState.startY);
      const isActive = dragState.active || dist >= 6;
      if (isActive && !dragState.active) {
        document.body.style.userSelect = 'none';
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
      document.body.style.userSelect = '';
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

    window.addEventListener('pointermove', handleMove);
    window.addEventListener('pointerup', handleUp);
    return () => {
      document.body.style.userSelect = '';
      window.removeEventListener('pointermove', handleMove);
      window.removeEventListener('pointerup', handleUp);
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
        if (res.recording.notes || res.recording.tags.length > 0) {
          setShowMetaFields(true);
        }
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

  function handleStartFolderDrag(e: React.PointerEvent, rec: RecordingItem) {
    if (e.button !== 0) return;
    if ((e.target as HTMLElement).closest('button, input, select, a')) return;
    setDragState({
      recId: rec.id,
      title: rec.title,
      sourceFolderId: rec.folderId,
      startX: e.clientX,
      startY: e.clientY,
      x: e.clientX,
      y: e.clientY,
      active: false,
    });
  }

  async function handleCreateFolder() {
    if (!newFolderName.trim()) return;
    const f = await bridge.call<FolderItem>('create_folder', { name: newFolderName.trim() });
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

  return (
    <div className="h-screen flex flex-col bg-[#0B0D12] text-slate-100 overflow-hidden">
      <RecorderBar
        status={status}
        audioLevel={audioLevel}
        hasRealtimeModel={hasRealtimeModel}
        whisperEngine={whisperEngine}
        firstDownloadedModelId={firstDownloadedModelId}
        isModelBusy={modelActionPending}
        isModelExecuting={isModelExecuting}
        monitors={init.monitors || []}
        selectedMonitorIndex={init.settings.selectedMonitorIndex ?? 0}
        onSelectMonitor={(idx) => handleSaveSettings({ ...init.settings, selectedMonitorIndex: idx })}
        onToggleSource={handleToggleSource}
        onStart={handleStartRecording}
        onStop={handleStopRecording}
        onPauseToggle={() => bridge.call('pause_recording')}
        onAddMarker={() => bridge.call('add_marker')}
        onToggleRealtime={(en) => bridge.call('set_realtime_enabled', { enabled: en })}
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
        <div className="bg-rose-500/15 border-b border-rose-500/30 px-5 py-2 text-xs text-rose-200 flex justify-between">
          <span>{errorBanner}</span>
          <button onClick={() => setErrorBanner(null)} className="underline cursor-pointer">
            Fechar
          </button>
        </div>
      )}

      {status.state !== 'idle' && status.realtimeTranscriptionActive && (
        <div className="bg-emerald-500/10 border-b border-emerald-500/20 px-5 py-2 text-xs text-emerald-200 flex items-center gap-2">
          <Sparkles className="w-3.5 h-3.5 shrink-0 text-emerald-400" />
          <span className="font-semibold shrink-0">Ao Vivo:</span>
          <span className="truncate text-slate-200">
            {realtimeLiveText || 'Ouvindo fala local...'}
          </span>
        </div>
      )}

      {/* Layout limpo em 2 colunas: Biblioteca (Esquerda) + Editor/Transcrição amplos (Direita) */}
      <div className="flex-1 flex min-h-0">
        <aside className="w-80 border-r border-white/[0.06] bg-[#0D1017] flex flex-col min-h-0 shrink-0">
          {/* Busca + Pastas (alvos de drag & drop) */}
          <div className="p-3 border-b border-white/[0.06] space-y-2.5 bg-[#0E1118]">
            <div className="relative">
              <Search className="w-3.5 h-3.5 text-slate-500 absolute left-3 top-2.5" />
              <input
                type="text"
                value={searchQuery}
                onChange={(e) => setSearchQuery(e.target.value)}
                placeholder="Buscar áudio, pessoa ou texto..."
                className="w-full bg-[#0B0D12] border border-white/[0.06] rounded-xl pl-8 pr-3 py-1.5 text-xs text-slate-200 placeholder:text-slate-500 focus:outline-none focus:border-indigo-500"
              />
            </div>

            <div className="flex items-center justify-between gap-1 text-[11px]">
              <span className="font-semibold text-slate-500 uppercase tracking-wider truncate">
                Pastas • <span className="text-slate-400 normal-case">{rootDisplayName}</span>
              </span>
              <div className="flex items-center gap-1 shrink-0">
                <button
                  onClick={handleSelectRootDir}
                  title="Selecionar pasta raiz dos áudios (reflete subpastas)"
                  className="p-1 rounded hover:bg-white/[0.06] text-slate-400 hover:text-indigo-300 cursor-pointer"
                >
                  <FolderOpen className="w-3.5 h-3.5" />
                </button>
                <button
                  onClick={() => setShowNewFolder((v) => !v)}
                  title="Nova subpasta"
                  className="p-1 rounded hover:bg-white/[0.06] text-slate-400 hover:text-slate-100 cursor-pointer"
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
              <div className="flex gap-1">
                <input
                  type="text"
                  value={newFolderName}
                  onChange={(e) => setNewFolderName(e.target.value)}
                  onKeyDown={(e) => e.key === 'Enter' && handleCreateFolder()}
                  placeholder="Nome da subpasta"
                  className="flex-1 bg-[#0B0D12] border border-slate-700 rounded-lg px-2 py-1 text-xs"
                />
                <button
                  onClick={handleCreateFolder}
                  className="px-2.5 py-1 rounded-lg bg-indigo-600 text-xs text-white cursor-pointer"
                >
                  OK
                </button>
              </div>
            )}

            {/* Chips de pastas compactos (Drop targets) */}
            <div className="flex flex-wrap gap-1.5 max-h-24 overflow-y-auto">
              <button
                onClick={() => {
                  activeFolderIdRef.current = 'all';
                  setActiveFolderId('all');
                }}
                className={`inline-flex items-center gap-1.5 px-2.5 py-1 rounded-lg text-[11px] transition cursor-pointer ${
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
                    className={`group inline-flex items-center gap-1 px-2 py-1 rounded-lg text-[11px] transition ${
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
                      className="inline-flex items-center gap-1.5 cursor-pointer"
                    >
                      <span
                        className="w-1.5 h-1.5 rounded-full shrink-0"
                        style={{ backgroundColor: f.color }}
                      />
                      <span className="max-w-[110px] truncate">{f.name}</span>
                      <span className="font-mono text-[10px] opacity-70">{f.recordingCount}</span>
                    </button>
                    {f.id !== 'folder-geral' && (
                      <button
                        onClick={() => handleDeleteFolder(f.id)}
                        title="Excluir pasta"
                        className="opacity-0 group-hover:opacity-100 text-slate-500 hover:text-rose-400 cursor-pointer ml-0.5"
                      >
                        <Trash2 className="w-2.5 h-2.5" />
                      </button>
                    )}
                  </div>
                );
              })}
            </div>
          </div>

          {/* Lista limpa de gravações (sem árvore de chunks poluindo) */}
          <div className="px-3.5 py-2 border-b border-white/[0.04] flex items-center justify-between text-[11px] text-slate-500">
            <span>Gravações ({recordings.length})</span>
            <span className="text-[10px] text-slate-600">Arraste p/ pasta acima</span>
          </div>

          <div className="flex-1 overflow-y-auto p-2 space-y-1.5">
            {recordings.length === 0 ? (
              <div className="text-xs text-slate-500 text-center py-12 px-4">
                Nenhuma gravação encontrada nesta pasta.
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
                    onPointerDown={(e) => handleStartFolderDrag(e, r)}
                    onClick={() => {
                      if (justDraggedRef.current) return;
                      selectedIdRef.current = r.id;
                      setSelectedId(r.id);
                    }}
                    className={`rounded-xl border p-2.5 transition cursor-pointer select-none ${
                      selected
                        ? 'bg-indigo-600/15 border-indigo-500/45'
                        : 'bg-[#11151F] border-white/[0.04] hover:border-slate-700'
                    } ${isDragging ? 'opacity-45 ring-1 ring-indigo-400/50' : ''}`}
                  >
                    <div className="flex items-center justify-between gap-1.5">
                      <div className="flex items-center gap-1.5 min-w-0">
                        <button
                          type="button"
                          onPointerDown={(e) => e.stopPropagation()}
                          onMouseDown={(e) => {
                            e.preventDefault();
                            e.stopPropagation();
                            bridge.call('start_file_drag', { path: r.filePath }).catch(() => {});
                          }}
                          title="Arrastar arquivo para Windows Explorer, Teams, Desktop..."
                          className="p-0.5 text-slate-600 hover:text-indigo-300 cursor-grab active:cursor-grabbing shrink-0"
                        >
                          <GripVertical className="w-3.5 h-3.5" />
                        </button>
                        <ModeIcon className="w-3.5 h-3.5 text-indigo-400 shrink-0" />
                        <span className="text-xs font-semibold text-slate-100 truncate">
                          {r.title}
                        </span>
                      </div>
                      <span className="font-mono text-[11px] text-slate-400 shrink-0">
                        {formatDuration(r.durationSeconds)}
                      </span>
                    </div>

                    <div className="flex items-center justify-between mt-1.5 pl-5 text-[11px] text-slate-500">
                      <div className="flex items-center gap-1.5 min-w-0">
                        <span>{formatBytes(r.sizeBytes)}</span>
                        {activeFolderId === 'all' && folder && (
                          <span className="inline-flex items-center gap-1 text-[10px] text-slate-400 truncate max-w-[85px]">
                            <span
                              className="w-1.5 h-1.5 rounded-full shrink-0"
                              style={{ backgroundColor: folder.color }}
                            />
                            <span className="truncate">{folder.name}</span>
                          </span>
                        )}
                      </div>

                      <div className="flex items-center gap-1 shrink-0">
                        {r.chunkCount > 0 && (
                          <span className="px-1.5 py-0.5 rounded bg-slate-800/80 text-slate-300 text-[10px]">
                            {r.chunkCount} rec.
                          </span>
                        )}
                        {isRecBusy ? (
                          <span className="px-1.5 py-0.5 rounded bg-indigo-500/20 text-indigo-300 text-[10px] font-mono">
                            {prog?.percent ?? 5}%
                          </span>
                        ) : (
                          r.transcriptStatus === 'done' && (
                            <span className="px-1.5 py-0.5 rounded bg-emerald-500/15 text-emerald-300 text-[10px]">
                              Transcrito
                            </span>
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

        {/* Área principal ampla: Header + Waveform + Gaveta opcional de Recortes + Transcrição sempre visível */}
        <main className="flex-1 overflow-y-auto p-5 space-y-4">
          {details ? (
            <>
              <div className="bg-[#111520] border border-white/[0.06] rounded-2xl p-4 space-y-2.5">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="flex items-center gap-2 min-w-0 flex-1">
                    <button
                      onMouseDown={(e) => {
                        e.preventDefault();
                        bridge
                          .call('start_file_drag', { path: details.recording.filePath })
                          .catch(() => {});
                      }}
                      title="Segure e arraste o arquivo direto para o Explorer, Desktop, Teams..."
                      className="p-1.5 rounded-lg bg-[#0B0D12] border border-white/[0.06] text-slate-400 hover:text-indigo-300 cursor-grab active:cursor-grabbing shrink-0"
                    >
                      <GripVertical className="w-4 h-4" />
                    </button>
                    <input
                      type="text"
                      value={editTitle}
                      onChange={(e) => setEditTitle(e.target.value)}
                      onBlur={handleSaveMetadata}
                      className="bg-transparent text-base font-semibold text-slate-100 focus:outline-none border-b border-transparent focus:border-indigo-500 flex-1 min-w-[160px]"
                    />
                  </div>

                  <div className="flex items-center gap-1.5">
                    <select
                      value={editFolderId}
                      onChange={(e) => {
                        setEditFolderId(e.target.value);
                        handleMoveToFolder(details.recording.id, e.target.value);
                      }}
                      className="bg-[#0B0D12] border border-white/[0.06] rounded-lg px-2.5 py-1.5 text-xs text-slate-200"
                    >
                      {init.folders.map((f) => (
                        <option key={f.id} value={f.id}>
                          {f.name}
                        </option>
                      ))}
                    </select>

                    <button
                      onClick={() => handleExportRecording(details.recording)}
                      className="flex items-center gap-1 px-2.5 py-1.5 rounded-lg bg-slate-800/80 hover:bg-slate-700 text-slate-200 text-xs cursor-pointer"
                      title="Exportar / Salvar arquivo em outra pasta..."
                    >
                      <Download className="w-3.5 h-3.5 text-indigo-400" />
                      <span>Exportar</span>
                    </button>

                    <button
                      onClick={() => handleCopyRecordingFile(details.recording)}
                      className="p-2 rounded-lg bg-slate-800/80 hover:bg-slate-700 text-slate-300 cursor-pointer"
                      title="Copiar arquivo (Ctrl+V em qualquer pasta)"
                    >
                      <Copy className="w-3.5 h-3.5" />
                    </button>

                    <button
                      onClick={() =>
                        bridge.call('open_folder_in_explorer', {
                          path: details.recording.filePath,
                        })
                      }
                      className="p-2 rounded-lg bg-slate-800/80 hover:bg-slate-700 text-slate-300 cursor-pointer"
                      title="Abrir no Explorer"
                    >
                      <ExternalLink className="w-3.5 h-3.5" />
                    </button>

                    <button
                      onClick={() => handleDeleteRecording(details.recording.id)}
                      className="p-2 rounded-lg bg-slate-800/80 hover:bg-rose-600/30 text-slate-400 hover:text-rose-300 cursor-pointer"
                      title="Excluir gravação"
                    >
                      <Trash2 className="w-3.5 h-3.5" />
                    </button>
                  </div>
                </div>

                <div className="flex items-center justify-between text-[11px] text-slate-500">
                  <span>
                    {details.recording.mode.toUpperCase()} •{' '}
                    {formatDuration(details.recording.durationSeconds)} •{' '}
                    {formatBytes(details.recording.sizeBytes)}
                  </span>
                  <button
                    onClick={() => setShowMetaFields((v) => !v)}
                    className="inline-flex items-center gap-1 text-slate-400 hover:text-slate-200 cursor-pointer"
                  >
                    {showMetaFields ? (
                      <ChevronDown className="w-3.5 h-3.5" />
                    ) : (
                      <ChevronRight className="w-3.5 h-3.5" />
                    )}
                    <span>Tags & Notas</span>
                  </button>
                </div>

                {showMetaFields && (
                  <div className="grid grid-cols-1 md:grid-cols-2 gap-2.5 pt-1">
                    <div className="flex items-center gap-2 bg-[#0B0D12] border border-white/[0.06] rounded-xl px-3 py-1.5">
                      <Tag className="w-3.5 h-3.5 text-slate-500 shrink-0" />
                      <input
                        type="text"
                        value={editTags}
                        onChange={(e) => setEditTags(e.target.value)}
                        onBlur={handleSaveMetadata}
                        placeholder="Tags separadas por vírgula"
                        className="w-full bg-transparent text-xs text-slate-200 placeholder:text-slate-600 focus:outline-none"
                      />
                    </div>
                    <input
                      type="text"
                      value={editNotes}
                      onChange={(e) => setEditNotes(e.target.value)}
                      onBlur={handleSaveMetadata}
                      placeholder="Notas rápidas (indexadas na busca)..."
                      className="bg-[#0B0D12] border border-white/[0.06] rounded-xl px-3 py-1.5 text-xs text-slate-200 placeholder:text-slate-600 focus:outline-none"
                    />
                  </div>
                )}
              </div>

              <WaveformEditor
                mediaBaseUrl={status.mediaBaseUrl}
                recording={details.recording}
                markers={details.markers}
                chunks={details.chunks}
                previewIntervals={previewIntervals}
                previewSensitivity={previewSensitivity}
                canUndo={details.canUndo}
                seekRequestSec={seekSec}
                selectionRequest={selectionRequest}
                onClearSeek={() => setSeekSec(null)}
                onRecordingEdited={(msg, showUndo) => {
                  refreshList(details.recording.id);
                  showToast(msg, showUndo ? details.recording.id : undefined);
                }}
                onChunksChanged={() => {
                  refreshList(details.recording.id);
                  setChunksDrawerOpen(true);
                }}
                onPreviewAutoChunks={handlePreviewAutoChunks}
                onConfirmPreview={handleConfirmPreview}
                onCancelPreview={() => setPreviewIntervals([])}
                onMarkersChanged={() => loadDetails(details.recording.id)}
              />

              {/* Gaveta recolhível de Recortes salvos (oculta se 0 recortes, recolhida por padrão) */}
              {details.chunks.length > 0 && (
                <div className="bg-[#111520] border border-white/[0.06] rounded-2xl overflow-hidden">
                  <button
                    onClick={() => setChunksDrawerOpen((v) => !v)}
                    className="w-full px-4 py-3 flex items-center justify-between text-xs font-medium text-slate-200 hover:bg-white/[0.02] cursor-pointer"
                  >
                    <span className="flex items-center gap-2">
                      <Scissors className="w-3.5 h-3.5 text-emerald-400" />
                      <span>Recortes salvos ({details.chunks.length})</span>
                    </span>
                    {chunksDrawerOpen ? (
                      <ChevronDown className="w-4 h-4 text-slate-400" />
                    ) : (
                      <ChevronRight className="w-4 h-4 text-slate-400" />
                    )}
                  </button>

                  {chunksDrawerOpen && (
                    <div className="px-4 pb-4 border-t border-white/[0.06] pt-3">
                      <ChunksPanel
                        mediaBaseUrl={status.mediaBaseUrl}
                        totalDuration={details.recording.durationSeconds}
                        chunks={details.chunks}
                        progressMap={transcriptionProgress}
                        onChanged={() => {
                          refreshList(details.recording.id);
                        }}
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
                    </div>
                  )}
                </div>
              )}

              {/* Transcrição sempre visível no espaço principal */}
              <div className="bg-[#111520] border border-white/[0.06] rounded-2xl p-4 space-y-3">
                <div className="flex items-center gap-2 text-xs font-semibold text-slate-300 border-b border-white/[0.06] pb-2.5">
                  <Sparkles className="w-3.5 h-3.5 text-indigo-400" />
                  <span>Transcrição Local</span>
                </div>

                <TranscriptPanel
                  recording={details.recording}
                  transcript={details.transcript}
                  models={init.models}
                  defaultRobustModelId={init.settings.robustModelId}
                  separateSpeakersDefault={init.settings.separateSpeakersDefault}
                  diarizationInstalled={init.diarization.isInstalled}
                  progressInfo={transcriptionProgress[`rec:${details.recording.id}`]}
                  onCancel={() =>
                    bridge.call('cancel_transcription', {
                      recordingId: details.recording.id,
                    })
                  }
                  onSeek={(s) => setSeekSec(s)}
                  onOpenSettings={() => setSettingsOpen(true)}
                  onTranscriptUpdated={() => loadDetails(details.recording.id)}
                />
              </div>
            </>
          ) : (
            <div className="h-full flex flex-col items-center justify-center text-slate-500 space-y-2">
              <Monitor className="w-10 h-10 text-slate-700" />
              <p className="text-sm">
                Selecione uma gravação ou clique nas bolinhas acima para gravar.
              </p>
              <p className="text-xs text-slate-600">
                Os modelos pesados só carregam na memória quando você quiser usar.
              </p>
            </div>
          )}
        </main>
      </div>

      {/* Fantasma visual durante drag para pastas */}
      {dragState?.active && (
        <div
          style={{ left: dragState.x + 12, top: dragState.y + 12 }}
          className="fixed z-50 pointer-events-none px-3 py-1.5 rounded-xl bg-[#181D2B]/95 border border-indigo-400/60 shadow-2xl text-xs text-slate-100 flex items-center gap-2"
        >
          <span className="font-medium truncate max-w-[180px]">Mover: {dragState.title}</span>
          {dragOverFolderId && (
            <span className="px-1.5 py-0.5 rounded bg-indigo-500/30 text-indigo-200 text-[10px]">
              → {init.folders.find((f) => f.id === dragOverFolderId)?.name}
            </span>
          )}
        </div>
      )}

      {/* Toast flutuante */}
      {toast && (
        <div className="fixed bottom-4 right-4 z-50 bg-[#181D2B] border border-white/10 text-slate-100 text-xs px-4 py-2.5 rounded-xl shadow-2xl flex items-center gap-3">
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
    </div>
  );
}
