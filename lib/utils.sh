#!/usr/bin/env bash
# lib/utils.sh - Common utility, cross-platform (Linux/macOS), & sudo auth functions

# Detect OS ("Linux" or "Darwin")
LSM_OS="$(uname -s 2>/dev/null || echo "Linux")"
is_macos() { [[ "$LSM_OS" == "Darwin" ]]; }

# In-memory sudo password cache for the current TUI session (never written to disk)
LSM_SUDO_PASS=""

# Bash 3.2-safe case conversion & case-insensitive substring check
to_lower() {
    printf "%s" "$1" | tr '[:upper:]' '[:lower:]'
}

to_upper() {
    printf "%s" "$1" | tr '[:lower:]' '[:upper:]'
}

contains_ci() {
    local haystack needle
    haystack=$(to_lower "$1")
    needle=$(to_lower "$2")
    [[ "$haystack" == *"$needle"* ]]
}

# Cross-platform stat helpers (GNU stat vs macOS BSD stat)
get_file_perms() {
    if is_macos; then
        stat -f "%Lp" "$1" 2>/dev/null
    else
        stat -c "%a" "$1" 2>/dev/null
    fi
}

get_file_mtime_iso() {
    if is_macos; then
        stat -f "%Sm" -t "%Y-%m-%d %H:%M:%S" "$1" 2>/dev/null
    else
        stat -c "%y" "$1" 2>/dev/null | cut -d'.' -f1
    fi
}

get_file_size_bytes() {
    if is_macos; then
        stat -f "%z" "$1" 2>/dev/null
    else
        stat -c "%s" "$1" 2>/dev/null
    fi
}

get_now_ms() {
    if is_macos; then
        python3 -c 'import time; print(int(time.time()*1000))' 2>/dev/null || echo $(( $(date +%s) * 1000 ))
    else
        date +%s%3N 2>/dev/null || echo $(( $(date +%s) * 1000 ))
    fi
}

# Strip ANSI escape codes for length calculation (sed -E works on both Linux & macOS)
strip_ansi() {
    sed -E 's/\x1B\[[0-9;]*[a-zA-Z]//g'
}

