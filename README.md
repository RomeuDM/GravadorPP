# GravadorPP v2 — Rust + Tauri v2 (Processo Único, 100% Local & Vulkan)

Gravador **100% local e open-source** em **Rust + Tauri v2**, com o motor Whisper (**`whisper-rs` + Vulkan**) embutido diretamente dentro do processo principal (`GravadorPP.exe`), sem processos extras de servidor e sem precisar abrir o PowerShell.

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

- **Processo único do aplicativo (`GravadorPP.exe`):** captura de áudio WASAPI, banco SQLite/FTS5, servidor de mídia local, bandeja, atalhos globais e o motor Whisper (Vulkan GPU / CPU) rodam todos dentro do mesmo executável `GravadorPP.exe`. O modelo Whisper permanece **descarregado por padrão** (baixo consumo de RAM em espera) e pode ser **Carregado / Descarregado sob demanda** na barra lateral ou em Ajustes.
- **Processos auxiliares nativos do sistema / sob demanda:**
  - `msedgewebview2.exe`: processos padrão do WebView2 do próprio Windows que renderizam a interface do Studio e a Pílula Flutuante.
  - `ffmpeg.exe` / `sherpa-onnx`: executados apenas sob demanda quando você grava a tela, exporta/edita cortes em MP3/Opus/MP4 ou roda diarização multi-falantes por IA.

---

## Recursos Principais

- **Seleção rápida por bolinhas (Studio e Pílula):** combine livremente **`Microfone`**, **`Sistema`** (Loopback), **`Tela`** (`ddagrab` + `h264_qsv` / `nvenc` / `amf` / `libx264`) e **`Tempo Real`**, com sincronia imediata entre o Studio e a Pílula Flutuante.
- **Corte rápido de trechos inúteis:** selecione na waveform para **`Ouvir trecho`**, **`Manter seleção`**, **`Remover seleção`** (apaga o trecho inútil do meio/pontas), **`Limpar silêncio`** das pontas, **`Desfazer`** a última edição ou **`Salvar Chunk`** / **`Auto-Chunk`** / **`Marcadores`**.
- **Organização & Drag and Drop:**
  - Arraste gravações da lista para as **Pastas** na barra lateral.
  - Arraste gravações ou chunks direto do programa para pastas do Windows (Explorer, Área de Trabalho, Teams, etc.), ou use **`Exportar...`** (`Salvar como`) e **`Copiar arquivo`**.
  - Aba dedicada **`Chunks`** com barra de posição na timeline e renomeação inline.
- **Modelos Whisper Opcionais (Disco × RAM):** escolha entre `Tiny`, `Base`, `Small` e `Large v3 Turbo` com visualização clara de tamanho em **Disco** vs **RAM**, indicador **Carregado / Descarregado** e controle manual de **Carregar / Descarregar**.
- **Separação de Pessoas (Diarização):**
  - Quando `Microfone` e `Sistema` estão ativos juntos, separa automaticamente **`Você`** (`_mic.wav`) de **`Sistema`** (`_sys.wav`).
  - Opcionalmente, instale o pacote **Sherpa-ONNX (~66 MB)** em **Modelos & Ajustes** para separar vários locutores na mesma faixa (`Falante 1`, `Falante 2`...), com **renomeação inline** salva na busca FTS5.
- **Pílula Flutuante + Bandeja + Atalhos Globais:**
  - `Ctrl + Shift + R`: Gravar / Parar
  - `Ctrl + Shift + P`: Pausar / Retomar
  - `Ctrl + Shift + M`: Marcar Chunk
  - `Ctrl + Shift + H`: Alternar Modo Invisível / Pílula

Os dados do usuário (gravações, chunks, modelos baixados e banco SQLite) ficam em `%LOCALAPPDATA%\GravadorPP\`.

---

## Para desenvolvedores (recompilar tudo)

```powershell
.\scripts\build.ps1
```
