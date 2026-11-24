#!/usr/bin/env bash
# modules/services.sh - Tab 2: Systemd Services & Process Control

SVC_SUBMODE="services"   # "services" or "processes"
SVC_CURSOR=0
SVC_FILTER=""
PROC_SORT="-%cpu"        # "-%cpu" or "-%mem"
SVC_LOADED=false
declare -a SVC_ITEMS=()
declare -a SVC_KEYS=()

load_services_data() {
    local force="${1:-false}"
    if [[ "$SVC_LOADED" == true && "$force" != "true" ]]; then
        SVC_LOADED=true
    local count=${#SVC_ITEMS[@]}
        (( count == 0 )) && SVC_CURSOR=0
        (( count > 0 && SVC_CURSOR >= count )) && SVC_CURSOR=$(( count - 1 ))
        (( SVC_CURSOR < 0 )) && SVC_CURSOR=0
        return
    fi

    SVC_ITEMS=()
    SVC_KEYS=()

    if [[ "$SVC_SUBMODE" == "services" ]]; then
        if is_macos; then
            while read -r pid exit_code label; do
                [[ -z "$label" || "$label" == "Label" ]] && continue
                if [[ -n "$SVC_FILTER" ]] && ! contains_ci "$label" "$SVC_FILTER"; then
                    continue
                fi
                local active="loaded" sub="idle"
                [[ "$pid" != "-" ]] && active="active" && sub="running($pid)"
                SVC_KEYS+=("$label")
                SVC_ITEMS+=("${label}|launchd|${active}|${sub}|Exit:${exit_code}")
            done < <(launchctl list 2>/dev/null | head -n 120)
        else
            while read -r unit load active sub desc; do
                [[ -z "$unit" ]] && continue
                if [[ -n "$SVC_FILTER" ]] && ! contains_ci "${unit} ${desc}" "$SVC_FILTER"; then
                    continue
                fi
                SVC_KEYS+=("$unit")
                SVC_ITEMS+=("${unit}|${load}|${active}|${sub}|${desc}")
            done < <(systemctl list-units --type=service --all --no-legend --no-pager 2>/dev/null | sed 's/^[●* ]*//' | head -n 120)
        fi
    else
        local ps_proc_cmd="ps -eo pid,user,%cpu,%mem,stat,args --sort=\"$PROC_SORT\" --no-headers 2>/dev/null"
        if is_macos; then
            if [[ "$PROC_SORT" == "-%mem" ]]; then
                ps_proc_cmd="ps -Amcwwwxo pid,user,%cpu,%mem,state,comm 2>/dev/null | tail -n +2"
            else
                ps_proc_cmd="ps -Arcwwwxo pid,user,%cpu,%mem,state,comm 2>/dev/null | tail -n +2"
            fi
        fi
        while read -r pid user cpu mem stat comm; do
            [[ -z "$pid" ]] && continue
            if [[ -n "$SVC_FILTER" ]] && ! contains_ci "${pid} ${user} ${comm}" "$SVC_FILTER"; then
                continue
            fi
            SVC_KEYS+=("$pid")
            SVC_ITEMS+=("${pid}|${user}|${cpu}|${mem}|${stat}|${comm}")
        done < <(eval "$ps_proc_cmd" | head -n 120)
    fi

    SVC_LOADED=true
    local count=${#SVC_ITEMS[@]}
    if (( count == 0 )); then
        SVC_CURSOR=0
    elif (( SVC_CURSOR >= count )); then
        SVC_CURSOR=$(( count - 1 ))
    elif (( SVC_CURSOR < 0 )); then
        SVC_CURSOR=0
    fi
}

render_services_tab() {
    load_services_data
    local total=${#SVC_ITEMS[@]}
    local list_height=$(( TERM_LINES - 9 ))
    (( list_height < 5 )) && list_height=5

    local mode_badge
    if [[ "$SVC_SUBMODE" == "services" ]]; then
        mode_badge="${BG_TAB_ACTIVE} [systemd 서비스 모드] ${C_RESET} ${C_GRAY}(p키: 프로세스 모드로 전환)${C_RESET}"
    else
        mode_badge="${BG_TAB_ACTIVE} [프로세스 관리 모드 (정렬: ${PROC_SORT#-%})] ${C_RESET} ${C_GRAY}(v키: 서비스 모드로 전환)${C_RESET}"
    fi

    local filter_badge="${C_GRAY}없음 (/ 키로 검색)${C_RESET}"
    [[ -n "$SVC_FILTER" ]] && filter_badge="${C_YELLOW}'${SVC_FILTER}'${C_RESET} (/ 키로 초기화)"

    draw_section_header "서비스 및 프로세스 제어" "총 ${total}개 항목"
    buf_line " 모드: ${mode_badge}  │ 검색 필터: ${filter_badge}"
    draw_hr "─" "$C_GRAY"

    if [[ "$SVC_SUBMODE" == "services" ]]; then
        buf_line " ${C_BOLD}${C_CYAN}$(printf "%-34s %-10s %-10s %-12s %s" "서비스 유닛(UNIT)" "LOAD" "ACTIVE" "SUB" "설명(DESCRIPTION)")${C_RESET}"
    else
        buf_line " ${C_BOLD}${C_CYAN}$(printf "%-8s %-12s %-8s %-8s %-8s %s" "PID" "USER" "CPU%" "MEM%" "STAT" "명령어(COMMAND)")${C_RESET}"
    fi

    if (( total == 0 )); then
        set_list_bounds 0 0 0
        buf_line " ${C_YELLOW}조건에 맞는 항목이 없습니다.${C_RESET}"
    else
        local start_idx=$(( (SVC_CURSOR / list_height) * list_height ))
        local end_idx=$(( start_idx + list_height ))
        (( end_idx > total )) && end_idx=$total
        set_list_bounds 8 "$start_idx" "$end_idx"

        local i
        for (( i = start_idx; i < end_idx; i++ )); do
            local row_prefix="  "
            local row_style=""
            local row_end="$C_RESET"
            if (( i == SVC_CURSOR )); then
                row_prefix="▶ "
                row_style="$BG_SELECTED"
            fi

            if [[ "$SVC_SUBMODE" == "services" ]]; then
                IFS='|' read -r unit load active sub desc <<< "${SVC_ITEMS[$i]}"
                local act_col="$C_WHITE"
                if (( i != SVC_CURSOR )); then
                    [[ "$active" == "active" ]] && act_col="$C_GREEN"
                    [[ "$active" == "failed" ]] && act_col="$C_RED"
                    [[ "$active" == "inactive" ]] && act_col="$C_GRAY"
                fi
                buf_line "${row_style}${row_prefix}$(fit_str "$unit" 33) $(fit_str "$load" 10) ${act_col}$(fit_str "$active" 10)${row_style} $(fit_str "$sub" 12) $(fit_str "$desc" $((TERM_COLS - 74)))${row_end}"
            else
                IFS='|' read -r pid user cpu mem stat comm <<< "${SVC_ITEMS[$i]}"
                buf_line "${row_style}${row_prefix}$(printf "%-8s %-12s %-8s %-8s %-8s %s" "$pid" "$(fit_str "$user" 12)" "${cpu}%" "${mem}%" "$stat" "$(fit_str "$comm" $((TERM_COLS - 52)))")${row_end}"
            fi
        done
    fi

    if [[ "$SVC_SUBMODE" == "services" ]]; then
        draw_bottom_bar "${C_CYAN}[↑/↓]${C_WHITE}이동 ${C_CYAN}[p]${C_WHITE}프로세스모드 ${C_CYAN}[/]${C_WHITE}검색 ${C_CYAN}[s]${C_WHITE}시작 ${C_CYAN}[x]${C_WHITE}중지 ${C_CYAN}[r]${C_WHITE}재시작 ${C_CYAN}[e]${C_WHITE}활성/비활성 ${C_CYAN}[Enter]${C_WHITE}상세상태"
    else
        draw_bottom_bar "${C_CYAN}[↑/↓]${C_WHITE}이동 ${C_CYAN}[v]${C_WHITE}서비스모드 ${C_CYAN}[/]${C_WHITE}검색 ${C_CYAN}[c/m]${C_WHITE}CPU/MEM정렬 ${C_CYAN}[t]${C_WHITE}종료(TERM) ${C_CYAN}[K]${C_WHITE}강제종료(KILL) ${C_CYAN}[Enter]${C_WHITE}상세"
    fi
    buf_flush
}

handle_services_key() {
    local key="$1"
    local total=${#SVC_KEYS[@]}
    local target="${SVC_KEYS[$SVC_CURSOR]:-}"

    case "$key" in
        UP|k) (( SVC_CURSOR > 0 )) && ((SVC_CURSOR--)) ;;
        DOWN|j) (( SVC_CURSOR < total - 1 )) && ((SVC_CURSOR++)) ;;
        PGUP) (( SVC_CURSOR -= 12 )); (( SVC_CURSOR < 0 )) && SVC_CURSOR=0 ;;
        PGDN) (( SVC_CURSOR += 12 )); (( SVC_CURSOR >= total )) && SVC_CURSOR=$(( total > 0 ? total - 1 : 0 )) ;;
        p)
            SVC_SUBMODE="processes"
            SVC_CURSOR=0
            SVC_LOADED=false
            STATUS_MSG="프로세스 관리 모드로 전환했습니다."
            ;;
        v)
            SVC_SUBMODE="services"
            SVC_CURSOR=0
            SVC_LOADED=false
            STATUS_MSG="systemd 서비스 관리 모드로 전환했습니다."
            ;;
        /)
            SVC_FILTER=$(prompt_input "검색할 서비스/프로세스 이름 입력 (빈 값이면 전체 보기):" "$SVC_FILTER")
            SVC_CURSOR=0
            SVC_LOADED=false
            STATUS_MSG="필터가 적용되었습니다: '${SVC_FILTER:-전체}'"
            ;;
        c)
            if [[ "$SVC_SUBMODE" == "processes" ]]; then
                PROC_SORT="-%cpu"
                SVC_LOADED=false
                STATUS_MSG="CPU 사용률 순으로 정렬합니다."
            fi
            ;;
        m)
            if [[ "$SVC_SUBMODE" == "processes" ]]; then
                PROC_SORT="-%mem"
                SVC_LOADED=false
                STATUS_MSG="메모리 사용률 순으로 정렬합니다."
            fi
            ;;
        R)
            SVC_LOADED=false
            STATUS_MSG="목록을 새로고침했습니다."
            ;;
        s)
            if [[ "$SVC_SUBMODE" == "services" && -n "$target" ]]; then
                if prompt_confirm "'${target}' 서비스를 시작(start)하시겠습니까?"; then
                    if is_macos; then
                        with_normal_term launchctl start "$target" && STATUS_MSG="'${target}' 시작 명령을 실행했습니다."
                    else
                        with_privileged_term systemctl start "$target" && STATUS_MSG="'${target}' 시작 명령을 실행했습니다."
                    fi
                fi
            fi
            ;;
        x)
            if [[ "$SVC_SUBMODE" == "services" && -n "$target" ]]; then
                if prompt_confirm "'${target}' 서비스를 중지(stop)하시겠습니까?"; then
                    if is_macos; then
                        with_normal_term launchctl stop "$target" && STATUS_MSG="'${target}' 중지 명령을 실행했습니다."
                    else
                        with_privileged_term systemctl stop "$target" && STATUS_MSG="'${target}' 중지 명령을 실행했습니다."
                    fi
                fi
            fi
            ;;
        r)
            if [[ "$SVC_SUBMODE" == "services" && -n "$target" ]]; then
                if prompt_confirm "'${target}' 서비스를 재시작(restart)하시겠습니까?"; then
                    if is_macos; then
                        with_normal_term bash -c "launchctl stop '$target'; launchctl start '$target'" && STATUS_MSG="'${target}' 재시작 명령을 실행했습니다."
                    else
                        with_privileged_term systemctl restart "$target" && STATUS_MSG="'${target}' 재시작 명령을 실행했습니다."
                    fi
                fi
            fi
            ;;
        e)
            if [[ "$SVC_SUBMODE" == "services" && -n "$target" ]] && ! is_macos; then
                local is_en
                is_en=$(systemctl is-enabled "$target" 2>/dev/null || echo "disabled")
                if [[ "$is_en" == "enabled" ]]; then
                    if prompt_confirm "'${target}' 자동 시작을 비활성화(disable)하시겠습니까?"; then
                        with_privileged_term systemctl disable "$target" && STATUS_MSG="'${target}' 비활성화 완료."
                    fi
                else
                    if prompt_confirm "'${target}' 자동 시작을 활성화(enable)하시겠습니까?"; then
                        with_privileged_term systemctl enable "$target" && STATUS_MSG="'${target}' 활성화 완료."
                    fi
                fi
            fi
            ;;
        t)
            if [[ "$SVC_SUBMODE" == "processes" && -n "$target" ]]; then
                if prompt_confirm "PID ${target} 프로세스에 종료 신호(SIGTERM)를 보내시겠습니까?"; then
                    if kill -15 "$target" 2>/dev/null || run_privileged kill -15 "$target" 2>/dev/null; then
                        STATUS_MSG="PID ${target}에 SIGTERM을 전송했습니다."
                    else
                        STATUS_MSG="PID ${target} 종료 실패 (권한 부족 또는 이미 종료됨)."
                    fi
                fi
            fi
            ;;
        K)
            if [[ "$SVC_SUBMODE" == "processes" && -n "$target" ]]; then
                if prompt_confirm "PID ${target} 프로세스를 강제 종료(SIGKILL -9)하시겠습니까?"; then
                    if kill -9 "$target" 2>/dev/null || run_privileged kill -9 "$target" 2>/dev/null; then
                        STATUS_MSG="PID ${target} 강제 종료(SIGKILL) 완료."
                    else
                        STATUS_MSG="PID ${target} 강제 종료 실패."
                    fi
                fi
            fi
            ;;
        ENTER|i)
            if [[ -n "$target" ]]; then
                if [[ "$SVC_SUBMODE" == "services" ]]; then
                    if is_macos; then
                        with_normal_term bash -c "launchctl list '$target' 2>/dev/null || launchctl print system/'$target' 2>/dev/null"
                    else
                        with_normal_term systemctl status "$target" --no-pager -l
                    fi
                else
                    with_normal_term bash -c "echo '=== 프로세스 상세 정보 (PID: $target) ==='; ps -fp $target; echo ''; lsof -p $target 2>/dev/null | head -n 20"
                fi
            fi
            ;;
    esac
}
