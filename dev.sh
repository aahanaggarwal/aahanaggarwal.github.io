#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")" && pwd)"

# Prefer the repo-local toolchain if present
if [ -d "$ROOT/.tools/cargo/bin" ]; then
    export CARGO_HOME="$ROOT/.tools/cargo"
    export RUSTUP_HOME="$ROOT/.tools/rust"
    export PATH="$CARGO_HOME/bin:$ROOT/.tools/bin:$PATH"
fi
if [ -x "$ROOT/.tools/cc" ] && ! command -v cc >/dev/null; then
    export CC="$ROOT/.tools/cc"
    export CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER="$ROOT/.tools/cc"
fi

if [ "${1:-}" = "--sand2-profile" ]; then
    exec "$ROOT/tools/sand2/profile.sh" "${@:2}"
fi
if [ "${1:-}" = "--sand2-only" ]; then
    "$ROOT/tools/sand2/build.sh"
    if [ "${2:-}" = "--no-serve" ]; then exit 0; fi
    cargo run --release --manifest-path "$ROOT/tools/site-gen/Cargo.toml" -- build
    exec cargo run --release --manifest-path "$ROOT/tools/site-gen/Cargo.toml" -- serve "${SAND2_PORT:-8012}"
fi

if [ "${1:-}" != "--no-wasm" ]; then
    if ! command -v cargo &> /dev/null; then
        echo "Cargo (Rust) not found. Installing via rustup..."
        curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
        source "$HOME/.cargo/env"
    fi

    if ! command -v wasm-pack &> /dev/null; then
        echo "wasm-pack not found. Installing..."
        curl https://rustwasm.github.io/wasm-pack/installer/init.sh -sSf | sh
    fi

    echo "Building Wasm modules..."
    wasm-pack build "$ROOT/wasm/graph" --target web --out-dir "$ROOT/graph/pkg"
    wasm-pack build "$ROOT/wasm/sand" --target web --out-dir "$ROOT/sand/pkg"
    wasm-pack build "$ROOT/wasm/pong" --target web --out-dir "$ROOT/pong/pkg"
    wasm-pack build "$ROOT/wasm/tron" --target web --out-dir "$ROOT/tron/pkg"
    wasm-pack build "$ROOT/wasm/mirror" --target web --out-dir "$ROOT/mirror/pkg"
fi

echo "Building site with Rust site-gen..."
cd "$ROOT"
cargo run --release --manifest-path "$ROOT/tools/site-gen/Cargo.toml" -- build

if [ "${1:-}" = "--build-only" ] || [ "${2:-}" = "--build-only" ]; then
    exit 0
fi

PORT="${PORT:-8000}"
PID=$(lsof -ti:"$PORT" || true)
if [ -n "$PID" ]; then
    echo "Stopping existing process on port $PORT (PID: $PID)..."
    kill -9 $PID || true
fi

exec cargo run --release --manifest-path "$ROOT/tools/site-gen/Cargo.toml" -- serve "$PORT"
