# VOCALOID7 engine (OpenV7)

## Files
    <Singers>\VOCALOID7\
      VoiceBank\<bank>\      .vmanifest, .vtb2, .vpit
      Model\VOCALOID7.vtmg   the editor's shared timing model
      G2PAManager_ENG.dll    English lyrics only

`openv7_native.dll` goes next to OpenUtau.exe (the build copies it from runtimes\win-x64\native).
prefs.json: `Vocaloid7Dir` adds a second folder with the same layout; `Vocaloid7NativeDir` points at the English DLL's folder.

## Use
Pick a singer of type "vocaloid7". Lyrics: kana or romaji; `en:` / `zh:` prefixes; `lyric[phonemes]`; `+` extends.
Pitch comes from OpenUTAU's curve. DYN, "air" (v7ai) and "character" (v7ch) curves are applied.

## Rebuild the DLL
With MinGW-w64 and CMake, in the OpenV7 folder:
    cmake -B build -G "MinGW Makefiles"
    cmake --build build --target openv7_native

## Status
The DLL cross-compiles. The C# has not been compiled. Nothing has been run on Windows or with a voicebank.
