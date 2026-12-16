import React, { useEffect, useRef, useState } from 'react';
import {
  Crop,
  Eraser,
  Maximize2,
  Minimize2,
  Monitor,
  Pause,
  PictureInPicture2,
  Play,
  Plus,
  Scissors,
  Sparkles,
  Undo2,
  Wand2,
  X,
} from 'lucide-react';
import { ChunkItem, ChunkPreview, MarkerItem, RecordingItem, RecordingStatus } from '../types';
import { bridge, formatDuration, resolveMediaUrl } from '../bridge';

const audioBoostGraphMap = new WeakMap<
  HTMLMediaElement,
  { ctx: AudioContext; gain: GainNode }
>();

const waveformMemoryCache = new Map<
  string,
  { peaks: number[]; durationSeconds: number }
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
  recording: RecordingItem | null;
  recordingStatus?: RecordingStatus | null;
  audioLevel?: number;
  realtimeLiveText?: string;
  markers: MarkerItem[];
  chunks: ChunkItem[];
  previewIntervals: ChunkPreview[];
  previewSensitivity: 'conservative' | 'balanced' | 'sensitive';
  canUndo: boolean;
  seekRequestSec: number | null;
  selectionRequest?: { recordingId: string; start: number; end: number; key: number } | null;
  playbackRate: number;
  playbackBoost: number;
  transportAction?: { type: 'togglePlay' | 'restart' | 'addMarker'; key: number } | null;
  onPlaybackStateChange?: (info: { currentTime: number; duration: number; isPlaying: boolean }) => void;
  onClearSeek: () => void;
  onRecordingEdited: (msg: string, showUndo?: boolean) => void;
  onChunksChanged: () => void;
  onPreviewAutoChunks: (sensitivity?: 'conservative' | 'balanced' | 'sensitive') => void;
  onConfirmPreview: () => void;
  onCancelPreview: () => void;
  onMarkersChanged?: () => void;
}

