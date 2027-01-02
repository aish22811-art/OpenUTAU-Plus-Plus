#!/usr/bin/env bash
set -euo pipefail

# Builds native Linux x64 libraries for OpenUTAU++ into runtimes/linux-x64/native:
#   - libopensv_v1.so, libopensv_v2.so, std-resources/r1/libr1_llsm2.so (RynthVX SynthV1/2/SVFlat)
#   - libopenv4_native.so (VOCALOID 3/4/5)
#   - libopenv6_native.so (VOCALOID 6)
#   - libopenv7_native.so (VOCALOID 7, if full OpenV7 source is present)
#
# Requires: Rust 1.99.0 (matching RynthVXBridge/rust-toolchain.toml), gcc/g++, cmake.

ROOT="$(cd "$(dirname "$0")" && pwd)"
OUT="$ROOT/runtimes/linux-x64/native"
TARGET="x86_64-unknown-linux-gnu"

mkdir -p "$OUT/std-resources/r1"

echo "=== 1. Building RynthVX SynthV bridges (opensv_v1, opensv_v2, r1_llsm2) ==="
cargo build --release --manifest-path "$ROOT/RynthVXBridge/Cargo.toml" --target "$TARGET" -p opensv_v1 -p opensv_v2
REL="$ROOT/RynthVXBridge/target/$TARGET/release"
cp -f "$REL/libopensv_v1.so" "$OUT/libopensv_v1.so"
cp -f "$REL/libopensv_v2.so" "$OUT/libopensv_v2.so"

R1_SRC="$(find "$REL" -name 'libr1_llsm2.so' -type f 2>/dev/null | head -n 1 || true)"
if [[ -n "$R1_SRC" ]]; then
  cp -f "$R1_SRC" "$OUT/std-resources/r1/libr1_llsm2.so"
  echo "Copied libr1_llsm2.so"
else
  echo "WARNING: libr1_llsm2.so not found (SynthV R1 STN playback requires it)."
fi

echo "=== 2. Building OpenV4 (VOCALOID 3/4/5) ==="
cargo build --release --manifest-path "$ROOT/OpenV4/Cargo.toml" --target "$TARGET"
cp -f "$ROOT/OpenV4/target/$TARGET/release/libopenv4_native.so" "$OUT/libopenv4_native.so"

echo "=== 3. Building OpenV6 (VOCALOID 6) ==="
if [[ -f "$ROOT/OpenV6/CMakeLists.txt" && -f "$ROOT/OpenV6/src/synthesizer.cpp" ]]; then
  cmake -S "$ROOT/OpenV6" -B "$ROOT/OpenV6/build-linux" -DCMAKE_BUILD_TYPE=Release
  cmake --build "$ROOT/OpenV6/build-linux" --target openv6_native -j"$(nproc)"
  V6_SO="$(find "$ROOT/OpenV6/build-linux" -maxdepth 2 \( -name 'openv6_native.so' -o -name 'libopenv6_native.so' \) | head -n 1)"
  cp -f "$V6_SO" "$OUT/libopenv6_native.so"
else
  echo "WARNING: Full OpenV6 source missing; skipping libopenv6_native.so."
fi

echo "=== 4. Building OpenV7 (VOCALOID 7) ==="
if [[ -f "$ROOT/OpenV7/CMakeLists.txt" && -f "$ROOT/OpenV7/src/acoustic_model.cpp" ]]; then
  cmake -S "$ROOT/OpenV7" -B "$ROOT/OpenV7/build-linux" -DCMAKE_BUILD_TYPE=Release
  cmake --build "$ROOT/OpenV7/build-linux" --target openv7_native -j"$(nproc)"
  V7_SO="$(find "$ROOT/OpenV7/build-linux" -maxdepth 2 \( -name 'openv7_native.so' -o -name 'libopenv7_native.so' \) | head -n 1)"
  cp -f "$V7_SO" "$OUT/libopenv7_native.so"
else
  echo "WARNING: Full OpenV7 source is not present in this repository; skipping libopenv7_native.so."
fi

echo "=== Native Linux x64 libraries in $OUT ==="
ls -lh "$OUT" "$OUT/std-resources/r1"
