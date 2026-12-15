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
  ChevronDown,
  ChevronUp,
  X,
  BookmarkPlus,
  Check,
  Edit3,
  Volume2,
  Wrench,
} from 'lucide-react';
import { ChunkItem, ChunkPreview, MarkerItem, RecordingItem } from '../types';
import { bridge, formatDuration, resolveMediaUrl } from '../bridge';

const audioBoostGraphMap = new WeakMap<
  HTMLMediaElement,
  { ctx: AudioContext; gain: GainNode }
>();

function applyPlaybackBoost(el: HTMLMediaElement | null, boost: number) {
  if (!el) return;
  const existing = audioBoostGraphMap.get(el);
  if (existing) {
    existing.gain.gain.value = boost;
    if (existing.ctx.state === 'suspended') {
      existing.ctx.resume().catch(() => {});
    }
    return;
  }
  if (boost <= 1.01) return;
  const AudioCtx =
    window.AudioContext ||
    (window as unknown as { webkitAudioContext: typeof AudioContext }).webkitAudioContext;
  if (!AudioCtx) return;
  try {
    const ctx = new AudioCtx();
    const source = ctx.createMediaElementSource(el);
    const gain = ctx.createGain();
    gain.gain.value = boost;
    const comp = ctx.createDynamicsCompressor();
    comp.threshold.value = -6;
    comp.knee.value = 12;
    comp.ratio.value = 8;
    comp.attack.value = 0.003;
    comp.release.value = 0.15;
    source.connect(gain);
    gain.connect(comp);
    comp.connect(ctx.destination);
    audioBoostGraphMap.set(el, { ctx, gain });
    if (ctx.state === 'suspended') {
      ctx.resume().catch(() => {});
    }
  } catch {
    // Fallback silencioso caso o WebView bloqueie criação do AudioContext
  }
}

interface WaveformEditorProps {
  mediaBaseUrl: string;
  recording: RecordingItem;
  markers: MarkerItem[];
  chunks: ChunkItem[];
  previewIntervals: ChunkPreview[];
  previewSensitivity: 'conservative' | 'balanced' | 'sensitive';
  canUndo: boolean;
  seekRequestSec: number | null;
  selectionRequest?: { recordingId: string; start: number; end: number; key: number } | null;
  onClearSeek: () => void;
  onRecordingEdited: (msg: string, showUndo?: boolean) => void;
  onChunksChanged: () => void;
  onPreviewAutoChunks: (sensitivity?: 'conservative' | 'balanced' | 'sensitive') => void;
  onConfirmPreview: () => void;
  onCancelPreview: () => void;
  onSelectChunkRange?: (chunk: ChunkItem) => void;
  onMarkersChanged?: () => void;
}

