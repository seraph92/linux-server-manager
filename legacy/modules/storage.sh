#!/usr/bin/env bash
# modules/storage.sh - Tab 8: Storage Deep Analyzer, Disk I/O & Space Cleanup

STORAGE_CURSOR=0
STORAGE_MODE="dirs"   # "dirs" (directory size ranking) or "files" (large files >20MB)
STORAGE_PATH="/var"
is_macos && STORAGE_PATH="$HOME"
STORAGE_LOADED=false
STORAGE_JOURNAL_SIZE="확인 중"
STORAGE_APT_CACHE_SIZE="0 KB"
declare -a STORAGE_ITEMS=()
declare -a STORAGE_PATHS=()

load_storage_data() {
    local force="${1:-false}"
    if [[ "$STORAGE_LOADED" == true && "$force" != "true" ]]; then
        local total=${#STORAGE_ITEMS[@]}
        (( total == 0 )) && STORAGE_CURSOR=0
        (( total > 0 && STORAGE_CURSOR >= total )) && STORAGE_CURSOR=$(( total - 1 ))
        (( STORAGE_CURSOR < 0 )) && STORAGE_CURSOR=0
        return
    fi

    STORAGE_ITEMS=()
    STORAGE_PATHS=()

    # Journal / Cache disk usage
    if is_macos; then
        STORAGE_JOURNAL_SIZE=$(du -sh "$HOME/Library/Logs" 2>/dev/null | awk '{print $1}' || echo "N/A")
        STORAGE_APT_CACHE_SIZE=$(du -sh "$HOME/Library/Caches" 2>/dev/null | awk '{print $1}' || echo "N/A")
    else
        STORAGE_JOURNAL_SIZE=$(journalctl --disk-usage 2>/dev/null | sed -E 's/.*take up ([0-9.]+[A-Za-z]+).*/\1/' || echo "N/A")
        if [[ -d /var/cache/apt/archives ]]; then
            STORAGE_APT_CACHE_SIZE=$(du -sh /var/cache/apt/archives 2>/dev/null | awk '{print $1}')
        fi
    fi

    local du_cmd="du"
    local find_cmd="find"
    if has_sudo_access; then
        du_cmd="run_privileged du"
        find_cmd="run_privileged find"
    fi

    if [[ "$STORAGE_MODE" == "dirs" ]]; then
        local du_depth_flag="--max-depth=1"
        is_macos && du_depth_flag="-d 1"
        while IFS=$'\t' read -r sz path; do
            [[ -z "$path" ]] && continue
            local item_type="DIR"
            [[ -f "$path" ]] && item_type="FILE"
            local mtime
            mtime=$(get_file_mtime_iso "$path" | cut -d' ' -f1)
            STORAGE_PATHS+=("$path")
            STORAGE_ITEMS+=("${sz}|${item_type}|${mtime:--}|${path}")
        done < <($du_cmd -xh "$du_depth_flag" "$STORAGE_PATH" 2>/dev/null | sort -hr | head -n 60)
    else
        if is_macos; then
            while read -r blk path; do
                [[ -z "$path" ]] && continue
                local human_sz
                human_sz=$(format_kb $(( blk / 2 )))
                local mtime
                mtime=$(get_file_mtime_iso "$path" | cut -d' ' -f1)
                STORAGE_PATHS+=("$path")
                STORAGE_ITEMS+=("${human_sz}|FILE|${mtime:--}|${path}")
            done < <($find_cmd "$STORAGE_PATH" -xdev -type f -size +20M -exec stat -f "%b %N" {} + 2>/dev/null | sort -nr | head -n 60)
        else
            while IFS='|' read -r sz mtime path; do
                [[ -z "$path" ]] && continue
                local human_sz
                human_sz=$(format_kb $(( sz / 1024 )))
                STORAGE_PATHS+=("$path")
                STORAGE_ITEMS+=("${human_sz}|FILE|${mtime}|${path}")
            done < <($find_cmd "$STORAGE_PATH" -xdev -type f -size +20M -printf '%s|%TY-%Tm-%Td|%p\n' 2>/dev/null | sort -t'|' -k1 -nr | head -n 60)
        fi
    fi

    STORAGE_LOADED=true
    local total=${#STORAGE_ITEMS[@]}
    if (( total == 0 )); then
        STORAGE_CURSOR=0
    elif (( STORAGE_CURSOR >= total )); then
        STORAGE_CURSOR=$(( total - 1 ))
    elif (( STORAGE_CURSOR < 0 )); then
        STORAGE_CURSOR=0
    fi
}

render_storage_tab() {
    sample_cpu_and_net
    load_storage_data
    local total=${#STORAGE_ITEMS[@]}

    local mode_badge
    if [[ "$STORAGE_MODE" == "dirs" ]]; then
        mode_badge="${BG_TAB_ACTIVE} [디렉터리별 용량 순위 (du -xh)] ${C_RESET} ${C_GRAY}(v키: 대용량 파일(>20MB) 탐색으로 전환)${C_RESET}"
    else
        mode_badge="${BG_TAB_ACTIVE} [대용량 파일(>20MB) 탐색] ${C_RESET} ${C_GRAY}(v키: 디렉터리별 용량 순위로 전환)${C_RESET}"
    fi

    draw_section_header "스토리지 심층 분석 및 용량 정리 (Storage & Disk I/O)" "탐색 경로: ${C_YELLOW}${STORAGE_PATH}${C_RESET}"
    buf_line " ${C_BOLD}실시간 디스크 I/O:${C_RESET} Read ${C_GREEN}↓ $(format_bps "$LAST_DISK_R_BPS")${C_RESET} │ Write ${C_YELLOW}↑ $(format_bps "$LAST_DISK_W_BPS")${C_RESET} │ ${C_BOLD}Journal 로그:${C_RESET} ${C_CYAN}${STORAGE_JOURNAL_SIZE}${C_RESET} │ ${C_BOLD}APT 캐시:${C_RESET} ${C_CYAN}${STORAGE_APT_CACHE_SIZE}${C_RESET}"
    buf_line " ${C_BOLD}분석 모드        :${C_RESET} ${mode_badge}"

    # Partition & Inode quick bar
    draw_section_header "파티션 용량 및 Inode 사용 현황 (Partitions & Inodes)"
    local part_rows=0
    local df_cmd="df -hP -x tmpfs -x devtmpfs -x squashfs -x overlay -x efivarfs 2>/dev/null"
    is_macos && df_cmd="df -h -l 2>/dev/null | grep -vE 'devfs|map '"
    while read -r fs size used avail pct ipct mount; do
        local p_num="${pct%%%}"
        [[ ! "$p_num" =~ ^[0-9]+$ ]] && continue
        buf_line " • ${C_BOLD}$(fit_str "$mount" 18)${C_RESET} $(render_bar "$p_num" 14)  용량: ${used}/${size} (여유: ${C_GREEN}${avail}${C_RESET}) │ Inode 사용률: ${C_CYAN}${ipct}${C_RESET} (${fs})"
        ((part_rows++))
    done < <(eval "$df_cmd" | awk 'NR>1 {print $1, $2, $3, $4, $5, $NF}' | while read -r fs sz us av pc mt; do
        ipct=$(df -i "$mt" 2>/dev/null | awk 'NR==2 {for(i=1;i<=NF;i++) if($i ~ /%$/) print $i}' | tail -n 1)
        echo "$fs $sz $us $av $pc ${ipct:-0%} $mt"
    done | head -n 3)

    draw_hr "─" "$C_GRAY"
    buf_line " ${C_BOLD}${C_CYAN}$(printf "%-12s %-8s %-14s %s" "용량(SIZE)" "유형" "수정일(MTIME)" "경로(PATH) - [Enter] 하위폴더 이동 / [u] 상위폴더")${C_RESET}"

    local list_height=$(( TERM_LINES - 14 ))
    (( list_height < 4 )) && list_height=4

    if (( total == 0 )); then
        set_list_bounds 0 0 0
        buf_line " ${C_YELLOW}표시할 항목이 없거나 권한이 부족합니다. ([A] 키로 sudo 인증 또는 [p] 키로 경로 변경)${C_RESET}"
    else
        local start_idx=$(( (STORAGE_CURSOR / list_height) * list_height ))
        local end_idx=$(( start_idx + list_height ))
        (( end_idx > total )) && end_idx=$total
        set_list_bounds $(( 10 + part_rows )) "$start_idx" "$end_idx"

        local path_w=$(( TERM_COLS - 42 ))
        (( path_w < 20 )) && path_w=20

        local i
        for (( i = start_idx; i < end_idx; i++ )); do
            IFS='|' read -r sz itype mtime path <<< "${STORAGE_ITEMS[$i]}"
            if (( i == STORAGE_CURSOR )); then
                buf_line "${BG_SELECTED}▶ $(fit_str "$sz" 12) $(fit_str "$itype" 8) $(fit_str "$mtime" 14) $(fit_str "$path" "$path_w")${C_RESET}"
            else
                local sz_col="$C_WHITE"
                [[ "$sz" == *G* ]] && sz_col="$C_RED"
                [[ "$sz" == *M* ]] && sz_col="$C_YELLOW"
                buf_line "  ${sz_col}$(fit_str "$sz" 12)${C_RESET} ${C_CYAN}$(fit_str "$itype" 8)${C_RESET} $(fit_str "$mtime" 14) $(fit_str "$path" "$path_w")${C_RESET}"
            fi
        done
    fi

    draw_bottom_bar "${C_CYAN}[↑/↓]${C_WHITE}이동 ${C_CYAN}[Enter/u]${C_WHITE}하위/상위폴더 ${C_CYAN}[p]${C_WHITE}경로변경 ${C_CYAN}[v]${C_WHITE}대용량파일 ${C_CYAN}[l]${C_WHITE}저널정리 ${C_CYAN}[c]${C_WHITE}캐시정리 ${C_CYAN}[x]${C_WHITE}삭제 ${C_CYAN}[b]${C_WHITE}블록트리"
    buf_flush
}

handle_storage_key() {
    local key="$1"
    local total=${#STORAGE_PATHS[@]}
    local target="${STORAGE_PATHS[$STORAGE_CURSOR]:-}"

    case "$key" in
        UP|k) (( STORAGE_CURSOR > 0 )) && ((STORAGE_CURSOR--)) ;;
        DOWN|j) (( STORAGE_CURSOR < total - 1 )) && ((STORAGE_CURSOR++)) ;;
        PGUP) (( STORAGE_CURSOR -= 10 )); (( STORAGE_CURSOR < 0 )) && STORAGE_CURSOR=0 ;;
        PGDN) (( STORAGE_CURSOR += 10 )); (( STORAGE_CURSOR >= total )) && STORAGE_CURSOR=$(( total > 0 ? total - 1 : 0 )) ;;
        r|R)
            STORAGE_LOADED=false
            STATUS_MSG="스토리지 분석 데이터를 새로고침했습니다."
            ;;
        v)
            if [[ "$STORAGE_MODE" == "dirs" ]]; then
                STORAGE_MODE="files"
                STATUS_MSG="'${STORAGE_PATH}' 내 20MB 이상 대용량 파일을 탐색합니다."
            else
                STORAGE_MODE="dirs"
                STATUS_MSG="'${STORAGE_PATH}' 하위 디렉터리별 용량 순위를 조회합니다."
            fi
            STORAGE_CURSOR=0
            STORAGE_LOADED=false
            ;;
        p)
            local new_p
            new_p=$(prompt_input "분석할 기준 디렉터리 경로 입력 (예: /var, /home, /):" "$STORAGE_PATH")
            if [[ -n "$new_p" && -d "$new_p" ]]; then
                STORAGE_PATH="${new_p%/}"
                [[ -z "$STORAGE_PATH" ]] && STORAGE_PATH="/"
                STORAGE_CURSOR=0
                STORAGE_LOADED=false
                STATUS_MSG="탐색 경로를 '${STORAGE_PATH}'(으)로 변경했습니다."
            elif [[ -n "$new_p" ]]; then
                STATUS_MSG="유효한 디렉터리 경로가 아닙니다: ${new_p}"
            fi
            ;;
        ENTER)
            if [[ -n "$target" && -d "$target" && "$target" != "$STORAGE_PATH" ]]; then
                STORAGE_PATH="$target"
                STORAGE_CURSOR=0
                STORAGE_LOADED=false
                STATUS_MSG="'${STORAGE_PATH}' 하위 디렉터리로 이동했습니다."
            elif [[ -n "$target" ]]; then
                with_normal_term bash -c "echo '=== [항목 상세 정보: $target] ==='; stat '$target' 2>/dev/null; echo ''; ls -lh '$target' 2>/dev/null | head -n 30"
            fi
            ;;
        u)
            local parent_p
            parent_p=$(dirname "$STORAGE_PATH")
            if [[ -d "$parent_p" ]]; then
                STORAGE_PATH="$parent_p"
                STORAGE_CURSOR=0
                STORAGE_LOADED=false
                STATUS_MSG="상위 디렉터리('${STORAGE_PATH}')로 이동했습니다."
            fi
            ;;
        l|J)
            if prompt_confirm "7일 이전 시스템 저널 로그(journalctl --vacuum-time=7d)를 정리하여 용량을 확보하시겠습니까?"; then
                with_privileged_term journalctl --vacuum-time=7d
                STORAGE_LOADED=false
                STATUS_MSG="시스템 저널 로그 정리를 완료했습니다."
            fi
            ;;
        c)
            if prompt_confirm "APT 패키지 캐시 및 /tmp 내 7일 이상 된 임시 파일을 정리하시겠습니까?"; then
                if ensure_sudo; then
                    with_normal_term run_privileged_sh "echo '1. APT 캐시 정리 중...'; apt-get clean 2>/dev/null || true; echo '2. /tmp 내 7일 이상 미사용 임시 파일 정리 중...'; find /tmp -mindepth 1 -mtime +7 -delete 2>/dev/null || true; echo '완료!'"
                    STORAGE_LOADED=false
                    STATUS_MSG="캐시 및 오래된 임시 파일 정리를 완료했습니다."
                fi
            fi
            ;;
        x)
            if [[ -n "$target" && "$target" != "/" && "$target" != "/var" && "$target" != "/home" && "$target" != "/etc" && "$target" != "/usr" && "$target" != "$STORAGE_PATH" ]]; then
                if prompt_confirm "⚠ 정말로 '${target}' 항목을 영구 삭제(rm -rf)하시겠습니까?"; then
                    if ensure_sudo; then
                        run_privileged rm -rf "$target"
                        STORAGE_LOADED=false
                        STATUS_MSG="'${target}' 항목을 삭제했습니다."
                    fi
                fi
            else
                STATUS_MSG="시스템 최상위 또는 현재 기준 폴더는 직접 삭제할 수 없습니다."
            fi
            ;;
        b)
            if is_macos; then
                with_normal_term bash -c "echo '=== [macOS 디스크 및 APFS 볼륨 구조 (diskutil list)] ==='; diskutil list; echo ''; echo '=== [파일시스템 Inode 상세 (df -i)] ==='; df -i -l"
            else
                with_normal_term bash -c "echo '=== [블록 디바이스 및 파티션 트리 (lsblk)] ==='; lsblk -o NAME,SIZE,TYPE,FSTYPE,FSUSE%,MOUNTPOINT,MODEL 2>/dev/null; echo ''; echo '=== [파일시스템 Inode 상세 (df -i)] ==='; df -iP -x tmpfs -x devtmpfs"
            fi
            ;;
    esac
}
