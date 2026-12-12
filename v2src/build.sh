#!/bin/sh
# Construit la version Rust dans ../v2 (WebAssembly + chargeur généré).
set -e
cd "$(dirname "$0")"
cargo build --release --target wasm32-unknown-unknown
wasm-bindgen --target web --no-typescript --out-dir ../pkg target/wasm32-unknown-unknown/release/rouen.wasm
# le chargeur généré ne se lance pas seul : on ajoute l'appel d'initialisation
printf '\n__wbg_init();\n' >> ../pkg/rouen.js
if command -v wasm-opt >/dev/null 2>&1; then wasm-opt -Oz --enable-bulk-memory --enable-nontrapping-float-to-int -o ../pkg/rouen_bg.wasm ../pkg/rouen_bg.wasm; fi
ls -la ../pkg
