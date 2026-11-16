#!/usr/bin/env bash
# lib/utils.sh - Common utility functions for Linux Server Manager (LSM)

# Strip ANSI escape codes for length calculation
strip_ansi() {
    sed -r 's/\x1B\[[0-9;]*[a-zA-Z]//g'
}

# Truncate or pad string to exact width
fit_str() {
    local str="$1"
    local width="$2"
    local clean
    clean=$(printf "%s" "$str" | strip_ansi)
    local len=${#clean}
    if (( len > width )); then
        if (( width > 2 )); then
            printf "%s.." "${clean:0:$((width-2))}"
        else
            printf "%s" "${clean:0:$width}"
        fi
    else
        printf "%s%*s" "$str" $((width - len)) ""
    fi
}

# Run command with sudo if not root
run_privileged() {
    if (( EUID == 0 )); then
        "$@"
    else
        sudo "$@"
    fi
}

# Pause and wait for any key after running interactive command
wait_for_key() {
    printf "\n\033[1;36m[아무 키나 누르면 대시보드로 돌아갑니다...]\033[0m"
    IFS= read -rsn1 _ </dev/tty
}

#Temporarily restore terminal for interactive subshells (sudo password, journalctl -f, docker exec, etc.)
with_normal_term() {
    tput rmcup 2>/dev/null || true
    tput cnorm 2>/dev/null || true
    stty echo icanon </dev/tty 2>/dev/null || true
    clear
    "$@"
    local rc=$?
    wait_for_key
    tput smcup 2>/dev/null || true
    tput civis 2>/dev/null || true
    return $rc
}

# Format bytes into human readable string (KB input from /proc)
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
