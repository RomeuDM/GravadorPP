import { useRef, useState } from 'react';
import {
  Play,
  Pause,
  GripVertical,
  Download,
  Copy,
  Sparkles,
  Trash2,
  Check,
  Scissors,
  X,
} from 'lucide-react';
import { ChunkItem, TranscriptionProgress } from '../types';
import { bridge, formatBytes, resolveMediaUrl } from '../bridge';

interface ChunksPanelProps {
  mediaBaseUrl: string;
  totalDuration: number;
  chunks: ChunkItem[];
  progressMap: Record<string, TranscriptionProgress>;
  onChanged: () => void;
  onTranscribeChunk: (chunkId: string) => void;
  onCancelChunkTranscription: (chunkId: string) => void;
  onSelectChunkRange?: (chunk: ChunkItem) => void;
  onNotify: (msg: string) => void;
}

export function ChunksPanel({
  mediaBaseUrl,
  totalDuration,
  chunks,
  progressMap,
  onChanged,
  onTranscribeChunk,
  onCancelChunkTranscription,
  onSelectChunkRange,
  onNotify,
}: ChunksPanelProps) {
  const audioRef = useRef<HTMLAudioElement | null>(null);
  const [playingUrl, setPlayingUrl] = useState<string | null>(null);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [editTitle, setEditTitle] = useState('');

  function togglePlay(chunk: ChunkItem) {
    const url = resolveMediaUrl(mediaBaseUrl, chunk.relativeMediaUrl);
    if (playingUrl === url) {
      audioRef.current?.pause();
      setPlayingUrl(null);
    } else {
      setPlayingUrl(url);
      setTimeout(() => audioRef.current?.play().catch(() => {}), 30);
    }
  }

  async function saveTitle(chunkId: string) {
    if (!editTitle.trim()) {
      setEditingId(null);
      return;
    }
    await bridge.call('rename_chunk', { chunkId, title: editTitle.trim() });
    setEditingId(null);
    onChanged();
  }

  async function handleExport(chunk: ChunkItem) {
    const savedPath = await bridge.call<string | null>('export_media_file', {
      sourcePath: chunk.filePath,
      suggestedName: chunk.title,
      format: chunk.format,
    });
    if (savedPath) onNotify(`Chunk exportado para: ${savedPath}`);
  }

  async function handleCopyFile(chunk: ChunkItem) {
    await bridge.call('copy_file_to_clipboard', { path: chunk.filePath });
    onNotify('Arquivo copiado! Cole com Ctrl+V em qualquer pasta ou app.');
  }

  async function handleDelete(chunkId: string) {
    await bridge.call('delete_chunk', { chunkId });
    onChanged();
  }

  if (chunks.length === 0) {
    return (
      <div className="text-xs text-slate-500 py-8 text-center border border-dashed border-white/[0.06] rounded-xl space-y-1">
        <Scissors className="w-5 h-5 mx-auto text-slate-600 mb-1" />
        <p>Nenhum chunk salvo ainda.</p>
        <p className="text-[11px] text-slate-600">
          Arraste na waveform acima e clique em <strong className="text-slate-300">Salvar Chunk</strong> ou use <strong className="text-slate-300">Auto</strong>.
        </p>
      </div>
    );
  }

  return (
    <div className="space-y-2">
      <audio
        ref={audioRef}
        src={playingUrl ?? undefined}
        onEnded={() => setPlayingUrl(null)}
      />

      {chunks.map((c) => {
        const url = resolveMediaUrl(mediaBaseUrl, c.relativeMediaUrl);
        const isPlaying = playingUrl === url;
        const dur = Math.max(0.1, totalDuration);
        const leftPct = Math.min(100, (c.startSeconds / dur) * 100);
        const widthPct = Math.max(3, Math.min(100 - leftPct, ((c.endSeconds - c.startSeconds) / dur) * 100));
        const prog = progressMap[`chunk:${c.id}`];
        const effStatus = prog?.status || c.transcriptStatus;
        const isBusy =
          effStatus === 'queued' || effStatus === 'running' || effStatus === 'cancelling';
        const pct = Math.max(2, Math.min(100, prog?.percent ?? (effStatus === 'queued' ? 2 : 10)));

        return (
          <div
            key={c.id}
            onClick={() => onSelectChunkRange?.(c)}
            className="bg-[#0B0D12] border border-white/[0.06] hover:border-slate-700/80 rounded-xl p-3 space-y-2 transition cursor-pointer"
          >
            <div className="flex items-center justify-between gap-2">
              <div className="flex items-center gap-2 min-w-0 flex-1">
                <button
                  onMouseDown={(e) => {
                    e.preventDefault();
                    bridge.call('start_file_drag', { path: c.filePath }).catch(() => {});
                  }}
                  title="Segure e arraste para o Explorer, Desktop, Teams, etc."
                  className="p-1 text-slate-500 hover:text-indigo-300 cursor-grab active:cursor-grabbing shrink-0"
                >
                  <GripVertical className="w-4 h-4" />
                </button>

                <button
                  onClick={() => togglePlay(c)}
                  className="w-7 h-7 rounded-full bg-indigo-600/20 hover:bg-indigo-600 text-indigo-300 hover:text-white flex items-center justify-center transition shrink-0 cursor-pointer"
                  title={isPlaying ? 'Pausar' : 'Ouvir chunk'}
                >
                  {isPlaying ? <Pause className="w-3.5 h-3.5" /> : <Play className="w-3.5 h-3.5 ml-0.5" />}
                </button>

                <div className="min-w-0 flex-1">
                  {editingId === c.id ? (
                    <div className="flex items-center gap-1">
                      <input
                        autoFocus
                        value={editTitle}
                        onChange={(e) => setEditTitle(e.target.value)}
                        onKeyDown={(e) => {
                          if (e.key === 'Enter') saveTitle(c.id);
                          if (e.key === 'Escape') setEditingId(null);
                        }}
                        className="bg-[#121621] border border-indigo-500 rounded px-2 py-0.5 text-xs text-slate-100 w-56 focus:outline-none"
                      />
                      <button
                        onClick={() => saveTitle(c.id)}
                        className="text-emerald-400 hover:text-emerald-300 cursor-pointer"
                      >
                        <Check className="w-3.5 h-3.5" />
                      </button>
                    </div>
                  ) : (
                    <button
                      onClick={() => {
                        setEditingId(c.id);
                        setEditTitle(c.title);
                      }}
                      title="Clique para renomear"
                      className="text-left text-xs font-medium text-slate-100 hover:text-indigo-300 truncate block max-w-full cursor-pointer"
                    >
                      {c.title}
                    </button>
                  )}

                  <div className="text-[11px] text-slate-500 font-mono">
                    {c.startSeconds.toFixed(1)}s – {c.endSeconds.toFixed(1)}s •{' '}
                    {(c.endSeconds - c.startSeconds).toFixed(1)}s • {c.format.toUpperCase()} •{' '}
                    {formatBytes(c.sizeBytes)}
                  </div>
                </div>
              </div>

              <div className="flex items-center gap-1 shrink-0" onClick={(e) => e.stopPropagation()}>
                <button
                  onClick={() => handleExport(c)}
                  className="p-1.5 rounded-lg bg-slate-800/70 hover:bg-slate-700 text-slate-300 cursor-pointer"
                  title="Salvar em outra pasta..."
                >
                  <Download className="w-3.5 h-3.5" />
                </button>
                <button
                  onClick={() => handleCopyFile(c)}
                  className="p-1.5 rounded-lg bg-slate-800/70 hover:bg-slate-700 text-slate-300 cursor-pointer"
                  title="Copiar arquivo (Ctrl+V)"
                >
                  <Copy className="w-3.5 h-3.5" />
                </button>
                {isBusy ? (
                  <button
                    onClick={() => onCancelChunkTranscription(c.id)}
                    className="inline-flex items-center gap-1 px-2 py-1 rounded-lg bg-rose-500/20 hover:bg-rose-500/35 border border-rose-500/30 text-rose-300 text-[11px] font-medium cursor-pointer"
                    title="Cancelar transcrição deste recorte"
                  >
                    <X className="w-3 h-3" />
                    <span>Cancelar</span>
                  </button>
                ) : (
                  <button
                    onClick={() => onTranscribeChunk(c.id)}
                    className="p-1.5 rounded-lg bg-indigo-500/15 hover:bg-indigo-500/30 text-indigo-300 cursor-pointer"
                    title="Transcrever este recorte"
                  >
                    <Sparkles className="w-3.5 h-3.5" />
                  </button>
                )}
                <button
                  onClick={() => handleDelete(c.id)}
                  className="p-1.5 rounded-lg bg-slate-800/70 hover:bg-rose-600/30 text-slate-400 hover:text-rose-300 cursor-pointer"
                  title="Excluir recorte"
                >
                  <Trash2 className="w-3.5 h-3.5" />
                </button>
              </div>
            </div>

            {isBusy && (
              <div className="space-y-1 bg-[#111520] border border-indigo-500/25 rounded-lg px-2.5 py-2">
                <div className="flex items-center justify-between text-[11px] text-indigo-300">
                  <span className="truncate">{prog?.message || 'Transcrevendo recorte...'}</span>
                  <span className="font-mono shrink-0 ml-2">{pct}%</span>
                </div>
                <div className="h-1.5 w-full bg-slate-800 rounded-full overflow-hidden">
                  <div
                    className="h-full bg-indigo-500 transition-all duration-200"
                    style={{ width: `${pct}%` }}
                  />
                </div>
              </div>
            )}

            {/* Mini-barra indicando posição do recorte na linha do tempo */}
            <div className="h-1 w-full bg-slate-800/80 rounded-full overflow-hidden relative">
              <div
                className="absolute top-0 bottom-0 bg-indigo-500/80 rounded-full"
                style={{ left: `${leftPct}%`, width: `${widthPct}%` }}
              />
            </div>

            {c.transcriptText && (
              <div className="text-[11px] text-slate-400 bg-[#111520] rounded-lg px-2.5 py-1.5 leading-relaxed">
                {c.transcriptText}
              </div>
            )}
          </div>
        );
      })}
    </div>
  );
}
