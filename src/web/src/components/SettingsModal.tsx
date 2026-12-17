import { useState } from 'react';
import {
  X,
  Download,
  Trash2,
  Cpu,
  CheckCircle2,
  Users,
  HardDrive,
  MemoryStick,
  Power,
  Play,
  Loader2,
  Sliders,
  Sparkles,
  FolderOpen,
  RotateCcw,
} from 'lucide-react';
import {
  AppSettings,
  AppUpdateInfo,
  AudioDeviceItem,
  DiarizationStatus,
  HardwareProfile,
  MonitorInfo,
  WhisperEngineStatus,
  WhisperModelInfo,
} from '../types';
import { bridge, formatBytes } from '../bridge';

interface SettingsModalProps {
  open: boolean;
  onClose: () => void;
  settings: AppSettings;
  hardware: HardwareProfile;
  whisperEngine: WhisperEngineStatus;
  devices: AudioDeviceItem[];
  monitors: MonitorInfo[];
  models: WhisperModelInfo[];
  diarization: DiarizationStatus;
  downloadProgress: Record<string, { percent: number; error?: string }>;
  diarizationProgress?: { percent: number; message?: string; error?: string; done?: boolean };
  onSaveSettings: (updated: AppSettings) => void;
  onModelsUpdated: (models: WhisperModelInfo[]) => void;
  onSelectRootDir: () => void;
  onResetRootDir: () => void;
}

