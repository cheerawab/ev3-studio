#!/usr/bin/env bash
# Vercel install step: Rust with the WebAssembly target, wasm-pack and the npm packages of app/.
set -euo pipefail
export PATH="$HOME/.cargo/bin:$PATH"
if ! command -v rustup >/dev/null; then
  curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable
fi
rustup toolchain install stable --profile minimal
rustup default stable
rustup target add wasm32-unknown-unknown
command -v wasm-pack >/dev/null || curl -sSf https://rustwasm.github.io/wasm-pack/installer/init.sh | sh
npm ci --prefix app
