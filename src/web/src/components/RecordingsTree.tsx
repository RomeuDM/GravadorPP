import React, { useRef, useState } from 'react';
import {
  ChevronDown,
  ChevronRight,
  Copy,
  Download,
  GripVertical,
  Layers,
  Mic,
  Monitor,
  Pause,
  Play,
  Scissors,
  Trash2,
  Volume2,
} from 'lucide-react';
import { ChunkItem, FolderItem, RecordingItem } from '../types';
import { bridge, formatBytes, formatDuration, resolveMediaUrl } from '../bridge';

interface RecordingsTreeProps {
  recordings: RecordingItem[];
  folders: FolderItem[];
  activeFolderId: string;
  selectedId: string | null;
  activeChunkId: string | null;
  draggingRecordingId: string | null;
  expandedIds: Record<string, boolean>;
  mediaBaseUrl: string;
  onSelectRecording: (id: string) => void;
  onSelectChunk: (recordingId: string, chunk: ChunkItem) => void;
  onToggleExpand: (recordingId: string) => void;
  onStartFolderDrag: (e: React.PointerEvent, rec: RecordingItem) => void;
  onExportChunk: (chunk: ChunkItem) => void;
  onCopyChunkFile: (chunk: ChunkItem) => void;
  onDeleteChunk: (chunkId: string) => void;
}

