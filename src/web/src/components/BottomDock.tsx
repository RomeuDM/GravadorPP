import { useEffect, useRef, useState } from 'react';
import {
  Check,
  ChevronDown,
  Edit3,
  Flag,
  Mic,
  Monitor,
  Pause,
  Play,
  RefreshCw,
  Scissors,
  SkipBack,
  SlidersHorizontal,
  Sparkles,
  Square,
  Volume2,
  X,
} from 'lucide-react';
import {
  AppSettings,
  AudioDeviceItem,
  MarkerItem,
  MonitorInfo,
  RecordingStatus,
} from '../types';
import { bridge, formatDuration } from '../bridge';

interface BottomDockProps {
  status: RecordingStatus;
  settings: AppSettings;
  devices: AudioDeviceItem[];
  monitors: MonitorInfo[];
  audioLevel: number;
  hasRealtimeModel: boolean;
  hasSelectedRecording: boolean;
  currentTime: number;
  duration: number;
  isPlaying: boolean;
  playbackRate: number;
  playbackBoost: number;
  markers: MarkerItem[];
  onToggleSource: (source: 'mic' | 'system' | 'screen') => void;
  onToggleRealtime: (enabled: boolean) => void;
  onStartRecording: () => void;
  onStopRecording: () => void;
  onPauseToggle: () => void;
  onPlayPause: () => void;
  onRestart: () => void;
  onCycleSpeed: () => void;
  onChangeBoost: (boost: number) => void;
  onAddMarker: () => void;
  onJumpToMarker: (sec: number) => void;
  onMarkersChanged: () => void;
  onSplitByMarkers?: () => void;
  onUpdateSettings: (next: AppSettings) => void;
  onRefreshDevices?: () => void;
}

