#!/usr/bin/env sh
# Compila l'app in WebAssembly e prepara il sito statico in dist/.
# Requisiti: rustup target add wasm32-unknown-unknown; cargo install wasm-bindgen-cli (stessa versione del crate).
set -eu
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"

if [ ! -f web/assets/fvg.bin ]; then
  echo "web/assets/fvg.bin mancante: esegui prima 'cargo run --release -p cumbinin-data -- build'" >&2
  exit 1
fi

# wasm-bindgen-cli deve avere la stessa versione del crate wasm-bindgen (vedi Cargo.lock).
WB_VERSION="$(sed -n '/^name = "wasm-bindgen"$/{n;s/^version = "\(.*\)"$/\1/p;}' Cargo.lock)"
if [ "$(wasm-bindgen --version 2>/dev/null | cut -d' ' -f2)" != "$WB_VERSION" ]; then
  echo "Serve wasm-bindgen-cli $WB_VERSION: cargo install wasm-bindgen-cli --version $WB_VERSION" >&2
  exit 1
fi

# I messaggi di panic contengono i percorsi dei sorgenti: nel wasm pubblicato non devono
# rivelare la home o la cartella di chi compila.
CARGO_ENCODED_RUSTFLAGS="$(printf '%s\037%s' "--remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo" "--remap-path-prefix=$PWD=/cumbinin")"
export CARGO_ENCODED_RUSTFLAGS
cargo build --release --target wasm32-unknown-unknown -p cumbinin-app
rm -rf dist
mkdir -p dist/pkg
# Senza i nomi delle funzioni (servono solo a leggere le tracce di un panic): il wasm pesa un terzo in meno.
wasm-bindgen --target web --no-typescript --remove-name-section --remove-producers-section --out-dir dist/pkg \
  target/wasm32-unknown-unknown/release/cumbinin_app.wasm
if command -v wasm-opt >/dev/null 2>&1; then
  wasm-opt -Os -o dist/pkg/cumbinin_app_bg.wasm dist/pkg/cumbinin_app_bg.wasm
fi
cp -r web/index.html web/style.css web/manifest.webmanifest web/sw.js web/fonts web/icons web/assets web/flags dist/
echo "Sito pronto in dist/ ($(du -sh dist | cut -f1)). Avvia con: scripts/serve.sh"
