#!/bin/sh
# Builds the reference directory the tests read through OPENV7_REFERENCE, by running the editor's own S5API.dll
# under Wine. Needs mingw (x86_64-w64-mingw32-gcc), wine and a built openv7_timing_rows.
#   make.sh <editor dir with S5API.dll> <voicebank dir> <VOCALOID7.vtmg> <openv7_timing_rows> <output dir>
set -e
editor=$(realpath "$1"); voice=$(realpath "$2"); vtmg=$(realpath "$3"); rows=$(realpath "$4"); out=$(realpath -m "$5")
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$out"
cp "$editor/S5API.dll" "$out/"
x86_64-w64-mingw32-gcc -O1 -o "$out/s5.exe" "$here/s5.c"
cp "$voice"/*.vtb2 "$out/voice.vtb2"
cp "$voice"/*.vpit "$out/voice.vpit"
cp "$vtmg" "$out/timing.vtmg"
cp "$here"/data/* "$out/"
cd "$out"
s5() { WINEDEBUG=-all wine s5.exe "$@"; }
speaker=$(grep -a -m1 '^NIdx=' "$voice"/*.vmanifest | tr -dc 0-9)
echo "$speaker" > speaker.txt
s5 features voice.vtb2 phonemes.tsv frames.f32
s5 synth voice.vtb2 frames.f32 cents.f32 native.f32 "$speaker" 0
s5 synth voice.vtb2 frames.f32 cents_low.f32 native_low.f32 "$speaker" 0.5
s5 synth voice.vtb2 frames.f32 cents.f32 native_shaped.f32 "$speaker" -0.4 0.2 0.5
s5 pitch voice.vpit pitch.txt pitch.f32
for score in ja zh; do
    "$rows" "score_$score.json" "rows_$score.bin"
    s5 timing timing.vtmg "rows_$score.bin" 10 0 "timing_${score}_10_0.tsv"
    s5 timing timing.vtmg "rows_$score.bin" 17 1 "timing_${score}_17_1.tsv"
done
rm -f s5.exe S5API.dll
