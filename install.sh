#!/usr/bin/env bash
# install.sh - Symlink LSM CLI tools to /usr/local/bin

set -e

BASE_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
TARGET_DIR="${1:-/usr/local/bin}"

echo "Installing Linux Server Manager (LSM) CLI tools to ${TARGET_DIR}..."

if (( EUID != 0 )) && [[ ! -w "$TARGET_DIR" ]]; then
    SUDO="sudo"
else
    SUDO=""
fi

$SUDO ln -sf "${BASE_DIR}/lsm.sh" "${TARGET_DIR}/lsm"
for cli in "${BASE_DIR}"/bin/lsm-*; do
    [[ -f "$cli" ]] || continue
    name="$(basename "$cli")"
    $SUDO ln -sf "$cli" "${TARGET_DIR}/${name}"
    echo "  -> Linked ${TARGET_DIR}/${name}"
done

echo "Done! Run 'lsm' to start the interactive TUI dashboard."
