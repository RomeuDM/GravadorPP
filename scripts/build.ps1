$ErrorActionPreference = "Stop"

$Root = Split-Path -Parent $PSScriptRoot
$env:LIBCLANG_PATH = "C:\Program Files\LLVM\bin"
$env:VULKAN_SDK = "C:\VulkanSDK\1.4.363.0"
$env:CMAKE_GENERATOR = "Ninja"
$env:CMAKE_CXX_FLAGS = "-O3 -ffunction-sections -fdata-sections -fPIC -m64 -w"
$env:BINDGEN_EXTRA_CLANG_ARGS = "--target=x86_64-pc-windows-gnu -IC:/mingw64/x86_64-w64-mingw32/include"
$env:PATH = "$env:USERPROFILE\.cargo\bin;C:\mingw64\bin;C:\Program Files\CMake\bin;C:\Program Files\LLVM\bin;C:\VulkanSDK\1.4.363.0\Bin;$env:PATH"

Write-Host "=== [1/4] Preparando dependências e DLLs de runtime ===" -ForegroundColor Cyan
Push-Location (Join-Path $Root "src\web")
try {
    if (-not (Test-Path "node_modules")) {
        npm install
        if ($LASTEXITCODE -ne 0) { throw "Falha no npm install" }
    }
}
finally {
    Pop-Location
}

$ResDir = Join-Path $Root "src-tauri\resources"
New-Item -ItemType Directory -Force -Path $ResDir | Out-Null
foreach ($dll in @("libstdc++-6.dll", "libgcc_s_seh-1.dll", "libwinpthread-1.dll", "libgomp-1.dll")) {
    $src = "C:\mingw64\bin\$dll"
    if (Test-Path $src) { Copy-Item $src "$ResDir\$dll" -Force }
}

# Garante aliases libggml*.a caso whisper-rs-sys já tenha rodado CMake em builds anteriores
$wsOutDirs = Get-ChildItem (Join-Path $Root "src-tauri\target\release\build\whisper-rs-sys\*\out") -ErrorAction SilentlyContinue
foreach ($outDir in $wsOutDirs) {
    foreach ($name in @("ggml", "ggml-base", "ggml-cpu", "ggml-vulkan")) {
        $found = Get-ChildItem $outDir.FullName -Recurse -Filter "$name.a" -ErrorAction SilentlyContinue | Select-Object -First 1
        if ($found) {
            Copy-Item $found.FullName (Join-Path $found.DirectoryName "lib$name.a") -Force
            Copy-Item $found.FullName (Join-Path $outDir.FullName "lib$name.a") -Force
        }
    }
}

Write-Host "=== [2/4] Compilando GravadorPP.exe + Instalador NSIS (Tauri v2) ===" -ForegroundColor Cyan
Push-Location $Root
try {
    & (Join-Path $Root "src\web\node_modules\.bin\tauri.cmd") build --bundles nsis
    if ($LASTEXITCODE -ne 0) { throw "Falha no tauri build --bundles nsis" }
}
finally {
    Pop-Location
}

Write-Host "=== [3/4] Atualizando pasta portátil (app/) e instalador (installer/) ===" -ForegroundColor Cyan
$AppDir = Join-Path $Root "app"
$InstDir = Join-Path $Root "installer"
$RelDir = Join-Path $Root "src-tauri\target\release"
New-Item -ItemType Directory -Force -Path $AppDir | Out-Null
New-Item -ItemType Directory -Force -Path $InstDir | Out-Null

Copy-Item (Join-Path $RelDir "GravadorPP.exe") (Join-Path $AppDir "GravadorPP.exe") -Force
Copy-Item (Join-Path $RelDir "WebView2Loader.dll") (Join-Path $AppDir "WebView2Loader.dll") -Force
Copy-Item "$ResDir\*.dll" $AppDir -Force

$NsisOut = Get-ChildItem (Join-Path $RelDir "bundle\nsis\*.exe") | Select-Object -First 1
if ($NsisOut) {
    Copy-Item $NsisOut.FullName (Join-Path $InstDir $NsisOut.Name) -Force
}

Write-Host "=== [4/4] Atualizando atalho GravadorPP.lnk na raiz ===" -ForegroundColor Cyan
$Wsh = New-Object -ComObject WScript.Shell
$Sc = $Wsh.CreateShortcut((Join-Path $Root "GravadorPP.lnk"))
$Sc.TargetPath = Join-Path $AppDir "GravadorPP.exe"
$Sc.WorkingDirectory = $AppDir
$Sc.IconLocation = Join-Path $Root "src-tauri\icons\icon.ico"
$Sc.Description = "GravadorPP — Gravador Local + Transcrição Whisper Vulkan"
$Sc.Save()

Write-Host "Concluído! Use GravadorPP.lnk, app\GravadorPP.exe ou installer\$($NsisOut.Name)." -ForegroundColor Green
