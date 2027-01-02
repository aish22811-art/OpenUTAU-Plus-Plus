# OpenUTAU++

OpenUTAU++ is a fork of [OpenUtau](https://github.com/stakira/OpenUtau) — a free, open-source vocal synthesis editor for UTAU voicebanks — that adds native **VOCALOID3/4/5**, **VOCALOID6**, and **VOCALOID7** rendering plus a **CeVIO AI** bridge, all from the same piano roll.

Nothing from Yamaha or CeVIO is bundled with OpenUTAU++. The native VOCALOID backends and the CeVIO bridge use your own installations at runtime, and the engines' own license checks still apply.

## Features

Everything from OpenUtau, plus:

- **Native VOCALOID3/4/5 rendering (`VOCALOID345`)**. Drop your own `.ddi` + `.ddb` voicebank pairs into `Documents\OpenUTAU++\Singers\VOCALOID345`; OpenUTAU++ analyses and synthesises them itself — no VOCALOID editor is required. See [VOCALOID345_BACKEND.md](VOCALOID345_BACKEND.md).
- **Native VOCALOID6 and VOCALOID7 rendering** using the OpenV6/OpenV7 backends. See [VOCALOID6_BACKEND.md](VOCALOID6_BACKEND.md) and [VOCALOID7_BACKEND.md](VOCALOID7_BACKEND.md).
- **Native Synthesizer V rendering via bundled RynthVX** (`SYNTHV1`, `SYNTHV2`) covering SynthV R1 (STN), SynthV R2 (STD & AI1), SynthV2 R3 (AI2), character illustrations (embedded `.dnni` & `.png`), AI1/AI2 voice colors (vocal modes), and AI Tuning pitch with sparse user `PITD` overrides. See [SRYNTHV_BACKEND.md](SRYNTHV_BACKEND.md).
- **CeVIO AI rendering** through the CeVIO bridge. See [CEVIO_BACKEND.md](CEVIO_BACKEND.md).
- **Full pitch control from the piano roll.** OpenUTAU++'s pitch curve (portamento, vibrato, pitch deviation) drives the voice directly.
- **Lyric-to-phoneme conversion built in.** Japanese kana/romaji, English, Korean, Spanish, and Chinese lyrics are converted automatically; force a specific pronunciation per note with `lyric[phonemes]`, e.g. `あ[a]`.
- **Your data stays in one place.** All of OpenUTAU++'s files — singers, resamplers, preferences, logs — live in `Documents\OpenUTAU++`, not scattered across Program Files or AppData.
- **Finds your existing singers.** If you already have UTAU singers installed for another OpenUtau build, OpenUTAU++ looks for them automatically on first launch and uses them — nothing to copy or reinstall.

Everything else is standard OpenUtau: UTAU/CVVC/VCV voicebank support, DiffSinger and other neural singers, a full phonemizer library for many languages, the expression graph, DAW integration, and more. See the [OpenUtau wiki](https://github.com/stakira/OpenUtau/wiki) for the general editor manual — it all still applies here.

## Requirements

- Windows 10/11, 64-bit.
- **VOCALOID3/4/5, VOCALOID6, and VOCALOID7** singers need no additional software — they are rendered natively by OpenUTAU++ from your own voicebank files.
- To use CeVIO singers: **CeVIO AI** installed (see [CEVIO_BACKEND.md](CEVIO_BACKEND.md)); its voices appear in the singer picker under type "CEVIO".
- UTAU and other non-VOCALOID singers need no extra software.

## Installation (using a release)

1. Go to the project's [Releases page](https://github.com/aish22811-art/OpenUTAU-Plus-Plus/releases) and download the latest `OpenUTAU-PlusPlus-win-x64.zip`.
2. Extract it anywhere you like — no installer, no admin rights needed.
3. Run `OpenUTAU++.exe`.
4. On first launch, OpenUTAU++ creates its data folder at `Documents\OpenUTAU++` and checks whether you already have singers installed for another OpenUtau build; if it finds some, it starts using them right away.
5. To use VOCALOID3/4/5 voicebanks, copy the `.ddi` and `.ddb` files into `Documents\OpenUTAU++\Singers\VOCALOID345` (subfolders are fine); they appear in the singer picker under type "VOCALOID345".

If a singer you expect doesn't show up, check **Preferences → Singers** for the additional-singers path.

## Building from source

1. Install the [.NET SDK](https://dotnet.microsoft.com/download) (the project targets .NET 10; `dotnet` will fetch what the `.csproj` files ask for).
2. Clone this repository:
   ```
   git clone https://github.com/aish22811-art/OpenUTAU-Plus-Plus.git
   cd OpenUTAU-Plus-Plus
   ```
3. Build the editor:
   ```
   dotnet build OpenUtau
   ```
   or open `OpenUtau.slnx` in Visual Studio and build the `OpenUtau` project. Building `OpenUtau` also builds the CeVIO host automatically on Windows.
4. Run `OpenUTAU++.exe` from the build output folder (e.g. `OpenUtau\bin\Debug\net10.0-windows\`).

### Making a release build

The repository's GitHub Actions workflow (**Actions → "Release OpenUTAU++" → Run workflow**) builds a self-contained Windows x64 package and publishes it to the Releases page, together with the update feed the app's built-in updater reads.

## Usage

The core workflow is the same as OpenUtau's: create a project, add a track, pick a singer, draw notes on the piano roll, type lyrics, and press play or render.

For a VOCALOID345 track specifically:

- Pick a `VOCALOID345` singer from the singer flyout the same way you'd pick a UTAU one.
- Type lyrics in Japanese (kana or romaji), English, Korean, Spanish, or Chinese, or force an exact phoneme set with `lyric[phonemes]`.
- Toggle **Lyric Editing Mode / Phoneme Editing Mode** in the piano roll's Edit menu to inspect or override the guessed phonemes.
- Pitch, vibrato, and the editor's expression curves (dynamics, pitch deviation) all carry over to the rendered audio.
- If a lyric doesn't convert the way you expect, override it with the `[phonemes]` syntax rather than relying on auto-conversion.

For everything else — UTAU voicebank setup, DiffSinger, the expression graph, DAW integration, and general editor use — the [OpenUtau wiki](https://github.com/stakira/OpenUtau/wiki) is the full reference.

## Credits

OpenUTAU++ is built on [OpenUtau](https://github.com/stakira/OpenUtau) by StAkira and contributors, licensed under the MIT License (see `LICENSE.txt`). The native VOCALOID backends and CeVIO integration are this fork's own additions and are not affiliated with or endorsed by Yamaha Corporation or CeVIO Creative Studio.

## License

MIT — see `LICENSE.txt`.
