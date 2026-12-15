import { useEffect, useState } from 'react';
import {
  Square,
  Pause,
  Play,
  Flag,
  Maximize2,
  EyeOff,
  Mic,
  Volume2,
  Monitor,
  Sparkles,
  SlidersHorizontal,
  RefreshCw,
} from 'lucide-react';
import { getCurrentWindow } from '@tauri-apps/api/window';
import {
  AppSettings,
  AudioDeviceItem,
  InitState,
  MonitorInfo,
  RecordingStatus,
} from './types';
import { bridge, formatDuration } from './bridge';

export function PillApp() {
  const [status, setStatus] = useState<RecordingStatus | null>(null);
  const [settings, setSettings] = useState<AppSettings | null>(null);
  const [devices, setDevices] = useState<AudioDeviceItem[]>([]);
  const [monitors, setMonitors] = useState<MonitorInfo[]>([]);
  const [level, setLevel] = useState(0);
  const [hasCaption, setHasCaption] = useState(false);
  const [optionsOpen, setOptionsOpen] = useState(false);

  useEffect(() => {
    bridge.call<InitState>('get_init_state').then((data) => {
      setStatus(data.status);
      setSettings(data.settings);
      setDevices(data.devices || []);
      setMonitors(data.monitors || []);
    });

    const u1 = bridge.on('status_update', (st: RecordingStatus) => {
      setStatus(st);
      const wantCap =
        (st.state === 'recording' || st.state === 'paused') &&
        st.realtimeTranscriptionActive &&
        Boolean(st.lastRealtimeText?.trim());
      setHasCaption(wantCap);
    });

    const u2 = bridge.on('audio_level', (d: { level: number }) => {
      setLevel(Math.min(1, d.level * 2.5));
    });

    const u3 = bridge.on('settings_updated', (s: AppSettings) => {
      setSettings(s);
    });

    return () => {
      u1();
      u2();
      u3();
    };
  }, []);

  useEffect(() => {
    const height = optionsOpen
      ? hasCaption
        ? 294
        : 260
      : hasCaption
        ? 88
        : 54;
    bridge.call('resize_pill', { width: 492, height }).catch(() => {});
  }, [optionsOpen, hasCaption]);

  if (!status) return null;

  const isRec = status.state === 'recording';
  const isPaused = status.state === 'paused';
  const isActive = isRec || isPaused;

  const vuBars = [0.55, 0.85, 1.0, 0.7].map((w, idx) =>
    isRec ? Math.max(20, Math.min(100, Math.round(level * w * 100 + (idx % 2) * 8))) : 18
  );

  const micDevices = devices.filter((d) => d.flow === 'capture');
  const renderDevices = devices.filter((d) => d.flow === 'render');

  function startDrag(e: React.MouseEvent) {
    if ((e.target as HTMLElement).closest('button, select, input')) return;
    getCurrentWindow().startDragging().catch(() => {});
  }

  async function toggleSource(source: 'mic' | 'system' | 'screen') {
    if (!status || isActive) return;
    const nextMic = source === 'mic' ? !status.captureMic : status.captureMic;
    const nextSys = source === 'system' ? !status.captureSystem : status.captureSystem;
    const nextScr = source === 'screen' ? !status.captureScreen : status.captureScreen;
    if (!nextMic && !nextSys && !nextScr) return;
    await bridge.call('set_capture_toggles', {
      captureMic: nextMic,
      captureSystem: nextSys,
      captureScreen: nextScr,
    });
  }

  async function toggleRecord() {
    if (isActive) await bridge.call('stop_recording');
    else await bridge.call('start_recording');
  }

  async function saveSettingsPatch(patch: Partial<AppSettings>) {
    if (!settings) return;
    const updated = { ...settings, ...patch };
    setSettings(updated);
    await bridge.call('update_settings', { settings: updated });
  }

  async function refreshDevicesAndMonitors() {
    const [devs, mons] = await Promise.all([
      bridge.call<AudioDeviceItem[]>('list_devices').catch(() => devices),
      bridge.call<MonitorInfo[]>('list_monitors').catch(() => monitors),
    ]);
    setDevices(devs);
    setMonitors(mons);
  }

  const activeMonitor =
    monitors.find((m) => m.index === (settings?.selectedMonitorIndex ?? 0)) || monitors[0];

  return (
    <div
      onMouseDown={startDrag}
      onDoubleClick={(e) => {
        if (!(e.target as HTMLElement).closest('button, select, input')) {
          bridge.call('open_studio');
        }
      }}
      className="w-full h-full flex flex-col justify-start p-0.5 select-none cursor-grab active:cursor-grabbing"
    >
      <div
        className={`w-full rounded-[24px] bg-[#111520]/95 backdrop-blur-md border shadow-xl transition-colors px-2.5 py-2 flex flex-col gap-1.5 ${
          isRec ? 'border-rose-500/60' : 'border-slate-700/80'
        }`}
      >
        <div className="flex items-center justify-between gap-2">
          {/* Status + timer + VU */}
          <div className="flex items-center gap-2 shrink-0 pl-1">
            <span
              className={`w-2 h-2 rounded-full shrink-0 ${
                isRec
                  ? 'bg-rose-500 animate-pulse'
                  : isPaused
                    ? 'bg-amber-400'
                    : 'bg-emerald-500'
              }`}
            />
            <span className="font-mono text-xs font-semibold tabular-nums text-slate-100">
              {formatDuration(status.elapsedSeconds)}
            </span>
            <div className="flex items-center gap-0.5 h-3.5">
              {vuBars.map((h, i) => (
                <span
                  key={i}
                  className={`w-0.5 rounded-full transition-all duration-75 ${
                    isRec && h > 75
                      ? 'bg-rose-500'
                      : isRec
                        ? 'bg-indigo-400'
                        : 'bg-slate-600'
                  }`}
                  style={{ height: `${h}%` }}
                />
              ))}
            </div>
          </div>

          {/* Bolinhas toggle (Mic / Sistema / Tela / Tempo Real) */}
          <div className="flex items-center gap-1 bg-black/30 rounded-full px-1.5 py-0.5 border border-white/[0.05]">
            <button
              disabled={isActive}
              onClick={() => toggleSource('mic')}
              title={`Microfone (${status.captureMic ? 'ON' : 'OFF'})`}
              className={`w-6 h-6 rounded-full flex items-center justify-center transition cursor-pointer disabled:opacity-45 ${
                status.captureMic
                  ? 'bg-emerald-500/25 text-emerald-300 border border-emerald-500/50'
                  : 'text-slate-500 hover:text-slate-300'
              }`}
            >
              <Mic className="w-3 h-3" />
            </button>
            <button
              disabled={isActive}
              onClick={() => toggleSource('system')}
              title={`Áudio do Sistema (${status.captureSystem ? 'ON' : 'OFF'})`}
              className={`w-6 h-6 rounded-full flex items-center justify-center transition cursor-pointer disabled:opacity-45 ${
                status.captureSystem
                  ? 'bg-indigo-500/25 text-indigo-300 border border-indigo-500/50'
                  : 'text-slate-500 hover:text-slate-300'
              }`}
            >
              <Volume2 className="w-3 h-3" />
            </button>
            <button
              disabled={isActive}
              onClick={() => toggleSource('screen')}
              title={`Tela: ${activeMonitor ? activeMonitor.name : 'Principal'} (${
                status.captureScreen ? 'ON' : 'OFF'
              })`}
              className={`w-6 h-6 rounded-full flex items-center justify-center transition cursor-pointer disabled:opacity-45 ${
                status.captureScreen
                  ? 'bg-amber-500/25 text-amber-300 border border-amber-500/50'
                  : 'text-slate-500 hover:text-slate-300'
              }`}
            >
              <Monitor className="w-3 h-3" />
            </button>
            <button
              onClick={() =>
                bridge.call('set_realtime_enabled', {
                  enabled: !status.realtimeTranscriptionActive,
                })
              }
              title={`Tempo Real (${status.realtimeTranscriptionActive ? 'ON' : 'OFF'})`}
              className={`w-6 h-6 rounded-full flex items-center justify-center transition cursor-pointer ${
                status.realtimeTranscriptionActive
                  ? 'bg-emerald-500/25 text-emerald-300 border border-emerald-500/50'
                  : 'text-slate-500 hover:text-slate-300'
              }`}
            >
              <Sparkles className="w-3 h-3" />
            </button>
          </div>

          {/* Controles essenciais */}
          <div className="flex items-center gap-1 shrink-0">
            <button
              onClick={toggleRecord}
              title={isActive ? 'Parar (Ctrl+Shift+R)' : 'Gravar (Ctrl+Shift+R)'}
              className="w-7 h-7 rounded-full bg-rose-600 hover:bg-rose-500 text-white flex items-center justify-center transition cursor-pointer"
            >
              {isActive ? (
                <Square className="w-3 h-3 fill-white" />
              ) : (
                <span className="w-2.5 h-2.5 rounded-full bg-white" />
              )}
            </button>

            <button
              disabled={!isActive}
              onClick={() => bridge.call('pause_recording')}
              title={isPaused ? 'Retomar (Ctrl+Shift+P)' : 'Pausar (Ctrl+Shift+P)'}
              className="w-7 h-7 rounded-full bg-slate-800 hover:bg-slate-700 disabled:opacity-35 text-slate-200 flex items-center justify-center transition cursor-pointer"
            >
              {isPaused ? <Play className="w-3.5 h-3.5" /> : <Pause className="w-3.5 h-3.5" />}
            </button>

            <button
              disabled={!isActive}
              onClick={() => bridge.call('add_marker')}
              title="Marcar momento no áudio (Ctrl+Shift+M)"
              className="w-7 h-7 rounded-full bg-slate-800 hover:bg-slate-700 disabled:opacity-35 text-amber-300 flex items-center justify-center transition cursor-pointer"
            >
              <Flag className="w-3 h-3" />
            </button>

            <button
              onClick={() => {
                if (!optionsOpen) refreshDevicesAndMonitors();
                setOptionsOpen((v) => !v);
              }}
              title="Opções rápidas: Microfone, Sistema, Ganho e Tela"
              className={`w-7 h-7 rounded-full flex items-center justify-center transition cursor-pointer ${
                optionsOpen
                  ? 'bg-indigo-600 text-white'
                  : 'bg-slate-800 hover:bg-slate-700 text-slate-300'
              }`}
            >
              <SlidersHorizontal className="w-3.5 h-3.5" />
            </button>

            <button
              onClick={() => bridge.call('open_studio')}
              title="Abrir Studio completo"
              className="w-7 h-7 rounded-full bg-slate-800 hover:bg-slate-700 text-indigo-300 flex items-center justify-center transition cursor-pointer"
            >
              <Maximize2 className="w-3.5 h-3.5" />
            </button>

            <button
              onClick={() => bridge.call('enter_invisible')}
              title="Modo Invisível (só bandeja)"
              className="w-7 h-7 rounded-full bg-slate-800 hover:bg-slate-700 text-slate-400 hover:text-slate-200 flex items-center justify-center transition cursor-pointer"
            >
              <EyeOff className="w-3.5 h-3.5" />
            </button>
          </div>
        </div>

        {/* Painel rápido de Microfone, Ganho, Monitor e Sistema */}
        {optionsOpen && settings && (
          <div className="border-t border-slate-800/90 pt-2 px-1 space-y-2 text-[11px] text-slate-300">
            <div className="flex items-center justify-between gap-2">
              <span className="font-semibold text-slate-200 flex items-center gap-1.5">
                <SlidersHorizontal className="w-3 h-3 text-indigo-400" />
                <span>Ajustes Rápidos</span>
              </span>
              <button
                onClick={refreshDevicesAndMonitors}
                title="Atualizar lista de microfones e monitores"
                className="inline-flex items-center gap-1 px-2 py-0.5 rounded bg-slate-800 hover:bg-slate-700 text-slate-300 text-[10px] cursor-pointer"
              >
                <RefreshCw className="w-2.5 h-2.5" />
                <span>Atualizar</span>
              </button>
            </div>

            <div className="grid grid-cols-2 gap-2">
              <label className="space-y-0.5">
                <span className="text-[10px] text-slate-400 flex items-center gap-1">
                  <Mic className="w-2.5 h-2.5 text-emerald-400" /> Microfone
                </span>
                <select
                  disabled={isActive}
                  value={settings.micDeviceId || ''}
                  onChange={(e) => saveSettingsPatch({ micDeviceId: e.target.value || null })}
                  className="w-full bg-[#0B0D12] border border-white/[0.08] rounded-lg px-2 py-1 text-[11px] text-slate-200 disabled:opacity-50"
                >
                  <option value="">Padrão do Windows</option>
                  {micDevices.map((d) => (
                    <option key={d.id} value={d.id}>
                      {d.name}
                    </option>
                  ))}
                </select>
              </label>

              <label className="space-y-0.5">
                <span className="text-[10px] text-slate-400 flex items-center gap-1">
                  <Monitor className="w-2.5 h-2.5 text-amber-400" /> Tela / Monitor
                </span>
                <select
                  disabled={isActive}
                  value={settings.selectedMonitorIndex ?? 0}
                  onChange={(e) =>
                    saveSettingsPatch({ selectedMonitorIndex: Number(e.target.value) })
                  }
                  className="w-full bg-[#0B0D12] border border-white/[0.08] rounded-lg px-2 py-1 text-[11px] text-slate-200 disabled:opacity-50"
                >
                  {monitors.length > 0 ? (
                    monitors.map((m) => (
                      <option key={m.index} value={m.index}>
                        {m.name}
                      </option>
                    ))
                  ) : (
                    <option value={0}>Tela Principal</option>
                  )}
                </select>
              </label>

              <label className="space-y-0.5">
                <span className="text-[10px] text-slate-400 flex items-center gap-1">
                  <Volume2 className="w-2.5 h-2.5 text-indigo-400" /> Áudio do Sistema
                </span>
                <select
                  disabled={isActive}
                  value={settings.loopbackDeviceId || ''}
                  onChange={(e) => saveSettingsPatch({ loopbackDeviceId: e.target.value || null })}
                  className="w-full bg-[#0B0D12] border border-white/[0.08] rounded-lg px-2 py-1 text-[11px] text-slate-200 disabled:opacity-50"
                >
                  <option value="">Padrão do Windows</option>
                  {renderDevices.map((d) => (
                    <option key={d.id} value={d.id}>
                      {d.name}
                    </option>
                  ))}
                </select>
              </label>

              <div className="space-y-0.5">
                <div className="flex items-center justify-between text-[10px] text-slate-400">
                  <span>Ganho Mic</span>
                  <span className="font-mono text-emerald-300">
                    {(settings.micGain ?? 1).toFixed(1)}x
                  </span>
                </div>
                <input
                  type="range"
                  min={0.5}
                  max={3.0}
                  step={0.1}
                  value={settings.micGain ?? 1.0}
                  onChange={(e) => saveSettingsPatch({ micGain: Number(e.target.value) })}
                  className="w-full accent-emerald-500 cursor-pointer"
                />
              </div>
            </div>
          </div>
        )}

        {/* Legenda ao vivo */}
        {hasCaption && status.lastRealtimeText && (
          <div className="border-t border-slate-800 pt-1 text-[11px] text-slate-200 truncate px-1">
            {status.lastRealtimeSpeaker && (
              <span className="text-indigo-300 font-semibold mr-1">
                {status.lastRealtimeSpeaker}:
              </span>
            )}
            <span>{status.lastRealtimeText}</span>
          </div>
        )}
      </div>
    </div>
  );
}
