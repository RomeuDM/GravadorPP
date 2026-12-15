import { useEffect, useState } from 'react';
import { Sparkles, Download, AlertCircle, Users, Check, Edit3, X, Copy } from 'lucide-react';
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
  onCancel: () => void;
  onSeek: (sec: number) => void;
  onOpenSettings: () => void;
  onTranscriptUpdated: () => void;
}

function speakerColor(speaker: string): string {
  const low = speaker.toLowerCase();
  if (low === 'você' || low === 'voce') return 'bg-emerald-500/20 text-emerald-300 border-emerald-500/40';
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
  onCancel,
  onSeek,
  onOpenSettings,
  onTranscriptUpdated,
}: TranscriptPanelProps) {
  const downloadedModels = models.filter((m) => m.isDownloaded);
  const [selectedModel, setSelectedModel] = useState(defaultRobustModelId);
  const [separateSpeakers, setSeparateSpeakers] = useState(separateSpeakersDefault);
  const [exportMsg, setExportMsg] = useState<string | null>(null);
  const [renamingSpeaker, setRenamingSpeaker] = useState<string | null>(null);
  const [renameValue, setRenameValue] = useState('');

  useEffect(() => {
    setSelectedModel(defaultRobustModelId);
  }, [defaultRobustModelId]);

  useEffect(() => {
    setSeparateSpeakers(separateSpeakersDefault);
  }, [separateSpeakersDefault]);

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
    <div className="space-y-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <p className="text-xs text-slate-400">
          {hasDualTracks
            ? 'Faixas separadas (Você vs Sistema)'
            : 'Áudio em faixa única'}
          {diarizationInstalled
            ? ' • Diarização Sherpa-ONNX ativa'
            : ''}
        </p>

        <div className="flex flex-wrap items-center gap-2">
          <label className="flex items-center gap-1.5 text-xs text-slate-300 bg-[#0B0D12] border border-white/[0.06] rounded-lg px-2.5 py-1.5 cursor-pointer">
            <input
              type="checkbox"
              checked={separateSpeakers}
              onChange={(e) => setSeparateSpeakers(e.target.checked)}
              className="accent-indigo-500"
            />
            <Users className="w-3.5 h-3.5 text-indigo-400" />
            <span>Separar pessoas</span>
          </label>

          {downloadedModels.length > 0 ? (
            <>
              <select
                value={modelToUse}
                onChange={(e) => setSelectedModel(e.target.value)}
                disabled={isBusy}
                className="bg-[#0B0D12] border border-white/[0.06] rounded-lg px-2.5 py-1.5 text-xs text-slate-200 focus:outline-none disabled:opacity-50"
              >
                {downloadedModels.map((m) => (
                  <option key={m.id} value={m.id}>
                    {m.name} {m.badge ? `[${m.badge}]` : ''}
                  </option>
                ))}
              </select>
              {isBusy ? (
                <button
                  onClick={onCancel}
                  className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-rose-600/20 hover:bg-rose-600/35 border border-rose-500/40 text-rose-300 text-xs font-medium transition cursor-pointer"
                >
                  <X className="w-3.5 h-3.5" />
                  <span>Cancelar</span>
                </button>
              ) : (
                <button
                  onClick={handleTranscribe}
                  className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-indigo-600 hover:bg-indigo-500 text-white text-xs font-medium transition cursor-pointer"
                >
                  <Sparkles className="w-3.5 h-3.5" />
                  <span>Transcrever</span>
                </button>
              )}
            </>
          ) : (
            <button
              onClick={onOpenSettings}
              className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-amber-500/20 border border-amber-500/40 text-amber-300 text-xs font-medium cursor-pointer"
            >
              <Download className="w-3.5 h-3.5" />
              <span>Baixar Modelo de Transcrição</span>
            </button>
          )}
        </div>
      </div>

      {isBusy && (
        <div className="bg-indigo-500/10 border border-indigo-500/30 rounded-xl px-3.5 py-2.5 space-y-2">
          <div className="flex items-center justify-between gap-2 text-xs text-indigo-200">
            <span className="truncate">{progressInfo?.message || 'Processando áudio localmente...'}</span>
            <div className="flex items-center gap-2 shrink-0">
              <span className="font-mono text-indigo-300 font-semibold">{progressPct}%</span>
              <button
                onClick={onCancel}
                className="inline-flex items-center gap-1 px-2 py-0.5 rounded bg-rose-500/20 hover:bg-rose-500/35 text-rose-300 text-[11px] cursor-pointer"
              >
                <X className="w-3 h-3" />
                <span>Cancelar</span>
              </button>
            </div>
          </div>
          <div className="h-2 w-full bg-slate-800/90 rounded-full overflow-hidden">
            <div
              className="h-full bg-gradient-to-r from-indigo-500 to-violet-500 transition-all duration-200"
              style={{ width: `${progressPct}%` }}
            />
          </div>
        </div>
      )}

      {effectiveStatus === 'error' && (
        <div className="flex items-center gap-2 text-xs text-rose-300 bg-rose-500/10 border border-rose-500/30 rounded-xl px-3 py-2">
          <AlertCircle className="w-4 h-4" />
          <span>{progressInfo?.message || 'Erro ao transcrever.'}</span>
        </div>
      )}

      {transcript ? (
        <div className="space-y-3">
          <div className="flex items-center justify-between text-xs text-slate-400">
            <span>
              Modelo: <strong className="text-slate-200">{transcript.modelId}</strong> • Clique no
              nome do falante para renomear
            </span>
            <div className="flex items-center gap-1.5">
              <button
                onClick={() => {
                  navigator.clipboard?.writeText(transcript.fullText || '').catch(() => {});
                  setExportMsg('Transcrição copiada para a área de transferência.');
                  setTimeout(() => setExportMsg(null), 3000);
                }}
                className="inline-flex items-center gap-1 px-2 py-1 rounded bg-slate-800 hover:bg-slate-700 text-slate-200 cursor-pointer"
                title="Copiar texto completo"
              >
                <Copy className="w-3 h-3" />
                <span>Copiar</span>
              </button>
              <button
                onClick={() => handleExport('txt')}
                className="px-2 py-1 rounded bg-slate-800 hover:bg-slate-700 text-slate-200 cursor-pointer"
              >
                .TXT
              </button>
              <button
                onClick={() => handleExport('srt')}
                className="px-2 py-1 rounded bg-slate-800 hover:bg-slate-700 text-slate-200 cursor-pointer"
              >
                .SRT
              </button>
              <button
                onClick={() => handleExport('md')}
                className="px-2 py-1 rounded bg-slate-800 hover:bg-slate-700 text-slate-200 cursor-pointer"
              >
                .MD
              </button>
            </div>
          </div>

          {exportMsg && (
            <div className="text-[11px] text-emerald-300 bg-emerald-500/10 border border-emerald-500/30 rounded-lg px-2.5 py-1.5">
              {exportMsg}
            </div>
          )}

          <div className="max-h-72 overflow-y-auto space-y-1.5 pr-1">
            {transcript.segments.length > 0 ? (
              transcript.segments.map((seg, i) => (
                <div
                  key={i}
                  className="flex items-start gap-2.5 p-2 rounded-xl hover:bg-slate-800/50 transition group"
                >
                  <button
                    onClick={() => onSeek(seg.start)}
                    className="font-mono text-[11px] text-indigo-400 hover:text-indigo-300 shrink-0 mt-0.5 cursor-pointer"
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
                            className="bg-[#0B0D12] border border-indigo-500 rounded px-1.5 py-0.5 text-[11px] text-slate-100 w-28 focus:outline-none"
                          />
                          <button
                            onClick={() => handleSaveRename(seg.speaker!)}
                            className="p-0.5 text-emerald-400 hover:text-emerald-300 cursor-pointer"
                          >
                            <Check className="w-3.5 h-3.5" />
                          </button>
                        </div>
                      ) : (
                        <button
                          onClick={() => {
                            setRenamingSpeaker(seg.speaker!);
                            setRenameValue(seg.speaker!);
                          }}
                          title="Clique para renomear este falante"
                          className={`inline-flex items-center gap-1 px-2 py-0.5 rounded-md border text-[11px] font-medium cursor-pointer ${speakerColor(
                            seg.speaker
                          )}`}
                        >
                          <span>{seg.speaker}</span>
                          <Edit3 className="w-2.5 h-2.5 opacity-60" />
                        </button>
                      )}
                    </div>
                  )}

                  <button
                    onClick={() => onSeek(seg.start)}
                    className="text-left text-xs text-slate-200 leading-relaxed flex-1 cursor-pointer"
                  >
                    {seg.text}
                  </button>
                </div>
              ))
            ) : (
              <p className="text-xs text-slate-200 leading-relaxed whitespace-pre-wrap p-2">
                {transcript.fullText}
              </p>
            )}
          </div>
        </div>
      ) : (
        !isBusy && (
          <div className="text-xs text-slate-500 py-8 text-center border border-dashed border-white/[0.06] rounded-xl">
            Nenhuma transcrição salva ainda. Clique em <strong className="text-slate-300">Transcrever</strong> para iniciar a transcrição local.
          </div>
        )
      )}
    </div>
  );
}
