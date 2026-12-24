# OpenUTAU++ : CeVIO AI backend (song voices)

OpenUTAU acts as the piano-roll editor; your **installed** CeVIO AI engine does the singing.
Nothing from CeVIO is shipped or referenced at build time: the host loads `CeVIO.Song.dll` from *your* install by reflection,
and the engine's own license checks apply.

## Architecture
```
OpenUtau (Avalonia)                                   OpenUtau.CeVIO.Host.exe (net48, x64)
  CevioSingerLoader --list--> CevioHostClient  <== JSON lines over stdin/stdout ==>  CevioEngine (reflection)
  CevioRenderer ----render--> (restarts host on crash/hang)                            -> CeVIO.Song.dll (tssinger2.TSSingerCLI)
```
Out-of-process because `CeVIO.Song.dll` is a C++/CLI (mixed-mode) .NET Framework assembly, which cannot load into the .NET 10 app,
and so an engine crash can't take the editor down.

## What is wired
* Voices found under `<install>\Configuration\VocalSource\Song` are listed as singers (type `cevio`, renderer `CEVIO`, phonemizer `CeVIO Phonemizer`).
* Japanese voices: romaji lyrics (`ka`, `sha`, `kka`, `n`, `kya`) are converted to hiragana automatically; kana lyrics pass through unchanged. Other languages are sent as written.
* Lyrics: `+` extender notes are merged into the previous note, rests (`R`, `-`) are skipped.
* **Pitch**: OpenUTAU's full pitch curve (portamento, vibrato, PITD) is resampled to the engine's 5 ms frames and replaces the engine's F0 on every voiced frame.
* `DYN` is applied as gain after rendering. The engine's 48 kHz output is resampled to 44.1 kHz by OpenUTAU.
* CeVIO AI is auto-detected wherever it is installed: Windows uninstall registry entries first, then standard/custom folders on every drive, then a 3-level search of all drives for a `CeVIO*` folder containing `CeVIO.Song.dll`. Override with `CevioInstallDir` / `CevioHostPath` in `prefs.json`.

## Build
`dotnet build OpenUtau.slnx` builds the host into `<app>\CeVIO\` automatically (Windows). Or run `.\build-cevio-host.ps1 -AppDir <folder containing OpenUtau.exe>`.
Needs the .NET Framework 4.8 targeting pack (comes with Visual Studio's .NET desktop workload, or the NuGet reference-assemblies package restores automatically).

## Test in this order (the integration was written without compiling or running it)
1. Selftest (no OpenUTAU needed), it also measures F0 of the rendered audio to verify the pitch path:
   `OpenUtau.CeVIO.Host.exe --selftest "C:\Program Files\CeVIO\CeVIO AI" "" .\selftest-out`
2. Launch OpenUTAU++, open the singer picker, pick a voice under type "cevio", enter kana lyrics, play.

## Not done / next
* Per-note phoneme override (`lyric[phonemes]` currently keeps only the lyric part).
* Engine parameters beyond pitch (Alpha/Husky, vibrato, expression) are not mapped; the host currently fixes Alpha at the voice default.
* English/other-language voices: language is taken from the voice file name; lyric language prefixes are not implemented.
* Preferences UI for install dir / host path.
