#!/usr/bin/env bash
# lib/ui.sh - TUI Rendering Engine, Colors, Gauges, and Dialogs

# ANSI Color Definitions
C_RESET="\033[0m"
C_BOLD="\033[1m"
C_DIM="\033[2m"
C_REV="\033[7m"

C_RED="\033[1;31m"
C_GREEN="\033[1;32m"
C_YELLOW="\033[1;33m"
C_BLUE="\033[1;34m"
C_MAGENTA="\033[1;35m"
C_CYAN="\033[1;36m"
C_WHITE="\033[1;37m"
C_GRAY="\033[0;90m"

BG_HEADER="\033[48;5;236m"
BG_TAB_ACTIVE="\033[48;5;31m\033[1;37m"
BG_TAB_INACTIVE="\033[48;5;238m\033[0;37m"
BG_SELECTED="\033[48;5;24m\033[1;37m"
BG_FOOTER="\033[48;5;235m"

# Terminal dimensions (updated on startup and SIGWINCH)
TERM_COLS=100
TERM_LINES=30
TERM_SIZE_DIRTY=true
LSM_HOST_NAME=""

# Mouse hit-testing state
declare -a TAB_HIT_START=()
declare -a TAB_HIT_END=()
declare -a TAB_HIT_NUM=()
LIST_START_ROW=0
LIST_PAGE_START=0
LIST_PAGE_END=0
MOUSE_ENABLED=false

enable_mouse() {
    MOUSE_ENABLED=true
    printf "\033[?1000h\033[?1006h"
}

disable_mouse() {
    printf "\033[?1000l\033[?1006l"
}

set_list_bounds() {
    LIST_START_ROW="$1"
    LIST_PAGE_START="$2"
    LIST_PAGE_END="$3"
}

# Screen frame buffer for flicker-free rendering
FRAME_BUF=""

update_term_size() {
    if [[ "$TERM_SIZE_DIRTY" == true ]]; then
        TERM_COLS=$(tput cols 2>/dev/null || echo 100)
        TERM_LINES=$(tput lines 2>/dev/null || echo 30)
        (( TERM_COLS < 80 )) && TERM_COLS=80
        (( TERM_LINES < 24 )) && TERM_LINES=24
        TERM_SIZE_DIRTY=false
    fi
}

on_term_resize() {
    TERM_SIZE_DIRTY=true
}

buf_reset() {
    # Disable auto-line-wrap (\033[?7l) during TUI rendering so long lines never wrap or scroll the screen
    FRAME_BUF="\033[?7l\033[H"
}

buf_append() {
    FRAME_BUF+="$1"
}

buf_line() {
    FRAME_BUF+="$1\033[K\n"
}

buf_flush() {
    printf "%b" "$FRAME_BUF"
}

# Draw a horizontal divider line
draw_hr() {
    local char="${1:-─}"
    local color="${2:-$C_GRAY}"
    local line=""
    printf -v line "%*s" "$(( TERM_COLS - 1 ))" ""
    line="${line// /$char}"
    buf_line "${color}${line}${C_RESET}"
}

