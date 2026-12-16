import { useEffect, useMemo, useRef, useState } from 'react';
import {
  AlertCircle,
  ArrowDown,
  Check,
  Copy,
  Download,
  Edit3,
  Sparkles,
  Users,
  X,
} from 'lucide-react';
import { RecordingItem, TranscriptRecord, TranscriptionProgress, WhisperModelInfo } from '../types';
import { bridge, formatDuration } from '../bridge';

interface TranscriptPanelProps {
  recording: RecordingItem;
  transcript: TranscriptRecord | null;
  models: WhisperModelInfo[];
  defaultRobustModelId: string;
  separateSpeakersDefault: boolean;
  diarizationInstalled: boolean;
  progressInfo?: TranscriptionProgress;
  currentTime: number;
  isPlaying: boolean;
  onCancel: () => void;
  onSeek: (sec: number) => void;
  onOpenSettings: () => void;
  onTranscriptUpdated: () => void;
  onClose?: () => void;
}

function speakerColor(speaker: string): string {
  const low = speaker.toLowerCase();
  if (low === 'você' || low === 'voce')
    return 'bg-emerald-500/20 text-emerald-300 border-emerald-500/40';
  if (low === 'sistema') return 'bg-indigo-500/20 text-indigo-300 border-indigo-500/40';
  const palette = [
    'bg-amber-500/20 text-amber-300 border-amber-500/40',
    'bg-rose-500/20 text-rose-300 border-rose-500/40',
    'bg-cyan-500/20 text-cyan-300 border-cyan-500/40',
    'bg-violet-500/20 text-violet-300 border-violet-500/40',
  ];
  let hash = 0;
  for (let i = 0; i < speaker.length; i++) hash = (hash * 31 + speaker.charCodeAt(i)) | 0;
  return palette[Math.abs(hash) % palette.length];
}

