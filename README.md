# GravadorPP v2 — Rust + Tauri v2 (Processo Único, 100% Local ONNX)

Gravador **100% local e open-source** em **Rust + Tauri v2**, com motores de transcrição local **ONNX Runtime + Sherpa-ONNX C-API** (**NVIDIA Nemotron 3.5 Streaming**, **Parakeet TDT/Ultra** e **Cohere Transcribe 2.0**) rodando diretamente dentro do processo principal (`GravadorPP.exe`), sem processos extras de servidor e sem precisar abrir o PowerShell.

> **Download (Windows 10/11 x64):** baixe a versão mais recente na página de [**Releases**](https://github.com/RomeuDM/GravadorPP/releases/latest) (`GravadorPP_..._x64-setup.exe` — instala no seu usuário sem precisar de Admin e já possui atualização automática).

---

## Como usar (sem PowerShell)

Dentro da pasta raiz do projeto você tem duas opções prontas para abrir com **duplo clique** (geradas pelo `scripts\build.ps1`):

1. **Rodar direto da pasta (portátil):**
   - Dê duplo clique no atalho **`GravadorPP`** (`GravadorPP.lnk` na raiz) ou diretamente em **`app\GravadorPP.exe`**.
2. **Instalar no Windows (sem precisar de Admin):**
   - Dê duplo clique em **`installer\GravadorPP_2.0.0_x64-setup.exe`**.
   - Instala para o seu usuário (`%LOCALAPPDATA%\GravadorPP`), cria atalhos no **Menu Iniciar** e **Área de Trabalho** e registra o desinstalador padrão do Windows.

---

## Arquitetura & Processos

- **Processo único do aplicativo (`GravadorPP.exe`):** captura de áudio WASAPI, banco SQLite/FTS5, servidor de mídia local, bandeja, atalhos globais e os motores locais de transcrição (**NVIDIA Nemotron 3.5 Streaming**, **Parakeet TDT/Ultra** e **Cohere Transcribe 2.0 Nano/2B** via ONNX Runtime / Sherpa C-API) rodam dentro de `GravadorPP.exe`. Todos os modelos seguem o mesmo ciclo de **Carregar / Descarregar sob demanda** (baixo consumo de RAM em espera).
- **Processos auxiliares nativos do sistema / sob demanda:**
  - `msedgewebview2.exe`: processos padrão do WebView2 do próprio Windows que renderizam a interface do Studio e a Pílula Flutuante.
  - `ffmpeg.exe` / `sherpa-onnx`: executados apenas sob demanda quando você grava a tela, exporta/edita cortes em MP3/Opus/MP4 ou roda diarização multi-falantes por IA.

---

## Recursos Principais

- **Layout em 2 colunas amplas:** barra lateral única com busca, chips de pastas (alvos de drag & drop) e lista limpa de gravações; área principal ampla com waveform interativa, gaveta recolhível de **Recortes salvos** (oculta quando vazia) e **Transcrição Local** sempre visível.
- **Pasta raiz personalizada + sincronização de subpastas:** selecione qualquer pasta do Windows para seus áudios — as subpastas diretas viram pastas no app automaticamente, áudios na raiz ficam em **Geral**, e alterações no Explorer sincronizam ao focar ou clicar em atualizar.
- **Seleção rápida por bolinhas (Studio e Pílula):** combine livremente **`Microfone`**, **`Sistema`** (Loopback), **`Tela`** (`ddagrab` + `h264_qsv` / `nvenc` / `amf` / `libx264`) e **`Tempo Real`**, com sincronia imediata entre o Studio e a Pílula Flutuante.
- **Corte rápido em bandeja retrátil + amplificador de volume (até 400%):** deixe **`Marcar momento`** em evidência abaixo da waveform com controle de **amplificação de reprodução (`100%–400%`)** para escutar áudios muito baixos sem distorção, e abra **`Ferramentas`** quando precisar de **`Manter seleção`**, **`Remover seleção`**, **`Limpar silêncio`** ou **`+ Salvar recorte`** / **`Auto-dividir`**.
- **Modelos Nemotron 3.5, Cohere 2.0 & Parakeet (Disco × RAM) + Aba Avançado:** catálogo unificado com **`NVIDIA Nemotron 3.5 ASR Streaming (0.6B INT8)`** (40 idiomas incl. PT-BR para tempo real e pós-gravação), **`Cohere Transcribe 2.0 Nano & 2B (INT8)`**, **`Parakeet TDT 0.6B v3`** e **`Moondream Parakeet Ultra`**, além de uma aba discreta **Avançado** nos ajustes para controlar RMS alvo, ganho máximo, passa-alta, Beam Search / Hotwords e threshold de diarização.
- **Ganho de Áudio, Pré-processamento e Seleção de Monitor:** configure ganho independente de microfone/sistema e normalização automática de volume antes da transcrição/diarização, além de escolher qual monitor/tela gravar tanto no Studio quanto nos **Ajustes Rápidos da Pílula Flutuante**.
- **Marcadores de Momento (`Marcar momento`):** salve timestamps clicáveis durante a gravação (`Ctrl + Shift + M`) ou diretamente na waveform para navegar pelos pontos importantes e renomear momentos.
- **Organização & Drag and Drop:** arraste gravações para os chips de **Pastas** acima da lista ou use a alça `⋮⋮` para arrastar gravações/recortes direto para pastas do Windows (Explorer, Área de Trabalho, Teams), além de **`Exportar`** e **`Copiar arquivo`**.
- **Separação de Pessoas (Diarização):**
  - Quando `Microfone` e `Sistema` estão ativos juntos, separa automaticamente **`Você`** (`_mic.wav`) de **`Sistema`** (`_sys.wav`).
  - Opcionalmente, instale o pacote **Sherpa-ONNX (~66 MB)** em **Modelos & Ajustes** para separar vários locutores na mesma faixa (`Falante 1`, `Falante 2`...), com **renomeação inline** salva na busca FTS5.
- **Pílula Flutuante + Bandeja + Atalhos Globais:**
  - `Ctrl + Shift + R`: Gravar / Parar
  - `Ctrl + Shift + P`: Pausar / Retomar
  - `Ctrl + Shift + M`: Marcar Momento
  - `Ctrl + Shift + H`: Alternar Modo Invisível / Pílula

Os dados do usuário (gravações, chunks, modelos baixados e banco SQLite) ficam em `%LOCALAPPDATA%\GravadorPP\`.

---

## Para desenvolvedores (recompilar tudo)

```powershell
.\scripts\build.ps1
```
