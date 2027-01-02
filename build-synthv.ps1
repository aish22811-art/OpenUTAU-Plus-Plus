# Builds the RynthVX vocal bridge DLLs (opensv_v1, opensv_v2) and R1 native renderer
# into runtimes\<rid>\native, where OpenUtau.csproj picks them up.
# Needs Rust 1.99.0 (matching RynthVXBridge\rust-toolchain.toml) and MSVC Build Tools.
param(
    [ValidateSet('win-x64', 'win-arm64')][string]$Rid = 'win-x64'
)
$ErrorActionPreference = 'Stop'
$target = @{ 'win-x64' = 'x86_64-pc-windows-msvc'; 'win-arm64' = 'aarch64-pc-windows-msvc' }[$Rid]
$manifest = "$PSScriptRoot\RynthVXBridge\Cargo.toml"

rustup target add $target
cargo build --release --manifest-path $manifest --target $target -p opensv_v1 -p opensv_v2
if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }

$releaseDir = "$PSScriptRoot\RynthVXBridge\target\$target\release"
$out = "$PSScriptRoot\runtimes\$Rid\native"
New-Item -ItemType Directory -Force $out | Out-Null

foreach ($dll in @('opensv_v1.dll', 'opensv_v2.dll')) {
    $src = Join-Path $releaseDir $dll
    if (Test-Path $src) {
        Copy-Item $src $out -Force
        Write-Host "Built $out\$dll"
    } else {
        throw "Expected DLL not found: $src"
    }
}

$r1Candidates = @(
    (Join-Path $releaseDir 'std-resources\r1\r1_llsm2.dll'),
    (Join-Path $releaseDir 'build\std-resources\r1\r1_llsm2.dll')
)
$r1Src = $r1Candidates | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $r1Src) {
    $r1Src = Get-ChildItem (Join-Path $releaseDir 'build\rynthvx') -Recurse -Filter 'r1_llsm2.dll' -ErrorAction SilentlyContinue |
        Sort-Object LastWriteTime -Descending | Select-Object -First 1 -ExpandProperty FullName
}
if ($r1Src) {
    $r1DestDir = Join-Path $out 'std-resources\r1'
    New-Item -ItemType Directory -Force $r1DestDir | Out-Null
    Copy-Item $r1Src (Join-Path $r1DestDir 'r1_llsm2.dll') -Force
    Write-Host "Copied $r1DestDir\r1_llsm2.dll"
} else {
    Write-Warning "R1 native renderer (r1_llsm2.dll) not found under $releaseDir (SynthV R1 STN playback requires it)."
}
