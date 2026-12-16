import { useEffect, useRef, useState } from 'react';
import {
  Copy,
  Download,
  ExternalLink,
  EyeOff,
  FileText,
  Loader2,
  Menu,
  Minimize2,
  MoreHorizontal,
  Play,
  Power,
  Scissors,
  Settings,
  Tag,
  Trash2,
} from 'lucide-react';
import { FolderItem, RecordingItem, RecordingStatus, WhisperEngineStatus } from '../types';
import { formatBytes, formatDuration } from '../bridge';

interface RecorderBarProps {
  status: RecordingStatus;
  whisperEngine: WhisperEngineStatus;
  firstDownloadedModelId?: string;
  isModelBusy?: boolean;
  isModelExecuting?: boolean;
  sidebarOpen: boolean;
  transcriptOpen: boolean;
  selectedRecording: RecordingItem | null;
  editTitle: string;
  editFolderId: string;
  folders: FolderItem[];
  chunksCount: number;
  transcriptProgressPct?: number;
  onToggleSidebar: () => void;
  onToggleTranscript: () => void;
  onChangeTitle: (title: string) => void;
  onCommitTitle: () => void;
  onMoveFolder: (folderId: string) => void;
  onToggleTagsNotes: () => void;
  onToggleChunksDrawer: () => void;
  onExportRecording: () => void;
  onCopyRecordingFile: () => void;
  onOpenInExplorer: () => void;
  onDeleteRecording: () => void;
  onLoadModel: () => void;
  onUnloadModel: () => void;
  onOpenSettings: () => void;
  onSwitchToPill: () => void;
  onEnterInvisible: () => void;
}