export function TranscriptPanel({
  recording,
  transcript,
  models,
  defaultRobustModelId,
  separateSpeakersDefault,
  diarizationInstalled,
  progressInfo,
  currentTime,
  isPlaying,
  onCancel,
  onSeek,
  onOpenSettings,
  onTranscriptUpdated,
  onClose,
}: TranscriptPanelProps) {
  const downloadedModels = models.filter((m) => m.isDownloaded);
  const [selectedModel, setSelectedModel] = useState(defaultRobustModelId);
  const [separateSpeakers, setSeparateSpeakers] = useState(separateSpeakersDefault);
  const [exportMsg, setExportMsg] = useState<string | null>(null);
  const [renamingSpeaker, setRenamingSpeaker] = useState<string | null>(null);
  const [renameValue, setRenameValue] = useState('');
  const [userScrolledAway, setUserScrolledAway] = useState(false);

  const listRef = useRef<HTMLDivElement | null>(null);
  const rowRefs = useRef<(HTMLDivElement | null)[]>([]);
  const programmaticScrollRef = useRef(false);

  useEffect(() => {
    setSelectedModel(defaultRobustModelId);
  }, [defaultRobustModelId]);

  useEffect(() => {
    setSeparateSpeakers(separateSpeakersDefault);
  }, [separateSpeakersDefault]);

  useEffect(() => {
    setUserScrolledAway(false);
  }, [recording.id]);

  const effectiveStatus = progressInfo?.status || recording.transcriptStatus;
  const isBusy =
    effectiveStatus === 'queued' ||
    effectiveStatus === 'running' ||
    effectiveStatus === 'cancelling';
  const progressPct = Math.max(
    2,
    Math.min(100, progressInfo?.percent ?? (effectiveStatus === 'queued' ? 2 : 8))
  );

  const modelToUse =
    downloadedModels.find((m) => m.id === selectedModel)?.id || downloadedModels[0]?.id;

  const activeSegIdx = useMemo(() => {
    if (!transcript?.segments?.length) return -1;
    const segs = transcript.segments;
    const exact = segs.findIndex((s) => {
      const end = s.end > s.start ? s.end : s.start + 1.5;
      return currentTime >= s.start && currentTime < end;
    });
    if (exact >= 0) return exact;

    for (let i = segs.length - 1; i >= 0; i--) {
      if (segs[i].start <= currentTime && currentTime - segs[i].end < 2.5) {
        return i;
      }
    }
    return -1;
  }, [transcript, currentTime]);

  useEffect(() => {
    if (userScrolledAway || activeSegIdx < 0) return;
    const targetEl = rowRefs.current[activeSegIdx];
    if (!targetEl) return;
    programmaticScrollRef.current = true;
    targetEl.scrollIntoView({ behavior: isPlaying ? 'smooth' : 'auto', block: 'center' });
    const t = setTimeout(() => {
      programmaticScrollRef.current = false;
    }, 360);
    return () => clearTimeout(t);
  }, [activeSegIdx, userScrolledAway, isPlaying]);

  async function handleTranscribe() {
    if (!modelToUse) {
      onOpenSettings();
      return;
    }
    await bridge.call('transcribe_recording', {
      recordingId: recording.id,
      modelId: modelToUse,
      separateSpeakers,
    });
  }

  async function handleExport(format: 'txt' | 'srt' | 'md') {
    const res = await bridge.call<{ path: string }>('export_transcript', {
      recordingId: recording.id,
      format,
    });
    setExportMsg(`Exportado: ${res.path}`);
    setTimeout(() => setExportMsg(null), 4000);
  }

  async function handleSaveRename(oldName: string) {
    if (!renameValue.trim() || renameValue.trim() === oldName) {
      setRenamingSpeaker(null);
      return;
    }
    await bridge.call('rename_speaker', {
      recordingId: recording.id,
      oldName,
      newName: renameValue.trim(),
    });
    setRenamingSpeaker(null);
    onTranscriptUpdated();
  }

  const hasDualTracks = Boolean(recording.micTrackPath && recording.sysTrackPath);

  return (
    <div className="h-full flex flex-col min-h-0 relative">
      {/* Cabeçalho fixo do painel */}
      <div className="p-3 border-b border-white/[0.06] space-y-2.5 shrink-0">
        <div className="flex items-center justify-between gap-2">
          <div className="min-w-0">
            <div className="flex items-center gap-1.5 text-xs font-semibold text-slate-200">
              <Sparkles className="w-3.5 h-3.5 text-indigo-400 shrink-0" />
              <span className="truncate">Transcrição Local</span>
            </div>
            <p className="text-[11px] text-slate-500 truncate mt-0.5">
              {hasDualTracks ? 'Você vs Sistema' : 'Faixa única'}
              {diarizationInstalled ? ' • Diarização ativa' : ''}
            </p>
          </div>

          <div className="flex items-center gap-1 shrink-0">
            {transcript && (
              <>
                <button
                  type="button"
                  onClick={() => {
                    navigator.clipboard?.writeText(transcript.fullText || '').catch(() => {});
                    setExportMsg('Copiado.');
                    setTimeout(() => setExportMsg(null), 2500);
                  }}
                  title="Copiar transcrição"
                  className="p-1.5 rounded-lg bg-[#0B0D12] border border-white/[0.06] hover:border-slate-700 text-slate-300 cursor-pointer"
                >
                  <Copy className="w-3 h-3" />
                </button>
                <button
                  type="button"
                  onClick={() => handleExport('srt')}
                  title="Exportar legenda .SRT"
                  className="px-2 py-1 rounded-lg bg-[#0B0D12] border border-white/[0.06] hover:border-slate-700 text-[11px] text-slate-300 cursor-pointer"
                >
                  .SRT
                </button>
                <button
                  type="button"
                  onClick={() => handleExport('txt')}
                  title="Exportar .TXT"
                  className="px-2 py-1 rounded-lg bg-[#0B0D12] border border-white/[0.06] hover:border-slate-700 text-[11px] text-slate-300 cursor-pointer"
                >
                  .TXT
                </button>
                <button
                  type="button"
                  onClick={() => handleExport('md')}
                  title="Exportar .MD"
                  className="px-2 py-1 rounded-lg bg-[#0B0D12] border border-white/[0.06] hover:border-slate-700 text-[11px] text-slate-300 cursor-pointer"
                >
                  .MD
                </button>
              </>
            )}
            {onClose && (
              <button
                type="button"
                onClick={onClose}
                title="Recolher transcrição"
                className="w-7 h-7 rounded-lg hover:bg-white/[0.06] text-slate-400 hover:text-slate-100 flex items-center justify-center cursor-pointer ml-0.5"
              >
                <X className="w-3.5 h-3.5" />
              </button>
            )}
          </div>
        </div>

        {/* Linha de seleção de modelo + diarização + Transcrever */}
        <div className="flex items-center gap-1.5">
          <button
            type="button"
            onClick={() => setSeparateSpeakers((v) => !v)}
            title={`Separar pessoas (${separateSpeakers ? 'Ativo' : 'Desativado'})`}
            className={`px-2 py-1.5 rounded-lg border text-[11px] flex items-center gap-1 shrink-0 transition cursor-pointer ${
              separateSpeakers
                ? 'bg-indigo-600/20 border-indigo-500/40 text-indigo-200'
                : 'bg-[#0B0D12] border-white/[0.06] text-slate-400 hover:text-slate-200'
            }`}
          >
            <Users className="w-3 h-3" />
            <span>Pessoas</span>
          </button>

          {downloadedModels.length > 0 ? (
            <>
              <select
                value={modelToUse}
                onChange={(e) => setSelectedModel(e.target.value)}
                disabled={isBusy}
                className="flex-1 min-w-0 bg-[#0B0D12] border border-white/[0.06] rounded-lg px-2 py-1.5 text-xs text-slate-200 focus:outline-none disabled:opacity-50"
              >
                {downloadedModels.map((m) => (
                  <option key={m.id} value={m.id}>
                    {m.name}
                  </option>
                ))}
              </select>
              {isBusy ? (
                <button
                  type="button"
                  onClick={onCancel}
                  className="flex items-center gap-1 px-2.5 py-1.5 rounded-lg bg-rose-600/20 hover:bg-rose-600/35 border border-rose-500/40 text-rose-300 text-xs font-medium shrink-0 cursor-pointer"
                >
                  <X className="w-3.5 h-3.5" />
                  <span>Parar</span>
                </button>
              ) : (
                <button
                  type="button"
                  onClick={handleTranscribe}
                  className="flex items-center gap-1 px-2.5 py-1.5 rounded-lg bg-indigo-600 hover:bg-indigo-500 text-white text-xs font-medium shrink-0 cursor-pointer"
                >
                  <Sparkles className="w-3.5 h-3.5" />
                  <span>{transcript ? 'Refazer' : 'Transcrever'}</span>
                </button>
              )}
            </>
          ) : (
            <button
              type="button"
              onClick={onOpenSettings}
              className="flex-1 flex items-center justify-center gap-1.5 px-2.5 py-1.5 rounded-lg bg-amber-500/20 border border-amber-500/40 text-amber-300 text-xs font-medium cursor-pointer"
            >
              <Download className="w-3.5 h-3.5" />
              <span>Baixar Modelo</span>
            </button>
          )}
        </div>

        {isBusy && (
          <div className="bg-indigo-500/10 border border-indigo-500/30 rounded-lg px-2.5 py-2 space-y-1.5">
            <div className="flex items-center justify-between text-[11px] text-indigo-200">
              <span className="truncate">
                {progressInfo?.message || 'Processando áudio localmente...'}
              </span>
              <span className="font-mono font-semibold shrink-0 ml-2">{progressPct}%</span>
            </div>
            <div className="h-1.5 w-full bg-slate-800 rounded-full overflow-hidden">
              <div
                className="h-full bg-gradient-to-r from-indigo-500 to-violet-500 transition-all duration-200"
                style={{ width: `${progressPct}%` }}
              />
            </div>
          </div>
        )}

        {effectiveStatus === 'error' && (
          <div className="flex items-center gap-2 text-xs text-rose-300 bg-rose-500/10 border border-rose-500/30 rounded-lg px-2.5 py-1.5">
            <AlertCircle className="w-3.5 h-3.5 shrink-0" />
            <span className="truncate">{progressInfo?.message || 'Erro ao transcrever.'}</span>
          </div>
        )}

        {exportMsg && (
          <div className="text-[11px] text-emerald-300 bg-emerald-500/10 border border-emerald-500/30 rounded-lg px-2.5 py-1 truncate">
            {exportMsg}
          </div>
        )}
      </div>

      {/* Lista de falas ocupando 100% da altura restante com acompanhamento em tempo real */}
      <div
        ref={listRef}
        onWheel={() => {
          if (isPlaying) setUserScrolledAway(true);
        }}
        onScroll={() => {
          if (!programmaticScrollRef.current && isPlaying) {
            setUserScrolledAway(true);
          }
        }}
        className="flex-1 overflow-y-auto p-2.5 space-y-1.5"
      >
        {transcript ? (
          transcript.segments.length > 0 ? (
            <>
              <div className="px-1.5 pb-1 text-[11px] text-slate-500">
                Modelo: <span className="text-slate-300">{transcript.modelId}</span> • Legenda{' '}
                <span className="text-slate-400">.srt</span> salva junto ao arquivo
              </div>
              {transcript.segments.map((seg, i) => {
                const isActiveSeg = i === activeSegIdx;
                return (
                  <div
                    key={i}
                    ref={(el) => {
                      rowRefs.current[i] = el;
                    }}
                    className={`rounded-xl p-2.5 transition border ${
                      isActiveSeg
                        ? 'bg-indigo-500/15 border-indigo-500/45 border-l-2 border-l-indigo-400 shadow-sm'
                        : 'border-transparent hover:bg-white/[0.03]'
                    }`}
                  >
                    <div className="flex items-center gap-2 mb-1">
                      <button
                        type="button"
                        onClick={() => {
                          setUserScrolledAway(false);
                          onSeek(seg.start);
                        }}
                        className={`font-mono text-[11px] shrink-0 cursor-pointer ${
                          isActiveSeg
                            ? 'text-indigo-300 font-semibold'
                            : 'text-indigo-400 hover:text-indigo-300'
                        }`}
                      >
                        [{formatDuration(seg.start)}]
                      </button>

                      {seg.speaker && (
                        <div className="shrink-0">
                          {renamingSpeaker === seg.speaker ? (
                            <div className="flex items-center gap-1">
                              <input
                                autoFocus
                                value={renameValue}
                                onChange={(e) => setRenameValue(e.target.value)}
                                onKeyDown={(e) => {
                                  if (e.key === 'Enter') handleSaveRename(seg.speaker!);
                                  if (e.key === 'Escape') setRenamingSpeaker(null);
                                }}
                                className="bg-[#0B0D12] border border-indigo-500 rounded px-1.5 py-0.5 text-[11px] text-slate-100 w-24 focus:outline-none"
                              />
                              <button
                                type="button"
                                onClick={() => handleSaveRename(seg.speaker!)}
                                className="p-0.5 text-emerald-400 hover:text-emerald-300 cursor-pointer"
                              >
                                <Check className="w-3 h-3" />
                              </button>
                            </div>
                          ) : (
                            <button
                              type="button"
                              onClick={() => {
                                setRenamingSpeaker(seg.speaker!);
                                setRenameValue(seg.speaker!);
                              }}
                              title="Clique para renomear este falante"
                              className={`inline-flex items-center gap-1 px-1.5 py-0.5 rounded border text-[11px] font-medium cursor-pointer ${speakerColor(
                                seg.speaker
                              )}`}
                            >
                              <span>{seg.speaker}</span>
                              <Edit3 className="w-2.5 h-2.5 opacity-60" />
                            </button>
                          )}
                        </div>
                      )}
                    </div>

                    <button
                      type="button"
                      onClick={() => {
                        setUserScrolledAway(false);
                        onSeek(seg.start);
                      }}
                      className={`text-left text-xs leading-relaxed w-full cursor-pointer ${
                        isActiveSeg ? 'text-slate-100' : 'text-slate-300'
                      }`}
                    >
                      {seg.text}
                    </button>
                  </div>
                );
              })}
            </>
          ) : (
            <p className="text-xs text-slate-200 leading-relaxed whitespace-pre-wrap p-2">
              {transcript.fullText}
            </p>
          )
        ) : (
          !isBusy && (
            <div className="text-xs text-slate-500 py-10 px-4 text-center border border-dashed border-white/[0.06] rounded-xl mt-2">
              Nenhuma transcrição salva ainda. Clique em{' '}
              <strong className="text-slate-300">Transcrever</strong> para gerar o texto e salvar a
              legenda <code className="text-slate-400">.srt</code> ao lado do áudio.
            </div>
          )
        )}
      </div>

      {userScrolledAway && isPlaying && activeSegIdx >= 0 && (
        <button
          type="button"
          onClick={() => {
            setUserScrolledAway(false);
            const targetEl = rowRefs.current[activeSegIdx];
            if (targetEl) {
              programmaticScrollRef.current = true;
              targetEl.scrollIntoView({ behavior: 'smooth', block: 'center' });
              setTimeout(() => {
                programmaticScrollRef.current = false;
              }, 360);
            }
          }}
          className="absolute bottom-3 left-1/2 -translate-x-1/2 z-20 flex items-center gap-1.5 px-3 py-1.5 rounded-full bg-indigo-600 hover:bg-indigo-500 text-white text-xs font-medium shadow-xl cursor-pointer transition"
        >
          <ArrowDown className="w-3.5 h-3.5" />
          <span>Acompanhar ({formatDuration(currentTime)})</span>
        </button>
      )}
    </div>
  );
}