export function WaveformEditor({
  mediaBaseUrl,
  recording,
  recordingStatus,
  audioLevel = 0,
  realtimeLiveText = '',
  markers,
  chunks,
  previewIntervals,
  previewSensitivity,
  canUndo,
  seekRequestSec,
  selectionRequest,
  playbackRate,
  playbackBoost,
  transportAction,
  onPlaybackStateChange,
  onClearSeek,
  onRecordingEdited,
  onChunksChanged,
  onPreviewAutoChunks,
  onConfirmPreview,
  onCancelPreview,
  onMarkersChanged,
}: WaveformEditorProps) {
  const mediaRef = useRef<HTMLVideoElement | HTMLAudioElement | null>(null);
  const videoContainerRef = useRef<HTMLDivElement | null>(null);
  const canvasWrapRef = useRef<HTMLDivElement | null>(null);
  const canvasRef = useRef<HTMLCanvasElement | null>(null);

  const [peaks, setPeaks] = useState<number[]>([]);
  const [duration, setDuration] = useState<number>(recording?.durationSeconds || 0);
  const [currentTime, setCurrentTime] = useState(0);
  const [isPlaying, setIsPlaying] = useState(false);

  const [selStart, setSelStart] = useState<number>(0);
  const [selEnd, setSelEnd] = useState<number>(0);
  const [isDragging, setIsDragging] = useState(false);
  const [playSelectionEnd, setPlaySelectionEnd] = useState<number | null>(null);
  const dragOriginRef = useRef<number>(0);

  const [cutFormat, setCutFormat] = useState<'wav' | 'mp3' | 'opus' | 'mp4'>(
    recording?.mode === 'screen' ? 'mp4' : 'wav'
  );
  const [busyAction, setBusyAction] = useState<string | null>(null);
  const [videoDisplayMode, setVideoDisplayMode] = useState<'integrated' | 'pip' | 'collapsed'>(
    'integrated'
  );
  const [cacheBust, setCacheBust] = useState<number>(Date.now());
  const [canvasSize, setCanvasSize] = useState<{ w: number; h: number }>({ w: 900, h: 240 });
  const [livePeaks, setLivePeaks] = useState<number[]>(() => Array(90).fill(0.03));

  const selectionRequestRef = useRef(selectionRequest ?? null);
  const recId = recording?.id ?? null;

  const isLiveMode =
    recordingStatus?.state === 'recording' || recordingStatus?.state === 'paused';

  useEffect(() => {
    const wrap = canvasWrapRef.current;
    if (!wrap || typeof ResizeObserver === 'undefined') return;
    const ro = new ResizeObserver((entries) => {
      for (const entry of entries) {
        const cr = entry.contentRect;
        if (cr.width > 40 && cr.height > 40) {
          setCanvasSize({ w: Math.floor(cr.width), h: Math.floor(cr.height) });
        }
      }
    });
    ro.observe(wrap);
    return () => ro.disconnect();
  }, [isLiveMode, videoDisplayMode, recId]);

  useEffect(() => {
    if (!isLiveMode) return;
    if (recordingStatus?.state === 'paused') return;
    const val = Math.min(0.98, Math.max(0.04, audioLevel * 2.1));
    setLivePeaks((prev) => [...prev.slice(1), val]);
  }, [audioLevel, isLiveMode, recordingStatus?.state]);

  useEffect(() => {
    if (!isLiveMode) {
      setLivePeaks(Array(90).fill(0.03));
    } else {
      mediaRef.current?.pause();
      setIsPlaying(false);
    }
  }, [isLiveMode]);

  useEffect(() => {
    selectionRequestRef.current = selectionRequest ?? null;
    if (selectionRequest && recording && selectionRequest.recordingId === recording.id) {
      const d = Math.max(duration, recording.durationSeconds, selectionRequest.end);
      setSelStart(Math.max(0, Math.min(selectionRequest.start, d)));
      setSelEnd(Math.max(0, Math.min(selectionRequest.end, d)));
    }
  }, [selectionRequest, recording?.id]);

  useEffect(() => {
    if (!recording) {
      setPeaks([]);
      setDuration(0);
      setCurrentTime(0);
      setIsPlaying(false);
      return;
    }
    let cancelled = false;
    mediaRef.current?.pause();
    const initialDur = recording.durationSeconds || 0;

    const cacheKey = `${recording.id}:${recording.sizeBytes}:${recording.durationSeconds}:${recording.relativeMediaUrl}`;
    const memHit = waveformMemoryCache.get(cacheKey);
    if (memHit) {
      setPeaks(memHit.peaks);
      const d = memHit.durationSeconds || recording.durationSeconds;
      setDuration(d);
      const req = selectionRequestRef.current;
      if (req && req.recordingId === recording.id) {
        setSelStart(Math.max(0, Math.min(req.start, d)));
        setSelEnd(Math.max(0, Math.min(req.end, d)));
      } else {
        setSelStart(0);
        setSelEnd(0);
      }
      return;
    }

    setPeaks([]);
    setDuration(initialDur);
    setCurrentTime(0);
    setIsPlaying(false);
    setPlaySelectionEnd(null);
    setSelStart(0);
    setSelEnd(0);
    setCutFormat(recording.mode === 'screen' ? 'mp4' : 'wav');
    setCacheBust(Date.now());

    bridge
      .call<{ peaks: number[]; durationSeconds: number }>('get_waveform', {
        recordingId: recording.id,
      })
      .then((res) => {
        if (cancelled) return;
        const nextPeaks = res.peaks || [];
        const d = res.durationSeconds || recording.durationSeconds;
        if (nextPeaks.length > 0) {
          waveformMemoryCache.set(cacheKey, { peaks: nextPeaks, durationSeconds: d });
        }
        setPeaks(nextPeaks);
        setDuration(d);
        const req = selectionRequestRef.current;
        if (req && req.recordingId === recording.id) {
          setSelStart(Math.max(0, Math.min(req.start, d)));
          setSelEnd(Math.max(0, Math.min(req.end, d)));
        } else {
          setSelStart(0);
          setSelEnd(0);
        }
      })
      .catch(() => {
        if (!cancelled) setPeaks([]);
      });

    return () => {
      cancelled = true;
    };
  }, [recording?.id, recording?.relativeMediaUrl, recording?.durationSeconds, recording?.sizeBytes]);

  useEffect(() => {
    onPlaybackStateChange?.({ currentTime, duration, isPlaying });
  }, [currentTime, duration, isPlaying]);

  useEffect(() => {
    if (mediaRef.current) {
      mediaRef.current.playbackRate = playbackRate;
    }
  }, [playbackRate, recording?.id]);

  useEffect(() => {
    applyPlaybackBoost(mediaRef.current, playbackBoost);
  }, [playbackBoost]);

  useEffect(() => {
    if (!isPlaying) return;
    let rafId = 0;
    const step = () => {
      const el = mediaRef.current;
      if (el && !el.paused) {
        const t = el.currentTime;
        setCurrentTime(t);
        if (playSelectionEnd !== null && t >= playSelectionEnd) {
          el.pause();
          setPlaySelectionEnd(null);
          setIsPlaying(false);
          return;
        }
      }
      rafId = requestAnimationFrame(step);
    };
    rafId = requestAnimationFrame(step);
    return () => cancelAnimationFrame(rafId);
  }, [isPlaying, playSelectionEnd]);

  useEffect(() => {
    if (seekRequestSec !== null && mediaRef.current) {
      mediaRef.current.currentTime = seekRequestSec;
      mediaRef.current.playbackRate = playbackRate;
      applyPlaybackBoost(mediaRef.current, playbackBoost);
      mediaRef.current.play().catch(() => {});
      setCurrentTime(seekRequestSec);
      setPlaySelectionEnd(null);
      setIsPlaying(true);
      onClearSeek();
    }
  }, [seekRequestSec]);

  useEffect(() => {
    if (!transportAction) return;
    if (transportAction.type === 'togglePlay') {
      togglePlay();
    } else if (transportAction.type === 'restart') {
      if (mediaRef.current) {
        mediaRef.current.currentTime = 0;
        setCurrentTime(0);
      }
    } else if (transportAction.type === 'addMarker') {
      handleAddMoment();
    }
  }, [transportAction]);

  useEffect(() => {
    drawWaveform();
  }, [
    peaks,
    livePeaks,
    isLiveMode,
    currentTime,
    duration,
    selStart,
    selEnd,
    markers,
    chunks,
    previewIntervals,
    canvasSize,
  ]);

  function drawWaveform() {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const dpr = window.devicePixelRatio || 1;
    const w = canvasSize.w;
    const h = canvasSize.h;
    if (canvas.width !== Math.floor(w * dpr) || canvas.height !== Math.floor(h * dpr)) {
      canvas.width = Math.floor(w * dpr);
      canvas.height = Math.floor(h * dpr);
    }
    const ctx = canvas.getContext('2d');
    if (!ctx) return;
    ctx.save();
    ctx.scale(dpr, dpr);

    ctx.fillStyle = '#090B10';
    ctx.fillRect(0, 0, w, h);

    // Linha horizontal central discreta estilo Gravador do Windows
    ctx.strokeStyle = 'rgba(148, 163, 184, 0.14)';
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(0, h / 2);
    ctx.lineTo(w, h / 2);
    ctx.stroke();

    if (isLiveMode) {
      const centerX = w * 0.5;
      const bars = livePeaks.length;
      const spacing = centerX / bars;
      for (let i = 0; i < bars; i++) {
        const val = livePeaks[i] ?? 0.03;
        const bh = Math.max(3, val * (h * 0.72));
        const x = i * spacing;
        ctx.fillStyle = '#818cf8';
        ctx.fillRect(x, (h - bh) / 2, Math.max(2, spacing * 0.58), bh);
      }

      ctx.strokeStyle = '#f43f5e';
      ctx.lineWidth = 2;
      ctx.beginPath();
      ctx.moveTo(centerX, 8);
      ctx.lineTo(centerX, h - 8);
      ctx.stroke();
      ctx.restore();
      return;
    }

    if (!recording) {
      ctx.restore();
      return;
    }

    // Recortes salvos desenhados discretamente na base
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
        ctx.font = '11px sans-serif';
        ctx.fillText(`#${idx + 1}`, px1 + 4, 14);
      });
    }

    // Região selecionada
    if (duration > 0 && selEnd > selStart + 0.1) {
      const x1 = (selStart / duration) * w;
      const x2 = (selEnd / duration) * w;
      ctx.fillStyle = 'rgba(99, 102, 241, 0.16)';
      ctx.fillRect(x1, 0, Math.max(2, x2 - x1), h);

      ctx.fillStyle = 'rgba(129, 140, 248, 0.9)';
      ctx.fillRect(x1, 0, 2, h);
      ctx.fillRect(Math.max(0, x2 - 2), 0, 2, h);
    }

    const count = peaks.length || 140;
    const stepX = w / count;
    const barW = Math.max(1.5, stepX * 0.62);
    const playRatio = duration > 0 ? currentTime / duration : 0;

    for (let i = 0; i < count; i++) {
      const val = peaks[i] ?? 0.05;
      const barH = Math.max(4, val * (h - 28));
      const x = i * stepX;
      const y = (h - barH) / 2;
      const ratio = i / count;
      const inSel =
        duration > 0 &&
        selEnd > selStart + 0.1 &&
        ratio * duration >= selStart &&
        ratio * duration <= selEnd;

      if (ratio <= playRatio) {
        ctx.fillStyle = '#818cf8';
      } else if (inSel) {
        ctx.fillStyle = '#6366f1';
      } else {
        ctx.fillStyle = '#283044';
      }
      ctx.fillRect(x, y, barW, barH);
    }

    if (duration > 0) {
      markers.forEach((m) => {
        const mx = (m.timeSeconds / duration) * w;
        ctx.strokeStyle = 'rgba(245, 158, 11, 0.78)';
        ctx.lineWidth = 1.5;
        ctx.beginPath();
        ctx.moveTo(mx, 10);
        ctx.lineTo(mx, h - 6);
        ctx.stroke();

        ctx.fillStyle = '#f59e0b';
        ctx.beginPath();
        ctx.arc(mx, 8, 3.5, 0, Math.PI * 2);
        ctx.fill();
      });

      const px = Math.max(4, Math.min(w - 4, playRatio * w));
      ctx.strokeStyle = '#f8fafc';
      ctx.lineWidth = 2;
      ctx.beginPath();
      ctx.moveTo(px, 12);
      ctx.lineTo(px, h - 6);
      ctx.stroke();

      ctx.fillStyle = '#f8fafc';
      ctx.beginPath();
      ctx.moveTo(px - 5, 2);
      ctx.lineTo(px + 5, 2);
      ctx.lineTo(px + 5, 8);
      ctx.lineTo(px, 13);
      ctx.lineTo(px - 5, 8);
      ctx.closePath();
      ctx.fill();
    }
    ctx.restore();
  }

  function pointerToTime(e: React.MouseEvent<HTMLCanvasElement>): number {
    const rect = e.currentTarget.getBoundingClientRect();
    const ratio = Math.min(1, Math.max(0, (e.clientX - rect.left) / rect.width));
    return Math.round(ratio * duration * 100) / 100;
  }

  function handleMouseDown(e: React.MouseEvent<HTMLCanvasElement>) {
    if (isLiveMode || duration <= 0) return;
    const t = pointerToTime(e);
    dragOriginRef.current = t;
    setIsDragging(true);
    setSelStart(t);
    setSelEnd(t);
  }

  function handleMouseMove(e: React.MouseEvent<HTMLCanvasElement>) {
    if (!isDragging || isLiveMode || duration <= 0) return;
    const t = pointerToTime(e);
    setSelStart(Math.min(dragOriginRef.current, t));
    setSelEnd(Math.max(dragOriginRef.current, t));
  }

  function handleMouseUp(e: React.MouseEvent<HTMLCanvasElement>) {
    if (!isDragging) return;
    setIsDragging(false);
    const t = pointerToTime(e);
    if (Math.abs(t - dragOriginRef.current) < 0.15) {
      if (mediaRef.current) {
        mediaRef.current.currentTime = t;
        setCurrentTime(t);
      }
      setSelStart(0);
      setSelEnd(0);
    }
  }

  function togglePlay() {
    const el = mediaRef.current;
    if (!el || isLiveMode) return;
    setPlaySelectionEnd(null);
    if (el.paused) {
      el.playbackRate = playbackRate;
      applyPlaybackBoost(el, playbackBoost);
      el.play()
        .then(() => setIsPlaying(true))
        .catch(() => setIsPlaying(false));
    } else {
      el.pause();
      setIsPlaying(false);
    }
  }

  function playSelection() {
    const el = mediaRef.current;
    if (!el || selEnd <= selStart + 0.1) return;
    el.currentTime = selStart;
    el.playbackRate = playbackRate;
    applyPlaybackBoost(el, playbackBoost);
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

  const hasSubSelection =
    !isLiveMode && duration > 0 && selEnd > selStart + 0.2;
  const selLen = Math.max(0, selEnd - selStart);

  async function handleTrimKeep() {
    if (!recording || !hasSubSelection) return;
    setBusyAction('trim');
    try {
      await bridge.call('trim_recording', {
        recordingId: recording.id,
        startSeconds: selStart,
        endSeconds: selEnd,
      });
      setSelStart(0);
      setSelEnd(0);
      onRecordingEdited('Gravação aparada para manter apenas a seleção.', true);
    } finally {
      setBusyAction(null);
    }
  }

  async function handleCutOut() {
    if (!recording || !hasSubSelection) return;
    setBusyAction('cutout');
    try {
      await bridge.call('cut_out_recording', {
        recordingId: recording.id,
        startSeconds: selStart,
        endSeconds: selEnd,
      });
      setSelStart(0);
      setSelEnd(0);
      onRecordingEdited('Trecho selecionado removido da gravação.', true);
    } finally {
      setBusyAction(null);
    }
  }

  async function handleCleanSilence() {
    if (!recording) return;
    setBusyAction('silence');
    try {
      await bridge.call('trim_silence_edges', { recordingId: recording.id });
      onRecordingEdited('Silêncio das pontas removido.', true);
    } finally {
      setBusyAction(null);
    }
  }

  async function handleUndo() {
    if (!recording) return;
    setBusyAction('undo');
    try {
      await bridge.call('undo_last_edit', { recordingId: recording.id });
      onRecordingEdited('Última edição desfeita.', false);
    } finally {
      setBusyAction(null);
    }
  }

  async function handleSaveChunk() {
    if (!recording || selEnd <= selStart + 0.1) return;
    setBusyAction('chunk');
    try {
      await bridge.call('cut_chunk', {
        recordingId: recording.id,
        startSeconds: selStart,
        endSeconds: selEnd,
        format: cutFormat,
      });
      setSelStart(0);
      setSelEnd(0);
      onChunksChanged();
      onRecordingEdited(`Recorte salvo (${selStart.toFixed(1)}s – ${selEnd.toFixed(1)}s).`, false);
    } finally {
      setBusyAction(null);
    }
  }

  async function handleAddMoment() {
    if (!recording) return;
    const t = mediaRef.current ? mediaRef.current.currentTime : currentTime;
    await bridge.call('add_marker_at', {
      recordingId: recording.id,
      timeSeconds: t,
    });
    onMarkersChanged?.();
  }

  const isVideo = recording?.mode === 'screen';
  const mediaSrc = recording
    ? resolveMediaUrl(mediaBaseUrl, recording.relativeMediaUrl, cacheBust)
    : '';

  const rulerTicks = (() => {
    const total = isLiveMode ? 20 : duration;
    const count = 6;
    return Array.from({ length: count + 1 }, (_, i) =>
      formatDuration((total / count) * i)
    );
  })();

  if (!recording && !isLiveMode) {
    return (
      <div className="flex-1 flex flex-col items-center justify-center text-slate-500 p-6 space-y-2">
        <Monitor className="w-10 h-10 text-slate-700" />
        <p className="text-sm text-slate-300">
          Clique no botão vermelho abaixo para gravar ou selecione um áudio à esquerda.
        </p>
        <p className="text-xs text-slate-600">
          Legendas <code className="text-slate-400">.srt</code> e modelos pesados rodam 100% locais.
        </p>
      </div>
    );
  }

  // Elemento <video> único sempre montado quando for gravação de tela (sem `controls` duplicados!)
  const videoContainerCls =
    videoDisplayMode === 'integrated'
      ? 'relative w-full h-[54%] min-h-[180px] max-h-[380px] rounded-xl bg-black border border-white/[0.06] overflow-hidden shrink-0 group'
      : videoDisplayMode === 'pip'
        ? 'absolute right-5 bottom-12 z-20 w-64 aspect-video rounded-xl bg-black border border-white/15 shadow-2xl overflow-hidden group'
        : 'hidden';

  return (
    <div className="flex-1 min-h-0 flex flex-col p-3 sm:p-4 gap-2 relative">
      {/* Elemento de mídia único (nunca desmonta ao trocar Integrado / PiP / Recolhido) */}
      {recording && !isLiveMode && (
        isVideo ? (
          <>
            {videoDisplayMode === 'collapsed' && (
              <div className="shrink-0 bg-[#111520] border border-white/[0.06] rounded-xl px-3.5 py-2 flex items-center justify-between text-xs">
                <span className="text-slate-400 flex items-center gap-2">
                  <Monitor className="w-3.5 h-3.5 text-amber-400" />
                  <span>Vídeo recolhido para foco total na faixa de áudio</span>
                </span>
                <div className="flex items-center gap-1.5">
                  <button
                    type="button"
                    onClick={() => setVideoDisplayMode('pip')}
                    className="px-2.5 py-1 rounded-lg bg-[#0B0D12] border border-white/[0.08] text-slate-200 hover:border-indigo-500/40 cursor-pointer"
                  >
                    PiP
                  </button>
                  <button
                    type="button"
                    onClick={() => setVideoDisplayMode('integrated')}
                    className="px-2.5 py-1 rounded-lg bg-indigo-600 hover:bg-indigo-500 text-white cursor-pointer"
                  >
                    Mostrar vídeo
                  </button>
                </div>
              </div>
            )}

            <div ref={videoContainerRef} className={videoContainerCls}>
              <video
                key={recording.id}
                ref={mediaRef as React.RefObject<HTMLVideoElement>}
                src={mediaSrc}
                crossOrigin="anonymous"
                playsInline
                onClick={togglePlay}
                onTimeUpdate={(e) => handleTimeUpdate(e.currentTarget.currentTime)}
                onPlay={(e) => {
                  e.currentTarget.playbackRate = playbackRate;
                  applyPlaybackBoost(e.currentTarget, playbackBoost);
                  setIsPlaying(true);
                }}
                onPause={() => setIsPlaying(false)}
                onEnded={() => setIsPlaying(false)}
                className="w-full h-full object-contain cursor-pointer"
              />

              {/* Botões discretos de layout do vídeo (sem 2º slider) */}
              <div className="absolute top-2.5 right-2.5 flex items-center gap-1.5 opacity-90 sm:opacity-0 sm:group-hover:opacity-100 transition">
                {videoDisplayMode === 'integrated' ? (
                  <>
                    <button
                      type="button"
                      onClick={(e) => {
                        e.stopPropagation();
                        setVideoDisplayMode('pip');
                      }}
                      title="Modo PiP flutuante sobre a onda"
                      className="px-2 py-1 rounded-lg bg-[#0B0D12]/85 border border-white/10 text-[11px] text-slate-200 hover:text-white flex items-center gap-1 cursor-pointer"
                    >
                      <PictureInPicture2 className="w-3 h-3" />
                      <span>PiP</span>
                    </button>
                    <button
                      type="button"
                      onClick={(e) => {
                        e.stopPropagation();
                        videoContainerRef.current?.requestFullscreen?.().catch(() => {});
                      }}
                      title="Tela cheia"
                      className="p-1.5 rounded-lg bg-[#0B0D12]/85 border border-white/10 text-slate-200 hover:text-white cursor-pointer"
                    >
                      <Maximize2 className="w-3 h-3" />
                    </button>
                    <button
                      type="button"
                      onClick={(e) => {
                        e.stopPropagation();
                        setVideoDisplayMode('collapsed');
                      }}
                      title="Recolher vídeo (só faixa de áudio)"
                      className="p-1.5 rounded-lg bg-[#0B0D12]/85 border border-white/10 text-slate-200 hover:text-white cursor-pointer"
                    >
                      <Minimize2 className="w-3 h-3" />
                    </button>
                  </>
                ) : (
                  <>
                    <button
                      type="button"
                      onClick={(e) => {
                        e.stopPropagation();
                        setVideoDisplayMode('integrated');
                      }}
                      title="Expandir vídeo acima da faixa"
                      className="px-2 py-0.5 rounded bg-[#0B0D12]/85 border border-white/10 text-[11px] text-slate-200 cursor-pointer"
                    >
                      Expandir
                    </button>
                    <button
                      type="button"
                      onClick={(e) => {
                        e.stopPropagation();
                        setVideoDisplayMode('collapsed');
                      }}
                      title="Recolher vídeo"
                      className="p-1 rounded bg-[#0B0D12]/85 border border-white/10 text-slate-200 cursor-pointer"
                    >
                      <X className="w-3 h-3" />
                    </button>
                  </>
                )}
              </div>

              {!isPlaying && (
                <button
                  type="button"
                  onClick={togglePlay}
                  className="absolute inset-0 m-auto w-12 h-12 rounded-full bg-[#0B0D12]/70 border border-white/15 text-white flex items-center justify-center opacity-80 hover:opacity-100 transition cursor-pointer"
                >
                  <Play className="w-5 h-5 ml-0.5" />
                </button>
              )}
            </div>
          </>
        ) : (
          <audio
            key={recording.id}
            ref={mediaRef as React.RefObject<HTMLAudioElement>}
            src={mediaSrc}
            crossOrigin="anonymous"
            onTimeUpdate={(e) => handleTimeUpdate(e.currentTarget.currentTime)}
            onPlay={(e) => {
              e.currentTarget.playbackRate = playbackRate;
              applyPlaybackBoost(e.currentTarget, playbackBoost);
              setIsPlaying(true);
            }}
            onPause={() => setIsPlaying(false)}
            onEnded={() => setIsPlaying(false)}
          />
        )
      )}

      {/* Régua de tempo limpa estilo Gravador do Windows */}
      <div className="px-2 flex items-center justify-between text-[11px] font-mono tabular-nums text-slate-500 shrink-0 select-none">
        {rulerTicks.map((label, idx) => (
          <span key={idx}>{label}</span>
        ))}
      </div>

      {/* Palco principal da Waveform (altura fluida) */}
      <div ref={canvasWrapRef} className="flex-1 min-h-[140px] relative">
        <canvas
          ref={canvasRef}
          onMouseDown={handleMouseDown}
          onMouseMove={handleMouseMove}
          onMouseUp={handleMouseUp}
          onMouseLeave={() => setIsDragging(false)}
          className={`w-full h-full block rounded-xl border border-white/[0.06] ${
            isLiveMode ? 'cursor-default' : 'cursor-crosshair'
          }`}
        />

        {/* Legenda ao vivo durante gravação */}
        {isLiveMode && recordingStatus?.realtimeTranscriptionActive && (
          <div className="absolute bottom-4 left-1/2 -translate-x-1/2 max-w-[90%] z-20 bg-[#111520]/95 border border-emerald-500/35 rounded-xl px-4 py-2 shadow-2xl flex items-center gap-2 text-xs text-emerald-200">
            <Sparkles className="w-3.5 h-3.5 shrink-0 text-emerald-400" />
            <span className="truncate">{realtimeLiveText || 'Ouvindo fala local...'}</span>
          </div>
        )}

        {/* Pílula contextual de edição: só aparece quando há seleção ou undo disponível */}
        {(hasSubSelection || canUndo) && !isLiveMode && (
          <div className="absolute bottom-3 left-1/2 -translate-x-1/2 z-20 bg-[#111520]/95 border border-white/10 rounded-full px-3 py-1.5 shadow-2xl flex flex-wrap items-center justify-center gap-1.5 text-xs max-w-[96%]">
            {hasSubSelection && (
              <>
                <span className="font-mono text-[11px] text-indigo-300 px-1.5">
                  {selStart.toFixed(1)}s → {selEnd.toFixed(1)}s
                </span>
                <button
                  type="button"
                  onClick={playSelection}
                  className="px-2.5 py-1 rounded-full bg-indigo-600 hover:bg-indigo-500 text-white text-[11px] font-medium cursor-pointer flex items-center gap-1"
                >
                  <Play className="w-2.5 h-2.5" />
                  <span>Ouvir ({selLen.toFixed(1)}s)</span>
                </button>
                <button
                  type="button"
                  disabled={busyAction !== null}
                  onClick={handleTrimKeep}
                  title="Corta fora o antes e o depois"
                  className="px-2 py-1 rounded-full hover:bg-white/[0.06] text-slate-200 text-[11px] cursor-pointer flex items-center gap-1"
                >
                  <Crop className="w-3 h-3 text-indigo-400" />
                  <span>Manter</span>
                </button>
                <button
                  type="button"
                  disabled={busyAction !== null}
                  onClick={handleCutOut}
                  title="Remove o trecho selecionado"
                  className="px-2 py-1 rounded-full hover:bg-rose-500/15 text-rose-300 text-[11px] cursor-pointer flex items-center gap-1"
                >
                  <Scissors className="w-3 h-3" />
                  <span>Remover</span>
                </button>
                <select
                  value={cutFormat}
                  onChange={(e) => setCutFormat(e.target.value as 'wav' | 'mp3' | 'opus' | 'mp4')}
                  className="bg-[#0B0D12] border border-white/10 rounded-full px-2 py-0.5 text-[11px] text-slate-300 focus:outline-none"
                >
                  <option value="wav">WAV</option>
                  <option value="mp3">MP3</option>
                  <option value="opus">Opus</option>
                  {isVideo && <option value="mp4">MP4</option>}
                </select>
                <button
                  type="button"
                  disabled={busyAction !== null}
                  onClick={handleSaveChunk}
                  className="px-2.5 py-1 rounded-full bg-emerald-500/20 hover:bg-emerald-500/30 border border-emerald-500/35 text-emerald-200 text-[11px] cursor-pointer flex items-center gap-1"
                >
                  <Plus className="w-3 h-3" />
                  <span>Recorte</span>
                </button>
              </>
            )}

            <button
              type="button"
              disabled={busyAction !== null}
              onClick={handleCleanSilence}
              title="Remover silêncio das pontas"
              className="px-2 py-1 rounded-full hover:bg-white/[0.06] text-slate-300 text-[11px] cursor-pointer flex items-center gap-1"
            >
              <Eraser className="w-3 h-3 text-emerald-400" />
              <span>Limpar silêncio</span>
            </button>

            <button
              type="button"
              disabled={busyAction !== null}
              onClick={() => onPreviewAutoChunks(previewSensitivity)}
              title="Detectar pausas e sugerir recortes"
              className="px-2 py-1 rounded-full hover:bg-white/[0.06] text-slate-300 text-[11px] cursor-pointer flex items-center gap-1"
            >
              <Wand2 className="w-3 h-3 text-amber-400" />
              <span>Auto-dividir</span>
            </button>

            {canUndo && (
              <button
                type="button"
                disabled={busyAction !== null}
                onClick={handleUndo}
                className="px-2.5 py-1 rounded-full bg-amber-500/20 hover:bg-amber-500/30 border border-amber-500/35 text-amber-200 text-[11px] cursor-pointer flex items-center gap-1"
              >
                <Undo2 className="w-3 h-3" />
                <span>Desfazer</span>
              </button>
            )}

            {hasSubSelection && (
              <button
                type="button"
                onClick={() => {
                  setSelStart(0);
                  setSelEnd(0);
                }}
                title="Limpar seleção"
                className="p-1 rounded-full text-slate-400 hover:text-white cursor-pointer"
              >
                <X className="w-3 h-3" />
              </button>
            )}
          </div>
        )}
      </div>

      {/* Barra de confirmação da prévia de auto-divisão */}
      {previewIntervals.length > 0 && (
        <div className="bg-amber-500/10 border border-amber-500/30 rounded-xl px-3.5 py-2 flex flex-wrap items-center justify-between gap-2 text-xs shrink-0">
          <div className="flex flex-wrap items-center gap-2 text-amber-200">
            <Wand2 className="w-3.5 h-3.5 text-amber-400 shrink-0" />
            <span>
              Prévia: <strong>{previewIntervals.length}</strong>{' '}
              {previewIntervals.length === 1 ? 'trecho' : 'trechos'}
            </span>
            <div className="flex items-center gap-1">
              {(
                [
                  { id: 'conservative', label: '3.5s' },
                  { id: 'balanced', label: '2.5s' },
                  { id: 'sensitive', label: '1.5s' },
                ] as const
              ).map((opt) => (
                <button
                  key={opt.id}
                  type="button"
                  onClick={() => onPreviewAutoChunks(opt.id)}
                  className={`px-2 py-0.5 rounded text-[11px] cursor-pointer ${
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
              type="button"
              onClick={onCancelPreview}
              className="px-2.5 py-1 rounded-lg bg-slate-800 hover:bg-slate-700 text-slate-300 text-xs cursor-pointer"
            >
              Cancelar
            </button>
            <button
              type="button"
              onClick={onConfirmPreview}
              className="px-3 py-1 rounded-lg bg-amber-500 hover:bg-amber-400 text-slate-950 font-semibold text-xs cursor-pointer"
            >
              Criar {previewIntervals.length} recortes
            </button>
          </div>
        </div>
      )}
    </div>
  );
}

export { Pause };
