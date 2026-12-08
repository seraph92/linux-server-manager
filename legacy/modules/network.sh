#!/usr/bin/env bash
# modules/network.sh - Tab 4: Listening Ports, Connections & Firewall (Linux UFW / macOS PF & AppFW)

NET_CURSOR=0
NET_FILTER=""
NET_LOADED=false
NET_EST_CNT=0
NET_TW_CNT=0
NET_LISTEN_CNT=0
NET_CW_CNT=0
NET_FW_BADGE=""
declare -a NET_ITEMS=()

load_network_ports() {
    local force="${1:-false}"
    if [[ "$NET_LOADED" == true && "$force" != "true" ]]; then
        local total=${#NET_ITEMS[@]}
        (( total == 0 )) && NET_CURSOR=0
        (( total > 0 && NET_CURSOR >= total )) && NET_CURSOR=$(( total - 1 ))
        (( NET_CURSOR < 0 )) && NET_CURSOR=0
        return
    fi

    NET_ITEMS=()

    if is_macos; then
        local lsof_cmd="lsof -iTCP -sTCP:LISTEN -nP 2>/dev/null"
        has_sudo_access && lsof_cmd="run_privileged lsof -iTCP -sTCP:LISTEN -nP 2>/dev/null"
        while read -r cmd pid user fd type dev sz node name; do
            [[ -z "$cmd" || "$cmd" == "COMMAND" ]] && continue
            local line="tcp|LISTEN|${name}|*|${cmd}(pid:${pid})"
            if [[ -n "$NET_FILTER" ]] && ! contains_ci "$line" "$NET_FILTER"; then
                continue
            fi
            NET_ITEMS+=("$line")
        done < <(eval "$lsof_cmd")
    else
        local ss_cmd="ss -tulnp"
        if has_sudo_access; then
            ss_cmd="run_privileged ss -tulnp"
        fi

        while read -r netid state recvq sendq local_addr peer_addr proc_info; do
            [[ -z "$netid" || "$netid" == "Netid" ]] && continue
            local line="${netid}|${state}|${local_addr}|${peer_addr}|${proc_info:-권한필요(A키:sudo인증)}"
            if [[ -n "$NET_FILTER" ]] && ! contains_ci "$line" "$NET_FILTER"; then
                continue
            fi
            NET_ITEMS+=("$line")
        done < <($ss_cmd 2>/dev/null | awk 'NR>1 {print $1, $2, $3, $4, $5, $6, $7}')
    fi

    # Connection state summary
    NET_EST_CNT=0; NET_TW_CNT=0; NET_LISTEN_CNT=0; NET_CW_CNT=0
    if is_macos; then
        eval "$(netstat -an -p tcp 2>/dev/null | awk 'NR>2 {c[$6]++} END {
            printf "NET_EST_CNT=%d NET_TW_CNT=%d NET_LISTEN_CNT=%d NET_CW_CNT=%d", c["ESTABLISHED"], c["TIME_WAIT"], c["LISTEN"], c["CLOSE_WAIT"]
        }')"
    else
        eval "$(ss -tan 2>/dev/null | awk 'NR>1 {c[$1]++} END {
            printf "NET_EST_CNT=%d NET_TW_CNT=%d NET_LISTEN_CNT=%d NET_CW_CNT=%d", c["ESTAB"], c["TIME-WAIT"], c["LISTEN"], c["CLOSE-WAIT"]
        }')"
    fi

    # Firewall detection
    NET_FW_BADGE="${C_YELLOW}확인에 sudo 권한 필요 ([A]키 인증 또는 [w]키 조회)${C_RESET}"
    if is_macos; then
        local appfw
        appfw=$(/usr/libexec/ApplicationFirewall/socketfilterfw --getglobalstate 2>/dev/null || echo "")
        if contains_ci "$appfw" "enabled"; then
            NET_FW_BADGE="${C_GREEN}● macOS 응용 프로그램 방화벽 활성화됨${C_RESET}"
        elif [[ -n "$appfw" ]]; then
            NET_FW_BADGE="${C_YELLOW}○ macOS 응용 프로그램 방화벽 비활성 (${appfw})${C_RESET}"
        fi
    elif has_sudo_access && command -v ufw >/dev/null 2>&1; then
        local ufw_st
        ufw_st=$(run_privileged ufw status 2>/dev/null | head -n 1)
        if [[ "$ufw_st" == *"active"* && "$ufw_st" != *"inactive"* ]]; then
            NET_FW_BADGE="${C_GREEN}● UFW 활성화됨 (${ufw_st})${C_RESET}"
        else
            NET_FW_BADGE="${C_RED}○ UFW 비활성화됨 (${ufw_st})${C_RESET}"
        fi
    else
        if systemctl is-active --quiet ufw 2>/dev/null; then
            NET_FW_BADGE="${C_GREEN}● UFW 서비스 실행 중${C_RESET} ([A]키로 sudo 인증 시 상세 표시)"
        elif systemctl is-active --quiet firewalld 2>/dev/null; then
            NET_FW_BADGE="${C_GREEN}● firewalld 실행 중${C_RESET}"
        else
            NET_FW_BADGE="${C_YELLOW}○ UFW 서비스 비활성${C_RESET}"
        fi
    fi

    NET_LOADED=true
    local total=${#NET_ITEMS[@]}
    if (( total == 0 )); then
        NET_CURSOR=0
    elif (( NET_CURSOR >= total )); then
        NET_CURSOR=$(( total - 1 ))
    elif (( NET_CURSOR < 0 )); then
        NET_CURSOR=0
    fi
}

