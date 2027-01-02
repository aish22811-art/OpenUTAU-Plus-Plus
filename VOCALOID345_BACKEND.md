# VOCALOID345 Backend (Bundled Clean-Room Rust DSE4 Engine)

OpenUTAU++ renders VOCALOID3, VOCALOID4, and VOCALOID5 `.ddi` + `.ddb` voicebanks natively via the bundled clean-room Rust DSE4 engine (`OpenV4/` → `openv4_native.dll`), replacing the former WORLD-based `VOCALOID345Synth.cs`.

## Installing Voicebanks

Place each `.ddi` and matching `.ddb` in `Documents\OpenUTAU++\Singers\VOCALOID345` (or add a custom folder under **Preferences → Resources → VOCALOID345**). Singers appear under type `VOCALOID345` with their clean bank name (no `(VOCALOID345)` suffix).

## Supported Parameters

| Parameter | `abbr` | Range | Description |
|---|---|---|---|
| Dynamics | `dyn` | -240..120 | Phrase dynamics curve |
| Pitch Deviation | `pitd` | -1200..1200 | Pitch curve (cents) |
| Velocity | `vel` | 0..200 | Note consonant velocity |
| Attack / Accent | `atk` | 0..200 | V4 note accent style |
| Decay | `dec` | 0..100 | V4 note decay style |
| Opening | `ope` | 0..127 | V4 note opening style |
| Gender | `genc` | -100..100 | Harmonic pitch-tilt / gender curve |
| Brightness | `bric` | -100..100 | Brightness / resonance boost curve |
| Clearness | `clrc` | -100..100 | Clearness / harmonic boost curve |

## Building `openv4_native.dll`

```powershell
cargo build --release --manifest-path OpenV4\Cargo.toml --target x86_64-pc-windows-msvc
Copy-Item OpenV4\target\x86_64-pc-windows-msvc\release\openv4_native.dll runtimes\win-x64\native\ -Force
```

`OpenUtau.csproj` copies `openv4_native.dll` beside `OpenUTAU++.exe` automatically.
