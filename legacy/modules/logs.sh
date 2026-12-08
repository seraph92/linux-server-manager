#!/usr/bin/env bash
# modules/logs.sh - Tab 3: Real-Time Log Viewer & Search (Linux journalctl / macOS log)

LOG_SOURCE_IDX=0
if is_macos; then
    LOG_SOURCES=("mac:all" "mac:err" "mac:kernel" "mac:proc" "file:/var/log/system.log" "file:/var/log/install.log")
    LOG_SOURCE_NAMES=("통합 로그(log show 5m)" "에러 로그(Error/Fault)" "커널 로그(kernel)" "특정 프로세스 로그" "/var/log/system.log" "/var/log/install.log")
    LOG_UNIT_NAME="sshd"
else
    LOG_SOURCES=("journal:all" "journal:err" "journal:kernel" "journal:unit" "file:/var/log/syslog" "file:/var/log/auth.log")
    LOG_SOURCE_NAMES=("시스템 전체(journalctl)" "에러/치명적 로그(-p err)" "커널 로그(dmesg/-k)" "특정 유닛 로그(-u)" "/var/log/syslog" "/var/log/auth.log")
    LOG_UNIT_NAME="ssh.service"
fi
LOG_GREP=""
LOG_SCROLL=0

render_logs_tab() {
    local src="${LOG_SOURCES[$LOG_SOURCE_IDX]}"
    local src_name="${LOG_SOURCE_NAMES[$LOG_SOURCE_IDX]}"
    local view_lines=$(( TERM_LINES - 9 ))
    (( view_lines < 6 )) && view_lines=6

    local unit_info=""
    [[ "$src" == "journal:unit" || "$src" == "mac:proc" ]] && unit_info=" (${C_CYAN}${LOG_UNIT_NAME}${C_RESET})"
    local grep_info="${C_GRAY}없음 (/ 키로 검색)${C_RESET}"
    [[ -n "$LOG_GREP" ]] && grep_info="${C_YELLOW}'${LOG_GREP}'${C_RESET}"

    draw_section_header "실시간 로그 뷰어 및 검색 (Logs & Journal)" "소스 전환: [←/→ 또는 s]"
    buf_line " ${C_BOLD}로그 소스:${C_RESET} ${BG_TAB_ACTIVE} ${src_name} ${C_RESET}${unit_info} │ ${C_BOLD}검색어:${C_RESET} ${grep_info} │ ${C_BOLD}오프셋:${C_RESET} 위로 ${LOG_SCROLL}줄"
    draw_hr "─" "$C_GRAY"

    local fetch_count=$(( view_lines + LOG_SCROLL + 40 ))
    local raw_cmd=""
    case "$src" in
        mac:all)
            raw_cmd="log show --last 5m --style compact 2>/dev/null | tail -n ${fetch_count}"
            ;;
        mac:err)
            raw_cmd="log show --last 30m --predicate 'messageType == error OR messageType == fault' --style compact 2>/dev/null | tail -n ${fetch_count}"
            ;;
        mac:kernel)
            raw_cmd="log show --last 15m --predicate 'process == \"kernel\"' --style compact 2>/dev/null | tail -n ${fetch_count}"
            ;;
        mac:proc)
            raw_cmd="log show --last 30m --predicate 'process == \"${LOG_UNIT_NAME}\"' --style compact 2>/dev/null | tail -n ${fetch_count}"
            ;;
        journal:all)
            raw_cmd="journalctl -n ${fetch_count} --no-pager -o short-iso 2>/dev/null"
            ;;
        journal:err)
            raw_cmd="journalctl -p err..emerg -n ${fetch_count} --no-pager -o short-iso 2>/dev/null"
            ;;
        journal:kernel)
            raw_cmd="journalctl -k -n ${fetch_count} --no-pager -o short-iso 2>/dev/null"
            ;;
        journal:unit)
            raw_cmd="journalctl -u '${LOG_UNIT_NAME}' -n ${fetch_count} --no-pager -o short-iso 2>/dev/null"
            ;;
        file:*)
            local fpath="${src#file:}"
            if [[ -r "$fpath" ]]; then
                raw_cmd="tail -n ${fetch_count} '${fpath}' 2>/dev/null"
            elif has_sudo_access; then
                raw_cmd="run_privileged tail -n ${fetch_count} '${fpath}' 2>/dev/null"
            else
                raw_cmd="echo '[안내] ${fpath} 파일 조회에는 관리자 권한이 필요합니다. [A] 키를 눌러 sudo 비밀번호를 입력하거나 [f] 키로 실시간 스트리밍을 실행하세요.'"
            fi
            ;;
    esac

    local -a lines=()
    local l_tmp=""
    if [[ -n "$LOG_GREP" ]]; then
        while IFS= read -r l_tmp; do
            lines+=("$l_tmp")
        done < <(eval "$raw_cmd" | grep -i -- "$LOG_GREP" | tail -n $(( view_lines + LOG_SCROLL )) | head -n "$view_lines")
    else
        while IFS= read -r l_tmp; do
            lines+=("$l_tmp")
        done < <(eval "$raw_cmd" | tail -n $(( view_lines + LOG_SCROLL )) | head -n "$view_lines")
    fi

    if (( ${#lines[@]} == 0 )); then
        buf_line " ${C_YELLOW}표시할 로그 항목이 없습니다.${C_RESET}"
    else
        local line
        for line in "${lines[@]}"; do
            local trimmed
            trimmed=$(fit_str "$line" $(( TERM_COLS - 2 )))
            local lower
            lower=$(to_lower "$trimmed")
            if [[ "$lower" == *"error"* || "$lower" == *"fail"* || "$lower" == *"crit"* || "$lower" == *"denied"* ]]; then
                buf_line " ${C_RED}${trimmed}${C_RESET}"
            elif [[ "$lower" == *"warn"* ]]; then
                buf_line " ${C_YELLOW}${trimmed}${C_RESET}"
            else
                buf_line " ${C_WHITE}${trimmed}${C_RESET}"
            fi
        done
    fi

    draw_bottom_bar "${C_CYAN}[s/←/→]${C_WHITE}소스변경 ${C_CYAN}[↑/↓]${C_WHITE}스크롤 ${C_CYAN}[/]${C_WHITE}검색필터 ${C_CYAN}[u]${C_WHITE}유닛지정 ${C_CYAN}[f]${C_WHITE}실시간스트리밍(Follow) ${C_CYAN}[b]${C_WHITE}최신으로"
    buf_flush
}

handle_logs_key() {
    local key="$1"
    local src="${LOG_SOURCES[$LOG_SOURCE_IDX]}"
    case "$key" in
        s|RIGHT)
            LOG_SOURCE_IDX=$(( (LOG_SOURCE_IDX + 1) % ${#LOG_SOURCES[@]} ))
            LOG_SCROLL=0
            STATUS_MSG="로그 소스를 '${LOG_SOURCE_NAMES[$LOG_SOURCE_IDX]}'(으)로 변경했습니다."
            ;;
        LEFT)
            LOG_SOURCE_IDX=$(( (LOG_SOURCE_IDX - 1 + ${#LOG_SOURCES[@]}) % ${#LOG_SOURCES[@]} ))
            LOG_SCROLL=0
            STATUS_MSG="로그 소스를 '${LOG_SOURCE_NAMES[$LOG_SOURCE_IDX]}'(으)로 변경했습니다."
            ;;
        UP|k)
            (( LOG_SCROLL += 3 ))
            ;;
        DOWN|j)
            (( LOG_SCROLL -= 3 ))
            (( LOG_SCROLL < 0 )) && LOG_SCROLL=0
            ;;
        PGUP)
            (( LOG_SCROLL += 15 ))
            ;;
        PGDN)
            (( LOG_SCROLL -= 15 ))
            (( LOG_SCROLL < 0 )) && LOG_SCROLL=0
            ;;
        b)
            LOG_SCROLL=0
            STATUS_MSG="가장 최신 로그 위치로 이동했습니다."
            ;;
        /)
            LOG_GREP=$(prompt_input "로그 내 검색할 키워드 입력 (초기화하려면 빈 값 입력):" "$LOG_GREP")
            LOG_SCROLL=0
            STATUS_MSG="로그 검색 필터: '${LOG_GREP:-없음}'"
            ;;
        u)
            local new_unit
            new_unit=$(prompt_input "조회할 서비스/프로세스 이름 입력 (예: ssh.service / sshd):" "$LOG_UNIT_NAME")
            if [[ -n "$new_unit" ]]; then
                LOG_UNIT_NAME="$new_unit"
                LOG_SOURCE_IDX=3
                LOG_SCROLL=0
                STATUS_MSG="'${LOG_UNIT_NAME}' 로그를 조회합니다."
            fi
            ;;
        f)
            case "$src" in
                mac:all)
                    with_normal_term bash -c "echo '=== macOS 실시간 통합 로그 스트리밍 (종료: Ctrl+C) ==='; log stream --style compact"
                    ;;
                mac:err)
                    with_normal_term bash -c "echo '=== macOS 실시간 에러 로그 스트리밍 (종료: Ctrl+C) ==='; log stream --level error --style compact"
                    ;;
                mac:kernel)
                    with_normal_term bash -c "echo '=== macOS 실시간 커널 로그 스트리밍 (종료: Ctrl+C) ==='; log stream --predicate 'process == \"kernel\"' --style compact"
                    ;;
                mac:proc)
                    with_normal_term bash -c "echo '=== macOS ${LOG_UNIT_NAME} 실시간 로그 (종료: Ctrl+C) ==='; log stream --predicate 'process == \"${LOG_UNIT_NAME}\"' --style compact"
                    ;;
                journal:all)
                    with_normal_term bash -c "echo '=== 실시간 로그 스트리밍 (종료: Ctrl+C) ==='; journalctl -f"
                    ;;
                journal:err)
                    with_normal_term bash -c "echo '=== 실시간 에러 로그 스트리밍 (종료: Ctrl+C) ==='; journalctl -p err..emerg -f"
                    ;;
                journal:kernel)
                    with_normal_term bash -c "echo '=== 실시간 커널 로그 스트리밍 (종료: Ctrl+C) ==='; journalctl -k -f"
                    ;;
                journal:unit)
                    with_normal_term bash -c "echo '=== 실시간 ${LOG_UNIT_NAME} 로그 스트리밍 (종료: Ctrl+C) ==='; journalctl -u '${LOG_UNIT_NAME}' -f"
                    ;;
                file:*)
                    local fpath="${src#file:}"
                    with_privileged_term tail -f "$fpath"
                    ;;
            esac
            ;;
    esac
}
