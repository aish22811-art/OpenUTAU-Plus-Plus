# OpenUTAU++ : VOCALOID backend (VOCALOID3/4/5 voicebanks)

OpenUTAU acts as the piano-roll/UTAU-style editor; your **installed** VOCALOID6/7 engine does the singing.
Nothing from Yamaha is shipped or referenced at build time: the host loads `VOCALOID6Plugin.dll` from *your* install by reflection,
and the engine's own license checks apply (the singer's Info panel shows license state / trial days; nothing is bypassed).

## Architecture
```
OpenUtau (Avalonia, cross-platform)                      OpenUtau.Vocaloid.Host.exe (net8.0-windows, WPF, x64)
  VocaloidSingerLoader --list--> VocaloidHostClient  <== JSON lines over stdin/stdout ==>  VocaloidEngine (reflection)
  VocaloidRenderer ----render--> (restarts host on crash/hang)                                  -> VOCALOID6/7 engine DLLs
```
Out-of-process because the engine needs WPF/`Microsoft.WindowsDesktop.App`, which the Avalonia app doesn't load, and so an engine crash can't take the editor down.

## What works in this first cut (STN banks only: V3/V4/V5 "Dse" banks)
* Banks are listed as singers (type `vocaloid`, renderer `VOCALOID`, phonemizer `VOCALOID Phonemizer`).
* Phrase rendering: notes -> engine part, lyric -> engine G2P, extender `+` notes merged, rests (`R`, `-`) skipped.
* **Pitch**: the engine's own bend/portamento is switched off; OpenUTAU's full pitch curve (portamento, vibrato, PITD) is sent as the engine's PitchBend controller (auto PBS 12 or 24 semitones).
* Curves: `BREC` -> Breathiness, plus new `vbri` (Brightness) and `vcle` (Clearness). `DYN` is applied as gain after rendering.
* Force phonemes per note with `lyric[phonemes]`, e.g. `あ[a]`.
* AI (VOCALOID:AI / "Dnn") banks are deliberately filtered out for now.

## Build
1. Apply the patch to a fresh OpenUTAU checkout: `patch -p1 < vocaloid-integration.patch`  (or unzip `OpenUtau++-vocaloid-files.zip` over it).
2. Check `"tfm"` in `<VOCALOID install>\VOCALOID6Plugin.runtimeconfig.json`; edit `TargetFramework` in `OpenUtau.Vocaloid.Host.csproj` if it isn't `net8.0-windows`.
3. `dotnet build OpenUtau.slnx`, then `.\build-vocaloid-host.ps1 -AppDir <folder containing OpenUtau.exe>`.

## Test in this order (I could not run the engine or a compiler here)
1. **Selftest** (no OpenUTAU needed):
   `OpenUtau.Vocaloid.Host.exe --selftest "C:\Program Files\VOCALOID6\Editor" BDGE8ZB2FCTKTDBA test.wav`
   It lists banks + license state, prints the engine's lyric->phoneme conversion for `あ か さくら a`, and renders a 4-note phrase with a pitch bend.
   Expect `engine returned ~3000 ms`. A very different number means the tempo assumption below is wrong.
2. Launch OpenUTAU++, open the singer picker: the V3/4/5 banks appear under type "vocaloid". Put a track on one, type notes, press play.

## Assumptions to verify (each is cheap to check with the selftest)
* **Tempo**: new sequence is 120 BPM = 960 ticks/s (inferred from your probe: a 3840-tick part gave a 2.0 s WAV). The renderer logs a warning on mismatch.
* **G2P**: notes are inserted with empty phonemes + `isValidPhonemes=false`, relying on the engine to convert the lyric. The selftest prints what it produced. If it is empty, use `lyric[phonemes]` and tell me the output; I'll add a kana/ARPA table.
* **Flat notes**: `BendDepth=0, BendLength=0`, no rise/fall portamento. If notes sound pitch-stiff at attacks, set `flatNotes:false` in the render request.
* **Head/tail**: 100 ms before the first note (the consonant sits before the note start), 600 ms release after the last.
* Vibrato edits, note velocity, and `DYN` as an engine controller are not mapped yet.

## Not done / next
* AI banks (your log: `VoiceBankNotFound` with `AiLangIDs` empty on the part, even though the bank is "available in sequence"). I haven't touched it; that's where I'd start.
* Preferences UI for install dir / Explib (currently `VocaloidInstallDir`, `VocaloidExplibDir`, `VocaloidHostPath` in `prefs.json`; empty = auto-detect).
* Singer-info avatar/portrait, per-track language override, V7-specific verification (V7 uses the same reflection paths via `VOCALOID7Plugin.dll`).