render_network_tab() {
    load_network_ports
    local total=${#NET_ITEMS[@]}

    draw_section_header "네트워크 연결 및 방화벽 상태 (Network & Firewall)"
    buf_line " ${C_BOLD}TCP 연결 요약:${C_RESET} LISTEN: ${C_CYAN}${NET_LISTEN_CNT}${C_RESET} │ ESTABLISHED: ${C_GREEN}${NET_EST_CNT}${C_RESET} │ TIME-WAIT: ${C_YELLOW}${NET_TW_CNT}${C_RESET} │ CLOSE-WAIT: ${C_RED}${NET_CW_CNT}${C_RESET}"
    buf_line " ${C_BOLD}방화벽 상태  :${C_RESET} ${NET_FW_BADGE} │ ${C_BOLD}검색 필터:${C_RESET} ${NET_FILTER:-없음 (/ 키로 검색)}"

    draw_section_header "열린 포트 및 리스닝 소켓 목록" "총 ${total}개 소켓"
    buf_line " ${C_BOLD}${C_CYAN}$(printf "%-8s %-12s %-28s %-22s %s" "PROTO" "STATE" "로컬 주소:포트" "원격 주소" "프로세스/PID")${C_RESET}"

    local list_height=$(( TERM_LINES - 11 ))
    (( list_height < 5 )) && list_height=5

    if (( total == 0 )); then
        set_list_bounds 0 0 0
        buf_line " ${C_YELLOW}조건에 맞는 리스닝 포트가 없습니다.${C_RESET}"
    else
        local start_idx=$(( (NET_CURSOR / list_height) * list_height ))
        local end_idx=$(( start_idx + list_height ))
        (( end_idx > total )) && end_idx=$total
        set_list_bounds 9 "$start_idx" "$end_idx"

        local i
        for (( i = start_idx; i < end_idx; i++ )); do
            IFS='|' read -r proto state laddr raddr proc <<< "${NET_ITEMS[$i]}"
            local prefix="  "
            local style=""
            if (( i == NET_CURSOR )); then
                prefix="▶ "
                style="$BG_SELECTED"
            fi
            buf_line "${style}${prefix}$(printf "%-8s %-12s %-28s %-22s %s" "$proto" "$state" "$(fit_str "$laddr" 28)" "$(fit_str "$raddr" 22)" "$(fit_str "$proc" $((TERM_COLS - 76)))")${C_RESET}"
        done
    fi

    if is_macos; then
        draw_bottom_bar "${C_CYAN}[↑/↓]${C_WHITE}이동 ${C_CYAN}[/]${C_WHITE}포트검색 ${C_CYAN}[w]${C_WHITE}PF/방화벽규칙 ${C_CYAN}[t]${C_WHITE}방화벽토글 ${C_CYAN}[c/Enter]${C_WHITE}활성연결상세"
    else
        draw_bottom_bar "${C_CYAN}[↑/↓]${C_WHITE}이동 ${C_CYAN}[/]${C_WHITE}포트검색 ${C_CYAN}[w]${C_WHITE}방화벽규칙 ${C_CYAN}[a]${C_WHITE}포트허용 ${C_CYAN}[d]${C_WHITE}포트차단 ${C_CYAN}[t]${C_WHITE}UFW토글 ${C_CYAN}[c]${C_WHITE}활성연결상세"
    fi
    buf_flush
}

handle_network_key() {
    local key="$1"
    local total=${#NET_ITEMS[@]}
    case "$key" in
        UP|k) (( NET_CURSOR > 0 )) && ((NET_CURSOR--)) ;;
        DOWN|j) (( NET_CURSOR < total - 1 )) && ((NET_CURSOR++)) ;;
        PGUP) (( NET_CURSOR -= 10 )); (( NET_CURSOR < 0 )) && NET_CURSOR=0 ;;
        PGDN) (( NET_CURSOR += 10 )); (( NET_CURSOR >= total )) && NET_CURSOR=$(( total > 0 ? total - 1 : 0 )) ;;
        r|R)
            NET_LOADED=false
            STATUS_MSG="네트워크 및 방화벽 상태를 새로고침했습니다."
            ;;
        /)
            NET_FILTER=$(prompt_input "검색할 포트 번호 또는 프로세스명 입력 (빈 값이면 전체):" "$NET_FILTER")
            NET_CURSOR=0
            NET_LOADED=false
            STATUS_MSG="포트 필터 적용: '${NET_FILTER:-전체}'"
            ;;
        w)
            if ensure_sudo; then
                if is_macos; then
                    with_normal_term run_privileged_sh "echo '=== [macOS Application Firewall] ==='; /usr/libexec/ApplicationFirewall/socketfilterfw --getglobalstate --listapps; echo ''; echo '=== [macOS PF (Packet Filter) 상태 및 규칙] ==='; pfctl -s info 2>/dev/null; pfctl -sr 2>/dev/null"
                else
                    with_normal_term run_privileged_sh "echo '=== [UFW 방화벽 상태 및 번호별 규칙] ==='; ufw status numbered; echo ''; echo '=== [iptables Filter 테이블 요약] ==='; iptables -L -n -v --line-numbers | head -n 35"
                fi
            fi
            ;;
        a)
            if ! is_macos; then
                local rule
                rule=$(prompt_input "허용할 포트/프로토콜 입력 (예: 80/tcp, 443/tcp, 22):" "")
                if [[ -n "$rule" ]]; then
                    if prompt_confirm "UFW 방화벽에서 '${rule}' 포트를 허용(allow)하시겠습니까?"; then
                        with_privileged_term ufw allow "$rule" && STATUS_MSG="UFW 허용 규칙('${rule}')을 적용했습니다."
                    fi
                fi
            fi
            ;;
        d)
            if ! is_macos; then
                local rule
                rule=$(prompt_input "차단할 포트/프로토콜 입력 (예: 8080/tcp):" "")
                if [[ -n "$rule" ]]; then
                    if prompt_confirm "UFW 방화벽에서 '${rule}' 포트를 차단(deny)하시겠습니까?"; then
                        with_privileged_term ufw deny "$rule" && STATUS_MSG="UFW 차단 규칙('${rule}')을 적용했습니다."
                    fi
                fi
            fi
            ;;
        t)
            if ensure_sudo; then
                if is_macos; then
                    local appfw
                    appfw=$(/usr/libexec/ApplicationFirewall/socketfilterfw --getglobalstate 2>/dev/null || echo "")
                    if contains_ci "$appfw" "enabled"; then
                        if prompt_confirm "macOS 응용 프로그램 방화벽을 비활성화하시겠습니까?"; then
                            with_privileged_term /usr/libexec/ApplicationFirewall/socketfilterfw --setglobalstate off && STATUS_MSG="방화벽이 비활성화되었습니다."
                        fi
                    else
                        if prompt_confirm "macOS 응용 프로그램 방화벽을 활성화하시겠습니까?"; then
                            with_privileged_term /usr/libexec/ApplicationFirewall/socketfilterfw --setglobalstate on && STATUS_MSG="방화벽이 활성화되었습니다."
                        fi
                    fi
                else
                    local cur_st
                    cur_st=$(run_privileged ufw status 2>/dev/null | head -n 1)
                    if [[ "$cur_st" == *"inactive"* ]]; then
                        if prompt_confirm "현재 UFW가 비활성 상태입니다. 활성화(enable)하시겠습니까?"; then
                            with_privileged_term ufw --force enable && STATUS_MSG="UFW 방화벽이 활성화되었습니다."
                        fi
                    else
                        if prompt_confirm "현재 UFW가 활성 상태입니다. 비활성화(disable)하시겠습니까?"; then
                            with_privileged_term ufw disable && STATUS_MSG="UFW 방화벽이 비활성화되었습니다."
                        fi
                    fi
                fi
            fi
            ;;
        c|ENTER)
            if is_macos; then
                with_normal_term bash -c "echo '=== [macOS 리스닝 포트 (lsof)] ==='; lsof -iTCP -sTCP:LISTEN -nP 2>/dev/null; echo ''; echo '=== [현재 ESTABLISHED 연결] ==='; netstat -an -p tcp | grep ESTABLISHED | head -n 30"
            elif ensure_sudo; then
                with_normal_term run_privileged_sh "echo '=== [프로세스 포함 전체 리스닝 포트 (ss -tulnp)] ==='; ss -tulnp; echo ''; echo '=== [현재 ESTABLISHED 외부 연결 목록] ==='; ss -tanp state established | head -n 30"
            fi
            ;;
    esac
}