# Draw a section header with title
draw_section_header() {
    local title="$1"
    local right_info="${2:-}"
    local clean_right="${right_info//$'\x1b'*/}"
    if [[ "$right_info" == *$'\x1b'* ]]; then
        clean_right=$(printf "%s" "$right_info" | sed -E 's/\x1B\[[0-9;]*[a-zA-Z]//g')
    fi
    local fill_len=$(( TERM_COLS - ${#title} - ${#clean_right} - 8 ))
    (( fill_len < 2 )) && fill_len=2
    local fill=""
    printf -v fill "%*s" "$fill_len" ""
    fill="${fill// /━}"
    if [[ -n "$right_info" ]]; then
        buf_line "${C_CYAN}${C_BOLD}━━ ${title} ${C_GRAY}${fill} ${C_RESET}${right_info}"
    else
        buf_line "${C_CYAN}${C_BOLD}━━ ${title} ${C_GRAY}${fill}━━${C_RESET}"
    fi
}

# Generate a colored usage bar: render_bar <percent_int> <width>
render_bar() {
    local pct=${1:-0}
    local width=${2:-25}
    (( pct < 0 )) && pct=0
    (( pct > 100 )) && pct=100

    local filled=$(( (pct * width) / 100 ))
    local empty=$(( width - filled ))

    local bar_color="$C_GREEN"
    if (( pct >= 85 )); then
        bar_color="$C_RED"
    elif (( pct >= 65 )); then
        bar_color="$C_YELLOW"
    fi

    local f_str="" e_str=""
    (( filled > 0 )) && { printf -v f_str "%*s" "$filled" ""; f_str="${f_str// /█}"; }
    (( empty > 0 )) && { printf -v e_str "%*s" "$empty" ""; e_str="${e_str// /░}"; }

    printf "${C_GRAY}[${bar_color}%s${C_GRAY}%s]${C_RESET} %3d%%" "$f_str" "$e_str" "$pct"
}

# Draw the top status bar and navigation tabs
draw_top_bar() {
    local active_tab="$1"
    [[ -z "$LSM_HOST_NAME" ]] && LSM_HOST_NAME=$(hostname 2>/dev/null || echo "linux-server")
    local host_name="$LSM_HOST_NAME"
    local now_str=""
    printf -v now_str '%(%Y-%m-%d %H:%M:%S)T' -1 2>/dev/null || now_str=$(date '+%Y-%m-%d %H:%M:%S')
    local user_badge
    if (( EUID == 0 )); then
        user_badge="${C_GREEN}● root${C_RESET}"
    elif has_sudo_access; then
        user_badge="${C_GREEN}🔓 ${USER:-user} (sudo 인증됨)${C_RESET}"
    else
        user_badge="${C_YELLOW}🔒 ${USER:-user} (A키: sudo 인증)${C_RESET}"
    fi

    local app_title="🐧 LSM (Linux Server Manager)"
    is_macos && app_title="🍎 MSM (macOS Server Manager)"
    buf_line "${BG_HEADER}${C_BOLD}${C_CYAN} ${app_title} ${C_WHITE}│ Host: ${C_YELLOW}${host_name}${C_WHITE} │ 권한: ${user_badge}${BG_HEADER}${C_WHITE} │ ${C_GRAY}${now_str}${C_RESET}"

    local tabs=(
        "1:요약"
        "2:서비스"
        "3:로그"
        "4:방화벽"
        "5:도커"
        "6:패키지"
        "7:보안"
        "8:스토리지"
        "9:스케줄"
        "0:HDD/USB"
    )

    local tab_line=""
    local idx=1
    local col_pos=1
    TAB_HIT_START=()
    TAB_HIT_END=()
    TAB_HIT_NUM=()

    for t in "${tabs[@]}"; do
        local tab_num=$(( idx == 10 ? 0 : idx ))
        local tw=0 ci ch ch_len
        for (( ci=0; ci<${#t}; ci++ )); do
            ch="${t:$ci:1}"
            { local LC_ALL=C; ch_len=${#ch}; }
            if (( ch_len > 1 )); then
                (( tw += 2 ))
            else
                (( tw += 1 ))
            fi
        done
        local btn_w=$(( tw + 2 ))
        TAB_HIT_START+=("$col_pos")
        TAB_HIT_END+=("$(( col_pos + btn_w - 1 ))")
        TAB_HIT_NUM+=("$tab_num")
        (( col_pos += btn_w + 1 ))

        if (( tab_num == active_tab )); then
            tab_line+="${BG_TAB_ACTIVE}[${t}]${C_RESET} "
        else
            tab_line+="${BG_TAB_INACTIVE} ${t} ${C_RESET} "
        fi
        ((idx++))
    done
    buf_line "$tab_line"
    draw_hr "─" "$C_GRAY"
}

# Draw the bottom status/toast message and keybinding help bar
draw_bottom_bar() {
    local help_text="$1"
    local target_row=$(( TERM_LINES - 1 ))
    # Clear from current cursor position (end of body content) down to bottom of screen FIRST
    FRAME_BUF+="\033[J\033[${target_row};1H"
    if [[ -n "$STATUS_MSG" ]]; then
        buf_line "${C_YELLOW} 💬 알림: ${C_WHITE}${STATUS_MSG}${C_RESET}"
    else
        draw_hr "─" "$C_GRAY"
    fi
    FRAME_BUF+="\033[${TERM_LINES};1H"
    buf_append "${BG_FOOTER}${C_WHITE} ${C_BOLD}단축키:${C_RESET}${BG_FOOTER} ${help_text} │ ${C_CYAN}[1-9,0/Tab]${C_WHITE}탭 ${C_CYAN}[A]${C_WHITE}sudo ${C_CYAN}[g]${C_WHITE}메뉴 ${C_CYAN}[q]${C_WHITE}종료\033[K${C_RESET}"
}

# Prompt user for single line input at the bottom of the screen
prompt_input() {
    local prompt_label="$1"
    local default_val="${2:-}"
    local result=""

    local row=$(( TERM_LINES - 1 ))
    if (( BASH_VERSINFO[0] >= 4 )) || [[ -z "$default_val" ]]; then
        printf "\033[%d;1H\033[K\033[48;5;236m\033[1;33m ✎ %s \033[0m" "$row" "$prompt_label" >/dev/tty
    else
        printf "\033[%d;1H\033[K\033[48;5;236m\033[1;33m ✎ %s [Enter=%s] \033[0m" "$row" "$prompt_label" "$default_val" >/dev/tty
    fi
    tput cnorm >/dev/tty 2>/dev/null || true
    stty echo icanon </dev/tty 2>/dev/null || true
    if [[ -n "$default_val" ]] && (( BASH_VERSINFO[0] >= 4 )); then
        IFS= read -re -i "$default_val" result </dev/tty || result=""
    else
        IFS= read -re result </dev/tty || result=""
        [[ -z "$result" && -n "$default_val" ]] && result="$default_val"
    fi
    stty -echo -icanon </dev/tty 2>/dev/null || true
    tput civis >/dev/tty 2>/dev/null || true
    printf "%s" "$result"
}

# Masked password input inside TUI bottom bar (supports Backspace & ESC to cancel)
prompt_password() {
    local prompt_label="$1"
    local pw=""
    local char=""
    local row=$(( TERM_LINES - 1 ))

    printf "\033[%d;1H\033[K\033[48;5;52m\033[1;33m 🔑 %s \033[0m" "$row" "$prompt_label" >/dev/tty
    tput cnorm >/dev/tty 2>/dev/null || true

    while IFS= read -rsn1 char </dev/tty; do
        # Enter pressed
        if [[ -z "$char" || "$char" == $'\r' || "$char" == $'\n' ]]; then
            break
        fi
        # ESC pressed -> cancel
        if [[ "$char" == $'\x1b' ]]; then
            local seq=""
            IFS= read -rsn2 -t 0.02 seq </dev/tty || true
            tput civis >/dev/tty 2>/dev/null || true
            return 1
        fi
        # Backspace / Delete
        if [[ "$char" == $'\x7f' || "$char" == $'\x08' ]]; then
            if (( ${#pw} > 0 )); then
                pw="${pw%?}"
                printf "\b \b" >/dev/tty
            fi
        else
            pw+="$char"
            printf "*" >/dev/tty
        fi
    done

    tput civis >/dev/tty 2>/dev/null || true
    printf "%s" "$pw"
    return 0
}

# Confirm action (y/N) at the bottom of the screen
prompt_confirm() {
    local question="$1"
    local row=$(( TERM_LINES - 1 ))
    printf "\033[%d;1H\033[K\033[48;5;52m\033[1;37m ⚠ %s [y/N]: \033[0m" "$row" "$question" >/dev/tty
    local key=""
    IFS= read -rsn1 key </dev/tty || true
    if [[ "$key" == "y" || "$key" == "Y" ]]; then
        return 0
    fi
    return 1
}
