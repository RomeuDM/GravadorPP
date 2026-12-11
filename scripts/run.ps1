param(
    [switch]$Pill,
    [switch]$Invisible
)

$Root = Split-Path -Parent $PSScriptRoot
$Exe = Join-Path $Root "app\GravadorPP.exe"

if (-not (Test-Path $Exe)) {
    Write-Host "Executável não encontrado em app\. Rodando build..." -ForegroundColor Yellow
    & (Join-Path $PSScriptRoot "build.ps1")
}

$argsList = @()
if ($Invisible) { $argsList += "--invisible" }
elseif ($Pill) { $argsList += "--pill" }

Start-Process -FilePath $Exe -ArgumentList $argsList
