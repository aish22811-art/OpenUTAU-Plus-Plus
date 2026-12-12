# Builds the VOCALOID host and drops it next to OpenUtau.exe in a "Vocaloid" folder.
# Usage:  .\build-vocaloid-host.ps1 -AppDir "OpenUtau\bin\Debug\net10.0"
param([string]$AppDir = "OpenUtau\bin\Debug\net10.0")
$ErrorActionPreference = "Stop"
$dest = Join-Path $AppDir "Vocaloid"
dotnet publish OpenUtau.Vocaloid.Host -c Release -r win-x64 --self-contained false -o $dest
Write-Host "Host published to $dest"
Write-Host "Smoke test:  & '$dest\OpenUtau.Vocaloid.Host.exe' --selftest 'C:\Program Files\VOCALOID6\Editor' BDGE8ZB2FCTKTDBA test.wav"