# Truncate or pad string to exact visual column width (Bash 3.2 + UTF-8 Korean safe)
fit_str() {
    local str="$1"
    local width="${2:-10}"
    (( width < 2 )) && width=2

    local clean
    clean=$(printf "%s" "$str" | strip_ansi | tr -d '\r\n')
    local char_len=${#clean}

    # Check if pure ASCII (LC_ALL=C byte length == char length)
    local byte_len
    byte_len=$(LC_ALL=C printf "%s" "$clean" | wc -c | tr -d ' ')

    if (( byte_len == char_len )); then
        if (( char_len > width )); then
            if (( width > 2 )); then
                printf "%s.." "${clean:0:$((width-2))}"
            else
                printf "%s" "${clean:0:$width}"
            fi
        else
            printf "%s%*s" "$str" $((width - char_len)) ""
        fi
        return
    fi

    # Multi-byte (Korean/UTF-8) aware truncation and padding
    local vis_w=0 i ch ch_bytes
    for (( i=0; i<char_len; i++ )); do
        ch="${clean:$i:1}"
        ch_bytes=$(LC_ALL=C printf "%s" "$ch" | wc -c | tr -d ' ')
        if (( ch_bytes > 1 )); then
            (( vis_w += 2 ))
        else
            (( vis_w += 1 ))
        fi
    done

    if (( vis_w > width )); then
        local target=$(( width > 2 ? width - 2 : width ))
        local out="" cur_w=0 ch_w
        for (( i=0; i<char_len; i++ )); do
            ch="${clean:$i:1}"
            ch_bytes=$(LC_ALL=C printf "%s" "$ch" | wc -c | tr -d ' ')
            if (( ch_bytes > 1 )); then
                ch_w=2
            else
                ch_w=1
            fi
            if (( cur_w + ch_w > target )); then
                break
            fi
            out+="$ch"
            (( cur_w += ch_w ))
        done
        if (( width > 2 )); then
            printf "%s..%*s" "$out" $(( width - cur_w - 2 )) ""
        else
            printf "%s%*s" "$out" $(( width - cur_w )) ""
        fi
    else
        printf "%s%*s" "$str" $(( width - vis_w )) ""
    fi
}

# Check if root or sudo session is already active
has_sudo_access() {
    if (( EUID == 0 )); then
        return 0
    fi
    if sudo -n true 2>/dev/null; then
        return 0
    fi
    if [[ -n "$LSM_SUDO_PASS" ]]; then
        if printf '%s\n' "$LSM_SUDO_PASS" | sudo -S -p '' -v 2>/dev/null; then
            return 0
        fi
    fi
    return 1
}

# Prompt for sudo password inside TUI if not already authenticated
ensure_sudo() {
    if has_sudo_access; then
        return 0
    fi

    local attempt
    for attempt in 1 2 3; do
        local pw=""
        local prompt_msg="[sudo] ${USER} 계정의 관리자 비밀번호 입력 (시도 ${attempt}/3, 취소: ESC):"
        pw=$(prompt_password "$prompt_msg") || {
            STATUS_MSG="관리자(sudo) 비밀번호 입력이 취소되었습니다."
            return 1
        }
        if [[ -z "$pw" ]]; then
            STATUS_MSG="비밀번호가 입력되지 않아 취소되었습니다."
            return 1
        fi
        if printf '%s\n' "$pw" | sudo -S -p '' -v 2>/dev/null; then
            LSM_SUDO_PASS="$pw"
            STATUS_MSG="관리자(sudo) 권한 인증이 완료되었습니다."
            return 0
        else
            STATUS_MSG="비밀번호가 올바르지 않습니다. 다시 시도해 주세요."
        fi
    done

    STATUS_MSG="관리자(sudo) 인증에 3회 실패하여 작업이 취소되었습니다."
    return 1
}

# Run command with root privileges (prompts for sudo password first if needed)
run_privileged() {
    if (( EUID == 0 )); then
        "$@"
        return $?
    fi
    if ! ensure_sudo; then
        return 1
    fi
    if sudo -n true 2>/dev/null; then
        sudo "$@"
    else
        printf '%s\n' "$LSM_SUDO_PASS" | sudo -S -p '' "$@" 2>/dev/null
    fi
}

# Run a bash command string with root privileges
run_privileged_sh() {
    local cmd_str="$1"
    if (( EUID == 0 )); then
        bash -c "$cmd_str"
        return $?
    fi
    if ! ensure_sudo; then
        return 1
    fi
    if sudo -n true 2>/dev/null; then
        sudo bash -c "$cmd_str"
    else
        printf '%s\n' "$LSM_SUDO_PASS" | sudo -S -p '' bash -c "$cmd_str"
    fi
}

# Pause and wait for any key after running interactive command
wait_for_key() {
    printf "\n\033[1;36m[아무 키나 누르면 대시보드로 돌아갑니다...]\033[0m"
    IFS= read -rsn1 _ </dev/tty
}

# Temporarily restore terminal for interactive subshells
with_normal_term() {
    disable_mouse 2>/dev/null || true
    printf "\033[?7h" >/dev/tty 2>/dev/null || true
    tput rmcup 2>/dev/null || true
    tput cnorm 2>/dev/null || true
    stty echo icanon </dev/tty 2>/dev/null || true
    clear
    "$@"
    local rc=$?
    wait_for_key
    stty -echo -icanon </dev/tty 2>/dev/null || true
    tput smcup 2>/dev/null || true
    tput civis 2>/dev/null || true
    [[ "${MOUSE_ENABLED:-false}" == true ]] && enable_mouse 2>/dev/null || true
    return $rc
}

# Ensure sudo first inside TUI, then run command in normal terminal view
with_privileged_term() {
    if ! ensure_sudo; then
        return 1
    fi
    with_normal_term run_privileged "$@"
}

# Format bytes into human readable string (KB input)
format_kb() {
    local kb=${1:-0}
    awk -v kb="$kb" 'BEGIN {
        if (kb >= 1048576) printf "%.1f GB", kb/1048576;
        else if (kb >= 1024) printf "%.1f MB", kb/1024;
        else printf "%d KB", kb;
    }'
}

# Format bytes per second
format_bps() {
    local bps=${1:-0}
    awk -v b="$bps" 'BEGIN {
        if (b >= 1073741824) printf "%.2f GB/s", b/1073741824;
        else if (b >= 1048576) printf "%.2f MB/s", b/1048576;
        else if (b >= 1024) printf "%.1f KB/s", b/1024;
        else printf "%d B/s", b;
    }'
}
