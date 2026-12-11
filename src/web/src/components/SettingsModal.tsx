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
} from 'lucide-react';
import {
  AppSettings,
  AudioDeviceItem,
  DiarizationStatus,
  HardwareProfile,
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
  models: WhisperModelInfo[];
  diarization: DiarizationStatus;
  downloadProgress: Record<string, { percent: number; error?: string }>;
  diarizationProgress?: { percent: number; message?: string; error?: string; done?: boolean };
  onSaveSettings: (updated: AppSettings) => void;
  onModelsUpdated: (models: WhisperModelInfo[]) => void;
}

export function SettingsModal({
  open,
  onClose,
  settings,
  hardware,
  whisperEngine,
  devices,
  models,
  diarization,
  downloadProgress,
  diarizationProgress,
  onSaveSettings,
  onModelsUpdated,
}: SettingsModalProps) {
  const [tab, setTab] = useState<'models' | 'devices' | 'diarization'>('models');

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
              { id: 'models' as const, label: 'Modelos Whisper', icon: Sparkles },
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
                        ? `Carregado na memória: ${whisperEngine.loadedModelId} (${
                            whisperEngine.usingGpu ? 'Vulkan GPU' : 'CPU'
                          })`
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
                    {models.map((m) => (
                      <option key={m.id} value={m.id}>
                        {m.name}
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
                    {models.map((m) => (
                      <option key={m.id} value={m.id}>
                        {m.name}
                      </option>
                    ))}
                  </select>
                </label>

                <label className="flex items-center gap-2 text-slate-300 cursor-pointer pt-1">
                  <input
                    type="checkbox"
                    checked={settings.autoWarmupModel}
                    onChange={(e) => updateField('autoWarmupModel', e.target.checked)}
                    className="accent-indigo-500"
                  />
                  <span>Carregar modelo automaticamente ao abrir o app</span>
                </label>

                <label className="flex items-center gap-2 text-slate-300 cursor-pointer pt-1">
                  <input
                    type="checkbox"
                    checked={settings.whisperUseGpu}
                    onChange={(e) => updateField('whisperUseGpu', e.target.checked)}
                    className="accent-indigo-500"
                  />
                  <span>Usar GPU Vulkan (fallback automático CPU)</span>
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
                            {m.role}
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

                        {/* Badges bonitinhos com ícones Disco e RAM */}
                        <div className="flex items-center gap-2 pt-0.5">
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
                            {isLoaded ? (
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
                  <div><strong className="text-slate-200">Ctrl+Shift+M</strong> — Marcar Chunk</div>
                  <div><strong className="text-slate-200">Ctrl+Shift+H</strong> — Invisível / Pílula</div>
                </div>
              </div>
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
