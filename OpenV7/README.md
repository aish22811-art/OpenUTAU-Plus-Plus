# OpenV7

A C++ library and command-line renderer that synthesizes singing with a VOCALOID7 voicebank.

It builds on OpenV6 for the score pipeline (lyrics, timing, pitch post-processing, controllers) and on OpenOV for the synthesis engine, which VOCALOID7 shares with Omnivocal in a non-causal configuration.

Prerequisites: CMake 3.20+, a C++20 compiler (GCC or Clang) and a VOCALOID7 voicebank with the editor's shared timing model.

## Build

```sh
cmake -B build
cmake --build build
ctest --test-dir build
```

Pass `-DOPENV7_NATIVE=ON` to build with `-march=native` (not portable).

## Usage

```sh
build/openv7_render <voicebank> <score.json> <out.wav>
build/openv7_render <voicebank> --list
```

`<voicebank>` is the voicebank's own directory, the one that holds its `.vmanifest`, `.vtb2` and `.vpit` (for example `VOCALOID7/VoiceBank/asa_V7.0`). The manifest names the timing model relative to that directory (`../../Model/VOCALOID7`), so `VOCALOID7.vtmg` has to be where the editor installs it. `VOCALOID7.vhnv` and `COMMON7.vpit` are not needed.

Options:

- `--voice-type NAME`: one of the voicebank's voice types (default: the first). `--list` prints them.
- `--speaker ROW`: sing with another row of the timbre and pitch models. `--list` prints all rows.
- `--native-language N`: the language whose timing takes the voice uses, 0 Japanese (default), 1 English, 4 Chinese. The editor derives this from the voicebank's ID; both voicebanks tested are Japanese.
- `--native-dir DIR` or `$OPENV7_NATIVE`: the editor directory holding `G2PAManager_ENG.dll`, needed for English lyrics only.
- `--f0 FILE`, `--positions FILE`, `--phonemes FILE`, `--no-audio`: as in OpenV6.

Output is 44.1 kHz mono 32-bit float. Score tick 0 is 0.5 s into the file.

## score.json

```json
{
  "tempoBpm": 120,
  "languageId": 0,
  "take": 0,
  "notes": [
    {"startTick": 0, "durationTick": 480, "pitch": 67, "lyric": "ど"},
    {"startTick": 480, "durationTick": 480, "pitch": 69, "lyric": "れ",
     "aiParams": {"pitchFine": 0.6}, "vibrato": {"depth": 80}},
    {"startTick": 960, "durationTick": 960, "pitch": 71, "phonemes": "m i"}
  ],
  "controllers": [{"name": "Dynamics", "events": [{"tick": 0, "value": 80}]}]
}
```

The format is OpenV6's, with these differences:

- `take` (0-4, default 0) is the editor's Take. Takes 0 and 3 start each vowel on the note; takes 1, 2 and 4 keep the timing model's own offset.
- `vibrato` is `{depth, rate, beginRate, ai}`. `depth` and `rate` are 0-127 with 64 meaning the voice's own. `beginRate` is where the vibrato starts, in percent of the note. A note without `vibrato` sings the pitch model's vibrato from where the model starts it, as a note freshly drawn in the editor does. `depth` 0 removes it.
- Controllers: `Expression` (0-100, 50 neutral), `Dynamics` (0-127, 64 neutral), `S5Air` (-100 to 100) and `S5Character` (-64 to 63). `S5Air` above 0 thins the voiced part and adds breath noise; below 0 it thins the breath part.
- A note's phonemes may include `br` for an explicit breath.

Everything else (`lyric`, `phonemes`, `phoneticHint`, `languageId`, `phonemeTicks`, `aiParams`, `pitch` with `pitchTicks`, `breaths`) works as described in OpenV6's README.

## What is verified

The engine stages are checked against the editor's own `S5API.dll` (15.28.0), called directly under Wine. `tools/reference/make.sh` produces that data and `test_reference` compares against it when `OPENV7_REFERENCE` points at the result:

| Stage | Difference from the native engine |
|---|---|
| Note timing (Japanese, Chinese; takes with and without snap) | under 1 µs |
| Style pitch (all rows of the pitch model) | under 0.001 cents |
| Phoneme frontend | 4e-4 |
| Synthesis, both output channels (neutral, loud, low pitch, formant warp and breath) | 0.05% to 0.7% RMS |

`test_cli` renders through the command line when `OPENV7_VOICE` points at a voicebank directory.

The steps around the engine follow `VSM.dll` 7.0.0 as read from its code, without a native render to compare with: vibrato post-processing, the Air mix of the two channels, dynamics and gate curves, section splitting and resampling. Treat those as faithful in structure but unconfirmed in detail.

## Not supported

- The `S5Attack` controller. It blends two feature sets from the phoneme frontend, and the second one is not reproduced yet; a score that uses it is rejected.
- VOCALOID6 voices and timbre models of the older `svs2025` and `npss2` types.
- A `[[Timing]]` block in the manifest (per-voice-type takes), the VoiceColor style offsets, Robot Voice, pitch bend controllers and the manifest's `ParamAtk`. Neither voicebank tested uses the first or the last.
- Breath insertion follows OpenV6's `breaths` list rather than the editor's Breath effect.
