#!/usr/bin/env bash
# modules/overview.sh - Tab 1: System Resource Monitoring Dashboard

PREV_CPU_TOTAL=0
PREV_CPU_IDLE=0
PREV_NET_RX=0
PREV_NET_TX=0
PREV_NET_TIME=0
LAST_CPU_PCT=0
LAST_RX_BPS=0
LAST_TX_BPS=0

sample_cpu_and_net() {
    # CPU delta from /proc/stat
    local cpu_line
    read -r _ u n s idle iow irq sirq steal _ < /proc/stat
    local total=$(( u + n + s + idle + iow + irq + sirq + steal ))
    local idle_all=$(( idle + iow ))

    if (( PREV_CPU_TOTAL > 0 && total > PREV_CPU_TOTAL )); then
        local d_total=$(( total - PREV_CPU_TOTAL ))
        local d_idle=$(( idle_all - PREV_CPU_IDLE ))
        LAST_CPU_PCT=$(( (100 * (d_total - d_idle)) / d_total ))
    fi
    PREV_CPU_TOTAL=$total
    PREV_CPU_IDLE=$idle_all

    # Network delta from /proc/net/dev (excluding lo)
    local now_ts
    now_ts=$(date +%s)
    local rx_sum=0 tx_sum=0
    while IFS=: read -r iface data; do
        iface="${iface// /}"
        [[ -z "$iface" || "$iface" == "lo" || "$iface" == "Inter-"* || "$iface" == "face"* ]] && continue
        read -r r_bytes _ _ _ _ _ _ _ t_bytes _ <<< "$data"
        rx_sum=$(( rx_sum + r_bytes ))
        tx_sum=$(( tx_sum + t_bytes ))
    done < /proc/net/dev

    if (( PREV_NET_TIME > 0 && now_ts > PREV_NET_TIME )); then
        local dt=$(( now_ts - PREV_NET_TIME ))
        LAST_RX_BPS=$(( (rx_sum - PREV_NET_RX) / dt ))
        LAST_TX_BPS=$(( (tx_sum - PREV_NET_TX) / dt ))
        (( LAST_RX_BPS < 0 )) && LAST_RX_BPS=0
        (( LAST_TX_BPS < 0 )) && LAST_TX_BPS=0
    fi
    PREV_NET_RX=$rx_sum
    PREV_NET_TX=$tx_sum
    PREV_NET_TIME=$now_ts
}