export function SettingsModal({
  open,
  onClose,
  settings,
  hardware,
  whisperEngine,
  devices,
  monitors,
  models,
  diarization,
  downloadProgress,
  diarizationProgress,
  onSaveSettings,
  onModelsUpdated,
  onSelectRootDir,
  onResetRootDir,
}: SettingsModalProps) {
  const [tab, setTab] = useState<'models' | 'devices' | 'diarization' | 'advanced'>('models');
  const [checkingUpdate, setCheckingUpdate] = useState(false);
  const [updateCheckResult, setUpdateCheckResult] = useState<AppUpdateInfo | null>(null);
  const [updateCheckErr, setUpdateCheckErr] = useState<string | null>(null);

  if (!open) return null;

  const micDevices = devices.filter((d) => d.flow === 'capture');
  const renderDevices = devices.filter((d) => d.flow === 'render');

  function updateField<K extends keyof AppSettings>(key: K, value: AppSettings[K]) {
    onSaveSettings({ ...settings, [key]: value });
  }

  async function handleDownload(modelId: string) {
    await bridge.call('download_model', { modelId });
  }

  async function handleDeleteModel(modelId: string) {
    const next = await bridge.call<WhisperModelInfo[]>('delete_model', { modelId });
    onModelsUpdated(next);
  }

  async function handleLoadModel(modelId: string) {
    await bridge.call('warmup_whisper', { modelId });
  }

  async function handleUnloadModel() {
    await bridge.call('unload_whisper');
  }

  async function handleInstallDiarization() {
    await bridge.call('install_diarization');
  }

  const isDiarDownloading =
    diarizationProgress && !diarizationProgress.done && !diarizationProgress.error;

  return (
    <div className="fixed inset-0 z-50 bg-black/75 backdrop-blur-sm flex items-center justify-center p-4">
      <div className="bg-[#111520] border border-white/[0.08] rounded-2xl w-full max-w-3xl max-h-[88vh] flex flex-col shadow-2xl overflow-hidden">
        {/* Cabeçalho + abas */}
        <div className="px-5 pt-4 pb-3 border-b border-white/[0.06] space-y-3">
          <div className="flex items-center justify-between">
            <div>
              <h2 className="text-base font-semibold text-slate-100">Configurações & Modelos</h2>
              <p className="text-xs text-slate-400">
                {hardware.cpuName} • {hardware.whisperBackend}
              </p>
            </div>
            <button
              onClick={onClose}
              className="p-1.5 rounded-lg hover:bg-slate-800 text-slate-400 hover:text-slate-100 cursor-pointer"
            >
              <X className="w-5 h-5" />
            </button>
          </div>

          <div className="flex items-center gap-1.5">
            {[
              { id: 'models' as const, label: 'Modelos ASR', icon: Sparkles },
              { id: 'devices' as const, label: 'Áudio & Vídeo', icon: Sliders },
              { id: 'diarization' as const, label: 'Diarização & Atalhos', icon: Users },
            ].map(({ id, label, icon: Icon }) => (
              <button
                key={id}
                onClick={() => setTab(id)}
                className={`flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-xs font-medium transition cursor-pointer ${
                  tab === id
                    ? 'bg-indigo-600 text-white'
                    : 'bg-[#0B0D12] text-slate-400 hover:text-slate-200 border border-white/[0.06]'
                }`}
              >
                <Icon className="w-3.5 h-3.5" />
                <span>{label}</span>
              </button>
            ))}

            <button
              onClick={() => setTab('advanced')}
              title="Ajustes avançados de precisão dos modelos"
              className={`ml-auto px-2 py-1 rounded-md text-[11px] transition cursor-pointer ${
                tab === 'advanced'
                  ? 'bg-slate-800 text-slate-200 border border-white/[0.12]'
                  : 'text-slate-500 hover:text-slate-300'
              }`}
            >
              Avançado
            </button>
          </div>
        </div>

        <div className="overflow-y-auto p-5 space-y-5">
          {tab === 'models' && (
            <>
              {/* Barra de status do motor em memória */}
              <div className="bg-[#0B0D12] border border-white/[0.06] rounded-xl p-3.5 flex flex-wrap items-center justify-between gap-3">
                <div className="flex items-center gap-2.5 text-xs">
                  <span
                    className={`w-2.5 h-2.5 rounded-full ${
                      whisperEngine.state === 'ready'
                        ? 'bg-emerald-400 shadow-[0_0_8px_rgba(52,211,153,0.7)]'
                        : whisperEngine.state === 'loading'
                          ? 'bg-amber-400 animate-pulse'
                          : 'bg-slate-600'
                    }`}
                  />
                  <div>
                    <div className="font-semibold text-slate-100">
                      {whisperEngine.state === 'ready'
                        ? `Carregado na memória: ${whisperEngine.loadedModelId} (ONNX Local)`
                        : whisperEngine.state === 'loading'
                          ? whisperEngine.message
                          : 'Nenhum modelo carregado na RAM (modo leve)'}
                    </div>
                    <div className="text-[11px] text-slate-500">
                      Você decide quando carregar ou descarregar da memória.
                    </div>
                  </div>
                </div>

                {whisperEngine.state === 'ready' && (
                  <button
                    onClick={handleUnloadModel}
                    className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-rose-500/15 hover:bg-rose-500/25 border border-rose-500/30 text-rose-300 text-xs font-medium cursor-pointer"
                  >
                    <Power className="w-3.5 h-3.5" />
                    <span>Descarregar da RAM</span>
                  </button>
                )}
              </div>

              {/* Seletores + opção auto-warmup */}
              <div className="grid grid-cols-1 sm:grid-cols-2 gap-3 bg-[#0B0D12] border border-white/[0.06] rounded-xl p-3.5 text-xs">
                <label className="space-y-1">
                  <span className="text-slate-400 block">Modelo Tempo Real</span>
                  <select
                    value={settings.realtimeModelId}
                    onChange={(e) => updateField('realtimeModelId', e.target.value)}
                    className="w-full bg-[#111520] border border-white/[0.06] rounded-lg px-2.5 py-1.5 text-slate-200"
                  >
                    {models
                      .filter((m) => m.supportsRealtime)
                      .map((m) => (
                        <option key={m.id} value={m.id}>
                          {m.name} {m.isDownloaded ? '' : '(Baixar)'}
                        </option>
                      ))}
                  </select>
                </label>

                <label className="space-y-1">
                  <span className="text-slate-400 block">Modelo Robusto (Pós-gravação)</span>
                  <select
                    value={settings.robustModelId}
                    onChange={(e) => updateField('robustModelId', e.target.value)}
                    className="w-full bg-[#111520] border border-white/[0.06] rounded-lg px-2.5 py-1.5 text-slate-200"
                  >
                    {models
                      .filter((m) => m.supportsOffline)
                      .map((m) => (
                        <option key={m.id} value={m.id}>
                          {m.name} {m.isDownloaded ? '' : '(Baixar)'}
                        </option>
                      ))}
                  </select>
                </label>

                <label className="col-span-full flex items-center gap-2 text-slate-300 cursor-pointer pt-1">
                  <input
                    type="checkbox"
                    checked={settings.autoWarmupModel}
                    onChange={(e) => updateField('autoWarmupModel', e.target.checked)}
                    className="accent-indigo-500"
                  />
                  <span>Carregar modelo automaticamente ao abrir o app</span>
                </label>
              </div>

              {/* Cards de modelos com ícones Disco & RAM + Carregar/Descarregar */}
              <div className="space-y-2.5">
                {models.map((m) => {
                  const prog = downloadProgress[m.id];
                  const isDownloading = prog && prog.percent < 100 && !prog.error;
                  const isLoaded =
                    whisperEngine.loadedModelId === m.id && whisperEngine.state === 'ready';
                  const isLoading =
                    whisperEngine.loadedModelId === m.id && whisperEngine.state === 'loading';

                  return (
                    <div
                      key={m.id}
                      className={`bg-[#0B0D12] border rounded-xl p-3.5 flex items-center justify-between gap-4 transition ${
                        isLoaded ? 'border-emerald-500/40' : 'border-white/[0.06]'
                      }`}
                    >
                      <div className="min-w-0 flex-1 space-y-1.5">
                        <div className="flex items-center gap-2 flex-wrap">
                          <span className="text-xs font-semibold text-slate-100">{m.name}</span>
                          <span className="text-[10px] px-1.5 py-0.5 rounded bg-slate-800 text-slate-300 uppercase">
                            {m.supportsRealtime ? 'realtime + offline' : m.role}
                          </span>
                          <span
                            className={`text-[10px] px-1.5 py-0.5 rounded font-medium ${
                              m.family === 'nemotron'
                                ? 'bg-lime-500/15 text-lime-300 border border-lime-500/30'
                                : m.family === 'cohere'
                                  ? 'bg-amber-500/15 text-amber-300 border border-amber-500/30'
                                  : m.family === 'parakeet'
                                    ? 'bg-emerald-500/15 text-emerald-300 border border-emerald-500/30'
                                    : 'bg-indigo-500/15 text-indigo-300 border border-indigo-500/30'
                            }`}
                          >
                            {m.badge || m.engine}
                          </span>
                          <span
                            className={`inline-flex items-center gap-1 text-[10px] px-2 py-0.5 rounded-full font-medium ${
                              isLoaded
                                ? 'bg-emerald-500/15 text-emerald-300 border border-emerald-500/30'
                                : isLoading
                                  ? 'bg-amber-500/15 text-amber-300 border border-amber-500/30'
                                  : 'bg-slate-800/80 text-slate-400'
                            }`}
                          >
                            <span
                              className={`w-1.5 h-1.5 rounded-full ${
                                isLoaded
                                  ? 'bg-emerald-400'
                                  : isLoading
                                    ? 'bg-amber-400 animate-pulse'
                                    : 'bg-slate-500'
                              }`}
                            />
                            {isLoaded ? 'Carregado' : isLoading ? 'Carregando...' : 'Descarregado'}
                          </span>
                        </div>

                        <p className="text-[11px] text-slate-400">{m.description}</p>

                        {/* Badges bonitinhos com ícones Disco, RAM e idiomas */}
                        <div className="flex flex-wrap items-center gap-2 pt-0.5">
                          <span className="inline-flex items-center gap-1.5 px-2 py-0.5 rounded-md bg-[#111520] border border-white/[0.06] text-[11px] text-slate-300 font-mono">
                            <HardDrive className="w-3 h-3 text-sky-400" />
                            <span>
                              {m.isDownloaded
                                ? formatBytes(m.actualSizeBytes)
                                : `${m.expectedSizeMb} MB`}
                            </span>
                          </span>
                          <span className="inline-flex items-center gap-1.5 px-2 py-0.5 rounded-md bg-[#111520] border border-white/[0.06] text-[11px] text-slate-300 font-mono">
                            <MemoryStick className="w-3 h-3 text-violet-400" />
                            <span>{m.estimatedRam} RAM</span>
                          </span>
                          {m.languages && (
                            <span className="text-[10px] px-2 py-0.5 rounded-md bg-[#111520] border border-white/[0.06] text-slate-400">
                              {m.languages}
                            </span>
                          )}
                        </div>

                        {isDownloading && (
                          <div className="mt-2 h-1.5 bg-slate-800 rounded-full overflow-hidden">
                            <div
                              className="h-full bg-indigo-500 transition-all"
                              style={{ width: `${prog.percent}%` }}
                            />
                          </div>
                        )}
                        {prog?.error && (
                          <div className="text-[11px] text-rose-400 mt-1">Erro: {prog.error}</div>
                        )}
                      </div>

                      <div className="shrink-0 flex items-center gap-1.5">
                        {m.isDownloaded ? (
                          <>
                            {m.supportsKeepWarm && (
                              isLoaded ? (
                                <button
                                  onClick={handleUnloadModel}
                                  className="flex items-center gap-1 px-2.5 py-1.5 rounded-lg bg-rose-500/15 hover:bg-rose-500/25 border border-rose-500/30 text-rose-300 text-xs font-medium cursor-pointer"
                                  title="Descarregar modelo da RAM"
                                >
                                  <Power className="w-3.5 h-3.5" />
                                  <span>Descarregar</span>
                                </button>
                              ) : (
                                <button
                                  disabled={isLoading}
                                  onClick={() => handleLoadModel(m.id)}
                                  className="flex items-center gap-1 px-2.5 py-1.5 rounded-lg bg-indigo-600/20 hover:bg-indigo-600/35 border border-indigo-500/30 text-indigo-300 text-xs font-medium cursor-pointer disabled:opacity-50"
                                  title="Carregar modelo na memória"
                                >
                                  {isLoading ? (
                                    <Loader2 className="w-3.5 h-3.5 animate-spin" />
                                  ) : (
                                    <Play className="w-3.5 h-3.5" />
                                  )}
                                  <span>Carregar</span>
                                </button>
                              )
                            )}
                            <button
                              onClick={() => handleDeleteModel(m.id)}
                              className="p-1.5 rounded-lg bg-slate-800 hover:bg-rose-600/30 text-slate-400 hover:text-rose-300 cursor-pointer"
                              title="Excluir arquivo do disco"
                            >
                              <Trash2 className="w-3.5 h-3.5" />
                            </button>
                          </>
                        ) : (
                          <button
                            disabled={Boolean(isDownloading)}
                            onClick={() => handleDownload(m.id)}
                            className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-indigo-600 hover:bg-indigo-500 disabled:opacity-50 text-white text-xs font-medium cursor-pointer"
                          >
                            <Download className="w-3.5 h-3.5" />
                            <span>{isDownloading ? `${prog.percent}%` : 'Baixar'}</span>
                          </button>
                        )}
                      </div>
                    </div>
                  );
                })}
              </div>
            </>
          )}

          {tab === 'devices' && (
            <div className="space-y-4">
              {/* Pasta raiz dos áudios */}
              <div className="bg-[#0B0D12] border border-white/[0.06] rounded-xl p-4 space-y-2.5">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="flex items-center gap-2 text-xs font-semibold text-indigo-300 uppercase tracking-wider">
                    <FolderOpen className="w-4 h-4" />
                    <span>Pasta Raiz dos Áudios</span>
                  </div>
                  <div className="flex items-center gap-1.5">
                    {settings.recordingsRootDir && (
                      <button
                        onClick={onResetRootDir}
                        className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg bg-slate-800 hover:bg-slate-700 text-slate-300 text-xs cursor-pointer"
                      >
                        <RotateCcw className="w-3 h-3" />
                        <span>Restaurar padrão</span>
                      </button>
                    )}
                    <button
                      onClick={onSelectRootDir}
                      className="inline-flex items-center gap-1.5 px-3 py-1 rounded-lg bg-indigo-600 hover:bg-indigo-500 text-white text-xs font-medium cursor-pointer"
                    >
                      <FolderOpen className="w-3.5 h-3.5" />
                      <span>Selecionar pasta...</span>
                    </button>
                  </div>
                </div>
                <div className="text-xs font-mono text-slate-200 bg-[#111520] border border-white/[0.06] rounded-lg px-3 py-2 truncate">
                  {settings.recordingsRootDir || 'Padrão (%LOCALAPPDATA%\\GravadorPP\\recordings)'}
                </div>
                <p className="text-[11px] text-slate-500">
                  As subpastas diretas desta pasta aparecem automaticamente na barra lateral do app. Áudios salvos diretamente na raiz ficam em <strong className="text-slate-300">Geral</strong>.
                </p>
              </div>

              <div className="bg-[#0B0D12] border border-white/[0.06] rounded-xl p-4 grid grid-cols-1 sm:grid-cols-2 gap-2 text-xs text-slate-300">
                <div className="flex items-center gap-2 col-span-full text-indigo-300 font-semibold uppercase tracking-wider pb-1">
                  <Cpu className="w-4 h-4" />
                  <span>Hardware Detectado</span>
                </div>
                <div>
                  <span className="text-slate-500">CPU:</span> {hardware.cpuName} (
                  {hardware.physicalCores}C/{hardware.logicalProcessors}T)
                </div>
                <div>
                  <span className="text-slate-500">GPU:</span>{' '}
                  {hardware.gpus.join(', ') || 'Integrada'}
                </div>
                <div>
                  <span className="text-slate-500">Encoder de Tela:</span>{' '}
                  <strong className="text-emerald-300">{hardware.recommendedVideoEncoder}</strong> (
                  {hardware.recommendedScreenCapture})
                </div>
                <div>
                  <span className="text-slate-500">RAM Total:</span>{' '}
                  {(hardware.totalRamMb / 1024).toFixed(0)} GB
                </div>
              </div>

              <div className="grid grid-cols-1 sm:grid-cols-2 gap-4">
                <div className="space-y-1.5">
                  <label className="text-xs font-medium text-slate-300">Microfone</label>
                  <select
                    value={settings.micDeviceId || ''}
                    onChange={(e) => updateField('micDeviceId', e.target.value || null)}
                    className="w-full bg-[#0B0D12] border border-white/[0.06] rounded-lg px-3 py-2 text-xs text-slate-200"
                  >
                    <option value="">Padrão do Windows</option>
                    {micDevices.map((d) => (
                      <option key={d.id} value={d.id}>
                        {d.name} {d.isDefault ? '(Padrão)' : ''}
                      </option>
                    ))}
                  </select>
                </div>

                <div className="space-y-1.5">
                  <label className="text-xs font-medium text-slate-300">
                    Áudio do Sistema (Loopback)
                  </label>
                  <select
                    value={settings.loopbackDeviceId || ''}
                    onChange={(e) => updateField('loopbackDeviceId', e.target.value || null)}
                    className="w-full bg-[#0B0D12] border border-white/[0.06] rounded-lg px-3 py-2 text-xs text-slate-200"
                  >
                    <option value="">Padrão do Windows</option>
                    {renderDevices.map((d) => (
                      <option key={d.id} value={d.id}>
                        {d.name} {d.isDefault ? '(Padrão)' : ''}
                      </option>
                    ))}
                  </select>
                </div>

                <div className="space-y-1.5">
                  <label className="text-xs font-medium text-slate-300">Encoder de Vídeo</label>
                  <select
                    value={settings.preferredVideoEncoder}
                    onChange={(e) => updateField('preferredVideoEncoder', e.target.value)}
                    className="w-full bg-[#0B0D12] border border-white/[0.06] rounded-lg px-3 py-2 text-xs text-slate-200"
                  >
                    <option value="auto">Automático ({hardware.recommendedVideoEncoder})</option>
                    {hardware.hasQsv && <option value="h264_qsv">Intel Quick Sync (h264_qsv)</option>}
                    {hardware.hasNvenc && <option value="h264_nvenc">NVIDIA NVENC (h264_nvenc)</option>}
                    {hardware.hasAmf && <option value="h264_amf">AMD AMF (h264_amf)</option>}
                    <option value="libx264">CPU Software (libx264)</option>
                  </select>
                </div>

                <div className="space-y-1.5">
                  <label className="text-xs font-medium text-slate-300">Tela / Monitor para Gravação</label>
                  <select
                    value={settings.selectedMonitorIndex ?? 0}
                    onChange={(e) => updateField('selectedMonitorIndex', Number(e.target.value))}
                    className="w-full bg-[#0B0D12] border border-white/[0.06] rounded-lg px-3 py-2 text-xs text-slate-200"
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
                </div>

                <div className="space-y-1.5">
                  <label className="text-xs font-medium text-slate-300">Idioma da Transcrição</label>
                  <select
                    value={settings.transcriptionLanguage}
                    onChange={(e) => updateField('transcriptionLanguage', e.target.value)}
                    className="w-full bg-[#0B0D12] border border-white/[0.06] rounded-lg px-3 py-2 text-xs text-slate-200"
                  >
                    <option value="pt">Português (pt)</option>
                    <option value="en">Inglês (en)</option>
                    <option value="es">Espanhol (es)</option>
                    <option value="auto">Detectar automaticamente</option>
                  </select>
                </div>

                <div className="space-y-1.5">
                  <div className="flex items-center justify-between text-xs font-medium text-slate-300">
                    <span>Ganho do Microfone</span>
                    <span className="font-mono text-emerald-300">{(settings.micGain ?? 1).toFixed(1)}x</span>
                  </div>
                  <input
                    type="range"
                    min={0.5}
                    max={3.0}
                    step={0.1}
                    value={settings.micGain ?? 1.0}
                    onChange={(e) => updateField('micGain', Number(e.target.value))}
                    className="w-full accent-emerald-500 cursor-pointer"
                  />
                </div>

                <div className="space-y-1.5">
                  <div className="flex items-center justify-between text-xs font-medium text-slate-300">
                    <span>Ganho do Áudio do Sistema</span>
                    <span className="font-mono text-indigo-300">{(settings.systemGain ?? 1).toFixed(1)}x</span>
                  </div>
                  <input
                    type="range"
                    min={0.5}
                    max={3.0}
                    step={0.1}
                    value={settings.systemGain ?? 1.0}
                    onChange={(e) => updateField('systemGain', Number(e.target.value))}
                    className="w-full accent-indigo-500 cursor-pointer"
                  />
                </div>

                <label className="col-span-full flex items-center gap-2 text-xs text-slate-300 cursor-pointer bg-[#0B0D12] border border-white/[0.06] rounded-xl p-3">
                  <input
                    type="checkbox"
                    checked={settings.autoNormalizeAsrAudio ?? true}
                    onChange={(e) => updateField('autoNormalizeAsrAudio', e.target.checked)}
                    className="accent-indigo-500"
                  />
                  <span>
                    Pré-processar volume automaticamente na transcrição e diarização (aumenta áudios baixos sem distorcer)
                  </span>
                </label>
              </div>
            </div>
          )}

          {tab === 'advanced' && (
            <div className="space-y-4">
              <div className="bg-[#0B0D12] border border-white/[0.06] rounded-xl p-4 space-y-3">
                <div className="text-[11px] font-semibold text-slate-300 uppercase tracking-wider">
                  Pré-processamento de Áudio (Pré-ASR)
                </div>

                <div className="grid grid-cols-1 sm:grid-cols-3 gap-3 text-xs">
                  <div className="space-y-1">
                    <div className="flex justify-between text-slate-300">
                      <span>Volume alvo (RMS)</span>
                      <span className="font-mono text-indigo-300">
                        {(settings.asrTargetRms ?? 0.15).toFixed(2)}
                      </span>
                    </div>
                    <input
                      type="range"
                      min={0.08}
                      max={0.25}
                      step={0.01}
                      value={settings.asrTargetRms ?? 0.15}
                      onChange={(e) => updateField('asrTargetRms', Number(e.target.value))}
                      className="w-full accent-indigo-500 cursor-pointer"
                    />
                    <p className="text-[10px] text-slate-500">Padrão 0.15 (-16.5 dBFS)</p>
                  </div>

                  <div className="space-y-1">
                    <div className="flex justify-between text-slate-300">
                      <span>Ganho máx. auto</span>
                      <span className="font-mono text-indigo-300">
                        {(settings.asrMaxGain ?? 10).toFixed(0)}x
                      </span>
                    </div>
                    <input
                      type="range"
                      min={2}
                      max={20}
                      step={1}
                      value={settings.asrMaxGain ?? 10}
                      onChange={(e) => updateField('asrMaxGain', Number(e.target.value))}
                      className="w-full accent-indigo-500 cursor-pointer"
                    />
                    <p className="text-[10px] text-slate-500">Limite em falas muito baixas</p>
                  </div>

                  <div className="space-y-1">
                    <label className="text-slate-300 block">Filtro passa-alta</label>
                    <select
                      value={settings.asrHighpassHz ?? 75}
                      onChange={(e) => updateField('asrHighpassHz', Number(e.target.value))}
                      className="w-full bg-[#111520] border border-white/[0.06] rounded-lg px-2.5 py-1.5 text-xs text-slate-200"
                    >
                      <option value={0}>Desligado</option>
                      <option value={60}>60 Hz (suave)</option>
                      <option value={75}>75 Hz (padrão)</option>
                      <option value={100}>100 Hz (anti-zumbido)</option>
                      <option value={120}>120 Hz (foco vocal)</option>
                    </select>
                    <p className="text-[10px] text-slate-500">Remove graves de vento/ar</p>
                  </div>
                </div>
              </div>

              <div className="bg-[#0B0D12] border border-white/[0.06] rounded-xl p-4 space-y-3">
                <div className="text-[11px] font-semibold text-slate-300 uppercase tracking-wider">
                  Decodificação & Precisão do Modelo
                </div>

                <div className="grid grid-cols-1 sm:grid-cols-2 gap-3 text-xs">
                  <div className="space-y-1">
                    <label className="text-slate-300 block">Estratégia de decodificação</label>
                    <select
                      value={settings.asrDecodingMethod ?? 'greedy_search'}
                      onChange={(e) => updateField('asrDecodingMethod', e.target.value)}
                      className="w-full bg-[#111520] border border-white/[0.06] rounded-lg px-2.5 py-1.5 text-slate-200"
                    >
                      <option value="greedy_search">Greedy Search (mais rápido)</option>
                      <option value="modified_beam_search">Modified Beam Search (mais preciso)</option>
                    </select>
                  </div>

                  <div className="space-y-1">
                    <div className="flex justify-between text-slate-300">
                      <span>Beam Size (caminhos ativos)</span>
                      <span className="font-mono text-indigo-300">{settings.asrBeamSize ?? 4}</span>
                    </div>
                    <input
                      type="range"
                      min={2}
                      max={10}
                      step={1}
                      disabled={(settings.asrDecodingMethod ?? 'greedy_search') !== 'modified_beam_search'}
                      value={settings.asrBeamSize ?? 4}
                      onChange={(e) => updateField('asrBeamSize', Number(e.target.value))}
                      className="w-full accent-indigo-500 cursor-pointer disabled:opacity-40"
                    />
                  </div>

                  <div className="space-y-1">
                    <div className="flex justify-between text-slate-300">
                      <span>Janela máx. de fala</span>
                      <span className="font-mono text-indigo-300">
                        {(settings.asrSpeechWindowMaxSec ?? 18).toFixed(0)}s
                      </span>
                    </div>
                    <input
                      type="range"
                      min={10}
                      max={30}
                      step={2}
                      value={settings.asrSpeechWindowMaxSec ?? 18}
                      onChange={(e) => updateField('asrSpeechWindowMaxSec', Number(e.target.value))}
                      className="w-full accent-indigo-500 cursor-pointer"
                    />
                  </div>

                  <div className="space-y-1">
                    <label className="text-slate-300 block">Threads de CPU (ONNX)</label>
                    <select
                      value={settings.asrThreads ?? 0}
                      onChange={(e) => updateField('asrThreads', Number(e.target.value))}
                      className="w-full bg-[#111520] border border-white/[0.06] rounded-lg px-2.5 py-1.5 text-slate-200"
                    >
                      <option value={0}>Automático ({hardware.recommendedThreads} threads)</option>
                      {[2, 4, 6, 8, 12].map((n) => (
                        <option key={n} value={n}>
                          {n} threads
                        </option>
                      ))}
                    </select>
                  </div>
                </div>

                <div className="grid grid-cols-1 sm:grid-cols-2 gap-3 pt-1 text-xs">
                  <label className="flex items-center gap-2 text-slate-300 cursor-pointer">
                    <input
                      type="checkbox"
                      checked={settings.cohereUsePunct ?? true}
                      onChange={(e) => updateField('cohereUsePunct', e.target.checked)}
                      className="accent-indigo-500"
                    />
                    <span>Pontuação automática (Cohere)</span>
                  </label>
                  <label className="flex items-center gap-2 text-slate-300 cursor-pointer">
                    <input
                      type="checkbox"
                      checked={settings.cohereUseItn ?? true}
                      onChange={(e) => updateField('cohereUseItn', e.target.checked)}
                      className="accent-indigo-500"
                    />
                    <span>Formatar números/datas ITN (Cohere 2B)</span>
                  </label>
                </div>

                <div className="space-y-1.5 pt-1 text-xs">
                  <div className="flex items-center justify-between text-slate-300">
                    <span>Palavras-chave / Hotwords (1 por linha — usa Beam Search)</span>
                    <span className="font-mono text-[11px] text-slate-400">
                      Peso {(settings.asrHotwordsScore ?? 1.5).toFixed(1)}
                    </span>
                  </div>
                  <div className="flex items-start gap-2">
                    <textarea
                      rows={2}
                      value={settings.asrHotwords ?? ''}
                      onChange={(e) => updateField('asrHotwords', e.target.value)}
                      placeholder="Ex.: GravadorPP&#10;Kubernetes"
                      className="flex-1 bg-[#111520] border border-white/[0.06] rounded-lg px-2.5 py-1.5 text-xs text-slate-200 placeholder:text-slate-600 focus:outline-none"
                    />
                    <input
                      type="range"
                      min={0.5}
                      max={4.5}
                      step={0.5}
                      value={settings.asrHotwordsScore ?? 1.5}
                      onChange={(e) => updateField('asrHotwordsScore', Number(e.target.value))}
                      title="Peso das hotwords"
                      className="w-24 mt-2 accent-indigo-500 cursor-pointer"
                    />
                  </div>
                </div>
              </div>

              <div className="bg-[#0B0D12] border border-white/[0.06] rounded-xl p-4 space-y-3">
                <div className="text-[11px] font-semibold text-slate-300 uppercase tracking-wider">
                  Diarização (Separação de Pessoas)
                </div>

                <div className="grid grid-cols-1 sm:grid-cols-2 gap-3 text-xs">
                  <div className="space-y-1">
                    <div className="flex justify-between text-slate-300">
                      <span>Threshold de agrupamento</span>
                      <span className="font-mono text-indigo-300">
                        {(settings.diarizationThreshold ?? 0.58).toFixed(2)}
                      </span>
                    </div>
                    <input
                      type="range"
                      min={0.35}
                      max={0.85}
                      step={0.02}
                      value={settings.diarizationThreshold ?? 0.58}
                      onChange={(e) => updateField('diarizationThreshold', Number(e.target.value))}
                      className="w-full accent-indigo-500 cursor-pointer"
                    />
                    <p className="text-[10px] text-slate-500">
                      Menor = separa mais vozes; Maior = agrupa mais (padrão 0.58)
                    </p>
                  </div>

                  <div className="space-y-1">
                    <label className="text-slate-300 block">Quantidade de falantes</label>
                    <select
                      value={settings.diarizationNumSpeakers ?? -1}
                      onChange={(e) => updateField('diarizationNumSpeakers', Number(e.target.value))}
                      className="w-full bg-[#111520] border border-white/[0.06] rounded-lg px-2.5 py-1.5 text-slate-200"
                    >
                      <option value={-1}>Automático (usa Threshold)</option>
                      {[2, 3, 4, 5, 6, 8].map((n) => (
                        <option key={n} value={n}>
                          Fixo em {n} falantes
                        </option>
                      ))}
                    </select>
                    <p className="text-[10px] text-slate-500">
                      Fixar melhora a precisão quando souber quantas pessoas falam
                    </p>
                  </div>
                </div>
              </div>

              <div className="flex justify-end">
                <button
                  onClick={() =>
                    onSaveSettings({
                      ...settings,
                      asrTargetRms: 0.15,
                      asrMaxGain: 10.0,
                      asrHighpassHz: 75.0,
                      asrDecodingMethod: 'greedy_search',
                      asrBeamSize: 4,
                      asrSpeechWindowMaxSec: 18.0,
                      asrThreads: 0,
                      asrHotwords: '',
                      asrHotwordsScore: 1.5,
                      cohereUsePunct: true,
                      cohereUseItn: true,
                      diarizationThreshold: 0.58,
                      diarizationNumSpeakers: -1,
                    })
                  }
                  className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-slate-800/80 hover:bg-slate-700 text-slate-300 text-xs cursor-pointer"
                >
                  <RotateCcw className="w-3 h-3" />
                  <span>Restaurar padrões avançados</span>
                </button>
              </div>
            </div>
          )}

          {tab === 'diarization' && (
            <div className="space-y-4">
              <div className="bg-[#0B0D12] border border-white/[0.06] rounded-xl p-4 flex items-center justify-between gap-4">
                <div className="space-y-1 min-w-0 flex-1">
                  <div className="flex items-center gap-2 text-xs font-semibold text-slate-100">
                    <Users className="w-4 h-4 text-indigo-400" />
                    <span>Diarização Multi-Falantes (Sherpa-ONNX)</span>
                    <span className="inline-flex items-center gap-1 text-[11px] text-slate-400">
                      <HardDrive className="w-3 h-3 text-sky-400" /> ~{diarization.expectedSizeMb} MB
                    </span>
                  </div>
                  <p className="text-[11px] text-slate-400">
                    Separa várias pessoas falando na mesma faixa (Falante 1, Falante 2...). No modo Misto, Você vs Sistema já funciona nativamente sem instalar nada extra.
                  </p>
                  {isDiarDownloading && (
                    <div className="space-y-1 pt-1">
                      <div className="text-[11px] text-indigo-300">{diarizationProgress?.message}</div>
                      <div className="h-1.5 bg-slate-800 rounded-full overflow-hidden">
                        <div
                          className="h-full bg-indigo-500 transition-all"
                          style={{ width: `${diarizationProgress?.percent || 0}%` }}
                        />
                      </div>
                    </div>
                  )}
                  {diarizationProgress?.error && (
                    <div className="text-[11px] text-rose-400">Erro: {diarizationProgress.error}</div>
                  )}
                </div>
                <div className="shrink-0">
                  {diarization.isInstalled ? (
                    <span className="flex items-center gap-1.5 text-xs text-emerald-400 font-medium">
                      <CheckCircle2 className="w-4 h-4" />
                      <span>Instalado</span>
                    </span>
                  ) : (
                    <button
                      disabled={Boolean(isDiarDownloading)}
                      onClick={handleInstallDiarization}
                      className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-indigo-600 hover:bg-indigo-500 disabled:opacity-50 text-white text-xs font-medium cursor-pointer"
                    >
                      <Download className="w-3.5 h-3.5" />
                      <span>
                        {isDiarDownloading ? `${diarizationProgress?.percent}%` : 'Instalar (~66 MB)'}
                      </span>
                    </button>
                  )}
                </div>
              </div>

              <label className="flex items-center gap-2 text-xs text-slate-300 cursor-pointer bg-[#0B0D12] border border-white/[0.06] rounded-xl p-3.5">
                <input
                  type="checkbox"
                  checked={settings.separateSpeakersDefault}
                  onChange={(e) => updateField('separateSpeakersDefault', e.target.checked)}
                  className="accent-indigo-500"
                />
                <span>Separar pessoas por padrão ao clicar em Transcrever</span>
              </label>

              <div className="bg-[#0B0D12] border border-white/[0.06] rounded-xl p-4 space-y-2 text-xs text-slate-400">
                <div className="font-semibold text-slate-200 uppercase tracking-wider text-[11px]">
                  Atalhos Globais do Windows
                </div>
                <div className="grid grid-cols-2 gap-2 pt-1">
                  <div><strong className="text-slate-200">Ctrl+Shift+R</strong> — Gravar / Parar</div>
                  <div><strong className="text-slate-200">Ctrl+Shift+P</strong> — Pausar / Retomar</div>
                  <div><strong className="text-slate-200">Ctrl+Shift+M</strong> — Marcar Momento</div>
                  <div><strong className="text-slate-200">Ctrl+Shift+H</strong> — Invisível / Pílula</div>
                </div>
              </div>

              <div className="bg-[#0B0D12] border border-white/[0.06] rounded-xl p-4 flex flex-wrap items-center justify-between gap-3 text-xs">
                <div className="space-y-0.5">
                  <div className="font-semibold text-slate-200">Atualizações (GitHub Releases)</div>
                  <div className="text-[11px] text-slate-400">
                    {updateCheckErr ? (
                      <span className="text-rose-400">{updateCheckErr}</span>
                    ) : updateCheckResult ? (
                      updateCheckResult.available ? (
                        <span className="text-indigo-300">
                          Nova versão v{updateCheckResult.latestVersion} disponível!
                        </span>
                      ) : (
                        <span className="text-emerald-400">
                          Você já está na versão mais recente (v{updateCheckResult.currentVersion}).
                        </span>
                      )
                    ) : (
                      'Verifica automaticamente em segundo plano ao abrir.'
                    )}
                  </div>
                </div>
                <div className="flex items-center gap-2">
                  {updateCheckResult?.available && (
                    <button
                      type="button"
                      onClick={() => {
                        if (updateCheckResult.isPortable) {
                          bridge.call('open_releases_page').catch(() => {});
                        } else {
                          bridge.call('install_app_update').catch(() => {});
                        }
                      }}
                      className="px-3 py-1.5 rounded-lg bg-indigo-600 hover:bg-indigo-500 text-white font-medium cursor-pointer"
                    >
                      {updateCheckResult.isPortable ? 'Abrir download' : 'Atualizar agora'}
                    </button>
                  )}
                  <button
                    type="button"
                    disabled={checkingUpdate}
                    onClick={async () => {
                      setCheckingUpdate(true);
                      setUpdateCheckErr(null);
                      try {
                        const res = await bridge.call<AppUpdateInfo>('check_app_update');
                        setUpdateCheckResult(res);
                      } catch (err: any) {
                        setUpdateCheckErr(String(err));
                      } finally {
                        setCheckingUpdate(false);
                      }
                    }}
                    className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-slate-800 hover:bg-slate-700 disabled:opacity-50 text-slate-200 cursor-pointer"
                  >
                    {checkingUpdate ? (
                      <Loader2 className="w-3.5 h-3.5 animate-spin" />
                    ) : (
                      <RotateCcw className="w-3.5 h-3.5" />
                    )}
                    <span>Verificar agora</span>
                  </button>
                </div>
              </div>
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