export function RecorderBar({
  status,
  whisperEngine,
  firstDownloadedModelId,
  isModelBusy = false,
  isModelExecuting = false,
  sidebarOpen,
  transcriptOpen,
  selectedRecording,
  editTitle,
  editFolderId,
  folders,
  chunksCount,
  transcriptProgressPct,
  onToggleSidebar,
  onToggleTranscript,
  onChangeTitle,
  onCommitTitle,
  onMoveFolder,
  onToggleTagsNotes,
  onToggleChunksDrawer,
  onExportRecording,
  onCopyRecordingFile,
  onOpenInExplorer,
  onDeleteRecording,
  onLoadModel,
  onUnloadModel,
  onOpenSettings,
  onSwitchToPill,
  onEnterInvisible,
}: RecorderBarProps) {
  const [moreOpen, setMoreOpen] = useState(false);
  const menuWrapRef = useRef<HTMLDivElement | null>(null);
  const titleInputRef = useRef<HTMLInputElement | null>(null);

  useEffect(() => {
    const onDocDown = (e: MouseEvent) => {
      if (menuWrapRef.current && !menuWrapRef.current.contains(e.target as Node)) {
        setMoreOpen(false);
      }
    };
    window.addEventListener('mousedown', onDocDown);
    return () => window.removeEventListener('mousedown', onDocDown);
  }, []);

  const isActiveRec = status.state === 'recording' || status.state === 'paused';
  const isLoadingModel = isModelBusy || whisperEngine.state === 'loading';
  const isActiveSpin = isLoadingModel || isModelExecuting;
  const isReady = whisperEngine.state === 'ready';

  return (
    <header className="h-12 shrink-0 border-b border-white/[0.06] bg-[#10131B] px-3 sm:px-4 flex items-center justify-between gap-3 relative z-30">
      {/* Esquerda: Hambúrguer (recolhe/expande lista) + Título da gravação ativa */}
      <div className="flex items-center gap-2 min-w-0 flex-1">
        <button
          type="button"
          onClick={onToggleSidebar}
          title={sidebarOpen ? 'Recolher biblioteca lateral' : 'Abrir biblioteca lateral'}
          className={`w-8 h-8 rounded-lg flex items-center justify-center transition cursor-pointer shrink-0 ${
            sidebarOpen
              ? 'text-slate-200 hover:bg-white/[0.06]'
              : 'bg-indigo-600/20 text-indigo-300 border border-indigo-500/35'
          }`}
        >
          <Menu className="w-4 h-4" />
        </button>

        {isActiveRec ? (
          <div className="flex items-center gap-2 min-w-0">
            <span className="w-2 h-2 rounded-full bg-rose-500 animate-pulse shrink-0" />
            <span className="text-sm font-semibold text-slate-100 truncate">
              {status.state === 'paused' ? 'Gravação pausada' : 'Gravando agora'}
            </span>
            <span className="hidden sm:inline text-xs text-slate-400 uppercase">
              • {status.mode}
            </span>
          </div>
        ) : selectedRecording ? (
          <div className="flex items-center gap-2.5 min-w-0 flex-1">
            <input
              ref={titleInputRef}
              type="text"
              value={editTitle}
              onChange={(e) => onChangeTitle(e.target.value)}
              onBlur={onCommitTitle}
              onKeyDown={(e) => {
                if (e.key === 'Enter') {
                  onCommitTitle();
                  (e.target as HTMLInputElement).blur();
                }
              }}
              className="bg-transparent text-sm font-semibold text-slate-100 focus:outline-none border-b border-transparent focus:border-indigo-500 truncate min-w-[120px] max-w-[320px]"
            />
            <span className="hidden md:inline-flex items-center gap-1.5 text-[11px] text-slate-500 shrink-0">
              <span>{selectedRecording.mode.toUpperCase()}</span>
              <span>•</span>
              <span className="font-mono">{formatDuration(selectedRecording.durationSeconds)}</span>
              <span>•</span>
              <span>{formatBytes(selectedRecording.sizeBytes)}</span>
            </span>
          </div>
        ) : (
          <span className="text-sm font-semibold text-slate-300 truncate">
            GravadorPP Studio
          </span>
        )}
      </div>

      {/* Direita: Status discreto do modelo + Toggle Transcrição + Exportar + Menu (...) */}
      <div className="flex items-center gap-1.5 shrink-0" ref={menuWrapRef}>
        <div
          className={`hidden sm:flex items-center gap-1.5 bg-[#0B0D12] border rounded-full pl-2.5 pr-1 py-1 text-[11px] transition-colors ${
            isLoadingModel
              ? 'border-amber-500/45 text-amber-200'
              : isModelExecuting
                ? 'border-indigo-500/50 text-indigo-200'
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
          <span className="max-w-[105px] truncate">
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
              type="button"
              disabled
              className="w-5 h-5 rounded-full flex items-center justify-center cursor-wait bg-indigo-500/20 text-indigo-300"
            >
              <Loader2 className="w-3 h-3 animate-spin" />
            </button>
          ) : isReady ? (
            <button
              type="button"
              onClick={onUnloadModel}
              title="Descarregar modelo da RAM"
              className="w-5 h-5 rounded-full bg-rose-500/15 hover:bg-rose-500/30 text-rose-300 flex items-center justify-center cursor-pointer"
            >
              <Power className="w-2.5 h-2.5" />
            </button>
          ) : (
            firstDownloadedModelId && (
              <button
                type="button"
                onClick={onLoadModel}
                title={`Carregar ${firstDownloadedModelId} na RAM`}
                className="w-5 h-5 rounded-full bg-indigo-500/20 hover:bg-indigo-500/35 text-indigo-300 flex items-center justify-center cursor-pointer"
              >
                <Play className="w-2.5 h-2.5 ml-0.5" />
              </button>
            )
          )}
        </div>

        <button
          type="button"
          onClick={onToggleTranscript}
          title={transcriptOpen ? 'Recolher painel de transcrição' : 'Abrir painel de transcrição'}
          className={`flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg border text-xs font-medium transition cursor-pointer ${
            transcriptOpen
              ? 'bg-indigo-600/20 border-indigo-500/45 text-indigo-200'
              : 'bg-[#0B0D12] border-white/[0.06] text-slate-300 hover:text-white hover:border-slate-700'
          }`}
        >
          <FileText className="w-3.5 h-3.5 text-indigo-400" />
          <span className="hidden sm:inline">Transcrição</span>
          {typeof transcriptProgressPct === 'number' && transcriptProgressPct > 0 && (
            <span className="font-mono text-[10px] px-1 rounded bg-indigo-500/30 text-indigo-200">
              {transcriptProgressPct}%
            </span>
          )}
        </button>

        {selectedRecording && !isActiveRec && (
          <button
            type="button"
            onClick={onExportRecording}
            title="Exportar / Salvar em outra pasta..."
            className="w-8 h-8 rounded-lg hover:bg-white/[0.06] text-slate-300 hover:text-white flex items-center justify-center transition cursor-pointer"
          >
            <Download className="w-4 h-4 text-indigo-400" />
          </button>
        )}

        <button
          type="button"
          onClick={() => setMoreOpen((v) => !v)}
          title="Mais opções"
          className="w-8 h-8 rounded-lg hover:bg-white/[0.06] text-slate-300 hover:text-white flex items-center justify-center transition cursor-pointer"
        >
          <MoreHorizontal className="w-4 h-4" />
        </button>

        {moreOpen && (
          <div className="absolute right-0 top-11 z-50 w-60 bg-[#111520] border border-white/10 rounded-xl p-1.5 shadow-2xl text-xs">
            {selectedRecording && !isActiveRec && (
              <>
                <div className="px-2.5 py-1.5 flex items-center justify-between gap-2">
                  <span className="text-slate-400">Pasta</span>
                  <select
                    value={editFolderId}
                    onChange={(e) => {
                      onMoveFolder(e.target.value);
                      setMoreOpen(false);
                    }}
                    className="bg-[#0B0D12] border border-white/[0.08] rounded-md px-2 py-0.5 text-[11px] text-slate-200 max-w-[130px]"
                  >
                    {folders.map((f) => (
                      <option key={f.id} value={f.id}>
                        {f.name}
                      </option>
                    ))}
                  </select>
                </div>

                <button
                  type="button"
                  onClick={() => {
                    setMoreOpen(false);
                    setTimeout(() => {
                      titleInputRef.current?.focus();
                      titleInputRef.current?.select();
                    }, 30);
                  }}
                  className="w-full flex items-center gap-2 px-2.5 py-2 rounded-lg hover:bg-white/[0.05] text-slate-200 text-left cursor-pointer"
                >
                  <FileText className="w-3.5 h-3.5 text-slate-400" />
                  <span>Renomear gravação</span>
                </button>

                <button
                  type="button"
                  onClick={() => {
                    setMoreOpen(false);
                    onToggleTagsNotes();
                  }}
                  className="w-full flex items-center gap-2 px-2.5 py-2 rounded-lg hover:bg-white/[0.05] text-slate-200 text-left cursor-pointer"
                >
                  <Tag className="w-3.5 h-3.5 text-indigo-400" />
                  <span>Tags & Notas</span>
                </button>

                <button
                  type="button"
                  onClick={() => {
                    setMoreOpen(false);
                    onToggleChunksDrawer();
                  }}
                  className="w-full flex items-center justify-between px-2.5 py-2 rounded-lg hover:bg-white/[0.05] text-slate-200 text-left cursor-pointer"
                >
                  <span className="flex items-center gap-2">
                    <Scissors className="w-3.5 h-3.5 text-emerald-400" />
                    <span>Recortes salvos</span>
                  </span>
                  <span className="font-mono text-[11px] text-slate-400">{chunksCount}</span>
                </button>

                <button
                  type="button"
                  onClick={() => {
                    setMoreOpen(false);
                    onCopyRecordingFile();
                  }}
                  className="w-full flex items-center gap-2 px-2.5 py-2 rounded-lg hover:bg-white/[0.05] text-slate-200 text-left cursor-pointer"
                >
                  <Copy className="w-3.5 h-3.5 text-slate-400" />
                  <span>Copiar arquivo (Ctrl+V)</span>
                </button>

                <button
                  type="button"
                  onClick={() => {
                    setMoreOpen(false);
                    onOpenInExplorer();
                  }}
                  className="w-full flex items-center gap-2 px-2.5 py-2 rounded-lg hover:bg-white/[0.05] text-slate-200 text-left cursor-pointer"
                >
                  <ExternalLink className="w-3.5 h-3.5 text-slate-400" />
                  <span>Mostrar na pasta</span>
                </button>

                <div className="my-1 border-t border-white/[0.06]" />
              </>
            )}

            <button
              type="button"
              onClick={() => {
                setMoreOpen(false);
                onSwitchToPill();
              }}
              className="w-full flex items-center justify-between px-2.5 py-2 rounded-lg hover:bg-white/[0.05] text-slate-200 text-left cursor-pointer"
            >
              <span className="flex items-center gap-2">
                <Minimize2 className="w-3.5 h-3.5 text-indigo-400" />
                <span>Modo Pílula</span>
              </span>
              <span className="text-[10px] text-slate-500">Ctrl+Shift+H</span>
            </button>

            <button
              type="button"
              onClick={() => {
                setMoreOpen(false);
                onEnterInvisible();
              }}
              className="w-full flex items-center gap-2 px-2.5 py-2 rounded-lg hover:bg-white/[0.05] text-slate-200 text-left cursor-pointer"
            >
              <EyeOff className="w-3.5 h-3.5 text-slate-400" />
              <span>Modo Invisível (Bandeja)</span>
            </button>

            <button
              type="button"
              onClick={() => {
                setMoreOpen(false);
                onOpenSettings();
              }}
              className="w-full flex items-center gap-2 px-2.5 py-2 rounded-lg hover:bg-white/[0.05] text-slate-200 text-left cursor-pointer"
            >
              <Settings className="w-3.5 h-3.5 text-slate-400" />
              <span>Configurações & Modelos</span>
            </button>

            {selectedRecording && !isActiveRec && (
              <>
                <div className="my-1 border-t border-white/[0.06]" />
                <button
                  type="button"
                  onClick={() => {
                    setMoreOpen(false);
                    onDeleteRecording();
                  }}
                  className="w-full flex items-center gap-2 px-2.5 py-2 rounded-lg hover:bg-rose-500/15 text-rose-300 text-left cursor-pointer"
                >
                  <Trash2 className="w-3.5 h-3.5" />
                  <span>Excluir gravação</span>
                </button>
              </>
            )}
          </div>
        )}
      </div>
    </header>
  );
}