render_overview_tab() {
    sample_cpu_and_net

    # 1. System Summary
    local os_name="Linux"
    [[ -f /etc/os-release ]] && os_name=$(awk -F= '/^PRETTY_NAME=/{gsub(/"/,"",$2); print $2}' /etc/os-release)
    local kernel
    kernel=$(uname -sr)
    local uptime_str
    uptime_str=$(uptime -p 2>/dev/null | sed 's/^up //')
    local load_avg
    read -r l1 l5 l15 procs _ < /proc/loadavg
    local cpu_cores
    cpu_cores=$(nproc 2>/dev/null || echo 1)
    local cpu_model
    cpu_model=$(awk -F: '/model name/{gsub(/^[ \t]+/,"",$2); print $2; exit}' /proc/cpuinfo)

    draw_section_header "시스템 요약 (System Summary)" "가동시간: ${C_GREEN}${uptime_str}${C_RESET}"
    buf_line " ${C_BOLD}OS 배포판:${C_RESET} $(fit_str "$os_name" 34) ${C_BOLD}커널 버전:${C_RESET} ${kernel}"
    buf_line " ${C_BOLD}CPU 모델 :${C_RESET} $(fit_str "${cpu_model:-Generic CPU} (${cpu_cores} Cores)" 34) ${C_BOLD}Load Avg :${C_RESET} ${C_YELLOW}${l1}${C_RESET} (1m) / ${l5} (5m) / ${l15} (15m) │ 실행 프로세스: ${procs}"

    # 2. CPU / Memory / Swap Gauges
    local mem_total=1 mem_avail=0 swap_total=0 swap_free=0 mem_cached=0
    while IFS=": " read -r k v _; do
        case "$k" in
            MemTotal) mem_total=$v ;;
            MemAvailable) mem_avail=$v ;;
            Cached) mem_cached=$v ;;
            SwapTotal) swap_total=$v ;;
            SwapFree) swap_free=$v ;;
        esac
    done < /proc/meminfo

    local mem_used=$(( mem_total - mem_avail ))
    local mem_pct=$(( (mem_used * 100) / (mem_total > 0 ? mem_total : 1) ))
    local swap_used=$(( swap_total - swap_free ))
    local swap_pct=0
    (( swap_total > 0 )) && swap_pct=$(( (swap_used * 100) / swap_total ))

    draw_section_header "실시간 리소스 게이지 (CPU / Memory / Network)"
    buf_line " ${C_BOLD}CPU 사용률 :${C_RESET} $(render_bar "$LAST_CPU_PCT" 30)  │ ${C_BOLD}네트워크 RX:${C_RESET} ${C_GREEN}↓ $(format_bps "$LAST_RX_BPS")${C_RESET}"
    buf_line " ${C_BOLD}RAM 메모리 :${C_RESET} $(render_bar "$mem_pct" 30)  $(format_kb "$mem_used") / $(format_kb "$mem_total") (캐시: $(format_kb "$mem_cached"))"
    buf_line " ${C_BOLD}SWAP 영역  :${C_RESET} $(render_bar "$swap_pct" 30)  $(format_kb "$swap_used") / $(format_kb "$swap_total") │ ${C_BOLD}네트워크 TX:${C_RESET} ${C_CYAN}↑ $(format_bps "$LAST_TX_BPS")${C_RESET}"

    # 3. Disk Usage
    draw_section_header "디스크 파티션 상태 (Disk Usage)"
    buf_line " ${C_GRAY}$(printf "%-22s %-8s %-8s %-8s %-26s %s" "마운트 경로" "크기" "사용됨" "여유" "사용률" "파일시스템")${C_RESET}"
    while read -r fs size used avail pct mount; do
        local p_num="${pct%%%}"
        [[ ! "$p_num" =~ ^[0-9]+$ ]] && continue
        local bar
        bar=$(render_bar "$p_num" 16)
        buf_line " $(printf "%-22s %-8s %-8s %-8s " "$(fit_str "$mount" 22)" "$size" "$used" "$avail")${bar}  ${C_GRAY}$(fit_str "$fs" 22)${C_RESET}"
    done < <(df -hP -x tmpfs -x devtmpfs -x squashfs -x overlay 2>/dev/null | awk 'NR>1 {print $1, $2, $3, $4, $5, $6}' | head -n 4)

    # 4. Network Interfaces Summary
    draw_section_header "네트워크 인터페이스 (Network Interfaces)"
    while read -r iface state addr; do
        [[ -z "$iface" ]] && continue
        local st_badge="${C_GREEN}UP${C_RESET}"
        [[ "$state" != "UP" && "$state" != "UNKNOWN" ]] && st_badge="${C_RED}${state}${C_RESET}"
        buf_line " • ${C_BOLD}$(fit_str "$iface" 12)${C_RESET} 상태: ${st_badge}   IP 주소: ${C_CYAN}${addr:-할당되지 않음}${C_RESET}"
    done < <(ip -br -4 addr show scope global 2>/dev/null | head -n 3)

    # 5. Top Processes (CPU Top 5)
    draw_section_header "상위 리소스 점유 프로세스 (Top 5 Processes by CPU)"
    buf_line " ${C_GRAY}$(printf "%-8s %-10s %-8s %-8s %-10s %s" "PID" "USER" "CPU%" "MEM%" "상태" "명령어(COMMAND)")${C_RESET}"
    while read -r pid user cpu mem stat comm; do
        [[ -z "$pid" ]] && continue
        buf_line " $(printf "%-8s %-10s ${C_YELLOW}%-8s${C_RESET} ${C_CYAN}%-8s${C_RESET} %-10s %s" "$pid" "$(fit_str "$user" 10)" "${cpu}%" "${mem}%" "$stat" "$(fit_str "$comm" $((TERM_COLS - 50)))")"
    done < <(ps -eo pid,user,%cpu,%mem,stat,args --sort=-%cpu --no-headers 2>/dev/null | head -n 5)

    draw_bottom_bar "${C_CYAN}[자동갱신 2초]${C_WHITE} │ ${C_CYAN}[2]${C_WHITE}서비스/프로세스 ${C_CYAN}[3]${C_WHITE}로그 ${C_CYAN}[4]${C_WHITE}방화벽 ${C_CYAN}[5]${C_WHITE}도커 ${C_CYAN}[6]${C_WHITE}패키지업데이트 ${C_CYAN}[7]${C_WHITE}보안점검"
    buf_flush
}

handle_overview_key() {
    local key="$1"
    case "$key" in
        r|R) STATUS_MSG="리소스 데이터를 새로고침했습니다." ;;
    esac
}
