#!/usr/bin/env bash
set -euo pipefail

rustup show
wasm_bindgen_version="$(python3 -c 'import tomllib; print(next(p["version"] for p in tomllib.load(open("Cargo.lock", "rb"))["package"] if p["name"] == "wasm-bindgen"))')"
if [[ "$(wasm-bindgen --version 2>/dev/null || true)" != "wasm-bindgen $wasm_bindgen_version" ]]; then
    cargo install --locked --force --bin wasm-bindgen wasm-bindgen-cli --version "=$wasm_bindgen_version"
fi
if [[ "${1:-}" == --bindgen-only ]]; then
    exit 0
fi
if [[ "$(cargo about --version 2>/dev/null || true)" != "cargo-about 0.9.2" ]]; then
    cargo install --locked --features cli --bin cargo-about cargo-about --version '=0.9.2'
fi
cargo about --version
