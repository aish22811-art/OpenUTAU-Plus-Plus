# Builds the CeVIO host and drops it next to OpenUtau.exe in a "CeVIO" folder.
# Usage:  .\build-cevio-host.ps1 -AppDir "OpenUtau\bin\Debug\net10.0"
param([string]$AppDir = "OpenUtau\bin\Debug\net10.0")
$ErrorActionPreference = "Stop"
$dest = Join-Path $AppDir "CeVIO"
dotnet publish OpenUtau.CeVIO.Host -c Release -o $dest
Write-Host "Host published to $dest"
Write-Host "Smoke test:  & '$dest\OpenUtau.CeVIO.Host.exe' --selftest 'C:\Program Files\CeVIO\CeVIO AI' '' .\selftest-out"
