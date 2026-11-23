#!/usr/bin/env bash
# install.sh - Symlink LSM CLI tools to /usr/local/bin

set -e

BASE_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
TARGET_DIR="${1:-/usr/local/bin}"

echo "Installing Server Manager (LSM / macOS MSM) CLI tools to ${TARGET_DIR}..."

if (( EUID != 0 )) && [[ ! -w "$TARGET_DIR" ]]; then
    SUDO="sudo"
else
    SUDO=""
fi

$SUDO mkdir -p "$TARGET_DIR"
$SUDO ln -sf "${BASE_DIR}/lsm.sh" "${TARGET_DIR}/lsm"
if [[ "$(uname -s)" == "Darwin" ]]; then
    $SUDO ln -sf "${BASE_DIR}/lsm.sh" "${TARGET_DIR}/msm"
    echo "  -> Linked ${TARGET_DIR}/msm (macOS alias)"
fi
for cli in "${BASE_DIR}"/bin/lsm-*; do
    [[ -f "$cli" ]] || continue
    name="$(basename "$cli")"
    $SUDO ln -sf "$cli" "${TARGET_DIR}/${name}"
    echo "  -> Linked ${TARGET_DIR}/${name}"
done

echo "Done! Run 'lsm' to start the interactive TUI dashboard."
