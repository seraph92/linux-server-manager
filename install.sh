#!/usr/bin/env bash
# install.sh - Install lsm-rs from local source (when run inside repo)
#              or download the latest prebuilt release binary (via curl | bash).

set -euo pipefail

REPO="seraph92/linux-server-manager"
EXPLICIT_DIR="${1:-${LSM_INSTALL_DIR:-}}"
if [[ -n "$EXPLICIT_DIR" ]]; then
    TARGET_DIR="$EXPLICIT_DIR"
elif (( EUID == 0 )) || [[ -w "/usr/local/bin" ]]; then
    TARGET_DIR="/usr/local/bin"
elif command -v sudo >/dev/null 2>&1 && (sudo -n true 2>/dev/null || id -nG 2>/dev/null | grep -qwE 'sudo|wheel|admin'); then
    TARGET_DIR="/usr/local/bin"
else
    TARGET_DIR="${HOME}/.local/bin"
fi
[[ "$TARGET_DIR" != "/" ]] && TARGET_DIR="${TARGET_DIR%/}"

SCRIPT_PATH="${BASH_SOURCE[0]:-}"
BASE_DIR=""
if [[ -n "$SCRIPT_PATH" && -f "$SCRIPT_PATH" ]]; then
    BASE_DIR="$(cd "$(dirname "$SCRIPT_PATH")" && pwd)"
fi

if (( EUID != 0 )) && [[ ! -w "$TARGET_DIR" ]]; then
    if [[ -z "$EXPLICIT_DIR" && "$TARGET_DIR" == "/usr/local/bin" ]] && ! sudo -v </dev/tty 2>/dev/null; then
        TARGET_DIR="${HOME}/.local/bin"
        SUDO=""
    else
        SUDO="sudo"
    fi
else
    SUDO=""
fi

TMP_DIR=""
cleanup() {
    if [[ -n "$TMP_DIR" && -d "$TMP_DIR" ]]; then
        rm -rf "$TMP_DIR"
    fi
}
trap cleanup EXIT

if [[ -n "$BASE_DIR" && -f "${BASE_DIR}/Cargo.toml" && "${LSM_FORCE_BINARY:-0}" != "1" ]]; then
    if ! command -v cargo >/dev/null 2>&1; then
        echo "Error: Rust/Cargo is not installed. Install it from https://rustup.rs or run with LSM_FORCE_BINARY=1." >&2
        exit 1
    fi
    echo "Building lsm-rs (release) from source..."
    cargo build --release --manifest-path "${BASE_DIR}/Cargo.toml"
    BIN_SRC="${BASE_DIR}/target/release/lsm-rs"
    if [[ ! -x "$BIN_SRC" ]]; then
        BIN_SRC="${BASE_DIR}/lsm-rs/target/release/lsm-rs"
    fi
else
    if ! command -v curl >/dev/null 2>&1; then
        echo "Error: curl is required for remote installation." >&2
        exit 1
    fi
    OS="$(uname -s)"
    ARCH="$(uname -m)"
    case "${OS}:${ARCH}" in
        Linux:x86_64|Linux:amd64)   ASSET="lsm-rs-linux-x86_64.tar.gz" ;;
        Linux:aarch64|Linux:arm64)  ASSET="lsm-rs-linux-aarch64.tar.gz" ;;
        Darwin:arm64|Darwin:aarch64) ASSET="lsm-rs-macos-arm64.tar.gz" ;;
        Darwin:x86_64)              ASSET="lsm-rs-macos-x86_64.tar.gz" ;;
        *)
            echo "Error: Unsupported platform (${OS}/${ARCH})." >&2
            exit 1
            ;;
    esac

    TMP_DIR="$(mktemp -d)"
    URL="https://github.com/${REPO}/releases/latest/download/${ASSET}"
    echo "Downloading ${ASSET} from ${REPO}..."
    curl -fL "$URL" -o "${TMP_DIR}/${ASSET}"

    if curl -fsSL "${URL}.sha256" -o "${TMP_DIR}/${ASSET}.sha256" 2>/dev/null; then
        if command -v sha256sum >/dev/null 2>&1; then
            (cd "$TMP_DIR" && sha256sum -c "${ASSET}.sha256")
        elif command -v shasum >/dev/null 2>&1; then
            (cd "$TMP_DIR" && shasum -a 256 -c "${ASSET}.sha256")
        fi
    fi

    tar -xzf "${TMP_DIR}/${ASSET}" -C "$TMP_DIR"
    BIN_SRC="${TMP_DIR}/lsm-rs"
    if [[ ! -f "$BIN_SRC" ]]; then
        echo "Error: lsm-rs binary not found in ${ASSET}." >&2
        exit 1
    fi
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

case ":${PATH}:" in
    *":${TARGET_DIR}:"*) ;;
    *)
        if [[ "$TARGET_DIR" == "${HOME}/.local/bin" ]]; then
            PROFILE_FILE="${HOME}/.profile"
            if ! grep -qs '\.local/bin' "$PROFILE_FILE" 2>/dev/null; then
                printf '\nexport PATH="$HOME/.local/bin:$PATH"\n' >> "$PROFILE_FILE"
                echo "  -> Added ${TARGET_DIR} to PATH in ${PROFILE_FILE}"
            fi
            echo "Note: Run 'source ~/.profile' or open a new terminal to use 'lsm' directly."
        else
            echo "Note: Add ${TARGET_DIR} to your PATH to run 'lsm' directly."
        fi
        ;;
esac

echo "Done! Run 'lsm-rs' or 'lsm' to start the interactive TUI dashboard."