export function BottomDock({
  status,
  settings,
  devices,
  monitors,
  audioLevel,
  hasRealtimeModel,
  hasSelectedRecording,
  currentTime,
  duration,
  isPlaying,
  playbackRate,
  playbackBoost,
  markers,
  onToggleSource,
  onToggleRealtime,
  onStartRecording,
  onStopRecording,
  onPauseToggle,
  onPlayPause,
  onRestart,
  onCycleSpeed,
  onChangeBoost,
  onAddMarker,
  onJumpToMarker,
  onMarkersChanged,
  onSplitByMarkers,
  onUpdateSettings,
  onRefreshDevices,
}: BottomDockProps) {
  const [openPopover, setOpenPopover] = useState<'devices' | 'volume' | 'markers' | null>(null);
  const [editingMarkerId, setEditingMarkerId] = useState<string | null>(null);
  const [editingMarkerLabel, setEditingMarkerLabel] = useState('');
  const dockRef = useRef<HTMLElement | null>(null);

  useEffect(() => {
    const onDocDown = (e: MouseEvent) => {
      if (dockRef.current && !dockRef.current.contains(e.target as Node)) {
        setOpenPopover(null);
      }
    };
    window.addEventListener('mousedown', onDocDown);
    return () => window.removeEventListener('mousedown', onDocDown);
  }, []);

  const isRecording = status.state === 'recording';
  const isPaused = status.state === 'paused';
  const isActive = isRecording || isPaused;
  const vuPercent = Math.min(100, Math.round(audioLevel * 220));

  const micDevices = devices.filter((d) => d.flow === 'capture');
  const renderDevices = devices.filter((d) => d.flow === 'render');
  const activeMicName =
    micDevices.find((d) => d.id === settings.micDeviceId)?.name ||
    micDevices.find((d) => d.isDefault)?.name ||
    'Microfone padrão';

  async function handleRenameMarker(markerId: string) {
    if (!editingMarkerLabel.trim()) {
      setEditingMarkerId(null);
      return;
    }
    await bridge.call('rename_marker', {
      markerId,
      label: editingMarkerLabel.trim(),
    });
    setEditingMarkerId(null);
    onMarkersChanged();
  }

  async function handleDeleteMarker(markerId: string) {
    await bridge.call('delete_marker', { markerId });
    onMarkersChanged();
  }

  const sources = [
    {
      id: 'mic' as const,
      active: status.captureMic,
      icon: Mic,
      title: `Microfone (${status.captureMic ? 'Ativado' : 'Desativado'})`,
      activeCls:
        'bg-emerald-500/20 border-emerald-500/60 text-emerald-300 shadow-[0_0_10px_rgba(16,185,129,0.2)]',
      dotCls: 'bg-emerald-400',
    },
    {
      id: 'system' as const,
      active: status.captureSystem,
      icon: Volume2,
      title: `Áudio do Sistema (${status.captureSystem ? 'Ativado' : 'Desativado'})`,
      activeCls:
        'bg-indigo-500/20 border-indigo-500/60 text-indigo-300 shadow-[0_0_10px_rgba(99,102,241,0.2)]',
      dotCls: 'bg-indigo-400',
    },
    {
      id: 'screen' as const,
      active: status.captureScreen,
      icon: Monitor,
      title: `Gravar Tela (${status.captureScreen ? 'Ativado' : 'Desativado'})`,
      activeCls:
        'bg-amber-500/20 border-amber-500/60 text-amber-300 shadow-[0_0_10px_rgba(245,158,11,0.2)]',
      dotCls: 'bg-amber-400',
    },
  ];

  return (
    <footer
      ref={dockRef}
      className="h-[90px] shrink-0 bg-[#10131B] border-t border-white/[0.06] px-5 flex items-center justify-between gap-4 relative z-30 select-none"
    >
      {/* ESQUERDA: Bolinhas de captura + Tempo Real + Seletor rápido de microfone/tela */}
      <div className="flex items-center gap-2 relative min-w-0">
        <div className="flex items-center gap-1.5 bg-[#0B0D12] border border-white/[0.06] rounded-full px-2 py-1.5">
          {sources.map(({ id, active, icon: Icon, title, activeCls, dotCls }) => (
            <button
              key={id}
              type="button"
              disabled={isActive}
              onClick={() => onToggleSource(id)}
              title={title}
              className={`relative w-9 h-9 rounded-full border flex items-center justify-center transition cursor-pointer disabled:opacity-50 ${
                active
                  ? activeCls
                  : 'bg-slate-900/80 border-slate-800 text-slate-500 hover:text-slate-300 hover:border-slate-700'
              }`}
            >
              <Icon className="w-4 h-4" />
              {active && (
                <span className={`absolute -bottom-0.5 w-1.5 h-1.5 rounded-full ${dotCls}`} />
              )}
            </button>
          ))}
        </div>

        <button
          type="button"
          onClick={() => onToggleRealtime(!status.realtimeTranscriptionActive)}
          title={
            hasRealtimeModel
              ? `Transcrição em Tempo Real (${status.realtimeTranscriptionActive ? 'ON' : 'OFF'})`
              : 'Baixe o Nemotron 3.5 em Ajustes para usar Tempo Real'
          }
          className={`relative w-9 h-9 rounded-full border flex items-center justify-center transition cursor-pointer shrink-0 ${
            status.realtimeTranscriptionActive
              ? 'bg-emerald-500/20 border-emerald-500/60 text-emerald-300 shadow-[0_0_10px_rgba(16,185,129,0.2)]'
              : 'bg-[#0B0D12] border-slate-800 text-slate-500 hover:text-slate-300'
          }`}
        >
          <Sparkles className="w-4 h-4" />
          {status.realtimeTranscriptionActive && (
            <span className="absolute -bottom-0.5 w-1.5 h-1.5 rounded-full bg-emerald-400" />
          )}
        </button>

        <button
          type="button"
          onClick={() => setOpenPopover((p) => (p === 'devices' ? null : 'devices'))}
          title="Escolher microfone, saída de áudio e monitor"
          className="hidden md:inline-flex items-center gap-1.5 px-2.5 py-2 rounded-lg hover:bg-white/[0.05] text-xs text-slate-400 hover:text-slate-200 transition cursor-pointer max-w-[180px]"
        >
          <SlidersHorizontal className="w-3.5 h-3.5 shrink-0 text-slate-500" />
          <span className="truncate">{activeMicName}</span>
          <ChevronDown className="w-3.5 h-3.5 shrink-0 opacity-70" />
        </button>

        {openPopover === 'devices' && (
          <div className="absolute left-0 bottom-[82px] z-50 w-72 bg-[#111520] border border-white/10 rounded-xl p-3 shadow-2xl space-y-2.5 text-xs">
            <div className="flex items-center justify-between text-slate-300 font-medium">
              <span>Dispositivos & Tela</span>
              {onRefreshDevices && (
                <button
                  type="button"
                  onClick={onRefreshDevices}
                  title="Atualizar lista de dispositivos"
                  className="p-1 rounded hover:bg-white/[0.06] text-slate-400 hover:text-slate-200 cursor-pointer"
                >
                  <RefreshCw className="w-3 h-3" />
                </button>
              )}
            </div>

            <div className="space-y-1">
              <label className="text-[11px] text-slate-500">Microfone</label>
              <select
                disabled={isActive}
                value={settings.micDeviceId || ''}
                onChange={(e) =>
                  onUpdateSettings({
                    ...settings,
                    micDeviceId: e.target.value || null,
                  })
                }
                className="w-full bg-[#0B0D12] border border-white/[0.08] rounded-lg px-2 py-1.5 text-xs text-slate-200 focus:outline-none disabled:opacity-50"
              >
                <option value="">Padrão do Windows</option>
                {micDevices.map((d) => (
                  <option key={d.id} value={d.id}>
                    {d.name}
                  </option>
                ))}
              </select>
            </div>

            <div className="space-y-1">
              <label className="text-[11px] text-slate-500">Áudio do Sistema</label>
              <select
                disabled={isActive}
                value={settings.loopbackDeviceId || ''}
                onChange={(e) =>
                  onUpdateSettings({
                    ...settings,
                    loopbackDeviceId: e.target.value || null,
                  })
                }
                className="w-full bg-[#0B0D12] border border-white/[0.08] rounded-lg px-2 py-1.5 text-xs text-slate-200 focus:outline-none disabled:opacity-50"
              >
                <option value="">Saída padrão do Windows</option>
                {renderDevices.map((d) => (
                  <option key={d.id} value={d.id}>
                    {d.name}
                  </option>
                ))}
              </select>
            </div>

            {monitors.length > 0 && (
              <div className="space-y-1">
                <label className="text-[11px] text-slate-500">Tela / Monitor</label>
                <select
                  disabled={isActive}
                  value={settings.selectedMonitorIndex ?? 0}
                  onChange={(e) =>
                    onUpdateSettings({
                      ...settings,
                      selectedMonitorIndex: Number(e.target.value),
                    })
                  }
                  className="w-full bg-[#0B0D12] border border-white/[0.08] rounded-lg px-2 py-1.5 text-xs text-slate-200 focus:outline-none disabled:opacity-50"
                >
                  {monitors.map((m) => (
                    <option key={m.index} value={m.index}>
                      {m.name}
                    </option>
                  ))}
                </select>
              </div>
            )}
          </div>
        )}
      </div>

      {/* CENTRO: Botão Gravar / Parar + Pausar + Cronômetro + Play/Pause + Reiniciar */}
      <div className="flex items-center gap-3 sm:gap-4 shrink-0">
        {!isActive ? (
          <button
            type="button"
            onClick={onStartRecording}
            title="Iniciar gravação (Ctrl+Shift+R)"
            className="w-12 h-12 rounded-full bg-rose-600 hover:bg-rose-500 text-white flex items-center justify-center shadow-lg shadow-rose-950/50 transition cursor-pointer"
          >
            <span className="w-4 h-4 rounded-full bg-white" />
          </button>
        ) : (
          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={onStopRecording}
              title="Parar gravação (Ctrl+Shift+R)"
              className="w-12 h-12 rounded-full bg-rose-600 hover:bg-rose-500 text-white flex items-center justify-center shadow-lg shadow-rose-950/50 transition cursor-pointer animate-pulse"
            >
              <Square className="w-4 h-4 fill-white" />
            </button>
            <button
              type="button"
              onClick={onPauseToggle}
              title={isPaused ? 'Retomar (Ctrl+Shift+P)' : 'Pausar (Ctrl+Shift+P)'}
              className="w-10 h-10 rounded-full bg-slate-800 hover:bg-slate-700 border border-white/10 text-slate-100 flex items-center justify-center transition cursor-pointer"
            >
              {isPaused ? <Play className="w-4 h-4 ml-0.5" /> : <Pause className="w-4 h-4" />}
            </button>
          </div>
        )}

        <div className="flex flex-col items-center min-w-[112px]">
          <div className="font-mono tabular-nums text-sm sm:text-base font-semibold text-slate-100">
            {isActive ? (
              <span>{formatDuration(status.elapsedSeconds)}</span>
            ) : (
              <>
                <span>{formatDuration(currentTime)}</span>
                <span className="text-slate-600 mx-1">/</span>
                <span className="text-slate-400">{formatDuration(duration)}</span>
              </>
            )}
          </div>
          {isActive && (
            <div className="w-24 h-1.5 bg-slate-800 rounded-full overflow-hidden mt-1.5">
              <div
                className={`h-full transition-all duration-75 ${
                  vuPercent > 80 ? 'bg-rose-500' : 'bg-indigo-400'
                }`}
                style={{ width: `${isRecording ? Math.max(6, vuPercent) : 0}%` }}
              />
            </div>
          )}
        </div>

        {!isActive && hasSelectedRecording && (
          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={onPlayPause}
              title={isPlaying ? 'Pausar reprodução (Espaço)' : 'Reproduzir (Espaço)'}
              className="w-11 h-11 rounded-full bg-[#171C2A] hover:bg-indigo-600 border border-white/10 hover:border-indigo-400 text-slate-100 flex items-center justify-center transition cursor-pointer"
            >
              {isPlaying ? <Pause className="w-5 h-5" /> : <Play className="w-5 h-5 ml-0.5" />}
            </button>
            <button
              type="button"
              onClick={onRestart}
              title="Voltar ao início"
              className="hidden sm:flex w-9 h-9 rounded-full hover:bg-white/[0.06] text-slate-400 hover:text-slate-100 items-center justify-center transition cursor-pointer"
            >
              <SkipBack className="w-4 h-4" />
            </button>
          </div>
        )}
      </div>

      {/* DIREITA: Velocidade (1x..2x) + Volume (100%..400%) + Marcar Momento */}
      <div className="flex items-center gap-2 relative shrink-0">
        {!isActive && hasSelectedRecording && (
          <>
            <button
              type="button"
              onClick={onCycleSpeed}
              title="Velocidade de reprodução"
              className="px-2.5 py-2 rounded-lg hover:bg-white/[0.06] text-xs font-mono tabular-nums text-slate-300 hover:text-white transition cursor-pointer"
            >
              {playbackRate}x
            </button>

            <button
              type="button"
              onClick={() => setOpenPopover((p) => (p === 'volume' ? null : 'volume'))}
              title="Amplificador de áudio (100% a 400%)"
              className={`px-2.5 py-2 rounded-lg hover:bg-white/[0.06] text-xs transition cursor-pointer flex items-center gap-1.5 ${
                playbackBoost > 1.05 ? 'text-amber-300' : 'text-slate-400 hover:text-slate-100'
              }`}
            >
              <Volume2 className="w-4 h-4" />
              {playbackBoost > 1.05 && (
                <span className="font-mono text-xs font-semibold">
                  {Math.round(playbackBoost * 100)}%
                </span>
              )}
            </button>
          </>
        )}

        {(isActive || hasSelectedRecording) && (
          <div className="flex items-center bg-[#0B0D12] border border-white/[0.08] rounded-xl overflow-hidden">
            <button
              type="button"
              onClick={onAddMarker}
              title="Marcar momento agora (Ctrl+Shift+M)"
              className="px-3 py-2 hover:bg-white/[0.05] text-xs text-slate-200 flex items-center gap-1.5 cursor-pointer transition"
            >
              <Flag className="w-4 h-4 text-amber-400" />
              <span className="hidden sm:inline">Marcar</span>
              <span className="font-mono text-xs text-amber-300/90">
                {isActive ? status.markerCount : markers.length}
              </span>
            </button>
            {!isActive && hasSelectedRecording && (
              <button
                type="button"
                onClick={() => setOpenPopover((p) => (p === 'markers' ? null : 'markers'))}
                title="Ver momentos marcados"
                className="px-2 py-2 border-l border-white/[0.08] hover:bg-white/[0.05] text-slate-400 hover:text-slate-100 cursor-pointer"
              >
                <ChevronDown className="w-4 h-4" />
              </button>
            )}
          </div>
        )}

        {openPopover === 'volume' && (
          <div className="absolute right-12 bottom-[82px] z-50 w-56 bg-[#111520] border border-white/10 rounded-xl p-3 shadow-2xl text-xs space-y-2">
            <div className="flex items-center justify-between">
              <span className="text-slate-400">Amplificar volume</span>
              <button
                type="button"
                onClick={() => onChangeBoost(1.0)}
                className="font-mono font-semibold text-amber-300 hover:text-amber-200 cursor-pointer"
              >
                {Math.round(playbackBoost * 100)}%
              </button>
            </div>
            <input
              type="range"
              min={1.0}
              max={4.0}
              step={0.25}
              value={playbackBoost}
              onChange={(e) => onChangeBoost(Number(e.target.value))}
              className="w-full accent-amber-400 cursor-pointer"
            />
            <p className="text-[11px] text-slate-500">
              Ganho via Web Audio (até 400%) para ouvir gravações baixas sem alterar o arquivo.
            </p>
          </div>
        )}

        {openPopover === 'markers' && (
          <div className="absolute right-0 bottom-[82px] z-50 w-72 bg-[#111520] border border-white/10 rounded-xl p-2 shadow-2xl text-xs space-y-1.5">
            <div className="flex items-center justify-between px-2 py-1 text-slate-400 font-medium">
              <span>Momentos marcados ({markers.length})</span>
              {markers.length > 0 && onSplitByMarkers && (
                <button
                  type="button"
                  onClick={() => {
                    setOpenPopover(null);
                    onSplitByMarkers();
                  }}
                  title="Criar recortes nos marcadores"
                  className="inline-flex items-center gap-1 text-[11px] text-indigo-300 hover:text-indigo-200 cursor-pointer"
                >
                  <Scissors className="w-3 h-3" />
                  <span>Dividir</span>
                </button>
              )}
            </div>

            {markers.length === 0 ? (
              <div className="px-2 py-3 text-slate-500 text-center">
                Nenhum momento marcado ainda.
              </div>
            ) : (
              <div className="max-h-52 overflow-y-auto space-y-1">
                {markers.map((m) =>
                  editingMarkerId === m.id ? (
                    <div
                      key={m.id}
                      className="flex items-center gap-1.5 bg-[#0B0D12] border border-amber-500/40 rounded-lg px-2 py-1"
                    >
                      <span className="font-mono text-amber-300 shrink-0">
                        {formatDuration(m.timeSeconds)}
                      </span>
                      <input
                        autoFocus
                        value={editingMarkerLabel}
                        onChange={(e) => setEditingMarkerLabel(e.target.value)}
                        onKeyDown={(e) => {
                          if (e.key === 'Enter') handleRenameMarker(m.id);
                          if (e.key === 'Escape') setEditingMarkerId(null);
                        }}
                        className="flex-1 min-w-0 bg-transparent text-slate-100 focus:outline-none"
                      />
                      <button
                        type="button"
                        onClick={() => handleRenameMarker(m.id)}
                        className="text-emerald-400 hover:text-emerald-300 cursor-pointer"
                      >
                        <Check className="w-3.5 h-3.5" />
                      </button>
                    </div>
                  ) : (
                    <div
                      key={m.id}
                      className="group flex items-center justify-between gap-1 rounded-lg px-2 py-1.5 hover:bg-white/[0.04]"
                    >
                      <button
                        type="button"
                        onClick={() => {
                          setOpenPopover(null);
                          onJumpToMarker(m.timeSeconds);
                        }}
                        className="flex items-center gap-2 min-w-0 flex-1 text-left cursor-pointer"
                      >
                        <span className="font-mono text-amber-300 font-semibold shrink-0">
                          {formatDuration(m.timeSeconds)}
                        </span>
                        <span className="text-slate-200 truncate">{m.label}</span>
                      </button>
                      <div className="flex items-center gap-1 opacity-0 group-hover:opacity-100 transition shrink-0">
                        <button
                          type="button"
                          onClick={() => {
                            setEditingMarkerId(m.id);
                            setEditingMarkerLabel(m.label);
                          }}
                          title="Renomear"
                          className="p-0.5 text-slate-400 hover:text-amber-200 cursor-pointer"
                        >
                          <Edit3 className="w-3 h-3" />
                        </button>
                        <button
                          type="button"
                          onClick={() => handleDeleteMarker(m.id)}
                          title="Remover"
                          className="p-0.5 text-slate-400 hover:text-rose-400 cursor-pointer"
                        >
                          <X className="w-3 h-3" />
                        </button>
                      </div>
                    </div>
                  )
                )}
              </div>
            )}
          </div>
        )}
      </div>
    </footer>
  );
}
