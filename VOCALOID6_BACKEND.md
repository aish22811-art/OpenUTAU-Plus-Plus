# VOCALOID6 backend (OpenV6)

Sings VOCALOID6 voices trained with TrainV6, using `OpenV6/` (built as `openv6_native.dll`).
At startup every drive is searched (8 folders deep) for `.vtb2` files, so your own voices can sit
anywhere. Folders with a `.vmanifest` are skipped by this scan. `VOCALOID6.vtmg` and the English
dictionary are picked up from wherever the scan sees them. Set `Vocaloid6ScanDrives` to false to
turn it off. Voices are also found the same way as VOCALOID7 ones: in `<Singers>\VOCALOID6` and in the folder
set as `Vocaloid6Dir` in the preferences file.

```
VOCALOID6\
  Model\
    VOCALOID6.vtmg        timing model (required, unless the bank has its own)
    VOCALOID6.vpit        fallback pitch model (optional)
  VoiceBank\
    Tobira Doaru\
      Tobira_Doaru.vtb2
      Tobira_Doaru.vpit
      *.vmanifest         optional, VOCALOID7 manifest format
```

A manifest can name the models and rows per `[[VoiceType]]`: `NModelName`, `PModelName`, `NIdx`,
`PIdx`, `ParamExp`. Without `NIdx` the speaker row is guessed.

Lyrics: prefix `en:` or `zh:` for English or Chinese; `word[phonemes]` sets phonemes; `br` is a breath.
English needs `G2PAManager_ENG.dll` in the `VOCALOID6` folder (or `Vocaloid6NativeDir`).

Build the library with `cmake -S OpenV6 -B OpenV6/build && cmake --build OpenV6/build --target openv6_native`
and copy it to `runtimes/win-x64/native/`.
