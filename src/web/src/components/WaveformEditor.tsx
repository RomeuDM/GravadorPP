import React, { useEffect, useRef, useState } from 'react';
import {
  Scissors,
  Wand2,
  Flag,
  Play,
  Pause,
  Crop,
  Eraser,
  Sparkles,
  Undo2,
  Plus,
} from 'lucide-react';
import { MarkerItem, RecordingItem } from '../types';
import { bridge, formatDuration, resolveMediaUrl } from '../bridge';

interface WaveformEditorProps {
  mediaBaseUrl: string;
  recording: RecordingItem;
  markers: MarkerItem[];
  canUndo: boolean;
  seekRequestSec: number | null;
  selectionRequest?: { recordingId: string; start: number; end: number; key: number } | null;
  onClearSeek: () => void;
  onRecordingEdited: (msg: string, showUndo?: boolean) => void;
  onChunksChanged: () => void;
}

export function WaveformEditor({
  mediaBaseUrl,
  recording,
  markers,
  canUndo,
  seekRequestSec,
  selectionRequest,
  onClearSeek,
  onRecordingEdited,
  onChunksChanged,
}: WaveformEditorProps) {
  const mediaRef = useRef<HTMLVideoElement | HTMLAudioElement | null>(null);
  const canvasRef = useRef<HTMLCanvasElement | null>(null);

  const [peaks, setPeaks] = useState<number[]>([]);
  const [duration, setDuration] = useState<number>(recording.durationSeconds || 0);
  const [currentTime, setCurrentTime] = useState(0);
  const [isPlaying, setIsPlaying] = useState(false);

  const [selStart, setSelStart] = useState<number>(0);
  const [selEnd, setSelEnd] = useState<number>(0);
  const [isDragging, setIsDragging] = useState(false);
  const [playSelectionEnd, setPlaySelectionEnd] = useState<number | null>(null);
  const dragOriginRef = useRef<number>(0);

  const [cutFormat, setCutFormat] = useState<'wav' | 'mp3' | 'opus' | 'mp4'>(
    recording.mode === 'screen' ? 'mp4' : 'wav'
  );
  const [busyAction, setBusyAction] = useState<string | null>(null);
  const [cacheBust, setCacheBust] = useState<number>(Date.now());
  const selectionRequestRef = useRef(selectionRequest ?? null);

  useEffect(() => {
    selectionRequestRef.current = selectionRequest ?? null;
    if (selectionRequest && selectionRequest.recordingId === recording.id) {
      const d = Math.max(duration, recording.durationSeconds, selectionRequest.end);
      setSelStart(Math.max(0, Math.min(selectionRequest.start, d)));
      setSelEnd(Math.max(0, Math.min(selectionRequest.end, d)));
    }
  }, [selectionRequest, recording.id]);

  useEffect(() => {
    setCurrentTime(0);
    setIsPlaying(false);
    setPlaySelectionEnd(null);
    setCutFormat(recording.mode === 'screen' ? 'mp4' : 'wav');
    setCacheBust(Date.now());

    bridge
      .call<{ peaks: number[]; durationSeconds: number }>('get_waveform', {
        recordingId: recording.id,
      })
      .then((res) => {
        setPeaks(res.peaks || []);
        const d = res.durationSeconds || recording.durationSeconds;
        setDuration(d);
        const req = selectionRequestRef.current;
        if (req && req.recordingId === recording.id) {
          setSelStart(Math.max(0, Math.min(req.start, d)));
          setSelEnd(Math.max(0, Math.min(req.end, d)));
        } else {
          setSelStart(0);
          setSelEnd(Math.round(d * 100) / 100);
        }
      })
      .catch(() => {
        setPeaks([]);
      });
  }, [recording.id, recording.durationSeconds, recording.sizeBytes]);

  useEffect(() => {
    if (seekRequestSec !== null && mediaRef.current) {
      mediaRef.current.currentTime = seekRequestSec;
      mediaRef.current.play().catch(() => {});
      setPlaySelectionEnd(null);
      setIsPlaying(true);
      onClearSeek();
    }
  }, [seekRequestSec]);

  useEffect(() => {
    drawWaveform();
  }, [peaks, currentTime, duration, selStart, selEnd, markers]);

  function drawWaveform() {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;

    const w = canvas.width;
    const h = canvas.height;
    ctx.clearRect(0, 0, w, h);

    ctx.fillStyle = '#090B10';
    ctx.fillRect(0, 0, w, h);

    // Região selecionada + alças
    if (duration > 0 && selEnd > selStart) {
      const x1 = (selStart / duration) * w;
      const x2 = (selEnd / duration) * w;
      ctx.fillStyle = 'rgba(99, 102, 241, 0.14)';
      ctx.fillRect(x1, 0, Math.max(2, x2 - x1), h);

      ctx.fillStyle = 'rgba(129, 140, 248, 0.85)';
      ctx.fillRect(x1, 0, 2, h);
      ctx.fillRect(Math.max(0, x2 - 2), 0, 2, h);
    }

    const count = peaks.length || 140;
    const barW = Math.max(1.5, w / count - 1);
    const playRatio = duration > 0 ? currentTime / duration : 0;

    for (let i = 0; i < count; i++) {
      const val = peaks[i] ?? 0.06;
      const barH = Math.max(4, val * (h - 18));
      const x = (i / count) * w;
      const y = (h - barH) / 2;
      const ratio = i / count;
      const inSel =
        duration > 0 && ratio * duration >= selStart && ratio * duration <= selEnd;

      if (ratio <= playRatio) {
        ctx.fillStyle = '#818cf8';
      } else if (inSel) {
        ctx.fillStyle = '#4f46e5';
      } else {
        ctx.fillStyle = '#242b3d';
      }
      ctx.fillRect(x, y, barW, barH);
    }

    if (duration > 0) {
      markers.forEach((m) => {
        const mx = (m.timeSeconds / duration) * w;
        ctx.strokeStyle = '#f59e0b';
        ctx.lineWidth = 1.5;
        ctx.beginPath();
        ctx.moveTo(mx, 0);
        ctx.lineTo(mx, h);
        ctx.stroke();

        ctx.fillStyle = '#f59e0b';
        ctx.beginPath();
        ctx.arc(mx, 7, 3.5, 0, Math.PI * 2);
        ctx.fill();
      });

      const px = playRatio * w;
      ctx.strokeStyle = '#f43f5e';
      ctx.lineWidth = 2;
      ctx.beginPath();
      ctx.moveTo(px, 0);
      ctx.lineTo(px, h);
      ctx.stroke();
    }
  }

  function pointerToTime(e: React.MouseEvent<HTMLCanvasElement>): number {
    const rect = e.currentTarget.getBoundingClientRect();
    const ratio = Math.min(1, Math.max(0, (e.clientX - rect.left) / rect.width));
    return Math.round(ratio * duration * 100) / 100;
  }

  function handleMouseDown(e: React.MouseEvent<HTMLCanvasElement>) {
    if (duration <= 0) return;
    const t = pointerToTime(e);
    dragOriginRef.current = t;
    setIsDragging(true);
    setSelStart(t);
    setSelEnd(t);
  }

  function handleMouseMove(e: React.MouseEvent<HTMLCanvasElement>) {
    if (!isDragging || duration <= 0) return;
    const t = pointerToTime(e);
    setSelStart(Math.min(dragOriginRef.current, t));
    setSelEnd(Math.max(dragOriginRef.current, t));
  }

  function handleMouseUp(e: React.MouseEvent<HTMLCanvasElement>) {
    if (!isDragging) return;
    setIsDragging(false);
    const t = pointerToTime(e);
    if (Math.abs(t - dragOriginRef.current) < 0.12) {
      if (mediaRef.current) {
        mediaRef.current.currentTime = t;
        setCurrentTime(t);
      }
      setSelStart(0);
      setSelEnd(Math.round(duration * 100) / 100);
    }
  }

  function togglePlay() {
    const el = mediaRef.current;
    if (!el) return;
    setPlaySelectionEnd(null);
    if (el.paused) {
      el.play().catch(() => {});
      setIsPlaying(true);
    } else {
      el.pause();
      setIsPlaying(false);
    }
  }

  function playSelection() {
    const el = mediaRef.current;
    if (!el || selEnd <= selStart + 0.1) return;
    el.currentTime = selStart;
    setPlaySelectionEnd(selEnd);
    el.play().catch(() => {});
    setIsPlaying(true);
  }

  function handleTimeUpdate(t: number) {
    setCurrentTime(t);
    if (playSelectionEnd !== null && t >= playSelectionEnd) {
      mediaRef.current?.pause();
      setPlaySelectionEnd(null);
      setIsPlaying(false);
    }
  }

  const hasSubSelection = duration > 0 && (selStart > 0.15 || selEnd < duration - 0.15) && selEnd - selStart > 0.2;
  const selLen = Math.max(0, selEnd - selStart);

  async function handleTrimKeep() {
    if (!hasSubSelection) return;
    setBusyAction('trim');
    try {
      await bridge.call('trim_recording', {
        recordingId: recording.id,
        startSeconds: selStart,
        endSeconds: selEnd,
      });
      onRecordingEdited('Gravação aparada para manter apenas a seleção.', true);
    } finally {
      setBusyAction(null);
    }
  }

  async function handleCutOut() {
    if (!hasSubSelection) return;
    setBusyAction('cutout');
    try {
      await bridge.call('cut_out_recording', {
        recordingId: recording.id,
        startSeconds: selStart,
        endSeconds: selEnd,
      });
      onRecordingEdited('Trecho selecionado removido da gravação.', true);
    } finally {
      setBusyAction(null);
    }
  }

  async function handleCleanSilence() {
    setBusyAction('silence');
    try {
      await bridge.call('trim_silence_edges', { recordingId: recording.id });
      onRecordingEdited('Silêncio das pontas removido.', true);
    } finally {
      setBusyAction(null);
    }
  }

  async function handleUndo() {
    setBusyAction('undo');
    try {
      await bridge.call('undo_last_edit', { recordingId: recording.id });
      onRecordingEdited('Última edição desfeita.', false);
    } finally {
      setBusyAction(null);
    }
  }

  async function handleSaveChunk() {
    if (selEnd <= selStart + 0.1) return;
    setBusyAction('chunk');
    try {
      await bridge.call('cut_chunk', {
        recordingId: recording.id,
        startSeconds: selStart,
        endSeconds: selEnd,
        format: cutFormat,
      });
      onChunksChanged();
      onRecordingEdited(`Chunk salvo (${selStart.toFixed(1)}s – ${selEnd.toFixed(1)}s).`, false);
    } finally {
      setBusyAction(null);
    }
  }

  async function handleAutoChunk() {
    setBusyAction('auto');
    try {
      await bridge.call('auto_chunk_silence', { recordingId: recording.id });
      onChunksChanged();
      onRecordingEdited('Chunks gerados automaticamente por silêncio.', false);
    } finally {
      setBusyAction(null);
    }
  }

  async function handleSplitMarkers() {
    setBusyAction('markers');
    try {
      await bridge.call('split_by_markers', { recordingId: recording.id });
      onChunksChanged();
      onRecordingEdited('Chunks gerados pelos marcadores.', false);
    } finally {
      setBusyAction(null);
    }
  }

  const isVideo = recording.mode === 'screen';
  const mediaSrc = `${resolveMediaUrl(mediaBaseUrl, recording.relativeMediaUrl)}?v=${cacheBust}`;

  return (
    <div className="bg-[#111520] border border-white/[0.06] rounded-2xl p-4 space-y-3">
      {isVideo ? (
        <video
          ref={mediaRef as React.RefObject<HTMLVideoElement>}
          src={mediaSrc}
          controls
          onTimeUpdate={(e) => handleTimeUpdate(e.currentTarget.currentTime)}
          onPlay={() => setIsPlaying(true)}
          onPause={() => setIsPlaying(false)}
          className="w-full max-h-56 rounded-xl bg-black border border-white/[0.06]"
        />
      ) : (
        <audio
          ref={mediaRef as React.RefObject<HTMLAudioElement>}
          src={mediaSrc}
          onTimeUpdate={(e) => handleTimeUpdate(e.currentTarget.currentTime)}
          onPlay={() => setIsPlaying(true)}
          onPause={() => setIsPlaying(false)}
          onEnded={() => setIsPlaying(false)}
        />
      )}

      {/* Barra superior da waveform */}
      <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
        <div className="flex items-center gap-2">
          <button
            onClick={togglePlay}
            className="w-8 h-8 rounded-full bg-indigo-600 hover:bg-indigo-500 text-white flex items-center justify-center transition cursor-pointer"
          >
            {isPlaying ? <Pause className="w-3.5 h-3.5" /> : <Play className="w-3.5 h-3.5 ml-0.5" />}
          </button>
          <span className="font-mono text-slate-200">
            {formatDuration(currentTime)} <span className="text-slate-600">/</span>{' '}
            {formatDuration(duration)}
          </span>
          {hasSubSelection && (
            <button
              onClick={playSelection}
              className="px-2.5 py-1 rounded-full bg-indigo-500/15 hover:bg-indigo-500/25 border border-indigo-500/30 text-indigo-300 text-[11px] font-medium transition cursor-pointer"
            >
              Ouvir trecho ({selLen.toFixed(1)}s)
            </button>
          )}
        </div>

        <span className="text-[11px] text-slate-400">
          Seleção:{' '}
          <strong className="text-indigo-300 font-mono">
            {selStart.toFixed(1)}s → {selEnd.toFixed(1)}s
          </strong>{' '}
          <span className="text-slate-600">(arraste para marcar)</span>
        </span>
      </div>

      {/* Canvas waveform */}
      <canvas
        ref={canvasRef}
        width={900}
        height={92}
        onMouseDown={handleMouseDown}
        onMouseMove={handleMouseMove}
        onMouseUp={handleMouseUp}
        onMouseLeave={() => setIsDragging(false)}
        className="w-full h-[92px] rounded-xl border border-white/[0.06] cursor-crosshair"
      />

      {/* Ações rápidas de corte e extração */}
      <div className="flex flex-wrap items-center justify-between gap-2 pt-1">
        <div className="flex flex-wrap items-center gap-1.5">
          <button
            disabled={busyAction !== null || !hasSubSelection}
            onClick={handleTrimKeep}
            title="Corta fora o antes e o depois, mantendo só o trecho selecionado"
            className="flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg bg-slate-800/80 hover:bg-indigo-600/30 disabled:opacity-40 text-slate-200 text-xs font-medium transition cursor-pointer"
          >
            <Crop className="w-3.5 h-3.5 text-indigo-400" />
            <span>Manter seleção</span>
          </button>

          <button
            disabled={busyAction !== null || !hasSubSelection}
            onClick={handleCutOut}
            title="Remove a parte selecionada (inútil) e junta o restante"
            className="flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg bg-slate-800/80 hover:bg-rose-600/25 disabled:opacity-40 text-slate-200 text-xs font-medium transition cursor-pointer"
          >
            <Scissors className="w-3.5 h-3.5 text-rose-400" />
            <span>Remover seleção</span>
          </button>

          <button
            disabled={busyAction !== null}
            onClick={handleCleanSilence}
            title="Remove silêncio morto no início e no fim automaticamente"
            className="flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg bg-slate-800/80 hover:bg-emerald-600/20 disabled:opacity-40 text-slate-200 text-xs font-medium transition cursor-pointer"
          >
            <Eraser className="w-3.5 h-3.5 text-emerald-400" />
            <span>Limpar silêncio</span>
          </button>

          {canUndo && (
            <button
              disabled={busyAction !== null}
              onClick={handleUndo}
              className="flex items-center gap-1 px-2.5 py-1.5 rounded-lg bg-amber-500/15 hover:bg-amber-500/25 border border-amber-500/30 text-amber-300 text-xs font-medium transition cursor-pointer"
            >
              <Undo2 className="w-3.5 h-3.5" />
              <span>Desfazer</span>
            </button>
          )}
        </div>

        <div className="flex flex-wrap items-center gap-1.5">
          <div className="flex items-center bg-[#090B10] border border-white/[0.06] rounded-lg overflow-hidden">
            <select
              value={cutFormat}
              onChange={(e) => setCutFormat(e.target.value as any)}
              className="bg-transparent px-2 py-1.5 text-[11px] text-slate-300 focus:outline-none"
            >
              <option value="wav">WAV</option>
              <option value="mp3">MP3</option>
              <option value="opus">Opus</option>
              {isVideo && <option value="mp4">MP4</option>}
            </select>
            <button
              disabled={busyAction !== null || selEnd <= selStart + 0.1}
              onClick={handleSaveChunk}
              className="flex items-center gap-1 px-2.5 py-1.5 bg-indigo-600 hover:bg-indigo-500 disabled:opacity-45 text-white text-xs font-medium transition cursor-pointer"
            >
              <Plus className="w-3.5 h-3.5" />
              <span>Salvar Chunk</span>
            </button>
          </div>

          <button
            disabled={busyAction !== null}
            onClick={handleAutoChunk}
            title="Detectar falas por silêncio e dividir em chunks"
            className="flex items-center gap-1 px-2.5 py-1.5 rounded-lg bg-slate-800/80 hover:bg-slate-700 disabled:opacity-40 text-slate-300 text-xs transition cursor-pointer"
          >
            <Wand2 className="w-3.5 h-3.5 text-emerald-400" />
            <span>Auto</span>
          </button>

          {markers.length > 0 && (
            <button
              disabled={busyAction !== null}
              onClick={handleSplitMarkers}
              title="Dividir pelos marcadores gravados"
              className="flex items-center gap-1 px-2.5 py-1.5 rounded-lg bg-slate-800/80 hover:bg-slate-700 disabled:opacity-40 text-slate-300 text-xs transition cursor-pointer"
            >
              <Flag className="w-3.5 h-3.5 text-amber-400" />
              <span>Marcadores ({markers.length})</span>
            </button>
          )}
        </div>
      </div>
    </div>
  );
}

// Re-export Sparkles silence warning avoidance if needed
export { Sparkles };
