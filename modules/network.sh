#!/usr/bin/env bash
# modules/network.sh - Tab 4: Listening Ports, Connections & Firewall (UFW / iptables)

NET_CURSOR=0
NET_FILTER=""
declare -a NET_ITEMS=()

load_network_ports() {
    NET_ITEMS=()
    while read -r netid state recvq sendq local_addr peer_addr proc_info; do
        [[ -z "$netid" || "$netid" == "Netid" ]] && continue
        local line="${netid}|${state}|${local_addr}|${peer_addr}|${proc_info:-권한필요(sudo)}"
        if [[ -n "$NET_FILTER" ]] && [[ "${line,,}" != *"${NET_FILTER,,}"* ]]; then
            continue
        fi
        NET_ITEMS+=("$line")
    done < <(ss -tulnp 2>/dev/null | awk 'NR>1 {print $1, $2, $3, $4, $5, $6, $7}')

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

    # Connection state summary
    local est_cnt=0 tw_cnt=0 listen_cnt=0 cw_cnt=0
    eval "$(ss -tan 2>/dev/null | awk 'NR>1 {c[$1]++} END {
        printf "est_cnt=%d tw_cnt=%d listen_cnt=%d cw_cnt=%d", c["ESTAB"], c["TIME-WAIT"], c["LISTEN"], c["CLOSE-WAIT"]
    }')"

    # Firewall detection
    local fw_badge="${C_YELLOW}확인에 sudo 권한 필요 (w키로 상세 조회)${C_RESET}"
    if (( EUID == 0 )); then
        if command -v ufw >/dev/null 2>&1; then
            local ufw_st
            ufw_st=$(ufw status 2>/dev/null | head -n 1)
            if [[ "$ufw_st" == *"active"* && "$ufw_st" != *"inactive"* ]]; then
                fw_badge="${C_GREEN}● UFW 활성화됨 (${ufw_st})${C_RESET}"
            else
                fw_badge="${C_RED}○ UFW 비활성화됨 (${ufw_st})${C_RESET}"
            fi
        fi
    else
        if systemctl is-active --quiet ufw 2>/dev/null; then
            fw_badge="${C_GREEN}● UFW 서비스 실행 중${C_RESET} (규칙 조회/변경은 하단 단축키 사용)"
        elif systemctl is-active --quiet firewalld 2>/dev/null; then
            fw_badge="${C_GREEN}● firewalld 실행 중${C_RESET}"
        else
            fw_badge="${C_YELLOW}○ UFW 서비스 비활성${C_RESET}"
        fi
    fi

    draw_section_header "네트워크 연결 및 방화벽 상태 (Network & Firewall)"
    buf_line " ${C_BOLD}TCP 연결 요약:${C_RESET} LISTEN: ${C_CYAN}${listen_cnt}${C_RESET} │ ESTABLISHED: ${C_GREEN}${est_cnt}${C_RESET} │ TIME-WAIT: ${C_YELLOW}${tw_cnt}${C_RESET} │ CLOSE-WAIT: ${C_RED}${cw_cnt}${C_RESET}"
    buf_line " ${C_BOLD}방화벽 상태  :${C_RESET} ${fw_badge} │ ${C_BOLD}검색 필터:${C_RESET} ${NET_FILTER:-없음 (/ 키로 검색)}"

    draw_section_header "열린 포트 및 리스닝 소켓 목록 (ss -tulnp)" "총 ${total}개 소켓"
    buf_line " ${C_BOLD}${C_CYAN}$(printf "%-8s %-12s %-28s %-22s %s" "PROTO" "STATE" "로컬 주소:포트" "원격 주소" "프로세스/PID")${C_RESET}"

    local list_height=$(( TERM_LINES - 11 ))
    (( list_height < 5 )) && list_height=5

    if (( total == 0 )); then
        buf_line " ${C_YELLOW}조건에 맞는 리스닝 포트가 없습니다.${C_RESET}"
    else
        local start_idx=$(( (NET_CURSOR / list_height) * list_height ))
        local end_idx=$(( start_idx + list_height ))
        (( end_idx > total )) && end_idx=$total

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

    draw_bottom_bar "${C_CYAN}[↑/↓]${C_WHITE}이동 ${C_CYAN}[/]${C_WHITE}포트검색 ${C_CYAN}[w]${C_WHITE}방화벽규칙조회 ${C_CYAN}[a]${C_WHITE}포트허용(Allow) ${C_CYAN}[d]${C_WHITE}포트차단(Deny) ${C_CYAN}[t]${C_WHITE}UFW활성/비활성 ${C_CYAN}[c]${C_WHITE}활성연결상세"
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
        /)
            NET_FILTER=$(prompt_input "검색할 포트 번호 또는 프로세스명 입력 (빈 값이면 전체):" "$NET_FILTER")
            NET_CURSOR=0
            STATUS_MSG="포트 필터 적용: '${NET_FILTER:-전체}'"
            ;;
        w)
            with_normal_term bash -c "echo '=== [UFW 방화벽 상태 및 번호별 규칙] ==='; sudo ufw status numbered 2>/dev/null || ufw status numbered; echo ''; echo '=== [iptables Filter 테이블 요약] ==='; sudo iptables -L -n -v --line-numbers 2>/dev/null | head -n 35"
            ;;
        a)
            local rule
            rule=$(prompt_input "허용할 포트/프로토콜 입력 (예: 80/tcp, 443/tcp, 22):" "")
            if [[ -n "$rule" ]]; then
                if prompt_confirm "UFW 방화벽에서 '${rule}' 포트를 허용(allow)하시겠습니까?"; then
                    with_normal_term run_privileged ufw allow "$rule"
                    STATUS_MSG="UFW 허용 규칙('${rule}')을 적용했습니다."
                fi
            fi
            ;;
        d)
            local rule
            rule=$(prompt_input "차단할 포트/프로토콜 입력 (예: 8080/tcp) 또는 삭제할 규칙:" "")
            if [[ -n "$rule" ]]; then
                if prompt_confirm "UFW 방화벽에서 '${rule}' 포트를 차단(deny)하시겠습니까?"; then
                    with_normal_term run_privileged ufw deny "$rule"
                    STATUS_MSG="UFW 차단 규칙('${rule}')을 적용했습니다."
                fi
            fi
            ;;
        t)
            if prompt_confirm "UFW 방화벽 상태를 전환(enable / status 확인)하시겠습니까?"; then
                with_normal_term bash -c "sudo ufw status; echo ''; read -rp '명령 선택 (1: enable, 2: disable, Enter: 취소): ' ch; [[ \$ch == 1 ]] && sudo ufw enable; [[ \$ch == 2 ]] && sudo ufw disable"
            fi
            ;;
        c|ENTER)
            with_normal_term bash -c "echo '=== [프로세스 포함 전체 리스닝 포트 (sudo ss -tulnp)] ==='; sudo ss -tulnp; echo ''; echo '=== [현재 ESTABLISHED 외부 연결 목록] ==='; sudo ss -tanp state established | head -n 30"
            ;;
    esac
}