export function WaveformEditor({
  mediaBaseUrl,
  recording,
  markers,
  chunks,
  previewIntervals,
  previewSensitivity,
  canUndo,
  seekRequestSec,
  selectionRequest,
  onClearSeek,
  onRecordingEdited,
  onChunksChanged,
  onPreviewAutoChunks,
  onConfirmPreview,
  onCancelPreview,
  onMarkersChanged,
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
  const [toolsTrayOpen, setToolsTrayOpen] = useState(false);
  const [playbackBoost, setPlaybackBoost] = useState<number>(() => {
    try {
      const saved = Number(localStorage.getItem('gpp_playback_boost'));
      return Number.isFinite(saved) && saved >= 1 && saved <= 4 ? saved : 1.0;
    } catch {
      return 1.0;
    }
  });
  const [cacheBust, setCacheBust] = useState<number>(Date.now());
  const [editingMarkerId, setEditingMarkerId] = useState<string | null>(null);
  const [editingMarkerLabel, setEditingMarkerLabel] = useState('');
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
    let cancelled = false;
    mediaRef.current?.pause();
    const initialDur = recording.durationSeconds || 0;

    setPeaks([]);
    setDuration(initialDur);
    setCurrentTime(0);
    setIsPlaying(false);
    setPlaySelectionEnd(null);
    setSelStart(0);
    setSelEnd(Math.round(initialDur * 100) / 100);
    setCutFormat(recording.mode === 'screen' ? 'mp4' : 'wav');
    setCacheBust(Date.now());

    bridge
      .call<{ peaks: number[]; durationSeconds: number }>('get_waveform', {
        recordingId: recording.id,
      })
      .then((res) => {
        if (cancelled) return;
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
        if (!cancelled) setPeaks([]);
      });

    return () => {
      cancelled = true;
    };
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
  }, [peaks, currentTime, duration, selStart, selEnd, markers, chunks, previewIntervals]);

  useEffect(() => {
    try {
      localStorage.setItem('gpp_playback_boost', String(playbackBoost));
    } catch {
      // ignora
    }
    applyPlaybackBoost(mediaRef.current, playbackBoost);
  }, [playbackBoost]);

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

    // Recortes salvos desenhados discretamente na base da waveform
    if (duration > 0 && chunks.length > 0) {
      chunks.forEach((c) => {
        const cx1 = (c.startSeconds / duration) * w;
        const cx2 = (c.endSeconds / duration) * w;
        const cw = Math.max(3, cx2 - cx1);
        ctx.fillStyle = 'rgba(16, 185, 129, 0.08)';
        ctx.fillRect(cx1, 0, cw, h);
        ctx.fillStyle = 'rgba(16, 185, 129, 0.55)';
        ctx.fillRect(cx1, h - 4, cw, 4);
      });
    }

    // Prévia de auto-divisão (âmbar tracejado)
    if (duration > 0 && previewIntervals.length > 0) {
      previewIntervals.forEach((iv, idx) => {
        const px1 = (iv.startSeconds / duration) * w;
        const px2 = (iv.endSeconds / duration) * w;
        const pw = Math.max(4, px2 - px1);
        ctx.fillStyle = 'rgba(245, 158, 11, 0.14)';
        ctx.fillRect(px1, 0, pw, h);
        ctx.save();
        ctx.strokeStyle = 'rgba(245, 158, 11, 0.85)';
        ctx.lineWidth = 1.5;
        ctx.setLineDash([4, 3]);
        ctx.strokeRect(px1 + 0.5, 1, Math.max(2, pw - 1), h - 2);
        ctx.restore();
        ctx.fillStyle = '#fbbf24';
        ctx.font = '10px sans-serif';
        ctx.fillText(`#${idx + 1}`, px1 + 4, 12);
      });
    }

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
      onRecordingEdited(`Recorte salvo (${selStart.toFixed(1)}s – ${selEnd.toFixed(1)}s).`, false);
    } finally {
      setBusyAction(null);
    }
  }

  async function handleSplitMarkers() {
    setBusyAction('markers');
    try {
      await bridge.call('split_by_markers', { recordingId: recording.id });
      onChunksChanged();
      onRecordingEdited('Recortes gerados pelos marcadores.', false);
    } finally {
      setBusyAction(null);
    }
  }

  async function handleAddMoment() {
    const t = mediaRef.current ? mediaRef.current.currentTime : currentTime;
    await bridge.call('add_marker_at', {
      recordingId: recording.id,
      timeSeconds: t,
    });
    onMarkersChanged?.();
  }

  async function handleRenameMoment(markerId: string) {
    if (!editingMarkerLabel.trim()) {
      setEditingMarkerId(null);
      return;
    }
    await bridge.call('rename_marker', {
      markerId,
      label: editingMarkerLabel.trim(),
    });
    setEditingMarkerId(null);
    onMarkersChanged?.();
  }

  async function handleDeleteMoment(markerId: string) {
    await bridge.call('delete_marker', { markerId });
    onMarkersChanged?.();
  }

  const isVideo = recording.mode === 'screen';
  const mediaSrc = `${resolveMediaUrl(mediaBaseUrl, recording.relativeMediaUrl)}?v=${cacheBust}`;

  return (
    <div className="bg-[#111520] border border-white/[0.06] rounded-2xl p-4 space-y-3">
      {isVideo ? (
        <video
          key={recording.id}
          ref={mediaRef as React.RefObject<HTMLVideoElement>}
          src={mediaSrc}
          crossOrigin="anonymous"
          controls
          onTimeUpdate={(e) => handleTimeUpdate(e.currentTarget.currentTime)}
          onPlay={(e) => {
            applyPlaybackBoost(e.currentTarget, playbackBoost);
            setIsPlaying(true);
          }}
          onPause={() => setIsPlaying(false)}
          className="w-full max-h-56 rounded-xl bg-black border border-white/[0.06]"
        />
      ) : (
        <audio
          key={recording.id}
          ref={mediaRef as React.RefObject<HTMLAudioElement>}
          src={mediaSrc}
          crossOrigin="anonymous"
          onTimeUpdate={(e) => handleTimeUpdate(e.currentTarget.currentTime)}
          onPlay={(e) => {
            applyPlaybackBoost(e.currentTarget, playbackBoost);
            setIsPlaying(true);
          }}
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

      {/* Barra principal: apenas Marcar Momento em evidência + Amplificador de Volume + gaveta Ferramentas retrátil */}
      <div className="flex flex-wrap items-center justify-between gap-2 pt-1">
        <div className="flex flex-wrap items-center gap-2">
          <button
            disabled={busyAction !== null}
            onClick={handleAddMoment}
            title="Salvar marcador de momento no ponto atual do player (Ctrl+Shift+M ao gravar)"
            className="flex items-center gap-1.5 px-3.5 py-1.5 rounded-lg bg-amber-500/20 hover:bg-amber-500/30 border border-amber-500/45 disabled:opacity-40 text-amber-200 text-xs font-semibold shadow-sm transition cursor-pointer"
          >
            <BookmarkPlus className="w-3.5 h-3.5 text-amber-400" />
            <span>Marcar momento</span>
          </button>

          {/* Amplificador de volume de reprodução (100% a 400%) para áudios muito baixos */}
          <div
            className="flex items-center gap-1.5 bg-[#0B0D12] border border-white/[0.06] rounded-lg px-2.5 py-1 text-xs"
            title="Amplificar volume ao ouvir áudios muito baixos (Web Audio com limitador suave)"
          >
            <Volume2
              className={`w-3.5 h-3.5 shrink-0 ${
                playbackBoost > 1.05 ? 'text-amber-400' : 'text-slate-400'
              }`}
            />
            <input
              type="range"
              min={1.0}
              max={4.0}
              step={0.25}
              value={playbackBoost}
              onChange={(e) => setPlaybackBoost(Number(e.target.value))}
              className="w-20 accent-amber-400 cursor-pointer"
            />
            <button
              type="button"
              onClick={() => setPlaybackBoost(1.0)}
              title={playbackBoost > 1.05 ? 'Clique para voltar para 100%' : 'Volume padrão 100%'}
              className={`font-mono text-[11px] min-w-[36px] text-right cursor-pointer ${
                playbackBoost > 1.05
                  ? 'text-amber-300 font-semibold hover:text-amber-200'
                  : 'text-slate-400'
              }`}
            >
              {Math.round(playbackBoost * 100)}%
            </button>
          </div>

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

        <button
          type="button"
          onClick={() => setToolsTrayOpen((v) => !v)}
          className={`flex items-center gap-1.5 px-3 py-1.5 rounded-lg border text-xs font-medium transition cursor-pointer ${
            toolsTrayOpen
              ? 'bg-indigo-600/20 border-indigo-500/40 text-indigo-200'
              : 'bg-[#0B0D12] border-white/[0.06] text-slate-300 hover:bg-slate-800/80'
          }`}
          title="Abrir ou recolher ferramentas de corte e recortes"
        >
          <Wrench className="w-3.5 h-3.5 text-slate-400" />
          <span>Ferramentas</span>
          {hasSubSelection && !toolsTrayOpen && (
            <span className="w-1.5 h-1.5 rounded-full bg-indigo-400" />
          )}
          {toolsTrayOpen ? (
            <ChevronUp className="w-3.5 h-3.5 opacity-75" />
          ) : (
            <ChevronDown className="w-3.5 h-3.5 opacity-75" />
          )}
        </button>
      </div>

      {/* Bandeja retrátil de ferramentas (edição, corte e recortes) */}
      {toolsTrayOpen && (
        <div className="bg-[#0B0D12] border border-white/[0.06] rounded-xl p-2.5 flex flex-wrap items-center justify-between gap-2 text-xs">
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
          </div>

          <div className="flex flex-wrap items-center gap-1.5">
            <select
              value={cutFormat}
              onChange={(e) => setCutFormat(e.target.value as any)}
              className="bg-[#111520] border border-white/[0.08] rounded-lg px-2 py-1.5 text-[11px] text-slate-300 focus:outline-none"
            >
              <option value="wav">WAV</option>
              <option value="mp3">MP3</option>
              <option value="opus">Opus</option>
              {isVideo && <option value="mp4">MP4</option>}
            </select>
            <button
              disabled={busyAction !== null || selEnd <= selStart + 0.1}
              onClick={handleSaveChunk}
              className="flex items-center gap-1 px-2.5 py-1.5 rounded-lg bg-indigo-600/25 hover:bg-indigo-600/40 border border-indigo-500/35 disabled:opacity-45 text-indigo-200 font-medium cursor-pointer"
            >
              <Plus className="w-3.5 h-3.5" />
              <span>Salvar recorte</span>
            </button>
            <button
              disabled={busyAction !== null}
              onClick={() => onPreviewAutoChunks(previewSensitivity)}
              className="flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg bg-slate-800/80 hover:bg-slate-700 text-slate-200 cursor-pointer"
            >
              <Wand2 className="w-3.5 h-3.5 text-emerald-400" />
              <span>Auto-dividir</span>
            </button>
            {markers.length > 0 && (
              <button
                disabled={busyAction !== null}
                onClick={handleSplitMarkers}
                className="flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg bg-slate-800/80 hover:bg-slate-700 text-slate-200 cursor-pointer"
              >
                <Flag className="w-3.5 h-3.5 text-amber-400" />
                <span>Dividir p/ marcadores ({markers.length})</span>
              </button>
            )}
          </div>
        </div>
      )}

      {/* Momentos marcados (timestamps clicáveis) */}
      {markers.length > 0 && (
        <div className="flex flex-wrap items-center gap-1.5 pt-1 border-t border-white/[0.05]">
          <span className="text-[11px] text-amber-300/80 font-medium inline-flex items-center gap-1 mr-1">
            <Flag className="w-3 h-3 text-amber-400" />
            <span>Momentos:</span>
          </span>
          {markers.map((m) =>
            editingMarkerId === m.id ? (
              <div
                key={m.id}
                className="inline-flex items-center gap-1 bg-[#0B0D12] border border-amber-500/50 rounded-lg px-2 py-0.5 text-[11px]"
              >
                <span className="font-mono text-amber-300">{formatDuration(m.timeSeconds)}</span>
                <input
                  autoFocus
                  value={editingMarkerLabel}
                  onChange={(e) => setEditingMarkerLabel(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter') handleRenameMoment(m.id);
                    if (e.key === 'Escape') setEditingMarkerId(null);
                  }}
                  className="bg-transparent text-slate-100 w-28 focus:outline-none"
                />
                <button
                  onClick={() => handleRenameMoment(m.id)}
                  className="text-emerald-400 hover:text-emerald-300 cursor-pointer"
                >
                  <Check className="w-3 h-3" />
                </button>
              </div>
            ) : (
              <div
                key={m.id}
                className="group inline-flex items-center gap-1 bg-amber-500/10 hover:bg-amber-500/20 border border-amber-500/30 rounded-lg pl-2 pr-1 py-0.5 text-[11px] transition"
              >
                <button
                  onClick={() => {
                    if (mediaRef.current) {
                      mediaRef.current.currentTime = m.timeSeconds;
                      mediaRef.current.play().catch(() => {});
                      setCurrentTime(m.timeSeconds);
                      setIsPlaying(true);
                    }
                  }}
                  title={`Pular para ${formatDuration(m.timeSeconds)} (${m.label})`}
                  className="inline-flex items-center gap-1.5 text-amber-100 cursor-pointer"
                >
                  <span className="font-mono text-amber-300 font-semibold">
                    {formatDuration(m.timeSeconds)}
                  </span>
                  <span className="max-w-[140px] truncate">{m.label}</span>
                </button>
                <button
                  onClick={() => {
                    setEditingMarkerId(m.id);
                    setEditingMarkerLabel(m.label);
                  }}
                  title="Renomear momento"
                  className="p-0.5 text-amber-300/60 hover:text-amber-200 opacity-0 group-hover:opacity-100 cursor-pointer"
                >
                  <Edit3 className="w-2.5 h-2.5" />
                </button>
                <button
                  onClick={() => handleDeleteMoment(m.id)}
                  title="Remover marcador"
                  className="p-0.5 text-amber-300/60 hover:text-rose-300 opacity-0 group-hover:opacity-100 cursor-pointer"
                >
                  <X className="w-2.5 h-2.5" />
                </button>
              </div>
            )
          )}
        </div>
      )}

      {/* Barra de confirmação da prévia antes de gravar recortes no disco */}
      {previewIntervals.length > 0 && (
        <div className="bg-amber-500/10 border border-amber-500/30 rounded-xl px-3.5 py-2.5 flex flex-wrap items-center justify-between gap-2 text-xs">
          <div className="flex flex-wrap items-center gap-2 text-amber-200">
            <Wand2 className="w-3.5 h-3.5 text-amber-400 shrink-0" />
            <span>
              Prévia: <strong>{previewIntervals.length}</strong>{' '}
              {previewIntervals.length === 1 ? 'trecho encontrado' : 'trechos encontrados'}
            </span>
            <div className="flex items-center gap-1 ml-1">
              {(
                [
                  { id: 'conservative', label: 'Conservador 3.5s' },
                  { id: 'balanced', label: 'Padrão 2.5s' },
                  { id: 'sensitive', label: 'Sensível 1.5s' },
                ] as const
              ).map((opt) => (
                <button
                  key={opt.id}
                  onClick={() => onPreviewAutoChunks(opt.id)}
                  className={`px-2 py-0.5 rounded-md text-[11px] cursor-pointer transition ${
                    previewSensitivity === opt.id
                      ? 'bg-amber-500/30 text-amber-100 border border-amber-400/50'
                      : 'bg-[#0B0D12]/80 text-slate-400 hover:text-slate-200'
                  }`}
                >
                  {opt.label}
                </button>
              ))}
            </div>
          </div>

          <div className="flex items-center gap-1.5">
            <button
              onClick={onCancelPreview}
              className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg bg-slate-800/80 hover:bg-slate-700 text-slate-300 text-xs cursor-pointer"
            >
              <X className="w-3.5 h-3.5" />
              <span>Cancelar</span>
            </button>
            <button
              onClick={onConfirmPreview}
              className="inline-flex items-center gap-1 px-3 py-1 rounded-lg bg-amber-500 hover:bg-amber-400 text-slate-950 font-semibold text-xs cursor-pointer"
            >
              <span>Criar {previewIntervals.length} recortes</span>
            </button>
          </div>
        </div>
      )}
    </div>
  );
}

// Re-export Sparkles silence warning avoidance if needed
export { Sparkles };
