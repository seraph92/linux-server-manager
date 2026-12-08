#!/usr/bin/env bash
# modules/overview.sh - Tab 1: System Resource & GPU Monitoring Dashboard

PREV_CPU_TOTAL=0
PREV_CPU_IDLE=0
PREV_NET_RX=0
PREV_NET_TX=0
PREV_NET_TIME=0
PREV_DISK_R=0
PREV_DISK_W=0
LAST_CPU_PCT=0
LAST_RX_BPS=0
LAST_TX_BPS=0
LAST_DISK_R_BPS=0
LAST_DISK_W_BPS=0

# Intel GPU RC6 residency delta tracking for live iGPU utilization
PREV_IGPU_RC6_MS=0
PREV_IGPU_TIME_MS=0
LAST_IGPU_PCT=0

format_temp_badge() {
    local t="${1:-0}"
    if [[ ! "$t" =~ ^[0-9]+$ ]]; then
        printf "${C_GRAY}N/A${C_RESET}"
        return
    fi
    if (( t >= 80 )); then
        printf "${C_RED}%d°C${C_RESET}" "$t"
    elif (( t >= 65 )); then
        printf "${C_YELLOW}%d°C${C_RESET}" "$t"
    else
        printf "${C_GREEN}%d°C${C_RESET}" "$t"
    fi
}

get_cpu_package_temp() {
    local h name t_raw
    for h in /sys/class/hwmon/hwmon*; do
        [[ -r "$h/name" ]] || continue
        read -r name < "$h/name"
        if [[ "$name" == "coretemp" || "$name" == "k10temp" || "$name" == "zenpower" || "$name" == "cpu_thermal" ]]; then
            if [[ -r "$h/temp1_input" ]]; then
                read -r t_raw < "$h/temp1_input"
                echo $(( t_raw / 1000 ))
                return
            fi
        fi
    done
    # Fallback to first available hwmon temp1_input
    for h in /sys/class/hwmon/hwmon*/temp1_input; do
        if [[ -r "$h" ]]; then
            read -r t_raw < "$h"
            echo $(( t_raw / 1000 ))
            return
        fi
    done
    echo ""
}

sample_cpu_and_net() {
    local now_ts
    now_ts=$(date +%s)

    if is_macos; then
        # macOS CPU usage via top
        local cpu_u
        cpu_u=$(top -l 1 -n 0 2>/dev/null | awk '/CPU usage:/ {gsub(/%/,""); printf "%d", $3 + $5}')
        [[ "$cpu_u" =~ ^[0-9]+$ ]] && LAST_CPU_PCT=$cpu_u

        # macOS Network RX/TX delta via netstat -ib
        local rx_sum=0 tx_sum=0
        while read -r r_b t_b; do
            [[ "$r_b" =~ ^[0-9]+$ && "$t_b" =~ ^[0-9]+$ ]] || continue
            rx_sum=$(( rx_sum + r_b ))
            tx_sum=$(( tx_sum + t_b ))
        done < <(netstat -ibn 2>/dev/null | awk '$1 ~ /^en[0-9]+$/ && $4 ~ /Link#/ {print $7, $10}')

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
        return
    fi

    # Linux CPU delta from /proc/stat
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

    # Disk I/O delta from /proc/diskstats (512 bytes per sector)
    local d_read_sec=0 d_write_sec=0
    while read -r r_sec w_sec; do
        d_read_sec=$(( d_read_sec + r_sec ))
        d_write_sec=$(( d_write_sec + w_sec ))
    done < <(awk '$3 ~ /^(sd[a-z]+|nvme[0-9]+n[0-9]+|vd[a-z]+|xvd[a-z]+|mmcblk[0-9]+)$/ {print $6, $10}' /proc/diskstats 2>/dev/null)

    if (( PREV_NET_TIME > 0 && now_ts > PREV_NET_TIME )); then
        local dt=$(( now_ts - PREV_NET_TIME ))
        LAST_DISK_R_BPS=$(( ((d_read_sec - PREV_DISK_R) * 512) / dt ))
        LAST_DISK_W_BPS=$(( ((d_write_sec - PREV_DISK_W) * 512) / dt ))
        (( LAST_DISK_R_BPS < 0 )) && LAST_DISK_R_BPS=0
        (( LAST_DISK_W_BPS < 0 )) && LAST_DISK_W_BPS=0
    fi
    PREV_DISK_R=$d_read_sec
    PREV_DISK_W=$d_write_sec
    PREV_NET_TIME=$now_ts

    # Sample Intel GPU RC6 residency if present
    local rc6_file=""
    for f in /sys/class/drm/card[0-9]/gt/gt0/rc6_residency_ms /sys/class/drm/card[0-9]/power/rc6_residency_ms; do
        if [[ -r "$f" ]]; then
            rc6_file="$f"
            break
        fi
    done
    if [[ -n "$rc6_file" ]]; then
        local rc6_now now_ms
        read -r rc6_now < "$rc6_file"
        now_ms=$(get_now_ms)
        if (( PREV_IGPU_TIME_MS > 0 && now_ms > PREV_IGPU_TIME_MS && rc6_now >= PREV_IGPU_RC6_MS )); then
            local dt_ms=$(( now_ms - PREV_IGPU_TIME_MS ))
            local d_rc6=$(( rc6_now - PREV_IGPU_RC6_MS ))
            local busy_pct=$(( 100 - ((d_rc6 * 100) / dt_ms) ))
            (( busy_pct < 0 )) && busy_pct=0
            (( busy_pct > 100 )) && busy_pct=100
            LAST_IGPU_PCT=$busy_pct
        fi
        PREV_IGPU_RC6_MS=$rc6_now
        PREV_IGPU_TIME_MS=$now_ms
    fi
}

