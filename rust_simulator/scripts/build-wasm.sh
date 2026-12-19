#!/usr/bin/env bash
# Builds the threaded browser package into rust_simulator/pkg (consumed by Map_Simulator_Optimized).
# Extra arguments are passed to wasm-pack, e.g. `./scripts/build-wasm.sh --dev`.
set -euo pipefail

cd "$(dirname "$0")/../engine-wasm"
wasm-pack build --target web --release --out-dir ../pkg "$@"