export function RecordingsTree({
  recordings,
  folders,
  activeFolderId,
  selectedId,
  activeChunkId,
  draggingRecordingId,
  expandedIds,
  mediaBaseUrl,
  onSelectRecording,
  onSelectChunk,
  onToggleExpand,
  onStartFolderDrag,
  onExportChunk,
  onCopyChunkFile,
  onDeleteChunk,
}: RecordingsTreeProps) {
  const audioRef = useRef<HTMLAudioElement | null>(null);
  const [playingChunkId, setPlayingChunkId] = useState<string | null>(null);
  const [playingUrl, setPlayingUrl] = useState<string | null>(null);

  function toggleCollapse(e: React.MouseEvent, recId: string) {
    e.stopPropagation();
    onToggleExpand(recId);
  }

  function togglePlayChunk(e: React.MouseEvent, chunk: ChunkItem) {
    e.stopPropagation();
    const url = resolveMediaUrl(mediaBaseUrl, chunk.relativeMediaUrl);
    if (playingChunkId === chunk.id) {
      audioRef.current?.pause();
      setPlayingChunkId(null);
      setPlayingUrl(null);
    } else {
      setPlayingChunkId(chunk.id);
      setPlayingUrl(url);
      setTimeout(() => audioRef.current?.play().catch(() => {}), 30);
    }
  }

  if (recordings.length === 0) {
    return (
      <div className="text-xs text-slate-500 text-center py-12 px-4">
        Nenhuma gravação encontrada.
      </div>
    );
  }

  return (
    <div className="flex-1 overflow-y-auto p-2 space-y-1.5">
      <audio
        ref={audioRef}
        src={playingUrl ?? undefined}
        onEnded={() => {
          setPlayingChunkId(null);
          setPlayingUrl(null);
        }}
      />

      {recordings.map((r) => {
        const selected = selectedId === r.id;
        const chunks = r.chunks || [];
        const hasChunks = chunks.length > 0;
        const isExpanded = hasChunks && Boolean(expandedIds[r.id]);
        const isDragging = draggingRecordingId === r.id;
        const folder = folders.find((f) => f.id === r.folderId);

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
            className={`rounded-xl border transition select-none ${
              selected
                ? 'bg-indigo-600/15 border-indigo-500/40'
                : 'bg-[#11151F] border-white/[0.04] hover:border-slate-700'
            } ${isDragging ? 'opacity-45 ring-1 ring-indigo-400/50' : ''}`}
          >
            {/* Cabeçalho / Card da gravação principal (arrastável para pastas) */}
            <div
              onPointerDown={(e) => onStartFolderDrag(e, r)}
              onClick={() => onSelectRecording(r.id)}
              className="p-2.5 cursor-pointer"
            >
              <div className="flex items-center justify-between gap-1.5">
                <div className="flex items-center gap-1.5 min-w-0">
                  {hasChunks ? (
                    <button
                      type="button"
                      onPointerDown={(e) => e.stopPropagation()}
                      onClick={(e) => toggleCollapse(e, r.id)}
                      title={isExpanded ? 'Recolher chunks' : 'Expandir chunks'}
                      className="p-0.5 rounded text-slate-400 hover:text-slate-100 hover:bg-white/5 cursor-pointer shrink-0"
                    >
                      {isExpanded ? (
                        <ChevronDown className="w-3.5 h-3.5" />
                      ) : (
                        <ChevronRight className="w-3.5 h-3.5" />
                      )}
                    </button>
                  ) : (
                    <span className="w-4 shrink-0" />
                  )}

                  <button
                    type="button"
                    onPointerDown={(e) => e.stopPropagation()}
                    onMouseDown={(e) => {
                      e.preventDefault();
                      e.stopPropagation();
                      bridge.call('start_file_drag', { path: r.filePath }).catch(() => {});
                    }}
                    title="Arrastar arquivo para Explorer, Desktop, Teams..."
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
                    <span className="inline-flex items-center gap-1 text-[10px] text-slate-400 truncate max-w-[90px]">
                      <span
                        className="w-1.5 h-1.5 rounded-full shrink-0"
                        style={{ backgroundColor: folder.color }}
                      />
                      <span className="truncate">{folder.name}</span>
                    </span>
                  )}
                </div>

                <div className="flex items-center gap-1 shrink-0">
                  {hasChunks && (
                    <span className="inline-flex items-center gap-1 px-1.5 py-0.5 rounded bg-slate-800/90 text-slate-300 text-[10px]">
                      <Scissors className="w-2.5 h-2.5 text-indigo-400" />
                      {chunks.length}
                    </span>
                  )}
                  {r.transcriptStatus === 'done' && (
                    <span className="px-1.5 py-0.5 rounded bg-emerald-500/15 text-emerald-300 text-[10px]">
                      Transcrito
                    </span>
                  )}
                </div>
              </div>
            </div>

            {/* Sub-lista agrupada de Chunks do arquivo principal */}
            {isExpanded && (
              <div className="mx-2.5 mb-2.5 ml-4 pl-2.5 border-l border-indigo-500/30 space-y-1">
                {chunks.map((c) => {
                  const isChunkActive = selected && activeChunkId === c.id;
                  const isPlaying = playingChunkId === c.id;
                  const chunkDur = Math.max(0, c.endSeconds - c.startSeconds);

                  return (
                    <div
                      key={c.id}
                      onClick={(e) => {
                        e.stopPropagation();
                        onSelectChunk(r.id, c);
                      }}
                      className={`group flex items-center justify-between gap-1.5 px-2 py-1.5 rounded-lg border transition cursor-pointer ${
                        isChunkActive
                          ? 'bg-indigo-500/20 border-indigo-400/50 text-white'
                          : 'bg-[#0B0E15] border-white/[0.04] hover:border-slate-700/90 text-slate-300'
                      }`}
                    >
                      <div className="flex items-center gap-1.5 min-w-0 flex-1">
                        <button
                          type="button"
                          onPointerDown={(e) => e.stopPropagation()}
                          onMouseDown={(e) => {
                            e.preventDefault();
                            e.stopPropagation();
                            bridge.call('start_file_drag', { path: c.filePath }).catch(() => {});
                          }}
                          title="Arrastar chunk para Explorer, Desktop, Teams..."
                          className="p-0.5 text-slate-600 hover:text-indigo-300 cursor-grab active:cursor-grabbing shrink-0"
                        >
                          <GripVertical className="w-3 h-3" />
                        </button>

                        <button
                          type="button"
                          onPointerDown={(e) => e.stopPropagation()}
                          onClick={(e) => togglePlayChunk(e, c)}
                          title={isPlaying ? 'Pausar chunk' : 'Ouvir chunk'}
                          className="w-5 h-5 rounded-full bg-indigo-500/20 hover:bg-indigo-600 text-indigo-300 hover:text-white flex items-center justify-center shrink-0 cursor-pointer transition"
                        >
                          {isPlaying ? (
                            <Pause className="w-2.5 h-2.5" />
                          ) : (
                            <Play className="w-2.5 h-2.5 ml-0.5" />
                          )}
                        </button>

                        <div className="min-w-0 flex-1">
                          <div className="text-[11px] font-medium truncate text-slate-200">
                            {c.title}
                          </div>
                          <div className="text-[10px] font-mono text-slate-500 truncate">
                            {c.startSeconds.toFixed(1)}s→{c.endSeconds.toFixed(1)}s •{' '}
                            {chunkDur.toFixed(1)}s • {c.format.toUpperCase()}
                          </div>
                        </div>
                      </div>

                      <div
                        className="flex items-center gap-0.5 opacity-0 group-hover:opacity-100 transition shrink-0"
                        onPointerDown={(e) => e.stopPropagation()}
                        onClick={(e) => e.stopPropagation()}
                      >
                        <button
                          type="button"
                          onClick={() => onExportChunk(c)}
                          title="Exportar chunk..."
                          className="p-1 rounded hover:bg-slate-800 text-slate-400 hover:text-indigo-300 cursor-pointer"
                        >
                          <Download className="w-3 h-3" />
                        </button>
                        <button
                          type="button"
                          onClick={() => onCopyChunkFile(c)}
                          title="Copiar arquivo do chunk"
                          className="p-1 rounded hover:bg-slate-800 text-slate-400 hover:text-slate-200 cursor-pointer"
                        >
                          <Copy className="w-3 h-3" />
                        </button>
                        <button
                          type="button"
                          onClick={() => onDeleteChunk(c.id)}
                          title="Excluir chunk"
                          className="p-1 rounded hover:bg-rose-500/20 text-slate-500 hover:text-rose-300 cursor-pointer"
                        >
                          <Trash2 className="w-3 h-3" />
                        </button>
                      </div>
                    </div>
                  );
                })}
              </div>
            )}
          </div>
        );
      })}
    </div>
  );
}