# Render GPU section if any GPU (NVIDIA / AMD / Intel) is detected.
# Sets GPU_LINES_USED for dynamic layout sizing.
GPU_LINES_USED=0
render_gpu_section() {
    GPU_LINES_USED=0
    local cpu_pkg_temp="$1"

    local gpu_lines_start=0
    if is_macos; then
        local sp_gpu
        sp_gpu=$(system_profiler SPDisplaysDataType 2>/dev/null | awk -F': ' '
            /Chipset Model:/ { if (m != "") printf "%s|%s|%s|%s\n", m, c, v, mt; m=$2; c="-"; v="Unified"; mt="-" }
            /Total Number of Cores:/ { c=$2 }
            /VRAM/ { v=$2 }
            /Metal Support:/ { mt=$2 }
            END { if (m != "") printf "%s|%s|%s|%s\n", m, c, v, mt }
        ')
        if [[ -n "$sp_gpu" ]]; then
            draw_section_header "그래픽 카드 상태 (GPU Status - macOS)" "[v키: GPU 상세정보]"
            ((GPU_LINES_USED++))
            while IFS='|' read -r g_model g_cores g_vram g_metal; do
                buf_line " ${C_BOLD}GPU 모델   :${C_RESET} ${C_CYAN}$(fit_str "$g_model" 34)${C_RESET} │ ${C_BOLD}코어:${C_RESET} ${g_cores} │ ${C_BOLD}메모리:${C_RESET} ${C_GREEN}${g_vram}${C_RESET} │ ${C_BOLD}Metal:${C_RESET} ${g_metal}"
                ((GPU_LINES_USED++))
            done <<< "$sp_gpu"
        fi
        return
    fi

    # 1. Check NVIDIA GPU via nvidia-smi first
    if command -v nvidia-smi >/dev/null 2>&1; then
        local nv_out
        nv_out=$(nvidia-smi --query-gpu=index,name,utilization.gpu,memory.used,memory.total,temperature.gpu,power.draw,clocks.current.graphics --format=csv,noheader,nounits 2>/dev/null || true)
        if [[ -n "$nv_out" ]]; then
            draw_section_header "그래픽 카드 상태 (GPU Status - NVIDIA)" "[v키: GPU 상세정보]"
            ((GPU_LINES_USED++))
            while IFS=',' read -r idx name util mem_u mem_t temp pwr clk; do
                idx="${idx// /}"
                name="${name# }"
                util="${util// /}"
                mem_u="${mem_u// /}"
                mem_t="${mem_t// /}"
                temp="${temp// /}"
                pwr="${pwr// /}"
                clk="${clk// /}"
                [[ ! "$util" =~ ^[0-9]+$ ]] && util=0
                local mem_pct=0
                if [[ "$mem_u" =~ ^[0-9]+$ && "$mem_t" =~ ^[0-9]+$ ]] && (( mem_t > 0 )); then
                    mem_pct=$(( (mem_u * 100) / mem_t ))
                fi
                buf_line " ${C_BOLD}GPU #${idx} 모델:${C_RESET} ${C_CYAN}$(fit_str "$name" 36)${C_RESET} │ ${C_BOLD}온도:${C_RESET} $(format_temp_badge "$temp") │ ${C_BOLD}전력:${C_RESET} ${pwr}W │ ${C_BOLD}클럭:${C_RESET} ${clk}MHz"
                buf_line " ${C_BOLD}GPU 사용률 :${C_RESET} $(render_bar "$util" 20) │ ${C_BOLD}VRAM 메모리:${C_RESET} $(render_bar "$mem_pct" 18) ${mem_u}MB / ${mem_t}MB"
                (( GPU_LINES_USED += 2 ))
            done <<< "$nv_out"
            return
        fi
    fi

    # 2. Check Linux DRM sysfs GPUs (/sys/class/drm/card0, card1, ...)
    local card_path card_name found_drm=false
    for card_path in /sys/class/drm/card[0-9]*; do
        card_name=$(basename "$card_path")
        [[ "$card_name" =~ ^card[0-9]+$ ]] || continue
        [[ -d "$card_path/device" ]] || continue

        local pci_slot pci_short driver model
        pci_slot=$(basename "$(readlink -f "$card_path/device" 2>/dev/null)")
        pci_short="${pci_slot#0000:}"
        driver=$(basename "$(readlink -f "$card_path/device/driver" 2>/dev/null)" 2>/dev/null)
        model=$(lspci -s "$pci_short" 2>/dev/null | cut -d: -f3- | sed -E 's/^[ \t]+//; s/Corporation //; s/Integrated Graphics Controller/Integrated GPU/')
        [[ -z "$model" ]] && model="DRM Graphics Device (${pci_short})"

        local driver_up
        driver_up=$(to_upper "$driver")
        if [[ "$found_drm" == false ]]; then
            draw_section_header "그래픽 카드 상태 (GPU Status - ${driver_up})" "[v키: GPU/센서 상세]"
            ((GPU_LINES_USED++))
            found_drm=true
        fi

        # GPU Temperature (check card hwmon first, fallback to CPU package temp for iGPU)
        local gpu_temp="" temp_note=""
        local hw_temp_file
        for hw_temp_file in "$card_path"/device/hwmon/hwmon*/temp1_input; do
            if [[ -r "$hw_temp_file" ]]; then
                read -r gpu_temp < "$hw_temp_file"
                gpu_temp=$(( gpu_temp / 1000 ))
                break
            fi
        done
        if [[ -z "$gpu_temp" && -n "$cpu_pkg_temp" ]]; then
            gpu_temp="$cpu_pkg_temp"
            temp_note=" (패키지)"
        fi

        # GPU Utilization & Clock frequency
        local gpu_pct=0 clk_info=""
        if [[ -r "$card_path/device/gpu_busy_percent" ]]; then
            read -r gpu_pct < "$card_path/device/gpu_busy_percent"
        elif [[ "$driver" == "i915" || "$driver" == "xe" ]]; then
            gpu_pct=$LAST_IGPU_PCT
            local cur_f="" max_f="" act_f=""
            [[ -r "$card_path/gt_cur_freq_mhz" ]] && read -r cur_f < "$card_path/gt_cur_freq_mhz"
            [[ -r "$card_path/gt_act_freq_mhz" ]] && read -r act_f < "$card_path/gt_act_freq_mhz"
            [[ -r "$card_path/gt_max_freq_mhz" ]] && read -r max_f < "$card_path/gt_max_freq_mhz"
            if [[ -n "$cur_f" && -n "$max_f" ]]; then
                clk_info=" │ ${C_BOLD}클럭:${C_RESET} ${act_f:-$cur_f}/${max_f} MHz"
                # If RC6 wasn't active but actual freq > 0, estimate load from frequency
                if (( gpu_pct == 0 && ${act_f:-0} > 0 && max_f > 0 )); then
                    gpu_pct=$(( (act_f * 100) / max_f ))
                fi
            fi
        fi

        # GPU Memory (Dedicated VRAM vs Shared Aperture)
        local mem_str=""
        if [[ -r "$card_path/device/mem_info_vram_total" && -r "$card_path/device/mem_info_vram_used" ]]; then
            local vram_t=0 vram_u=0 vram_pct=0
            read -r vram_t < "$card_path/device/mem_info_vram_total"
            read -r vram_u < "$card_path/device/mem_info_vram_used"
            local vram_t_kb=$(( vram_t / 1024 ))
            local vram_u_kb=$(( vram_u / 1024 ))
            (( vram_t_kb > 0 )) && vram_pct=$(( (vram_u_kb * 100) / vram_t_kb ))
            mem_str="$(render_bar "$vram_pct" 16) $(format_kb "$vram_u_kb") / $(format_kb "$vram_t_kb")"
        else
            local aperture_mb=256
            if [[ -e "$card_path/device/resource2" ]]; then
                local ap_bytes
                ap_bytes=$(stat -c "%s" "$card_path/device/resource2" 2>/dev/null || echo 268435456)
                (( ap_bytes > 0 )) && aperture_mb=$(( ap_bytes / 1048576 ))
            fi
            mem_str="${C_CYAN}시스템 RAM 공유 (Aperture: ${aperture_mb} MB)${C_RESET}"
        fi

        buf_line " ${C_BOLD}GPU 모델   :${C_RESET} ${C_CYAN}$(fit_str "$model" 44)${C_RESET} │ ${C_BOLD}GPU 온도:${C_RESET} $(format_temp_badge "$gpu_temp")${temp_note}${clk_info}"
        buf_line " ${C_BOLD}GPU 사용률 :${C_RESET} $(render_bar "$gpu_pct" 24)  │ ${C_BOLD}GPU 메모리:${C_RESET} ${mem_str}"
        (( GPU_LINES_USED += 2 ))
    done
}

render_overview_tab() {
    sample_cpu_and_net

    # 1. System Summary
    local os_name="Linux" kernel="" uptime_str="" l1="" l5="" l15="" cpu_cores=1 cpu_model="" cpu_temp="" virt_badge="${C_GRAY}미지원${C_RESET}"

    if is_macos; then
        os_name="$(sw_vers -productName 2>/dev/null || echo macOS) $(sw_vers -productVersion 2>/dev/null)"
        kernel=$(uname -sr)
        uptime_str=$(uptime 2>/dev/null | sed -E 's/.*up ([^,]+(, [^,]+)?),.*/\1/')
        read -r _ l1 l5 l15 _ < <(sysctl -n vm.loadavg 2>/dev/null)
        cpu_cores=$(sysctl -n hw.ncpu 2>/dev/null || echo 1)
        cpu_model=$(sysctl -n machdep.cpu.brand_string 2>/dev/null || sysctl -n hw.model 2>/dev/null)
        local hv_sup
        hv_sup=$(sysctl -n kern.hv_support 2>/dev/null || echo 0)
        [[ "$hv_sup" == "1" ]] && virt_badge="${C_GREEN}Hypervisor.fw${C_RESET}"
    else
        [[ -f /etc/os-release ]] && os_name=$(awk -F= '/^PRETTY_NAME=/{gsub(/"/,"",$2); print $2}' /etc/os-release)
        kernel=$(uname -sr)
        uptime_str=$(uptime -p 2>/dev/null | sed 's/^up //')
        read -r l1 l5 l15 procs _ < /proc/loadavg
        cpu_cores=$(nproc 2>/dev/null || echo 1)
        cpu_model=$(awk -F: '/model name/{gsub(/^[ \t]+/,"",$2); print $2; exit}' /proc/cpuinfo)
        cpu_temp=$(get_cpu_package_temp)
        local cpu_flags_line
        cpu_flags_line=$(awk -F: '/^flags/{print $2; exit}' /proc/cpuinfo 2>/dev/null)
        if [[ " $cpu_flags_line " == *" vmx "* ]]; then
            if [[ -e /dev/kvm ]]; then
                virt_badge="${C_GREEN}VT-x(KVM)${C_RESET}"
            else
                virt_badge="${C_YELLOW}VT-x(No KVM)${C_RESET}"
            fi
        elif [[ " $cpu_flags_line " == *" svm "* ]]; then
            if [[ -e /dev/kvm ]]; then
                virt_badge="${C_GREEN}AMD-V(KVM)${C_RESET}"
            else
                virt_badge="${C_YELLOW}AMD-V(No KVM)${C_RESET}"
            fi
        fi
    fi

    draw_section_header "시스템 요약 (System Summary)" "가동시간: ${C_GREEN}${uptime_str}${C_RESET}"
    buf_line " ${C_BOLD}OS 배포판:${C_RESET} $(fit_str "$os_name" 34) ${C_BOLD}커널 버전:${C_RESET} ${kernel} │ ${C_BOLD}가상화:${C_RESET} ${virt_badge}"
    buf_line " ${C_BOLD}CPU 모델 :${C_RESET} $(fit_str "${cpu_model:-Generic CPU} (${cpu_cores}C)" 34) ${C_BOLD}Load Avg :${C_RESET} ${C_YELLOW}${l1}${C_RESET}/${l5}/${l15} │ 온도: $(format_temp_badge "$cpu_temp")"

    # 2. CPU / Memory / Swap Gauges
    local mem_total=1 mem_used=0 mem_cached=0 swap_total=0 swap_used=0
    if is_macos; then
        local mem_bytes
        mem_bytes=$(sysctl -n hw.memsize 2>/dev/null || echo 0)
        mem_total=$(( mem_bytes / 1024 ))
        local psize
        psize=$(pagesize 2>/dev/null || echo 4096)
        eval "$(vm_stat 2>/dev/null | awk -v ps="$psize" '
            /Pages active:/ { gsub(/\./,"",$3); act=$3 }
            /Pages wired down:/ { gsub(/\./,"",$4); wired=$4 }
            /Pages occupied by compressor:/ { gsub(/\./,"",$5); comp=$5 }
            /File-backed pages:/ { gsub(/\./,"",$3); fcache=$3 }
            END {
                used_kb = int(((act + wired + comp) * ps) / 1024);
                cache_kb = int((fcache * ps) / 1024);
                printf "mem_used=%d mem_cached=%d", used_kb, cache_kb;
            }
        ')"
        eval "$(sysctl -n vm.swapusage 2>/dev/null | awk '{
            gsub(/M/,"");
            printf "swap_total=%d swap_used=%d", int($3*1024), int($6*1024);
        }')"
    else
        local mem_avail=0 swap_free=0
        while IFS=": " read -r k v _; do
            case "$k" in
                MemTotal) mem_total=$v ;;
                MemAvailable) mem_avail=$v ;;
                Cached) mem_cached=$v ;;
                SwapTotal) swap_total=$v ;;
                SwapFree) swap_free=$v ;;
            esac
        done < /proc/meminfo
        mem_used=$(( mem_total - mem_avail ))
        swap_used=$(( swap_total - swap_free ))
    fi

    local mem_pct=$(( (mem_used * 100) / (mem_total > 0 ? mem_total : 1) ))
    local swap_pct=0
    (( swap_total > 0 )) && swap_pct=$(( (swap_used * 100) / swap_total ))

    draw_section_header "실시간 리소스 게이지 (CPU / Memory / Disk I/O / Network)"
    buf_line " ${C_BOLD}CPU 사용률 :${C_RESET} $(render_bar "$LAST_CPU_PCT" 24)  │ ${C_BOLD}네트워크 :${C_RESET} ${C_GREEN}RX ↓ $(format_bps "$LAST_RX_BPS")${C_RESET} / ${C_CYAN}TX ↑ $(format_bps "$LAST_TX_BPS")${C_RESET}"
    buf_line " ${C_BOLD}RAM 메모리 :${C_RESET} $(render_bar "$mem_pct" 24)  $(format_kb "$mem_used") / $(format_kb "$mem_total") (캐시: $(format_kb "$mem_cached"))"
    buf_line " ${C_BOLD}SWAP 영역  :${C_RESET} $(render_bar "$swap_pct" 24)  $(format_kb "$swap_used") / $(format_kb "$swap_total") │ ${C_BOLD}디스크I/O:${C_RESET} ${C_GREEN}R $(format_bps "$LAST_DISK_R_BPS")${C_RESET} / ${C_YELLOW}W $(format_bps "$LAST_DISK_W_BPS")${C_RESET}"

    # 3. GPU Status (Auto-detected: NVIDIA / AMD / Intel)
    render_gpu_section "$cpu_temp"

    # 4. Disk Usage
    draw_section_header "디스크 파티션 상태 (Disk Usage)"
    buf_line " ${C_GRAY}$(printf "%-22s %-8s %-8s %-8s %-24s %s" "마운트 경로" "크기" "사용됨" "여유" "사용률" "파일시스템")${C_RESET}"
    local disk_rows=0
    local disk_cmd="df -hP -x tmpfs -x devtmpfs -x squashfs -x overlay -x efivarfs 2>/dev/null"
    is_macos && disk_cmd="df -h -l 2>/dev/null | grep -vE 'devfs|map '"
    while read -r fs size used avail pct mount; do
        local p_num="${pct%%%}"
        [[ ! "$p_num" =~ ^[0-9]+$ ]] && continue
        local bar
        bar=$(render_bar "$p_num" 14)
        buf_line " $(printf "%-22s %-8s %-8s %-8s " "$(fit_str "$mount" 22)" "$size" "$used" "$avail")${bar}  ${C_GRAY}$(fit_str "$fs" 20)${C_RESET}"
        ((disk_rows++))
    done < <(eval "$disk_cmd" | awk 'NR>1 {print $1, $2, $3, $4, $5, $NF}' | head -n 3)

    # 5. Network Interfaces Summary
    draw_section_header "네트워크 인터페이스 (Network Interfaces)"
    local net_rows=0
    if is_macos; then
        local iface ip_val
        for iface in en0 en1 en2 bridge0; do
            ip_val=$(ipconfig getifaddr "$iface" 2>/dev/null || true)
            if [[ -n "$ip_val" ]]; then
                buf_line " • ${C_BOLD}$(fit_str "$iface" 12)${C_RESET} 상태: ${C_GREEN}UP${C_RESET}   IP 주소: ${C_CYAN}${ip_val}${C_RESET}"
                ((net_rows++))
            fi
        done
    else
        while read -r iface state addr; do
            [[ -z "$iface" ]] && continue
            local st_badge="${C_GREEN}UP${C_RESET}"
            [[ "$state" != "UP" && "$state" != "UNKNOWN" ]] && st_badge="${C_RED}${state}${C_RESET}"
            buf_line " • ${C_BOLD}$(fit_str "$iface" 12)${C_RESET} 상태: ${st_badge}   IP 주소: ${C_CYAN}${addr:-할당되지 않음}${C_RESET}"
            ((net_rows++))
        done < <(ip -br -4 addr show scope global 2>/dev/null | head -n 2)
    fi

    # 6. Top Processes (dynamically fit remaining terminal height)
    local used_lines=$(( 3 + 3 + 4 + GPU_LINES_USED + 2 + disk_rows + 1 + net_rows + 4 ))
    local proc_limit=$(( TERM_LINES - used_lines ))
    (( proc_limit < 2 )) && proc_limit=2
    (( proc_limit > 5 )) && proc_limit=5

    draw_section_header "상위 리소스 점유 프로세스 (Top ${proc_limit} Processes by CPU)"
    buf_line " ${C_GRAY}$(printf "%-8s %-10s %-8s %-8s %-10s %s" "PID" "USER" "CPU%" "MEM%" "상태" "명령어(COMMAND)")${C_RESET}"
    local comm_w=$(( TERM_COLS - 50 ))
    (( comm_w < 15 )) && comm_w=15
    local ps_cmd="ps -eo pid,user,%cpu,%mem,stat,args --sort=-%cpu --no-headers 2>/dev/null"
    is_macos && ps_cmd="ps -Arcwwwxo pid,user,%cpu,%mem,state,comm 2>/dev/null | tail -n +2"
    while read -r pid user cpu mem stat comm; do
        [[ -z "$pid" ]] && continue
        buf_line " $(printf "%-8s %-10s ${C_YELLOW}%-8s${C_RESET} ${C_CYAN}%-8s${C_RESET} %-10s %s" "$pid" "$(fit_str "$user" 10)" "${cpu}%" "${mem}%" "$stat" "$(fit_str "$comm" "$comm_w")")"
    done < <(eval "$ps_cmd" | head -n "$proc_limit")

    draw_bottom_bar "${C_CYAN}[자동갱신 2초]${C_WHITE} ${C_CYAN}[c]${C_WHITE}CPU/가상화 ${C_CYAN}[v]${C_WHITE}GPU/온도 │ ${C_CYAN}[2]${C_WHITE}서비스 ${C_CYAN}[3]${C_WHITE}로그 ${C_CYAN}[4]${C_WHITE}방화벽 ${C_CYAN}[5]${C_WHITE}도커 ${C_CYAN}[6]${C_WHITE}패키지 ${C_CYAN}[7]${C_WHITE}보안"
    buf_flush
}

