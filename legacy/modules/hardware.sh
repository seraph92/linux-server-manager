#!/usr/bin/env bash
# modules/hardware.sh - Tab 0: Physical Disks (HDD/SSD/NVMe) & External/USB Devices

HW_CURSOR=0
HW_MODE="all"   # "all" (Disks + USB), "disks" (Disks & Partitions detail), "usb" (USB & Hotplug events)
HW_LOADED=false
declare -a HW_ITEMS=()
declare -a HW_KEYS=()
declare -a HW_DISK_SUMMARY=()
declare -a HW_USB_SUMMARY=()

load_hardware_data() {
    local force="${1:-false}"
    if [[ "$HW_LOADED" == true && "$force" != "true" ]]; then
        local total=${#HW_ITEMS[@]}
        (( total == 0 )) && HW_CURSOR=0
        (( total > 0 && HW_CURSOR >= total )) && HW_CURSOR=$(( total - 1 ))
        (( HW_CURSOR < 0 )) && HW_CURSOR=0
        return
    fi

    HW_ITEMS=()
    HW_KEYS=()
    HW_DISK_SUMMARY=()
    HW_USB_SUMMARY=()

    if is_macos; then
        # 1. macOS Physical Disks via diskutil
        local dname
        while read -r dname; do
            [[ -z "$dname" ]] && continue
            local dinfo model sz proto solid internal smart_st mounts
            dinfo=$(diskutil info "$dname" 2>/dev/null || true)
            model=$(awk -F': *' '/Device \/ Media Name:/{print $2; exit}' <<< "$dinfo")
            [[ -z "$model" ]] && model="Apple Disk"
            sz=$(awk -F': *' '/Disk Size:/{print $2; exit}' <<< "$dinfo" | awk '{print $1$2}')
            proto=$(awk -F': *' '/Protocol:/{print $2; exit}' <<< "$dinfo")
            solid=$(awk -F': *' '/Solid State:/{print $2; exit}' <<< "$dinfo")
            internal=$(awk -F': *' '/Internal:/{print $2; exit}' <<< "$dinfo")
            smart_st=$(awk -F': *' '/SMART Status:/{print $2; exit}' <<< "$dinfo")

            local mtag="DISK"
            if [[ "$internal" == "No" || "$proto" == "USB" ]]; then
                mtag="외장(${proto:-USB})"
            elif [[ "$solid" == "Yes" ]]; then
                mtag="SSD(${proto:-NVMe})"
            else
                mtag="HDD(${proto:-SATA})"
            fi
            mounts=$(df -h 2>/dev/null | awk -v d="/dev/${dname}" '$1 ~ d {printf "%s ", $NF}')
            [[ -z "$mounts" ]] && mounts="APFS/컨테이너"

            local item_line="DISK|${dname}|${mtag}|${sz:--}|${model}|SMART:${smart_st:--}|-|${proto:--}|${mounts}"
            HW_DISK_SUMMARY+=("$item_line")
            if [[ "$HW_MODE" == "all" || "$HW_MODE" == "disks" ]]; then
                HW_KEYS+=("disk|/dev/${dname}")
                HW_ITEMS+=("$item_line")
            fi
        done < <(diskutil list physical 2>/dev/null | awk '/^\/dev\/disk[0-9]+/ {gsub(/\/dev\//,"",$1); print $1}')

        # 2. macOS USB & External Devices via system_profiler
        while IFS='|' read -r uname uprod uvid uspd upwr; do
            [[ -z "$uname" ]] && continue
            local u_line="USB|USB-Port|외부/USB장치|${uspd:--}|${uname}|ID ${uvid:-0000}:${uprod:-0000}|${upwr:--}"
            HW_USB_SUMMARY+=("$u_line")
            if [[ "$HW_MODE" == "all" || "$HW_MODE" == "usb" ]]; then
                HW_KEYS+=("usb|${uname}|${uvid}:${uprod}")
                HW_ITEMS+=("$u_line")
            fi
        done < <(system_profiler SPUSBDataType 2>/dev/null | awk -F': ' '
            /^        [^ ]/ { if (n != "") printf "%s|%s|%s|%s|%s\n", n, pid, vid, spd, pwr; n=$1; gsub(/:/,"",n); pid=""; vid=""; spd=""; pwr="" }
            /Product ID:/ { pid=$2 }
            /Vendor ID:/ { vid=$2 }
            /Speed:/ { spd=$2 }
            /Current Available/ { pwr=$2 }
            END { if (n != "") printf "%s|%s|%s|%s|%s\n", n, pid, vid, spd, pwr }
        ')

        HW_LOADED=true
        local total=${#HW_ITEMS[@]}
        (( total == 0 )) && HW_CURSOR=0
        (( total > 0 && HW_CURSOR >= total )) && HW_CURSOR=$(( total - 1 ))
        (( HW_CURSOR < 0 )) && HW_CURSOR=0
        return
    fi

    # 1. Linux Discover Physical Disks & Removable Block Devices (excluding loop/ram)
    local dev_name dev_type
    while read -r dev_name dev_type; do
        [[ -z "$dev_name" ]] && continue
        local dev_path="/dev/${dev_name}"
        local sys_dir="/sys/block/${dev_name}"

        local size rota tran rm_flag model serial fw_rev rpm sata_gen sched mounts
        size=$(lsblk -dn -o SIZE "$dev_path" 2>/dev/null | tr -d ' ')
        rota=$(cat "$sys_dir/queue/rotational" 2>/dev/null || echo "0")
        rm_flag=$(cat "$sys_dir/removable" 2>/dev/null || echo "0")
        sched=$(sed -E 's/.*\[([^]]+)\].*/\1/' "$sys_dir/queue/scheduler" 2>/dev/null || echo "-")
        tran=$(lsblk -dn -o TRAN "$dev_path" 2>/dev/null | tr -d ' ')
        [[ -z "$tran" ]] && tran="local"

        # Query udevadm for rich hardware metadata (model, serial, firmware, RPM, SATA signal rate)
        local udev_props
        udev_props=$(udevadm info --query=property --name="$dev_path" 2>/dev/null || true)
        model=$(awk -F= '/^ID_MODEL=/{print $2; exit}' <<< "$udev_props" | tr '_' ' ')
        [[ -z "$model" ]] && model=$(cat "$sys_dir/device/model" 2>/dev/null | sed 's/[[:space:]]*$//')
        [[ -z "$model" ]] && model="Generic Disk"

        serial=$(awk -F= '/^ID_SERIAL_SHORT=/{print $2; exit}' <<< "$udev_props")
        [[ -z "$serial" ]] && serial=$(lsblk -dn -o SERIAL "$dev_path" 2>/dev/null | tr -d ' ')
        [[ -z "$serial" ]] && serial="-"

        fw_rev=$(awk -F= '/^ID_REVISION=/{print $2; exit}' <<< "$udev_props")
        [[ -z "$fw_rev" ]] && fw_rev=$(cat "$sys_dir/device/rev" 2>/dev/null | tr -d ' ')
        [[ -z "$fw_rev" ]] && fw_rev="-"

        rpm=$(awk -F= '/^ID_ATA_ROTATION_RATE_RPM=/{print $2; exit}' <<< "$udev_props")

        # Determine Media Category (HDD / SSD / NVMe / USB / ODD)
        local media_tag="DISK"
        if [[ "$dev_type" == "rom" ]]; then
            media_tag="ODD/ROM"
        elif [[ "$tran" == "usb" ]]; then
            media_tag="USB-DISK"
        elif [[ "$tran" == "nvme" || "$dev_name" == nvme* ]]; then
            media_tag="NVMe-SSD"
        elif [[ "$rm_flag" == "1" ]]; then
            media_tag="외장/이동식"
        elif [[ "$rota" == "0" || "$rpm" == "0" ]]; then
            media_tag="SATA-SSD"
        else
            media_tag="SATA-HDD"
            [[ -n "$rpm" && "$rpm" != "0" ]] && media_tag="HDD(${rpm}rpm)"
        fi

        # Collect mounted partitions or LVM usage under this disk
        mounts=$(lsblk -ln -o MOUNTPOINT,FSTYPE "$dev_path" 2>/dev/null | awk '
            NF>=1 && $1 != "" {
                if ($1 ~ /^\//) m = m ($1 " ");
                else if ($1 == "LVM2_member" || $2 == "LVM2_member") lvm = 1;
            }
            END {
                if (lvm) m = "LVM(" m ")";
                gsub(/[[:space:]]+$/, "", m);
                print (m == "" ? "미마운트" : m);
            }')

        local tran_up
        tran_up=$(to_upper "$tran")
        local item_line="DISK|${dev_name}|${media_tag}|${size}|${model}|${serial}|${fw_rev}|${tran_up}(${sched})|${mounts}"
        HW_DISK_SUMMARY+=("$item_line")
        if [[ "$HW_MODE" == "all" || "$HW_MODE" == "disks" ]]; then
            HW_KEYS+=("disk|${dev_path}")
            HW_ITEMS+=("$item_line")
        fi
    done < <(lsblk -dn -e7 -o NAME,TYPE 2>/dev/null)

    # 2. Discover Connected USB Buses & External USB Devices
    if command -v lsusb >/dev/null 2>&1; then
        local line
        while IFS= read -r line; do
            [[ -z "$line" ]] && continue
            # Format: Bus 001 Device 002: ID 8087:8008 Intel Corp. Integrated Rate Matching Hub
            local bus_num dev_num vid_pid desc
            bus_num=$(awk '{print $2}' <<< "$line")
            dev_num=$(awk '{gsub(/:/,"",$4); print $4}' <<< "$line")
            vid_pid=$(awk '{print $6}' <<< "$line")
            desc=$(cut -d' ' -f7- <<< "$line")

            # Lookup speed and max power from /sys/bus/usb/devices
            local b_int=$((10#$bus_num))
            local d_int=$((10#$dev_num))
            local speed_str="-" pwr_str="-" usb_ver="USB"
            local udir
            for udir in /sys/bus/usb/devices/*; do
                [[ -r "$udir/busnum" && -r "$udir/devnum" ]] || continue
                local bn dn
                read -r bn < "$udir/busnum"
                read -r dn < "$udir/devnum"
                if (( bn == b_int && dn == d_int )); then
                    local spd="" pwr=""
                    [[ -r "$udir/speed" ]] && read -r spd < "$udir/speed"
                    [[ -r "$udir/bMaxPower" ]] && read -r pwr < "$udir/bMaxPower"
                    if [[ -n "$spd" ]]; then
                        speed_str="${spd}Mbps"
                        if (( ${spd%.*} >= 5000 )); then
                            usb_ver="USB 3.x"
                        elif (( ${spd%.*} >= 480 )); then
                            usb_ver="USB 2.0"
                        else
                            usb_ver="USB 1.x"
                        fi
                    fi
                    [[ -n "$pwr" ]] && pwr_str="$pwr"
                    break
                fi
            done

            local dev_class="외부장치"
            local desc_l
            desc_l=$(to_lower "$desc")
            [[ "$desc_l" == *"root hub"* ]] && dev_class="루트허브"
            [[ "$desc_l" == *"hub"* && "$desc_l" != *"root hub"* ]] && dev_class="내장허브"

            local u_line="USB|Bus${bus_num}:Dev${dev_num}|${usb_ver}(${dev_class})|${speed_str}|${desc}|ID ${vid_pid}|${pwr_str}"
            HW_USB_SUMMARY+=("$u_line")
            if [[ "$HW_MODE" == "all" || "$HW_MODE" == "usb" ]]; then
                HW_KEYS+=("usb|${bus_num}:${dev_num}|${vid_pid}")
                HW_ITEMS+=("$u_line")
            fi
        done < <(lsusb 2>/dev/null)
    fi

    HW_LOADED=true
    local total=${#HW_ITEMS[@]}
    if (( total == 0 )); then
        HW_CURSOR=0
    elif (( HW_CURSOR >= total )); then
        HW_CURSOR=$(( total - 1 ))
    elif (( HW_CURSOR < 0 )); then
        HW_CURSOR=0
    fi
}

render_hardware_tab() {
    load_hardware_data
    local total=${#HW_ITEMS[@]}
    local disk_cnt=${#HW_DISK_SUMMARY[@]}
    local usb_cnt=${#HW_USB_SUMMARY[@]}

    local mode_badge
    case "$HW_MODE" in
        all)   mode_badge="${BG_TAB_ACTIVE} [통합 보기: 디스크(${disk_cnt}개) + USB(${usb_cnt}개)] ${C_RESET} ${C_GRAY}(v키: 보기 모드 전환)${C_RESET}" ;;
        disks) mode_badge="${BG_TAB_ACTIVE} [물리 디스크(HDD/SSD/ODD) 전용 (${disk_cnt}개)] ${C_RESET} ${C_GRAY}(v키: USB 전용으로 전환)${C_RESET}" ;;
        usb)   mode_badge="${BG_TAB_ACTIVE} [USB 및 외부 디바이스 전용 (${usb_cnt}개)] ${C_RESET} ${C_GRAY}(v키: 통합 보기로 전환)${C_RESET}" ;;
    esac

    local smart_status="${C_YELLOW}미설치 ([s]키로 자동 설치 및 SMART 진단 가능)${C_RESET}"
    if command -v smartctl >/dev/null 2>&1; then
        smart_status="${C_GREEN}● smartctl 사용 가능 ([s]키: 디스크 수명/건강 진단)${C_RESET}"
    fi

    draw_section_header "물리 디스크(HDD/SSD) 및 USB 외부 디바이스 관리 (Hardware & Devices)" "총 ${total}개 장치"
    buf_line " ${C_BOLD}조회 모드 :${C_RESET} ${mode_badge}"
    buf_line " ${C_BOLD}SMART 진단:${C_RESET} ${smart_status} │ ${C_BOLD}외장/USB 핫플러그 로그:${C_RESET} ${C_CYAN}[l] 키${C_RESET}"
    draw_hr "─" "$C_GRAY"

    buf_line " ${C_BOLD}${C_CYAN}$(printf "%-14s %-16s %-10s %-24s %-20s %-10s %s" "장치/버스" "종류(TYPE)" "용량/속도" "모델명 / 디바이스 설명" "시리얼 / USB ID" "펌웨어/전력" "인터페이스/마운트")${C_RESET}"

    local list_height=$(( TERM_LINES - 11 ))
    (( list_height < 5 )) && list_height=5

    if (( total == 0 )); then
        set_list_bounds 0 0 0
        buf_line " ${C_YELLOW}감지된 하드웨어 디바이스가 없습니다.${C_RESET}"
    else
        local start_idx=$(( (HW_CURSOR / list_height) * list_height ))
        local end_idx=$(( start_idx + list_height ))
        (( end_idx > total )) && end_idx=$total
        set_list_bounds 9 "$start_idx" "$end_idx"

        local extra_w=$(( TERM_COLS - 100 ))
        (( extra_w < 12 )) && extra_w=12

        local i
        for (( i = start_idx; i < end_idx; i++ )); do
            local entry="${HW_ITEMS[$i]}"
            local kind="${entry%%|*}"

            if [[ "$kind" == "DISK" ]]; then
                IFS='|' read -r _ dname mtag sz model serial fw tran_sched mounts <<< "$entry"
                local extra_str="${tran_sched} → ${mounts}"
                if (( i == HW_CURSOR )); then
                    buf_line "${BG_SELECTED}▶ $(fit_str "/dev/$dname" 14) $(fit_str "$mtag" 16) $(fit_str "$sz" 10) $(fit_str "$model" 24) $(fit_str "$serial" 20) $(fit_str "$fw" 10) $(fit_str "$extra_str" "$extra_w")${C_RESET}"
                else
                    local tag_col="$C_GREEN"
                    [[ "$mtag" == *HDD* ]] && tag_col="$C_YELLOW"
                    [[ "$mtag" == *USB* || "$mtag" == *외장* ]] && tag_col="$C_MAGENTA"
                    [[ "$mtag" == *ODD* ]] && tag_col="$C_CYAN"
                    buf_line "  ${C_BOLD}$(fit_str "/dev/$dname" 14)${C_RESET} ${tag_col}$(fit_str "$mtag" 16)${C_RESET} ${C_CYAN}$(fit_str "$sz" 10)${C_RESET} $(fit_str "$model" 24) ${C_GRAY}$(fit_str "$serial" 20)${C_RESET} $(fit_str "$fw" 10) $(fit_str "$extra_str" "$extra_w")${C_RESET}"
                fi
            else
                IFS='|' read -r _ bus_dev uver spd desc vid_pid pwr <<< "$entry"
                if (( i == HW_CURSOR )); then
                    buf_line "${BG_SELECTED}▶ $(fit_str "$bus_dev" 14) $(fit_str "$uver" 16) $(fit_str "$spd" 10) $(fit_str "$desc" 24) $(fit_str "$vid_pid" 20) $(fit_str "$pwr" 10) $(fit_str "USB Bus Device" "$extra_w")${C_RESET}"
                else
                    local u_col="$C_CYAN"
                    [[ "$uver" == *외부장치* ]] && u_col="$C_MAGENTA"
                    [[ "$uver" == *루트허브* ]] && u_col="$C_GRAY"
                    buf_line "  $(fit_str "$bus_dev" 14) ${u_col}$(fit_str "$uver" 16)${C_RESET} $(fit_str "$spd" 10) $(fit_str "$desc" 24) ${C_YELLOW}$(fit_str "$vid_pid" 20)${C_RESET} $(fit_str "$pwr" 10) ${C_GRAY}$(fit_str "USB Bus Device" "$extra_w")${C_RESET}"
                fi
            fi
        done
    fi

    draw_bottom_bar "${C_CYAN}[↑/↓]${C_WHITE}이동 ${C_CYAN}[Enter]${C_WHITE}상세 ${C_CYAN}[s]${C_WHITE}SMART ${C_CYAN}[c]${C_WHITE}CPU가상화 ${C_CYAN}[p]${C_WHITE}H/W·메모리스펙 ${C_CYAN}[v]${C_WHITE}필터 ${C_CYAN}[l]${C_WHITE}USB로그 ${C_CYAN}[m]${C_WHITE}마운트"
    buf_flush
}

handle_hardware_key() {
    local key="$1"
    local total=${#HW_KEYS[@]}
    local target_key="${HW_KEYS[$HW_CURSOR]:-}"

    case "$key" in
        UP|k) (( HW_CURSOR > 0 )) && ((HW_CURSOR--)) ;;
        DOWN|j) (( HW_CURSOR < total - 1 )) && ((HW_CURSOR++)) ;;
        PGUP) (( HW_CURSOR -= 10 )); (( HW_CURSOR < 0 )) && HW_CURSOR=0 ;;
        PGDN) (( HW_CURSOR += 10 )); (( HW_CURSOR >= total )) && HW_CURSOR=$(( total > 0 ? total - 1 : 0 )) ;;
        r|R)
            HW_LOADED=false
            STATUS_MSG="디스크 및 USB 디바이스 목록을 새로고침했습니다."
            ;;
        v)
            if [[ "$HW_MODE" == "all" ]]; then
                HW_MODE="disks"
                STATUS_MSG="물리 디스크(HDD/SSD/ODD) 전용 보기로 전환했습니다."
            elif [[ "$HW_MODE" == "disks" ]]; then
                HW_MODE="usb"
                STATUS_MSG="USB 및 외부 디바이스 전용 보기로 전환했습니다."
            else
                HW_MODE="all"
                STATUS_MSG="디스크 + USB 통합 보기로 전환했습니다."
            fi
            HW_CURSOR=0
            HW_LOADED=false
            ;;
        ENTER|i)
            [[ -z "$target_key" ]] && return
            local k_type="${target_key%%|*}"
            local k_val="${target_key#*|}"
            if is_macos; then
                if [[ "$k_type" == "disk" ]]; then
                    with_normal_term bash -c "echo '=== [macOS 디스크 상세 정보 ($k_val)] ==='; diskutil info '$k_val'; echo ''; diskutil list '$k_val'"
                else
                    with_normal_term system_profiler SPUSBDataType
                fi
                return
            fi
            if [[ "$k_type" == "disk" ]]; then
                if ensure_sudo; then
                    with_normal_term run_privileged_sh "
                        echo '=== [1. 블록 디바이스 및 파티션 구조 ($k_val)] ==='
                        lsblk -o NAME,MODEL,SERIAL,SIZE,ROTA,TRAN,FSTYPE,UUID,MOUNTPOINT '$k_val'
                        echo ''
                        echo '=== [2. udev 하드웨어 속성 ($k_val)] ==='
                        udevadm info --query=property --name='$k_val' | grep -E 'ID_MODEL|ID_SERIAL|ID_REVISION|ID_BUS|ID_ATA|ID_PART_TABLE|ID_USB'
                        echo ''
                        echo '=== [3. ATA/SATA 컨트롤러 및 디스크 상세 스펙 (hdparm -I $k_val)] ==='
                        hdparm -I '$k_val' 2>/dev/null | head -n 45 || true
                    "
                fi
            else
                local bus_dev="${k_val%%|*}"
                local vid_pid="${k_val#*|}"
                with_normal_term bash -c "
                    echo '=== [USB 디바이스 상세 디스크립터 (Bus:Dev = $bus_dev, ID = $vid_pid)] ==='
                    lsusb -v -s '$bus_dev' 2>/dev/null | head -n 65 || lsusb -s '$bus_dev'
                    echo ''
                    echo '=== [USB 포트 및 드라이버 트리 (lsusb -t)] ==='
                    lsusb -t
                "
            fi
            ;;
        s)
            if ! command -v smartctl >/dev/null 2>&1; then
                if prompt_confirm "SMART 디스크 진단을 위해 'smartmontools' 패키지를 지금 설치하시겠습니까?"; then
                    with_privileged_term apt install -y smartmontools
                    HW_LOADED=false
                    STATUS_MSG="smartmontools 설치 완료! 다시 [s] 키를 누르면 SMART 진단을 실행합니다."
                fi
                return
            fi

            local disk_dev="/dev/sda"
            if [[ "${target_key%%|*}" == "disk" ]]; then
                disk_dev="${target_key#*|}"
            fi
            if ensure_sudo; then
                with_normal_term run_privileged_sh "
                    echo '=== [디스크 SMART 건강 상태 및 수명/온도 진단 ($disk_dev)] ==='
                    smartctl -H -i -A '$disk_dev'
                "
            fi
            ;;
        l)
            if is_macos; then
                with_normal_term bash -c "echo '=== [macOS 최근 USB/디스크 커널 이벤트 로그] ==='; log show --last 30m --predicate 'eventMessage CONTAINS \"USB\" OR eventMessage CONTAINS \"disk\"' --style compact 2>/dev/null | tail -n 35"
            else
                with_normal_term bash -c "
                    echo '=== [최근 USB 및 외장 스토리지 연결/해제 커널 이벤트 로그] ==='
                    journalctl -k --no-pager -n 150 2>/dev/null | grep -iE 'usb [0-9]|new .* usb device|usb disconnect|sd [0-9]|Attached SCSI|sd[a-z]:' | tail -n 35
                "
            fi
            ;;
        p|P|h|H)
            if is_macos; then
                with_normal_term system_profiler SPHardwareDataType SPMemoryDataType SPStorageDataType
            else
                if has_sudo_access || prompt_confirm "메모리 슬롯/속도(DDR/MHz) 및 메인보드 상세(dmidecode) 조회를 위해 sudo 인증을 진행할까요? (N: 기본 정보만 표시)"; then
                    ensure_sudo >/dev/null 2>&1 || true
                fi
                with_normal_term render_system_hw_report
            fi
            ;;
        c|C)
            with_normal_term render_cpu_detail_report
            ;;
        m)
            local dev_target=""
            if [[ "${target_key%%|*}" == "disk" ]]; then
                dev_target="${target_key#*|}"
            fi
            local part_input
            part_input=$(prompt_input "마운트 또는 언마운트할 파티션 경로 입력 (예: /dev/sdc1):" "${dev_target}1")
            [[ -z "$part_input" ]] && return
            if [[ ! -b "$part_input" ]]; then
                STATUS_MSG="블록 디바이스가 존재하지 않습니다: ${part_input}"
                return
            fi
            local cur_mp
            cur_mp=$(lsblk -no MOUNTPOINT "$part_input" 2>/dev/null | head -n 1)
            if [[ -n "$cur_mp" ]]; then
                if prompt_confirm "'${part_input}' (현재 마운트: ${cur_mp}) 디바이스를 안전하게 언마운트(umount)하시겠습니까?"; then
                    with_privileged_term umount "$part_input"
                    HW_LOADED=false
                    STATUS_MSG="'${part_input}' 언마운트 완료."
                fi
            else
                local mp_target
                mp_target=$(prompt_input "마운트할 대상 디렉터리 입력 (예: /mnt/usb):" "/mnt/usb")
                if [[ -n "$mp_target" ]] && prompt_confirm "'${part_input}'을(를) '${mp_target}'에 마운트하시겠습니까?"; then
                    if ensure_sudo; then
                        with_normal_term run_privileged_sh "mkdir -p '$mp_target' && mount '$part_input' '$mp_target' && df -h '$mp_target'"
                        HW_LOADED=false
                        STATUS_MSG="'${part_input}' -> '${mp_target}' 마운트 완료."
                    fi
                fi
            fi
            ;;
    esac
}

render_system_hw_report() {
    if is_macos; then
        system_profiler SPHardwareDataType SPMemoryDataType SPStorageDataType
        return
    fi

    echo -e "\033[1;36m━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━\033[0m"
    echo -e "\033[1;36m 🔧 시스템 전체 하드웨어 상세 스펙 (메인보드 / BIOS / 메모리 슬롯·속도 / PCIe)\033[0m"
    echo -e "\033[1;36m━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━\033[0m"

    echo -e "\n\033[1;33m[1. 시스템 / 메인보드 / BIOS 정보]\033[0m"
    local sys_v sys_p brd_v brd_n bios_v bios_d boot_mode="Legacy BIOS"
    sys_v=$(cat /sys/devices/virtual/dmi/id/sys_vendor 2>/dev/null || echo "-")
    sys_p=$(cat /sys/devices/virtual/dmi/id/product_name 2>/dev/null || echo "-")
    brd_v=$(cat /sys/devices/virtual/dmi/id/board_vendor 2>/dev/null || echo "-")
    brd_n=$(cat /sys/devices/virtual/dmi/id/board_name 2>/dev/null || echo "-")
    bios_v=$(cat /sys/devices/virtual/dmi/id/bios_version 2>/dev/null || echo "-")
    bios_d=$(cat /sys/devices/virtual/dmi/id/bios_date 2>/dev/null || echo "-")
    [[ -d /sys/firmware/efi ]] && boot_mode="UEFI"
    printf "  • %-22s : %s %s\n" "시스템 모델" "$sys_v" "$sys_p"
    printf "  • %-22s : %s %s\n" "메인보드" "$brd_v" "$brd_n"
    printf "  • %-22s : %s (날짜: %s) │ 부팅 모드: %s\n" "BIOS/UEFI 버전" "$bios_v" "$bios_d" "$boot_mode"

    echo -e "\n\033[1;33m[2. 메모리(RAM) 슬롯 및 동작 속도 상세]\033[0m"
    if has_sudo_access && command -v dmidecode >/dev/null 2>&1; then
        run_privileged dmidecode -t memory 2>/dev/null | awk '
            /^Memory Device$/ { in_dev=1; size=""; loc=""; type=""; spd=""; cfg_spd=""; mfg=""; part=""; next }
            in_dev && /^$/ {
                if (loc != "" && size != "") {
                    if (size ~ /No Module/) {
                        printf "  • %-14s : [빈 슬롯]\n", loc
                    } else {
                        printf "  • %-14s : %-8s │ %-6s │ 속도: %-12s (설정: %-10s) │ 제조사: %s (%s)\n", loc, size, type, spd, cfg_spd, mfg, part
                    }
                }
                in_dev=0; next
            }
            in_dev && /^\tSize:/ { sub(/^\tSize: /,""); size=$0 }
            in_dev && /^\tLocator:/ { sub(/^\tLocator: /,""); loc=$0 }
            in_dev && /^\tType:/ { sub(/^\tType: /,""); type=$0 }
            in_dev && /^\tSpeed:/ { sub(/^\tSpeed: /,""); spd=$0 }
            in_dev && /^\tConfigured Memory Speed:/ { sub(/^\tConfigured Memory Speed: /,""); cfg_spd=$0 }
            in_dev && /^\tManufacturer:/ { sub(/^\tManufacturer: /,""); mfg=$0 }
            in_dev && /^\tPart Number:/ { sub(/^\tPart Number: /,""); part=$0 }
        '
    else
        awk '/^(MemTotal|MemFree|MemAvailable|SwapTotal|HardwareCorrupted)/{printf "  • %s\n", $0}' /proc/meminfo 2>/dev/null
        echo -e "  \033[0;90m(슬롯별 DDR 규격 및 MHz 속도 조회는 [A] 키로 sudo 인증 후 다시 [p] 키를 누르세요)\033[0m"
    fi

    echo -e "\n\033[1;33m[3. PCIe / 네트워크 / 오디오 / 컨트롤러 장치 (lspci)]\033[0m"
    lspci 2>/dev/null | sed 's/^/  /' | head -n 25

    echo -e "\n\033[1;33m[4. 하드웨어 온도 센서 현황 (/sys/class/hwmon)]\033[0m"
    local h t
    for h in /sys/class/hwmon/hwmon*; do
        [[ -r "$h/name" ]] || continue
        local hname
        hname=$(cat "$h/name" 2>/dev/null)
        for t in "$h"/temp*_input; do
            [[ -r "$t" ]] || continue
            local t_base="${t%_input}"
            local t_lbl t_val
            t_lbl=$(cat "${t_base}_label" 2>/dev/null || basename "$t_base")
            t_val=$(cat "$t" 2>/dev/null)
            printf "  • %-12s | %-16s : %d.%d °C\n" "$hname" "$t_lbl" $((t_val/1000)) $(((t_val%1000)/100))
        done
    done
}
