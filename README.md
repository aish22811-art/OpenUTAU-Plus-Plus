# OpenUTAU++

OpenUTAU++ is a fork of [OpenUtau](https://github.com/stakira/OpenUtau) — a free, open-source vocal synthesis editor for UTAU voicebanks — with one major addition: it can also drive your own installed **VOCALOID6** engine to sing with **VOCALOID3/4/5 ("STN") voicebanks**, right from the same piano roll.

<<<<<<< HEAD
OpenUTAU++ is a free, open-source editor made for the UTAU community based on the fork "OpenUtau"
=======
Nothing from Yamaha is bundled with OpenUTAU++. The VOCALOID bridge loads your own VOCALOID6 install at runtime, and the engine's own license checks still apply — OpenUTAU++ just gives it a modern editor to sing from.

## Features
>>>>>>> 6d1fa5f (Fix prefs, add Documents folder + singer auto-detect + auto host build, add README)

Everything from OpenUtau, plus:

<<<<<<< HEAD
=======
- **VOCALOID3/4/5 singer support.** Install your STN voicebanks as usual in VOCALOID6; they show up in OpenUTAU++'s singer picker like any other singer.
- **Full pitch control from the piano roll.** The engine's own bend/portamento is switched off; OpenUTAU++'s pitch curve (portamento, vibrato, pitch deviation) drives the voice directly.
- **Lyric-to-phoneme conversion built in.** Japanese kana and simple romaji are converted automatically; force a specific pronunciation per note with `lyric[phonemes]`, e.g. `あ[a]`.
- **Expression curves mapped to the engine:** breathiness, brightness, clearness, and dynamics.
- **Runs out-of-process.** The VOCALOID engine runs in its own small helper process, so a crash or hang in the engine can't take the editor down.
- **No manual build step.** Building OpenUTAU++ also builds the VOCALOID bridge automatically — see [Building from source](#building-from-source).
- **Your data stays in one place.** All of OpenUTAU++'s files — singers, resamplers, preferences, logs — live in `Documents\OpenUTAU++`, not scattered across Program Files or AppData.
- **Finds your existing singers.** If you already have UTAU singers installed for another OpenUtau build, OpenUTAU++ looks for them automatically on first launch and uses them — nothing to copy or reinstall.
>>>>>>> 6d1fa5f (Fix prefs, add Documents folder + singer auto-detect + auto host build, add README)

Everything else is standard OpenUtau: UTAU/CVVC/VCV voicebank support, DiffSinger and other neural singers, a full phonemizer library for many languages, the expression graph, DAW integration, and more. See the [OpenUtau wiki](https://github.com/stakira/OpenUtau/wiki) for the general editor manual — it all still applies here.

## Requirements

- Windows 10/11, 64-bit.
- To use VOCALOID singers: **VOCALOID6** installed, with your VOCALOID3/4/5 voicebanks already added to it.
- UTAU and other non-VOCALOID singers need no extra software.

<<<<<<< HEAD
Tried OpenUtau and not satisfied? Don't just walk away! You can help:
- Report issues on Github.
- Suggest features on Discord or Github.
- Add or update translations for your language by editing the matching file in [OpenUtau/Strings](OpenUtau/Strings).
=======
## Installation (using a release)
>>>>>>> 6d1fa5f (Fix prefs, add Documents folder + singer auto-detect + auto host build, add README)

1. Go to the project's [Releases page](https://github.com/aish22811-art/OpenUTAU-Plus-Plus/releases) and download the latest `OpenUTAU-PlusPlus-win-x64.zip`.
2. Extract it anywhere you like — no installer, no admin rights needed.
3. Run `OpenUtau.exe`.
4. On first launch, OpenUTAU++ creates its data folder at `Documents\OpenUTAU++` and checks whether you already have singers installed for another OpenUtau build; if it finds some, it starts using them right away.
5. To use a VOCALOID voicebank, make sure it's installed in VOCALOID6 first, then open OpenUTAU++'s singer picker — it should appear there automatically, under type "vocaloid".
6. OpenUTAU++ checks for updates against this same repository and will offer to install new releases when they're published.

If a singer you expect doesn't show up, check **Preferences → Singers** for the additional-singers path, and your VOCALOID6 install for the voicebank's license/trial status.

## Building from source

1. Install the [.NET SDK](https://dotnet.microsoft.com/download) (the project currently targets .NET 10 for the main app and .NET 8 for the VOCALOID bridge; `dotnet` will fetch what the `.csproj` files ask for).
2. Clone this repository:
   ```
   git clone https://github.com/aish22811-art/OpenUTAU-Plus-Plus.git
   cd OpenUTAU-Plus-Plus
   ```
3. Build the editor:
   ```
   dotnet build OpenUtau
   ```
   or open `OpenUtau.slnx` in Visual Studio and build the `OpenUtau` project.
4. That's it — building `OpenUtau` also builds the VOCALOID bridge and drops it into a `Vocaloid` subfolder next to `OpenUtau.exe` automatically. You don't need to build or run anything separately for VOCALOID support to work.
5. Run `OpenUtau.exe` from the build output folder (e.g. `OpenUtau\bin\Debug\net10.0-windows\`).

### Testing the VOCALOID bridge on its own

If you want to check the VOCALOID connection without the full editor, the bridge has a built-in smoke test:
```
OpenUtau.Vocaloid.Host.exe --selftest "C:\Program Files\VOCALOID6\Editor" <compId> test.wav
```
`<compId>` is a voicebank's component ID, visible in VOCALOID6's own singer list; omit it to use the first bank found. It lists your installed banks, converts a few sample lyrics to phonemes, and renders a short test phrase.

### Making a release build

The repository's GitHub Actions workflow (**Actions → "Release OpenUTAU++" → Run workflow**) builds a self-contained Windows x64 package — including the VOCALOID bridge — and publishes it to the Releases page, together with the update feed the app's built-in updater reads.

## Usage

The core workflow is the same as OpenUtau's: create a project, add a track, pick a singer, draw notes on the piano roll, type lyrics, and press play or render.

For a VOCALOID track specifically:
- Pick a VOCALOID singer from the singer flyout the same way you'd pick a UTAU one.
- Type lyrics as kana, romaji, or force an exact phoneme set with `lyric[phonemes]`.
- Pitch, vibrato, and the editor's expression curves (breathiness, brightness, clearness, dynamics) all carry over to the rendered VOCALOID audio.
- If a lyric doesn't convert the way you expect, override it with the `[phonemes]` syntax rather than relying on auto-conversion.

For everything else — UTAU voicebank setup, DiffSinger, the expression graph, DAW integration, and general editor use — the [OpenUtau wiki](https://github.com/stakira/OpenUtau/wiki) is the full reference.

## Credits

<<<<<<< HEAD
## All features
- Modern user experience.
- Easy navigation using the mouse and keyboard.
- Feature-rich MIDI editor.
  - Support for importing VSQX (Vocaloid 4) tracks.
- Selective backward compatibility with UTAU.
  - OpenUtau aims to solve problems with fewer steps. It is not designed to replicate UTAU features exactly.
- Extensible real-time phonetic editing.
  - Includes phonemizers for different phonetic systems (VCV, CVVC, Arpasing, etc.) in many different languages (English, Japanese, Chinese, Korean, Russian and more).
- Expressions replace the standard UTAU "flags" for tuning.
  - The built-in WORLDLINE-R resampler supports curve tuning, similar to many vocal synth editors.
- Internationalisation, including UI translation and file system encoding support.
  - Unlike UTAU, there is no need to change your system locale to use OpenUtau.
- Smooth preview/rendering experience.
  - Pre-rendering allows OpenUtau to render vocals before playback, saving time during editing and tuning.
- Supports ENUNU AI singers. See the [ENUNU wiki page](https://github.com/stakira/OpenUtau/wiki/ENUNU-NNSVS-Support) for more info.
- Easy-to-use plugin system.
- Versatile resampling engine interface.
  - Compatible with most UTAU resamplers.
- Runs on Windows (32/64 bit), macOS, and Linux.
- Compatibility with VOCALOID3/4/5 voicebanks, requires VOCALOID6 to be installed and authorized.

### What it doesn't do
- While OpenUtau can do very minimal mixing, it will not replace your digital audio workstation of choice.
=======
OpenUTAU++ is built on [OpenUtau](https://github.com/stakira/OpenUtau) by StAkira and contributors, licensed under the MIT License (see `LICENSE.txt`). The VOCALOID bridge is this fork's own addition and is not affiliated with or endorsed by Yamaha Corporation.

## License

MIT — see `LICENSE.txt`.
>>>>>>> 6d1fa5f (Fix prefs, add Documents folder + singer auto-detect + auto host build, add README)
