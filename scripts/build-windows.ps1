# PowerShell Build & Setup Script for Windows 10 / 11
# Builds the ultra-lightweight `printing-assistant.exe` companion for Bambu Studio & OrcaSlicer
# and exports outputs strictly to your user-specified Destination Folder (never AppData).

param(
    [string]$DestinationDir = ".\PrintingAssistant_Output",
    [switch]$ExportOrcaPlugin,
    [switch]$BuildNativeWheel
)

$ErrorActionPreference = "Stop"

Write-Host "==> Building ultra-lightweight stripped release binary (printing-assistant.exe)..." -ForegroundColor Green
cargo build --release -p printing-assistant

$ExePath = Resolve-Path ".\target\release\printing-assistant.exe"
$SizeMB = [math]::Round((Get-Item $ExePath).Length / 1MB, 2)
Write-Host "==> Built: $ExePath ($SizeMB MB)" -ForegroundColor Cyan

New-Item -ItemType Directory -Force -Path $DestinationDir | Out-Null
$ResolvedDest = Resolve-Path $DestinationDir
& $ExePath set-destination "$ResolvedDest"

if ($BuildNativeWheel) {
    if (Get-Command maturin -ErrorAction SilentlyContinue) {
        Write-Host "==> Building PyO3 native extension wheel (printing_assistant_native)..." -ForegroundColor Green
        maturin build --release -m .\crates\pa-py\Cargo.toml --out "$ResolvedDest\wheels"
    } else {
        Write-Warning "maturin not found (install via `pip install maturin`). Skipping optional .whl build."
    }
}

if ($ExportOrcaPlugin) {
    Write-Host "==> Exporting native OrcaSlicer Tab & Dock Panel extension into $ResolvedDest..." -ForegroundColor Green
    & $ExePath --dest-dir "$ResolvedDest" install-orca-plugin
    $PluginDir = Join-Path $ResolvedDest "orca_plugins\p1s_printing_assistant"
    Copy-Item -Path $ExePath -Destination (Join-Path $PluginDir "printing-assistant.exe") -Force
    Write-Host "==> Exported plugin bundle to $PluginDir" -ForegroundColor Green
}

Write-Host "`nDone! Double-click $ExePath (all files save to $ResolvedDest)." -ForegroundColor Green
