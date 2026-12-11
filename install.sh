#!/usr/bin/env bash
# install.sh - Build lsm-rs (Rust release binary) and install to /usr/local/bin

set -euo pipefail

BASE_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
TARGET_DIR="${1:-/usr/local/bin}"
[[ "$TARGET_DIR" != "/" ]] && TARGET_DIR="${TARGET_DIR%/}"

if ! command -v cargo >/dev/null 2>&1; then
    echo "Error: Rust/Cargo is not installed. Install it first from https://rustup.rs" >&2
    exit 1
fi

echo "Building lsm-rs (release)..."
cargo build --release --manifest-path "${BASE_DIR}/Cargo.toml"

BIN_SRC="${BASE_DIR}/target/release/lsm-rs"
if [[ ! -x "$BIN_SRC" ]]; then
    BIN_SRC="${BASE_DIR}/lsm-rs/target/release/lsm-rs"
fi

if (( EUID != 0 )) && [[ ! -w "$TARGET_DIR" ]]; then
    SUDO="sudo"
else
    SUDO=""
fi

$SUDO mkdir -p "$TARGET_DIR"
$SUDO cp -f "$BIN_SRC" "${TARGET_DIR}/lsm-rs"
$SUDO chmod 755 "${TARGET_DIR}/lsm-rs"
$SUDO ln -sfn "lsm-rs" "${TARGET_DIR}/lsm"
if [[ "$(uname -s)" == "Darwin" ]]; then
    $SUDO ln -sfn "lsm-rs" "${TARGET_DIR}/msm"
    echo "  -> Installed ${TARGET_DIR}/lsm-rs (aliases: lsm, msm)"
else
    echo "  -> Installed ${TARGET_DIR}/lsm-rs (alias: lsm)"
fi

echo "Done! Run 'lsm-rs' or 'lsm' to start the interactive TUI dashboard."