render_cpu_detail_report() {
    if is_macos; then
        echo -e "\033[1;36m━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━\033[0m"
        echo -e "\033[1;36m 🖥  macOS CPU 아키텍처, 가상화(Hypervisor) 및 하드웨어 특성 리포트\033[0m"
        echo -e "\033[1;36m━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━\033[0m"
        echo -e "\n\033[1;33m[1. CPU 모델, 코어 및 캐시 정보 (sysctl)]\033[0m"
        sysctl hw.model machdep.cpu.brand_string hw.ncpu hw.physicalcpu hw.logicalcpu hw.l1icachesize hw.l1dcachesize hw.l2cachesize hw.l3cachesize 2>/dev/null | sed 's/^/  /'
        echo -e "\n\033[1;33m[2. 하드웨어 가상화 (Hypervisor.framework / VT-x)]\033[0m"
        echo "  kern.hv_support : $(sysctl -n kern.hv_support 2>/dev/null || echo 0) (1=가상화 지원)"
        sysctl -a 2>/dev/null | grep -E '^(machdep\.cpu\.features|machdep\.cpu\.leaf7_features|hw\.optional\.arm)' | sed 's/^/  /'
        return
    fi

    local flags_str
    flags_str=" $(awk -F: '/^flags/{print $2; exit}' /proc/cpuinfo 2>/dev/null) "
    has_flag() { [[ "$flags_str" == *" $1 "* ]]; }
    badge_yn() {
        if has_flag "$1"; then
            printf "\033[1;32m✔ 지원 (%s)\033[0m" "$1"
        else
            printf "\033[0;90m✖ 미지원 (%s)\033[0m" "$1"
        fi
    }

    echo -e "\033[1;36m━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━\033[0m"
    echo -e "\033[1;36m 🖥  CPU 아키텍처, 가상화(VT-x/AMD-V/KVM) 및 명령어 특성 상세 리포트\033[0m"
    echo -e "\033[1;36m━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━\033[0m"

    echo -e "\n\033[1;33m[1. 기본 아키텍처, 토폴로지 및 캐시]\033[0m"
    LC_ALL=C lscpu 2>/dev/null | grep -E '^(Architecture|CPU op-mode|Address sizes|Vendor ID|Model name|CPU\(s\)|Thread\(s\) per core|Core\(s\) per socket|Socket\(s\)|NUMA node\(s\)|CPU max MHz|CPU min MHz|Virtualization|L1d|L1i|L2|L3)' | sed 's/^/  /'

    local gov_file="/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor"
    if [[ -r "$gov_file" ]]; then
        printf "  %-30s %s\n" "Scaling Governor:" "$(cat "$gov_file" 2>/dev/null)"
    fi
    printf "  %-30s " "Core Frequencies (MHz):"
    awk '/^cpu MHz/{printf "%.0f ", $4}' /proc/cpuinfo 2>/dev/null
    echo ""

    echo -e "\n\033[1;33m[2. 하드웨어 가상화 및 하이퍼바이저 (Virtualization & KVM)]\033[0m"
    local virt_env="베어메탈 (Physical Host)"
    if has_flag "hypervisor"; then
        virt_env="가상머신 내부 (Guest VM: $(systemd-detect-virt 2>/dev/null || echo hypervisor))"
    fi
    printf "  • %-28s : %s\n" "실행 환경" "$virt_env"
    printf "  • %-28s : %b\n" "Intel VT-x (vmx)" "$(badge_yn vmx)"
    printf "  • %-28s : %b\n" "AMD-V (svm)" "$(badge_yn svm)"
    printf "  • %-28s : %b\n" "SLAT 2단계 페이징 (EPT)" "$(badge_yn ept)"
    printf "  • %-28s : %b\n" "가상 프로세서 ID (VPID)" "$(badge_yn vpid)"
    printf "  • %-28s : %b\n" "가상 인터럽트 (VNMI)" "$(badge_yn vnmi)"

    if [[ -e /dev/kvm ]]; then
        echo -e "  • KVM 장치 (/dev/kvm)        : \033[1;32m✔ 활성화됨 ($(ls -l /dev/kvm | awk '{print $1, $3":"$4}'))\033[0m"
    else
        echo -e "  • KVM 장치 (/dev/kvm)        : \033[1;31m✖ 비활성 (BIOS 가상화 설정 또는 kvm 모듈 확인 필요)\033[0m"
    fi

    local kvm_mods
    kvm_mods=$(awk '/^kvm/{print $1}' /proc/modules 2>/dev/null | tr '\n' ' ')
    printf "  • %-28s : %s\n" "커널 KVM 모듈" "${kvm_mods:-로드되지 않음}"

    local nested_val="-"
    if [[ -r /sys/module/kvm_intel/parameters/nested ]]; then
        nested_val=$(cat /sys/module/kvm_intel/parameters/nested 2>/dev/null)
    elif [[ -r /sys/module/kvm_amd/parameters/nested ]]; then
        nested_val=$(cat /sys/module/kvm_amd/parameters/nested 2>/dev/null)
    fi
    printf "  • %-28s : %s\n" "중첩 가상화 (Nested)" "$nested_val"

    local iommu_devs
    iommu_devs=$(ls /sys/class/iommu 2>/dev/null | tr '\n' ' ')
    if [[ -n "$iommu_devs" ]]; then
        echo -e "  • IOMMU (VT-d / AMD-Vi)      : \033[1;32m✔ 활성화됨 (${iommu_devs})\033[0m"
    else
        echo -e "  • IOMMU (VT-d / AMD-Vi)      : \033[0;90m○ 비활성 (PCI Passthrough 사용 시 커널 옵션 intel_iommu=on 필요)\033[0m"
    fi

    echo -e "\n\033[1;33m[3. 연산 가속, 암호화 및 하드웨어 보안 특성 (CPU Flags)]\033[0m"
    printf "  • %-28s : %b  │  %b\n" "암호화/난수 가속" "$(badge_yn aes)" "$(badge_yn rdrand)"
    printf "  • %-28s : %b  │  %b\n" "벡터/SIMD 연산" "$(badge_yn avx)" "$(badge_yn avx2)"
    printf "  • %-28s : %b  │  %b\n" "고급 벡터/행렬" "$(badge_yn fma)" "$(badge_yn avx512f)"
    printf "  • %-28s : %b  │  %b\n" "하드웨어 보안" "$(badge_yn nx)" "$(badge_yn smep)"
    printf "  • %-28s : %b  │  %b\n" "커널 페이지 격리" "$(badge_yn pti)" "$(badge_yn smap)"

    echo -e "\n\033[1;33m[4. CPU 보안 취약점 커널 완화(Mitigation) 현황]\033[0m"
    local vf
    for vf in /sys/devices/system/cpu/vulnerabilities/*; do
        [[ -r "$vf" ]] || continue
        local vname vstate
        vname=$(basename "$vf")
        vstate=$(cat "$vf" 2>/dev/null)
        if [[ "$vstate" == "Not affected" ]]; then
            printf "  • %-26s : \033[1;32m%s\033[0m\n" "$vname" "$vstate"
        elif [[ "$vstate" == *"Vulnerable"* || "$vstate" == *"No mitigations"* ]]; then
            printf "  • %-26s : \033[1;31m%s\033[0m\n" "$vname" "$vstate"
        else
            printf "  • %-26s : \033[1;36m%s\033[0m\n" "$vname" "$vstate"
        fi
    done
}

handle_overview_key() {
    local key="$1"
    case "$key" in
        r|R)
            STATUS_MSG="리소스 및 GPU 데이터를 새로고침했습니다."
            ;;
        c|C)
            with_normal_term render_cpu_detail_report
            ;;
        v|V)
            if is_macos; then
                with_normal_term system_profiler SPDisplaysDataType
            else
                with_normal_term bash -c "
                echo '=== [1. PCI 그래픽 장치 상세 정보 (lspci)] ==='
                lspci | grep -iE 'vga|3d|display'
                echo ''
                if command -v nvidia-smi >/dev/null 2>&1; then
                    echo '=== [2. NVIDIA GPU 상태 (nvidia-smi)] ==='
                    nvidia-smi
                else
                    echo '=== [2. DRM 그래픽 카드 주파수 및 상태 (/sys/class/drm)] ==='
                    for f in /sys/class/drm/card[0-9]/gt_*freq_mhz /sys/class/drm/card[0-9]/device/gpu_busy_percent /sys/class/drm/card[0-9]/device/mem_info_vram_*; do
                        [[ -r \"\$f\" ]] && printf '%-48s : %s\n' \"\$f\" \"\$(cat \"\$f\" 2>/dev/null)\"
                    done
                fi
                echo ''
                echo '=== [3. 하드웨어 온도 센서 현황 (/sys/class/hwmon)] ==='
                for h in /sys/class/hwmon/hwmon*; do
                    [[ -r \"\$h/name\" ]] || continue
                    hname=\$(cat \"\$h/name\" 2>/dev/null)
                    for t in \"\$h\"/temp*_input; do
                        [[ -r \"\$t\" ]] || continue
                        t_base=\"\${t%_input}\"
                        t_lbl=\$(cat \"\${t_base}_label\" 2>/dev/null || basename \"\$t_base\")
                        t_val=\$(cat \"\$t\" 2>/dev/null)
                        printf '  • %-12s | %-16s : %d.%d °C\n' \"\$hname\" \"\$t_lbl\" \$((t_val/1000)) \$(((t_val%1000)/100))
                    done
                done
            "
            fi
            ;;
    esac
}
