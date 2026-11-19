# hermitix-lobby client launcher (kill old + clean lock + GTK path + start)
# usage: powershell -ExecutionPolicy Bypass -File scripts/run-client.ps1 [-Package] [-Dev]
param(
    [switch]$Package,
    [switch]$Dev
)
$ErrorActionPreference = "Continue"
$Root = Split-Path -Parent $PSScriptRoot
# 1) kill all old instances + clean stale lock
Get-Process | Where-Object { $_.ProcessName -like "hermitix-lobby*" } | ForEach-Object { $_.Kill() }
Start-Sleep -Seconds 2
Remove-Item (Join-Path $env:TEMP "hermitix-lobby.lock") -Force -ErrorAction SilentlyContinue
# 2) pick exe dir
if ($Package) {
    $cdir = Join-Path $Root "dist\hermitix-lobby-0.1.7\client"
    $exe = Join-Path $cdir "hermitix-lobby.exe"
} elseif ($Dev) {
    $cdir = Join-Path $Root "apps\desktop\target\debug"
    $exe = Join-Path $cdir "hermitix-lobby-desktop.exe"
} else {
    $cdir = Join-Path $Root "apps\desktop\target\release"
    $exe = Join-Path $cdir "hermitix-lobby-desktop.exe"
}
if (-not (Test-Path $exe)) { throw "exe not found: $exe" }
# 3) GTK runtime path (package ships DLL+schemas; dev falls back to msys64)
$gtk = $cdir
if (-not (Test-Path (Join-Path $gtk "libadwaita-1-0.dll"))) { $gtk = "D:\tools\msys64\ucrt64\bin" }
$env:Path = "$gtk;$env:Path"
# 4) start
$proc = Start-Process -FilePath $exe -WorkingDirectory $cdir -PassThru
Start-Sleep -Seconds 8
if ($proc.HasExited) { Write-Host ("FAILED exit=" + $proc.ExitCode) -ForegroundColor Red; exit 1 }
Write-Host ("client running pid=" + $proc.Id) -ForegroundColor Green