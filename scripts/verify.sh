#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
npm --prefix web ci
npm --prefix web run build
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked -- --include-ignored
cargo build --locked
python3 tests/smoke.py
node web/panel.test.cjs
python3 tests/jni_smoke.py
if [[ -n "${FRPC:-}" && -n "${FRPS:-}" ]]; then
    python3 tests/frp_local.py "$FRPC" "$FRPS"
fi
