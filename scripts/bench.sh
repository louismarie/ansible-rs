#!/usr/bin/env bash
set -euo pipefail

cargo build --locked --release -p ansible_rs-cli -p ansible_rs-parity
BIN="${CARGO_TARGET_DIR:-target}/release/ansible-rs"

echo "==> Benchmarking $BIN on parity fixtures"
"$BIN" --version
"${CARGO_TARGET_DIR:-target}/release/ansible_rs-parity" bench
