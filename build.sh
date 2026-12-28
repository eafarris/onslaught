#!/bin/sh
# Build the WebAssembly game into ./web
set -e
cd "$(dirname "$0")"
TC="$(rustup which rustc --toolchain stable)"
RUSTC="$TC" "$(dirname "$TC")/cargo" build --release --target wasm32-unknown-unknown
cp target/wasm32-unknown-unknown/release/onslaught.wasm web/
GLJS=$(ls -d ~/.cargo/registry/src/*/miniquad-0.4.*/js/gl.js | tail -1)
cp "$GLJS" web/gl.js
ls -lh web/onslaught.wasm
python3 tools/bundle.py
