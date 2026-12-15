import {
  Mic,
  Volume2,
  Monitor,
  Play,
  Pause,
  Square,
  Flag,
  Sparkles,
  Minimize2,
  EyeOff,
  Power,
  Settings,
  Loader2,
} from 'lucide-react';
import { MonitorInfo, RecordingStatus, WhisperEngineStatus } from '../types';
import { formatDuration } from '../bridge';

interface RecorderBarProps {
  status: RecordingStatus;
  audioLevel: number;
  hasRealtimeModel: boolean;
  whisperEngine: WhisperEngineStatus;
  firstDownloadedModelId?: string;
  isModelBusy?: boolean;
  isModelExecuting?: boolean;
  monitors?: MonitorInfo[];
  selectedMonitorIndex?: number;
  onSelectMonitor?: (index: number) => void;
  onToggleSource: (source: 'mic' | 'system' | 'screen') => void;
  onStart: () => void;
  onStop: () => void;
  onPauseToggle: () => void;
  onAddMarker: () => void;
  onToggleRealtime: (enabled: boolean) => void;
  onLoadModel: () => void;
  onUnloadModel: () => void;
  onOpenSettings: () => void;
  onSwitchToPill: () => void;
  onEnterInvisible: () => void;
}

export function RecorderBar({
  status,
  audioLevel,
  hasRealtimeModel,
  whisperEngine,
  firstDownloadedModelId,
  isModelBusy = false,
  isModelExecuting = false,
  monitors = [],
  selectedMonitorIndex = 0,
  onSelectMonitor,
  onToggleSource,
  onStart,
  onStop,
  onPauseToggle,
  onAddMarker,
  onToggleRealtime,
  onLoadModel,
  onUnloadModel,
  onOpenSettings,
  onSwitchToPill,
  onEnterInvisible,
}: RecorderBarProps) {
  const isRecording = status.state === 'recording';
  const isPaused = status.state === 'paused';
  const isActive = isRecording || isPaused;
  const vuPercent = Math.min(100, Math.round(audioLevel * 220));

  const sources = [
    {
      id: 'mic' as const,
      active: status.captureMic,
      icon: Mic,
      title: `Microfone (${status.captureMic ? 'Ativado' : 'Desativado'})`,
      activeCls: 'bg-emerald-500/20 border-emerald-500/60 text-emerald-300 shadow-[0_0_12px_rgba(16,185,129,0.2)]',
      dotCls: 'bg-emerald-400',
    },
    {
      id: 'system' as const,
      active: status.captureSystem,
      icon: Volume2,
      title: `Áudio do Sistema (${status.captureSystem ? 'Ativado' : 'Desativado'})`,
      activeCls: 'bg-indigo-500/20 border-indigo-500/60 text-indigo-300 shadow-[0_0_12px_rgba(99,102,241,0.2)]',
      dotCls: 'bg-indigo-400',
    },
    {
      id: 'screen' as const,
      active: status.captureScreen,
      icon: Monitor,
      title: `Gravar Tela (${status.captureScreen ? 'Ativado' : 'Desativado'})`,
      activeCls: 'bg-amber-500/20 border-amber-500/60 text-amber-300 shadow-[0_0_12px_rgba(245,158,11,0.2)]',
      dotCls: 'bg-amber-400',
    },
  ];

  return (
    <header className="border-b border-white/[0.06] bg-[#10131B] px-5 py-2.5 flex flex-wrap items-center justify-between gap-4">
      {/* Bolinhas toggle de captura + Tempo Real */}
      <div className="flex items-center gap-2">
        <div className="flex items-center gap-1.5 bg-[#0B0D12] border border-white/[0.06] rounded-full px-2 py-1">
          {sources.map(({ id, active, icon: Icon, title, activeCls, dotCls }) => (
            <button
              key={id}
              disabled={isActive}
              onClick={() => onToggleSource(id)}
              title={title}
              className={`relative w-8 h-8 rounded-full border flex items-center justify-center transition cursor-pointer disabled:opacity-50 ${
                active
                  ? activeCls
                  : 'bg-slate-900/80 border-slate-800 text-slate-500 hover:text-slate-300 hover:border-slate-700'
              }`}
            >
              <Icon className="w-3.5 h-3.5" />
              {active && (
                <span className={`absolute -bottom-0.5 w-1.5 h-1.5 rounded-full ${dotCls}`} />
              )}
            </button>
          ))}
        </div>

        <button
          onClick={() => onToggleRealtime(!status.realtimeTranscriptionActive)}
          title={
            hasRealtimeModel
              ? `Transcrição em Tempo Real (${status.realtimeTranscriptionActive ? 'ON' : 'OFF'})`
              : 'Baixe o Nemotron 3.5 em Ajustes para usar Tempo Real'
          }
          className={`relative w-8 h-8 rounded-full border flex items-center justify-center transition cursor-pointer ${
            status.realtimeTranscriptionActive
              ? 'bg-emerald-500/20 border-emerald-500/60 text-emerald-300 shadow-[0_0_12px_rgba(16,185,129,0.2)]'
              : 'bg-[#0B0D12] border-slate-800 text-slate-500 hover:text-slate-300'
          }`}
        >
          <Sparkles className="w-3.5 h-3.5" />
          {status.realtimeTranscriptionActive && (
            <span className="absolute -bottom-0.5 w-1.5 h-1.5 rounded-full bg-emerald-400" />
          )}
        </button>

        {status.captureScreen && monitors.length > 0 && (
          <select
            disabled={isActive}
            value={selectedMonitorIndex}
            onChange={(e) => onSelectMonitor?.(Number(e.target.value))}
            title="Monitor / Tela que será gravado"
            className="hidden md:block max-w-[175px] bg-[#0B0D12] border border-amber-500/30 rounded-full px-2.5 py-1 text-[11px] text-amber-200 focus:outline-none disabled:opacity-50"
          >
            {monitors.map((m) => (
              <option key={m.index} value={m.index}>
                {m.name}
              </option>
            ))}
          </select>
        )}
      </div>

      {/* Controles centrais de gravação + VU */}
      <div className="flex items-center gap-2.5">
        <div className="flex items-center gap-2.5 bg-[#0B0D12] border border-white/[0.06] rounded-full px-3.5 py-1.5">
          <span
            className={`w-2 h-2 rounded-full ${
              isRecording
                ? 'bg-rose-500 animate-pulse'
                : isPaused
                  ? 'bg-amber-400'
                  : 'bg-emerald-500'
            }`}
          />
          <span className="font-mono text-xs font-semibold tabular-nums text-slate-100 w-12">
            {formatDuration(status.elapsedSeconds)}
          </span>
          <div className="w-20 h-1.5 bg-slate-800/90 rounded-full overflow-hidden">
            <div
              className={`h-full transition-all duration-75 ${
                vuPercent > 80 ? 'bg-rose-500' : 'bg-indigo-500'
              }`}
              style={{ width: `${isRecording ? Math.max(4, vuPercent) : 0}%` }}
            />
          </div>
        </div>

        {!isActive ? (
          <button
            onClick={onStart}
            className="flex items-center gap-2 px-4 py-1.5 rounded-full bg-rose-600 hover:bg-rose-500 text-white text-xs font-semibold shadow-lg shadow-rose-950/50 transition cursor-pointer"
          >
            <span className="w-2 h-2 rounded-full bg-white" />
            <span>Gravar</span>
          </button>
        ) : (
          <div className="flex items-center gap-1.5">
            <button
              onClick={onPauseToggle}
              className="flex items-center gap-1.5 px-3 py-1.5 rounded-full bg-slate-800 hover:bg-slate-700 text-slate-100 text-xs font-medium transition cursor-pointer"
            >
              {isPaused ? <Play className="w-3.5 h-3.5" /> : <Pause className="w-3.5 h-3.5" />}
              <span>{isPaused ? 'Retomar' : 'Pausar'}</span>
            </button>
            <button
              onClick={onAddMarker}
              title="Marcar momento no áudio (Ctrl+Shift+M)"
              className="flex items-center gap-1.5 px-3 py-1.5 rounded-full bg-indigo-500/20 hover:bg-indigo-500/30 border border-indigo-500/40 text-indigo-300 text-xs font-medium transition cursor-pointer"
            >
              <Flag className="w-3.5 h-3.5" />
              <span>{status.markerCount}</span>
            </button>
            <button
              onClick={onStop}
              className="flex items-center gap-1.5 px-4 py-1.5 rounded-full bg-rose-600 hover:bg-rose-500 text-white text-xs font-semibold transition cursor-pointer"
            >
              <Square className="w-3 h-3 fill-white" />
              <span>Parar</span>
            </button>
          </div>
        )}
      </div>

      {/* Status discreto do modelo + Modos de janela + Ajustes */}
      <div className="flex items-center gap-1.5">
        {(() => {
          const isLoadingModel = isModelBusy || whisperEngine.state === 'loading';
          const isActiveSpin = isLoadingModel || isModelExecuting;
          const isReady = whisperEngine.state === 'ready';
          return (
            <div
              className={`hidden sm:flex items-center gap-1.5 bg-[#0B0D12] border rounded-full pl-2.5 pr-1 py-1 text-[11px] transition-colors ${
                isLoadingModel
                  ? 'border-amber-500/45 text-amber-200'
                  : isModelExecuting
                    ? 'border-indigo-500/50 text-indigo-200 shadow-[0_0_12px_rgba(99,102,241,0.22)]'
                    : 'border-white/[0.06] text-slate-300'
              }`}
            >
              <span
                className={`w-1.5 h-1.5 rounded-full shrink-0 ${
                  isLoadingModel
                    ? 'bg-amber-400 animate-pulse'
                    : isModelExecuting
                      ? 'bg-indigo-400 animate-pulse'
                      : isReady
                        ? 'bg-emerald-400'
                        : 'bg-slate-600'
                }`}
              />
              <span className="max-w-[115px] truncate">
                {isLoadingModel
                  ? 'Carregando...'
                  : isReady
                    ? whisperEngine.loadedModelId
                    : isModelExecuting
                      ? 'Transcrevendo...'
                      : 'Modelo Off'}
              </span>
              {isActiveSpin ? (
                <button
                  disabled
                  title={
                    isLoadingModel
                      ? 'Carregando modelo na memória...'
                      : 'Modelo em execução (transcrevendo áudio)...'
                  }
                  className={`w-5 h-5 rounded-full flex items-center justify-center cursor-wait ${
                    isLoadingModel
                      ? 'bg-amber-500/20 text-amber-300'
                      : 'bg-indigo-500/25 text-indigo-300'
                  }`}
                >
                  <Loader2 className="w-3 h-3 animate-spin" />
                </button>
              ) : isReady ? (
                <button
                  onClick={onUnloadModel}
                  title="Descarregar modelo da RAM"
                  className="w-5 h-5 rounded-full bg-rose-500/15 hover:bg-rose-500/30 text-rose-300 flex items-center justify-center cursor-pointer"
                >
                  <Power className="w-2.5 h-2.5" />
                </button>
              ) : (
                firstDownloadedModelId && (
                  <button
                    onClick={onLoadModel}
                    title={`Carregar ${firstDownloadedModelId} na RAM`}
                    className="w-5 h-5 rounded-full bg-indigo-500/20 hover:bg-indigo-500/35 text-indigo-300 flex items-center justify-center cursor-pointer"
                  >
                    <Play className="w-2.5 h-2.5 ml-0.5" />
                  </button>
                )
              )}
            </div>
          );
        })()}

        <button
          onClick={onSwitchToPill}
          title="Ocultar Studio (mantém na RAM) e focar na Pílula Flutuante"
          className="flex items-center gap-1.5 px-3 py-1.5 rounded-full bg-slate-800/70 hover:bg-slate-700/80 text-slate-200 text-xs font-medium transition cursor-pointer"
        >
          <Minimize2 className="w-3.5 h-3.5 text-indigo-400" />
          <span>Pílula</span>
        </button>
        <button
          onClick={onEnterInvisible}
          title="Modo Invisível: oculta tudo na bandeja do Windows"
          className="flex items-center gap-1.5 px-3 py-1.5 rounded-full bg-slate-800/70 hover:bg-slate-700/80 text-slate-300 text-xs font-medium transition cursor-pointer"
        >
          <EyeOff className="w-3.5 h-3.5 text-slate-400" />
          <span>Invisível</span>
        </button>
        <button
          onClick={onOpenSettings}
          title="Configurações & Modelos"
          className="w-8 h-8 rounded-full bg-slate-800/70 hover:bg-slate-700/80 text-slate-300 flex items-center justify-center transition cursor-pointer"
        >
          <Settings className="w-3.5 h-3.5" />
        </button>
      </div>
    </header>
  );
}
