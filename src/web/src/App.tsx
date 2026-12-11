import React, { useEffect, useMemo, useRef, useState } from 'react';
import {
  Folder,
  FolderPlus,
  Search,
  Settings,
  Trash2,
  ExternalLink,
  Cpu,
  Monitor,
  Sparkles,
  Tag,
  GripVertical,
  Download,
  Copy,
  Power,
  Play,
  Scissors,
  ChevronDown,
  ChevronRight,
  ChevronsDownUp,
  ChevronsUpDown,
  RefreshCw,
  Undo2,
} from 'lucide-react';
import {
  AppSettings,
  ChunkItem,
  DiarizationStatus,
  FolderItem,
  InitState,
  MarkerItem,
  RecordingItem,
  RecordingStatus,
  TranscriptRecord,
  WhisperEngineStatus,
  WhisperModelInfo,
} from './types';
import { bridge, formatBytes, formatDuration } from './bridge';
import { RecorderBar } from './components/RecorderBar';
import { WaveformEditor } from './components/WaveformEditor';
import { TranscriptPanel } from './components/TranscriptPanel';
import { ChunksPanel } from './components/ChunksPanel';
import { RecordingsTree } from './components/RecordingsTree';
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
  const [activeChunkId, setActiveChunkId] = useState<string | null>(null);
  const [expandedIds, setExpandedIds] = useState<Record<string, boolean>>({});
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

  const [activeDetailTab, setActiveDetailTab] = useState<'transcript' | 'chunks'>('transcript');
  const [showMetaFields, setShowMetaFields] = useState(false);

  const [editTitle, setEditTitle] = useState('');
  const [editNotes, setEditNotes] = useState('');
  const [editTags, setEditTags] = useState('');
  const [editFolderId, setEditFolderId] = useState('');
  const [seekSec, setSeekSec] = useState<number | null>(null);

  const [realtimeLiveText, setRealtimeLiveText] = useState('');
  const [transcriptionProgress, setTranscriptionProgress] = useState<
    Record<string, { status: string; message: string }>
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
      bridge.on(
        'transcription_progress',
        (d: { recordingId: string; status: string; message: string }) => {
          setTranscriptionProgress((prev) => ({
            ...prev,
            [d.recordingId]: { status: d.status, message: d.message },
          }));
          if (d.status === 'done') {
            refreshList();
          }
        }
      ),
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
      setActiveChunkId(null);
    } else {
      selectedIdRef.current = null;
      setSelectedId(null);
      setActiveChunkId(null);
      setDetails(null);
    }
  }

  async function loadDetails(recordingId: string) {
    try {
      const res = await bridge.call<typeof details>('get_recording_details', { recordingId });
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
      setDetails(null);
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
      setActiveChunkId(null);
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
    await refreshList();
  }

  async function handleMoveToFolder(recordingId: string, folderId: string) {
    await bridge.call('update_recording', { recordingId, folderId });
    const folderName = init?.folders.find((f) => f.id === folderId)?.name || 'pasta';
    showToast(`Movido para "${folderName}"`);
    await refreshList();
  }

  async function handleDeleteRecording(id: string) {
    if (selectedIdRef.current === id) {
      selectedIdRef.current = null;
      setSelectedId(null);
      setDetails(null);
      setActiveChunkId(null);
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

  async function handleExportChunkFile(chunk: ChunkItem) {
    const savedPath = await bridge.call<string | null>('export_media_file', {
      sourcePath: chunk.filePath,
      suggestedName: chunk.title,
      format: chunk.format,
    });
    if (savedPath) showToast(`Chunk exportado para: ${savedPath}`);
  }

  async function handleCopyChunkFile(chunk: ChunkItem) {
    await bridge.call('copy_file_to_clipboard', { path: chunk.filePath });
    showToast('Arquivo copiado! Cole com Ctrl+V em qualquer pasta ou app.');
  }

  async function handleDeleteChunkFromTree(chunkId: string) {
    await bridge.call('delete_chunk', { chunkId });
    if (activeChunkId === chunkId) setActiveChunkId(null);
    await refreshList();
  }

  async function handleCreateFolder() {
    if (!newFolderName.trim()) return;
    const f = await bridge.call('create_folder', { name: newFolderName.trim() });
    setNewFolderName('');
    setShowNewFolder(false);
    setInit((prev) => (prev ? { ...prev, folders: [...prev.folders, f] } : prev));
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

  const hasRealtimeModel = useMemo(
    () => Boolean(init?.models.some((m) => m.isDownloaded)),
    [init?.models]
  );

  const firstDownloadedModelId = useMemo(
    () =>
      init?.models.find((m) => m.id === init.settings.robustModelId && m.isDownloaded)?.id ||
      init?.models.find((m) => m.isDownloaded)?.id,
    [init?.models, init?.settings.robustModelId]
  );

  const recordingsWithChunks = useMemo(
    () => recordings.filter((r) => (r.chunks?.length || 0) > 0),
    [recordings]
  );

  const allExpanded = useMemo(
    () =>
      recordingsWithChunks.length > 0 &&
      recordingsWithChunks.every((r) => Boolean(expandedIds[r.id])),
    [recordingsWithChunks, expandedIds]
  );

  const totalRecordingsCount = useMemo(
    () => init?.folders.reduce((acc, f) => acc + f.recordingCount, 0) ?? recordings.length,
    [init?.folders, recordings.length]
  );

  if (!init || !status || !whisperEngine) {
    return (
      <div className="h-screen bg-[#0B0D12] text-slate-300 flex items-center justify-center text-sm">
        Carregando GravadorPP Studio...
      </div>
    );
  }

  return (
    <div className="h-screen flex flex-col bg-[#0B0D12] text-slate-100 overflow-hidden">
      <RecorderBar
        status={status}
        audioLevel={audioLevel}
        hasRealtimeModel={hasRealtimeModel}
        onToggleSource={handleToggleSource}
        onStart={handleStartRecording}
        onStop={handleStopRecording}
        onPauseToggle={() => bridge.call('pause_recording')}
        onAddMarker={() => bridge.call('add_marker')}
        onToggleRealtime={(en) => bridge.call('set_realtime_enabled', { enabled: en })}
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

      <div className="flex-1 flex min-h-0">
        {/* Sidebar esquerda: Busca + Pastas (Drag & Drop target) + Status Whisper */}
        <aside className="w-60 border-r border-white/[0.06] bg-[#0E1118] flex flex-col justify-between p-3 shrink-0">
          <div className="space-y-4 overflow-y-auto">
            <div className="relative">
              <Search className="w-3.5 h-3.5 text-slate-500 absolute left-3 top-2.5" />
              <input
                type="text"
                value={searchQuery}
                onChange={(e) => setSearchQuery(e.target.value)}
                placeholder="Buscar áudio, pessoa..."
                className="w-full bg-[#0B0D12] border border-white/[0.06] rounded-xl pl-8 pr-3 py-2 text-xs text-slate-200 placeholder:text-slate-500 focus:outline-none focus:border-indigo-500"
              />
            </div>

            <div className="space-y-1">
              <div className="flex items-center justify-between px-2 text-[11px] font-semibold text-slate-500 uppercase tracking-wider">
                <span>Pastas</span>
                <button
                  onClick={() => setShowNewFolder((v) => !v)}
                  className="hover:text-slate-200 cursor-pointer"
                  title="Nova pasta"
                >
                  <FolderPlus className="w-3.5 h-3.5" />
                </button>
              </div>

              {showNewFolder && (
                <div className="flex gap-1 px-1 py-1">
                  <input
                    type="text"
                    value={newFolderName}
                    onChange={(e) => setNewFolderName(e.target.value)}
                    onKeyDown={(e) => e.key === 'Enter' && handleCreateFolder()}
                    placeholder="Nome da pasta"
                    className="flex-1 bg-[#0B0D12] border border-slate-700 rounded-lg px-2 py-1 text-xs"
                  />
                  <button
                    onClick={handleCreateFolder}
                    className="px-2 py-1 rounded-lg bg-indigo-600 text-xs text-white cursor-pointer"
                  >
                    OK
                  </button>
                </div>
              )}

              <button
                onClick={() => {
                  activeFolderIdRef.current = 'all';
                  setActiveFolderId('all');
                }}
                className={`w-full flex items-center justify-between px-2.5 py-2 rounded-xl text-xs transition cursor-pointer ${
                  activeFolderId === 'all'
                    ? 'bg-indigo-600/20 text-indigo-300 font-medium'
                    : 'text-slate-400 hover:bg-slate-800/50 hover:text-slate-200'
                }`}
              >
                <span className="flex items-center gap-2">
                  <Folder className="w-3.5 h-3.5" />
                  <span>Todas</span>
                </span>
                <span className="text-[10px] text-slate-500 font-mono">
                  {totalRecordingsCount}
                </span>
              </button>

              {init.folders.map((f) => {
                const isDropTarget = Boolean(dragState?.active && dragOverFolderId === f.id);
                return (
                  <div
                    key={f.id}
                    data-folder-drop-id={f.id}
                    className={`group flex items-center justify-between rounded-xl px-2.5 py-2 text-xs transition ${
                      isDropTarget
                        ? 'bg-indigo-500/30 border border-indigo-400 text-white shadow-lg shadow-indigo-500/20 scale-[1.01]'
                        : activeFolderId === f.id
                          ? 'bg-indigo-600/20 text-indigo-300 font-medium border border-transparent'
                          : 'text-slate-400 hover:bg-slate-800/50 hover:text-slate-200 border border-transparent'
                    }`}
                  >
                    <button
                      onClick={() => {
                        activeFolderIdRef.current = f.id;
                        setActiveFolderId(f.id);
                      }}
                      className="flex items-center gap-2 min-w-0 flex-1 text-left cursor-pointer"
                    >
                      <span
                        className="w-2 h-2 rounded-full shrink-0"
                        style={{ backgroundColor: f.color }}
                      />
                      <span className="truncate">{f.name}</span>
                    </button>
                    <div className="flex items-center gap-1 shrink-0">
                      <span className="text-[10px] text-slate-500 font-mono">
                        {f.recordingCount}
                      </span>
                      {f.id !== 'folder-geral' && (
                        <button
                          onClick={() => handleDeleteFolder(f.id)}
                          title="Excluir pasta"
                          className="opacity-0 group-hover:opacity-100 text-slate-500 hover:text-rose-400 cursor-pointer"
                        >
                          <Trash2 className="w-3 h-3" />
                        </button>
                      )}
                    </div>
                  </div>
                );
              })}
              <div className="text-[10px] text-slate-600 px-2 pt-1">
                Arraste gravações para uma pasta para organizar.
              </div>
            </div>
          </div>

          <div className="space-y-2 pt-3 border-t border-white/[0.06]">
            {/* Card compacto de status Whisper + carregar/descarregar */}
            <div className="bg-[#0B0D12] border border-white/[0.06] rounded-xl p-2.5 text-[11px] space-y-2 text-slate-400">
              <div className="flex items-center justify-between gap-1">
                <div className="flex items-center gap-1.5 text-slate-200 font-medium min-w-0">
                  <Cpu className="w-3.5 h-3.5 text-indigo-400 shrink-0" />
                  <span className="truncate">{init.hardware.recommendedVideoEncoder}</span>
                </div>
                {init.hardware.hasVulkan && (
                  <span className="text-[10px] px-1.5 py-0.2 rounded bg-emerald-500/15 text-emerald-300 shrink-0">
                    Vulkan
                  </span>
                )}
              </div>

              <div className="flex items-center justify-between gap-1.5">
                <div className="flex items-center gap-1.5 min-w-0">
                  <span
                    className={`w-2 h-2 rounded-full shrink-0 ${
                      whisperEngine.state === 'ready'
                        ? 'bg-emerald-400'
                        : whisperEngine.state === 'loading'
                          ? 'bg-amber-400 animate-pulse'
                          : 'bg-slate-600'
                    }`}
                  />
                  <span className="truncate text-[11px]">
                    {whisperEngine.state === 'ready'
                      ? whisperEngine.loadedModelId
                      : 'Modelo descarregado'}
                  </span>
                </div>

                {whisperEngine.state === 'ready' ? (
                  <button
                    onClick={() => bridge.call('unload_whisper')}
                    title="Descarregar modelo da RAM"
                    className="p-1 rounded bg-rose-500/15 hover:bg-rose-500/30 text-rose-300 cursor-pointer shrink-0"
                  >
                    <Power className="w-3 h-3" />
                  </button>
                ) : (
                  firstDownloadedModelId && (
                    <button
                      onClick={() =>
                        bridge.call('warmup_whisper', { modelId: firstDownloadedModelId })
                      }
                      title={`Carregar ${firstDownloadedModelId}`}
                      className="p-1 rounded bg-indigo-500/15 hover:bg-indigo-500/30 text-indigo-300 cursor-pointer shrink-0"
                    >
                      <Play className="w-3 h-3" />
                    </button>
                  )
                )}
              </div>
            </div>

            <button
              onClick={() => setSettingsOpen(true)}
              className="w-full flex items-center justify-center gap-2 px-3 py-2 rounded-xl bg-slate-800/70 hover:bg-slate-700/80 text-xs font-medium text-slate-200 transition cursor-pointer"
            >
              <Settings className="w-3.5 h-3.5" />
              <span>Modelos & Ajustes</span>
            </button>
          </div>
        </aside>

        {/* Lista agrupada de gravações + chunks */}
        <section className="w-80 border-r border-white/[0.06] bg-[#0D1017] flex flex-col min-h-0 shrink-0">
          <div className="px-3.5 py-2.5 border-b border-white/[0.06] flex items-center justify-between gap-2">
            <span className="text-xs font-semibold text-slate-300">
              Gravações ({recordings.length})
            </span>
            <div className="flex items-center gap-1">
              <button
                type="button"
                disabled={recordingsWithChunks.length === 0}
                onClick={() => {
                  if (allExpanded) {
                    setExpandedIds({});
                  } else {
                    setExpandedIds(
                      Object.fromEntries(recordingsWithChunks.map((r) => [r.id, true]))
                    );
                  }
                }}
                title={allExpanded ? 'Retrair todos os chunks' : 'Expandir todos os chunks'}
                className={`inline-flex items-center gap-1 px-2 py-1 rounded-lg text-[11px] transition ${
                  recordingsWithChunks.length === 0
                    ? 'text-slate-600 opacity-40 cursor-not-allowed'
                    : 'text-slate-300 bg-white/[0.04] hover:bg-white/[0.08] cursor-pointer'
                }`}
              >
                {allExpanded ? (
                  <>
                    <ChevronsDownUp className="w-3.5 h-3.5 text-indigo-400" />
                    <span>Retrair</span>
                  </>
                ) : (
                  <>
                    <ChevronsUpDown className="w-3.5 h-3.5 text-indigo-400" />
                    <span>Expandir</span>
                  </>
                )}
              </button>
              <button
                type="button"
                onClick={() => refreshList()}
                title="Sincronizar pastas e arquivos"
                className="p-1.5 rounded-lg text-slate-400 hover:text-slate-100 hover:bg-white/[0.06] cursor-pointer transition"
              >
                <RefreshCw className="w-3.5 h-3.5" />
              </button>
            </div>
          </div>
          <RecordingsTree
            recordings={recordings}
            folders={init.folders}
            activeFolderId={activeFolderId}
            selectedId={selectedId}
            activeChunkId={activeChunkId}
            draggingRecordingId={dragState?.active ? dragState.recId : null}
            expandedIds={expandedIds}
            mediaBaseUrl={status.mediaBaseUrl}
            onSelectRecording={(id) => {
              if (justDraggedRef.current) return;
              selectedIdRef.current = id;
              setSelectedId(id);
              setActiveChunkId(null);
            }}
            onSelectChunk={(recordingId, chunk) => {
              if (justDraggedRef.current) return;
              selectedIdRef.current = recordingId;
              setSelectedId(recordingId);
              setActiveChunkId(chunk.id);
              setActiveDetailTab('chunks');
              setSelectionRequest({
                recordingId,
                start: chunk.startSeconds,
                end: chunk.endSeconds,
                key: Date.now(),
              });
            }}
            onToggleExpand={(recId) =>
              setExpandedIds((prev) => ({ ...prev, [recId]: !prev[recId] }))
            }
            onStartFolderDrag={handleStartFolderDrag}
            onExportChunk={handleExportChunkFile}
            onCopyChunkFile={handleCopyChunkFile}
            onDeleteChunk={handleDeleteChunkFromTree}
          />
        </section>

        {/* Área principal de detalhes */}
        <main className="flex-1 overflow-y-auto p-5 space-y-4">
          {details ? (
            <>
              {/* Header limpo da gravação + ações de exportação e drag-out */}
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
                      title="Segure e arraste o arquivo direto para o Explorer, Desktop, Teams, etc."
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
                  setActiveDetailTab('chunks');
                }}
              />

              {/* Painel unificado em abas: Transcrição | Chunks */}
              <div className="bg-[#111520] border border-white/[0.06] rounded-2xl p-4 space-y-4">
                <div className="flex items-center gap-2 border-b border-white/[0.06] pb-3">
                  <button
                    onClick={() => setActiveDetailTab('transcript')}
                    className={`flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-xs font-medium transition cursor-pointer ${
                      activeDetailTab === 'transcript'
                        ? 'bg-indigo-600 text-white'
                        : 'text-slate-400 hover:text-slate-200 bg-[#0B0D12]'
                    }`}
                  >
                    <Sparkles className="w-3.5 h-3.5" />
                    <span>Transcrição</span>
                  </button>
                  <button
                    onClick={() => setActiveDetailTab('chunks')}
                    className={`flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-xs font-medium transition cursor-pointer ${
                      activeDetailTab === 'chunks'
                        ? 'bg-indigo-600 text-white'
                        : 'text-slate-400 hover:text-slate-200 bg-[#0B0D12]'
                    }`}
                  >
                    <Scissors className="w-3.5 h-3.5" />
                    <span>Chunks ({details.chunks.length})</span>
                  </button>
                </div>

                {activeDetailTab === 'transcript' ? (
                  <TranscriptPanel
                    recording={details.recording}
                    transcript={details.transcript}
                    models={init.models}
                    defaultRobustModelId={init.settings.robustModelId}
                    separateSpeakersDefault={init.settings.separateSpeakersDefault}
                    diarizationInstalled={init.diarization.isInstalled}
                    progressInfo={transcriptionProgress[details.recording.id]}
                    onSeek={(s) => setSeekSec(s)}
                    onOpenSettings={() => setSettingsOpen(true)}
                    onTranscriptUpdated={() => loadDetails(details.recording.id)}
                  />
                ) : (
                  <ChunksPanel
                    mediaBaseUrl={status.mediaBaseUrl}
                    totalDuration={details.recording.durationSeconds}
                    chunks={details.chunks}
                    onChanged={() => {
                      refreshList(details.recording.id);
                    }}
                    onTranscribeChunk={(chunkId) => {
                      bridge.call('transcribe_recording', {
                        recordingId: details.recording.id,
                        chunkId,
                        modelId: init.settings.robustModelId,
                      });
                      showToast('Chunk enviado para transcrição local.');
                    }}
                    onNotify={(msg) => showToast(msg)}
                  />
                )}
              </div>
            </>
          ) : (
            <div className="h-full flex flex-col items-center justify-center text-slate-500 space-y-2">
              <Monitor className="w-10 h-10 text-slate-700" />
              <p className="text-sm">Selecione uma gravação ou clique nas bolinhas acima para gravar.</p>
              <p className="text-xs text-slate-600">
                Os modelos Whisper pesados só carregam na RAM quando você quiser usá-los.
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
        models={init.models}
        diarization={init.diarization}
        downloadProgress={downloadProgress}
        diarizationProgress={diarizationProgress}
        onSaveSettings={handleSaveSettings}
        onModelsUpdated={(models) =>
          setInit((prev) => (prev ? { ...prev, models } : prev))
        }
      />
    </div>
  );
}
