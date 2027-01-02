# OpenUTAU++ : SRYNTHV Backend (Bundled RynthVX Engine)

OpenUTAU++ bundles the **RynthVX** Rust synthesis engine source code (MIT License, see [RynthVX/LICENSE](RynthVX/LICENSE)) inside `RynthVX/` and exposes it through `RynthVXBridge/` for native vocal rendering.

## Supported Generations

| Bridge DLL | OpenUTAU++ Type | RynthVX `VoiceFamily` | Label in Singer Picker | Vocal Modes |
|---|---|---|---|---|
| `opensv_v1.dll` + `std-resources\r1\r1_llsm2.dll` | `SYNTHV1` | `R1Std` | SynthV R1 (STN) | No (STN) |
| `opensv_v1.dll` | `SYNTHV1` | `R2Std` | SynthV R2 (STD) | No (STD) |
| `opensv_v1.dll` | `SYNTHV1` | `Sv1` | SynthV R2 (AI1) | **Yes** (`vm_*` curves, `0–150%`) |
| `opensv_v1.dll` | `SVFLAT` | `Sv1` (`flat:*`) | SynthV Flat (AI1) | **Yes** (`vm_*` curves, `0–150%`) |
| `opensv_v2.dll` | `SYNTHV2` | `Sv2Compatible` | SynthV2 R3 (AI2 Compat) | **Yes** (`vm_*` + Pitch/Timbre/Pronun., `0–150%`) |
| `opensv_v2.dll` | `SYNTHV2` | `Sv2` | SynthV2 R3 (AI2) | **Yes** (`vm_*` + Pitch/Timbre/Pronun., `0–150%`) |

## Illustrations, Languages & Fast Voice Loading

- Voice discovery uses RynthVX's header-only `VoiceCatalog::scan` — neural weights are **not** loaded during startup or singer list refresh.
- Both **embedded `.dnni` artwork** (extracted once to `%TEMP%\openutau_sv_art\`) and **external AI1 `.png` artwork** (`profile.png` avatar and `background.png` portrait) are displayed in the singer picker, track header, side panel, and piano roll.
- Per-voicebank language filtering shows only languages actually supported by the selected voicebank (reads `.language` and `.multi` from SV1 NOFS headers as well as `.timbre_styles` for vocal modes).
- Drag-and-drop installing is supported for both `.svpk` and `.sfpk` voicebank packages.

## Pre-Note Consonants, Speed & Caching

- OpenUTAU++ gives RynthVX a **500 ms pre-roll** (`PreRollMs = 500.0`) before the first note of each phrase (matching RynthVX's internal `0.5s` context) so pre-note consonants are never clipped, and merges adjacent phrases across short rests (`PhrasePadding` = 180 ms head / 120 ms tail).
- Curves, pitch edits, dynamics (`DYN`), and rendered AI pitch overlays are aligned accurately across the pre-roll window.
- `LyricFrontend` lexicons are cached in memory across renders in `RynthVXBridge`.
- Rendered audio (`sv-7-<hash>.wav`) and AI pitch contours (`sv-7-<hash>.pitch`) are cached persistently on disk in OpenUTAU++'s cache folder with configurable LRU storage limit eviction in Settings.

## AI Pitch (AI Tuning) & User Edits

- By default, **RynthVX's AI pitch model generates natural tuning** for all unedited notes.
- Rendered AI pitch is displayed on the piano roll automatically.
- User pitch edits (pitch points, lines, shapes, vibrato, and freehand `PITD`) are tracked per sample; **only user-edited spans** override AI tuning (`pitch_curves`), preserving natural AI tuning everywhere else.

## Vocal Modes

For **SynthV1 R2 (AI1)**, **SynthV Flat (AI1)**, and **SynthV2 R3 (AI2 / AI2 Compat)** voices:
- Displayed as single-column rectangular cards in the Vocal Mode side panel (UTAU `CLR` voice colors are disabled for SynthV).
- Each mode exposes a `0–150%` curve (`vm_<mode>`).
- **SynthV2** cards display 3 concentric semicircular progress arcs (Outer = **Pitch**, Middle = **Timbre**, Inner = **Pronun.**) and expand with the `+` button to individual `0–150%` knobs (`vmc_pitch_*`, `vmc_timbre_*`, `vmc_pronun_*`).

## Resources & Models Configuration

OpenUTAU++ **does not scan your drives or external app folders** for voicebanks:

| Category | Default Location |
|---|---|
| **SynthV (STN)** | `Documents\OpenUTAU++\Singers\SynthV (STN)` |
| **SynthV1 (STN & AI1)** | `Documents\OpenUTAU++\Singers\SynthV1` |
| **SynthV2 (STN & AI2)** | `Documents\OpenUTAU++\Singers\SynthV2` |
| **SynthV Flat** | `Documents\OpenUTAU++\Singers\SynthV Flat` |
| **Models → Duration (SynthV)** | `Documents\OpenUTAU++\Models\Duration` |
| **Models → Models (SynthV Flat)** | `Documents\OpenUTAU++\Models\SynthV Flat` (also falls back to `Duration (SynthV)`) |
| **Models → clf-data (SynthV1)** | `Documents\OpenUTAU++\Models\clf-data` |
| **Models → clf-data2 (SynthV2)** | `Documents\OpenUTAU++\Models\clf-data2` |

## Building (Windows)

1. Install Rust `1.99.0` (pinned in `RynthVXBridge\rust-toolchain.toml`) and MSVC Build Tools.
2. Run `.\build-synthv.ps1 -Rid win-x64` to build `opensv_v1.dll`, `opensv_v2.dll`, and copy `std-resources\r1\r1_llsm2.dll` into `runtimes\win-x64\native\`.
3. Run `dotnet build OpenUtau.slnx`.
