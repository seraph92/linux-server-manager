#!/usr/bin/env bash
# modules/scheduler.sh - Tab 9: Scheduler Management (Crontab & Systemd Timers)

SCHED_CURSOR=0
SCHED_MODE="cron"   # "cron" (User & System Crontab) or "timers" (systemd timers)
SCHED_LOADED=false
declare -a SCHED_ITEMS=()
declare -a SCHED_KEYS=()

load_scheduler_data() {
    local force="${1:-false}"
    if [[ "$SCHED_LOADED" == true && "$force" != "true" ]]; then
        local total=${#SCHED_ITEMS[@]}
        (( total == 0 )) && SCHED_CURSOR=0
        (( total > 0 && SCHED_CURSOR >= total )) && SCHED_CURSOR=$(( total - 1 ))
        (( SCHED_CURSOR < 0 )) && SCHED_CURSOR=0
        return
    fi

    SCHED_ITEMS=()
    SCHED_KEYS=()

    if [[ "$SCHED_MODE" == "cron" ]]; then
        # 1. User crontab entries
        while IFS= read -r line; do
            line="${line#"${line%%[![:space:]]*}"}"
            [[ -z "$line" || "$line" == \#* || "$line" =~ ^[A-Za-z_][A-Za-z0-9_]*= ]] && continue
            local sched="" cmd=""
            if [[ "$line" == @* ]]; then
                sched="${line%%[[:space:]]*}"
                cmd="${line#*[[:space:]]}"
            else
                sched=$(awk '{print $1,$2,$3,$4,$5}' <<< "$line")
                cmd=$(awk '{first=$1;$1=$2=$3=$4=$5=""; sub(/^[ \t]+/,""); print}' <<< "$line")
            fi
            SCHED_KEYS+=("user|${line}")
            SCHED_ITEMS+=("사용자(${USER})|${sched}|${cmd}")
        done < <(crontab -l 2>/dev/null || true)

        # 2. System /etc/crontab entries
        if [[ -r /etc/crontab ]]; then
            while IFS= read -r line; do
                line="${line#"${line%%[![:space:]]*}"}"
                [[ -z "$line" || "$line" == \#* || "$line" =~ ^[A-Za-z_][A-Za-z0-9_]*= ]] && continue
                local sched="" usr="" cmd=""
                if [[ "$line" == @* ]]; then
                    sched="${line%%[[:space:]]*}"
                    usr=$(awk '{print $2}' <<< "$line")
                    cmd=$(awk '{$1=$2=""; sub(/^[ \t]+/,""); print}' <<< "$line")
                else
                    sched=$(awk '{print $1,$2,$3,$4,$5}' <<< "$line")
                    usr=$(awk '{print $6}' <<< "$line")
                    cmd=$(awk '{$1=$2=$3=$4=$5=$6=""; sub(/^[ \t]+/,""); print}' <<< "$line")
                fi
                [[ -z "$cmd" ]] && continue
                SCHED_KEYS+=("system|${cmd}")
                SCHED_ITEMS+=("시스템(${usr})|${sched}|${cmd}")
            done < /etc/crontab
        fi

        # 3. /etc/cron.d/* entries
        local cf
        for cf in /etc/cron.d/*; do
            [[ -f "$cf" && -r "$cf" && "$(basename "$cf")" != ".placeholder" ]] || continue
            while IFS= read -r line; do
                line="${line#"${line%%[![:space:]]*}"}"
                [[ -z "$line" || "$line" == \#* || "$line" =~ ^[A-Za-z_][A-Za-z0-9_]*= ]] && continue
                local sched="" usr="" cmd=""
                if [[ "$line" == @* ]]; then
                    sched="${line%%[[:space:]]*}"
                    usr=$(awk '{print $2}' <<< "$line")
                    cmd=$(awk '{$1=$2=""; sub(/^[ \t]+/,""); print}' <<< "$line")
                else
                    sched=$(awk '{print $1,$2,$3,$4,$5}' <<< "$line")
                    usr=$(awk '{print $6}' <<< "$line")
                    cmd=$(awk '{$1=$2=$3=$4=$5=$6=""; sub(/^[ \t]+/,""); print}' <<< "$line")
                fi
                [[ -z "$cmd" ]] && continue
                SCHED_KEYS+=("crond|${cmd}")
                SCHED_ITEMS+=("cron.d(${usr})|${sched}|${cmd}")
            done < "$cf"
        done
    else
        if is_macos; then
            # macOS LaunchAgents / LaunchDaemons plist files
            local plist
            for plist in "$HOME/Library/LaunchAgents"/*.plist /Library/LaunchAgents/*.plist /Library/LaunchDaemons/*.plist; do
                [[ -f "$plist" ]] || continue
                local label
                label=$(basename "$plist" .plist)
                local status_val="비활성"
                if launchctl list "$label" >/dev/null 2>&1; then
                    status_val="실행/로드됨"
                fi
                SCHED_KEYS+=("${label}|${plist}")
                SCHED_ITEMS+=("${label}|${plist}|${status_val}|launchd")
            done
        else
            # Systemd timers
            while IFS='|' read -r unit activates next_run passed; do
                [[ -z "$unit" ]] && continue
                SCHED_KEYS+=("${unit}|${activates}")
                SCHED_ITEMS+=("${unit}|${activates}|${next_run}|${passed}")
            done < <(LC_ALL=C systemctl list-timers --all --no-pager --no-legend 2>/dev/null | awk 'NF>=2 {
                unit=$(NF-1);
                act=$NF;
                next_t=($1 == "-" ? "비활성(-)" : $2 " " $3);
                passed="-";
                for (i=1; i<=NF-2; i++) {
                    if ($i == "ago") { passed=$(i-2) " " $(i-1) " ago"; break; }
                }
                printf "%s|%s|%s|%s\n", unit, act, next_t, passed
            }')
        fi
    fi

    SCHED_LOADED=true
    local total=${#SCHED_ITEMS[@]}
    if (( total == 0 )); then
        SCHED_CURSOR=0
    elif (( SCHED_CURSOR >= total )); then
        SCHED_CURSOR=$(( total - 1 ))
    elif (( SCHED_CURSOR < 0 )); then
        SCHED_CURSOR=0
    fi
}

render_scheduler_tab() {
    load_scheduler_data
    local total=${#SCHED_ITEMS[@]}

    local cron_active="${C_GREEN}● cron 실행 중${C_RESET}"
    if ! systemctl is-active --quiet cron 2>/dev/null && ! systemctl is-active --quiet crond 2>/dev/null; then
        cron_active="${C_RED}○ cron 중지됨${C_RESET}"
    fi

    local mode_badge
    if [[ "$SCHED_MODE" == "cron" ]]; then
        mode_badge="${BG_TAB_ACTIVE} [Crontab 스케줄 모드 (${total}개)] ${C_RESET} ${C_GRAY}(v키: systemd 타이머 모드로 전환)${C_RESET}"
    else
        mode_badge="${BG_TAB_ACTIVE} [systemd Timers 모드 (${total}개)] ${C_RESET} ${C_GRAY}(v키: Crontab 모드로 전환)${C_RESET}"
    fi

    draw_section_header "스케줄러 및 자동화 작업 관리 (Crontab & Systemd Timers)" "데몬 상태: ${cron_active}"
    buf_line " ${C_BOLD}조회 모드:${C_RESET} ${mode_badge}"
    draw_hr "─" "$C_GRAY"

    if [[ "$SCHED_MODE" == "cron" ]]; then
        buf_line " ${C_BOLD}${C_CYAN}$(printf "%-18s %-20s %s" "구분(OWNER)" "실행 주기(SCHEDULE)" "실행 명령어(COMMAND)")${C_RESET}"
    else
        buf_line " ${C_BOLD}${C_CYAN}$(printf "%-32s %-22s %-18s %s" "타이머 유닛(TIMER)" "다음 실행(NEXT)" "마지막 실행(LAST)" "대상 서비스(ACTIVATES)")${C_RESET}"
    fi

    local list_height=$(( TERM_LINES - 10 ))
    (( list_height < 5 )) && list_height=5

    if (( total == 0 )); then
        set_list_bounds 0 0 0
        buf_line " ${C_YELLOW}등록된 스케줄 작업이 없습니다. ([a] 키를 눌러 새 크론 작업을 추가해 보세요)${C_RESET}"
    else
        local start_idx=$(( (SCHED_CURSOR / list_height) * list_height ))
        local end_idx=$(( start_idx + list_height ))
        (( end_idx > total )) && end_idx=$total
        set_list_bounds 8 "$start_idx" "$end_idx"

        local i
        for (( i = start_idx; i < end_idx; i++ )); do
            if [[ "$SCHED_MODE" == "cron" ]]; then
                IFS='|' read -r owner sched cmd <<< "${SCHED_ITEMS[$i]}"
                local cmd_w=$(( TERM_COLS - 44 ))
                (( cmd_w < 20 )) && cmd_w=20
                if (( i == SCHED_CURSOR )); then
                    buf_line "${BG_SELECTED}▶ $(fit_str "$owner" 18) $(fit_str "$sched" 20) $(fit_str "$cmd" "$cmd_w")${C_RESET}"
                else
                    local own_col="$C_CYAN"
                    [[ "$owner" == 사용자* ]] && own_col="$C_GREEN"
                    buf_line "  ${own_col}$(fit_str "$owner" 18)${C_RESET} ${C_YELLOW}$(fit_str "$sched" 20)${C_RESET} $(fit_str "$cmd" "$cmd_w")${C_RESET}"
                fi
            else
                IFS='|' read -r unit activates next_run passed <<< "${SCHED_ITEMS[$i]}"
                local act_w=$(( TERM_COLS - 78 ))
                (( act_w < 15 )) && act_w=15
                if (( i == SCHED_CURSOR )); then
                    buf_line "${BG_SELECTED}▶ $(fit_str "$unit" 32) $(fit_str "$next_run" 22) $(fit_str "$passed" 18) $(fit_str "$activates" "$act_w")${C_RESET}"
                else
                    buf_line "  $(fit_str "$unit" 32) ${C_GREEN}$(fit_str "$next_run" 22)${C_RESET} ${C_GRAY}$(fit_str "$passed" 18)${C_RESET} ${C_CYAN}$(fit_str "$activates" "$act_w")${C_RESET}"
                fi
            fi
        done
    fi

    if [[ "$SCHED_MODE" == "cron" ]]; then
        draw_bottom_bar "${C_CYAN}[↑/↓]${C_WHITE}이동 ${C_CYAN}[v]${C_WHITE}타이머모드 ${C_CYAN}[a]${C_WHITE}크론추가 ${C_CYAN}[x]${C_WHITE}크론삭제 ${C_CYAN}[t]${C_WHITE}즉시실행테스트 ${C_CYAN}[E]${C_WHITE}crontab편집 ${C_CYAN}[Enter]${C_WHITE}상세"
    else
        draw_bottom_bar "${C_CYAN}[↑/↓]${C_WHITE}이동 ${C_CYAN}[v]${C_WHITE}크론모드 ${C_CYAN}[t]${C_WHITE}서비스즉시실행 ${C_CYAN}[s/x]${C_WHITE}시작/중지 ${C_CYAN}[e]${C_WHITE}활성/비활성 ${C_CYAN}[Enter]${C_WHITE}상세/로그"
    fi
    buf_flush
}

handle_scheduler_key() {
    local key="$1"
    local total=${#SCHED_KEYS[@]}
    local target_key="${SCHED_KEYS[$SCHED_CURSOR]:-}"

    case "$key" in
        UP|k) (( SCHED_CURSOR > 0 )) && ((SCHED_CURSOR--)) ;;
        DOWN|j) (( SCHED_CURSOR < total - 1 )) && ((SCHED_CURSOR++)) ;;
        PGUP) (( SCHED_CURSOR -= 10 )); (( SCHED_CURSOR < 0 )) && SCHED_CURSOR=0 ;;
        PGDN) (( SCHED_CURSOR += 10 )); (( SCHED_CURSOR >= total )) && SCHED_CURSOR=$(( total > 0 ? total - 1 : 0 )) ;;
        r|R)
            SCHED_LOADED=false
            STATUS_MSG="스케줄 목록을 새로고침했습니다."
            ;;
        v)
            if [[ "$SCHED_MODE" == "cron" ]]; then
                SCHED_MODE="timers"
                STATUS_MSG="systemd 타이머 조회 모드로 전환했습니다."
            else
                SCHED_MODE="cron"
                STATUS_MSG="Crontab 스케줄 조회 모드로 전환했습니다."
            fi
            SCHED_CURSOR=0
            SCHED_LOADED=false
            ;;
        a)
            if [[ "$SCHED_MODE" == "cron" ]]; then
                local sched_expr cmd_expr
                sched_expr=$(prompt_input "크론 주기 입력 (예: '0 3 * * *' 매일 03시, '@reboot' 부팅 시):" "0 3 * * *")
                [[ -z "$sched_expr" ]] && return
                cmd_expr=$(prompt_input "실행할 명령어 또는 스크립트 전체 경로 입력:" "")
                [[ -z "$cmd_expr" ]] && return
                if prompt_confirm "크론 작업 '${sched_expr} ${cmd_expr}'을(를) 등록하시겠습니까?"; then
                    (crontab -l 2>/dev/null || true; echo "${sched_expr} ${cmd_expr}") | crontab -
                    SCHED_LOADED=false
                    STATUS_MSG="새 크론 작업이 등록되었습니다: ${sched_expr} ${cmd_expr}"
                fi
            fi
            ;;
        x)
            if [[ "$SCHED_MODE" == "cron" && -n "$target_key" ]]; then
                local k_type="${target_key%%|*}"
                local k_line="${target_key#*|}"
                if [[ "$k_type" == "user" ]]; then
                    if prompt_confirm "사용자 크론 작업('${k_line}')을 삭제하시겠습니까?"; then
                        crontab -l 2>/dev/null | grep -vF -- "$k_line" | crontab -
                        SCHED_LOADED=false
                        STATUS_MSG="선택한 사용자 크론 작업을 삭제했습니다."
                    fi
                else
                    STATUS_MSG="시스템 크론(/etc/crontab, /etc/cron.d)은 관리자 편집기에서 수정하세요."
                fi
            elif [[ "$SCHED_MODE" == "timers" && -n "$target_key" ]]; then
                local t_unit="${target_key%%|*}"
                if prompt_confirm "'${t_unit}' 타이머를 중지(stop)하시겠습니까?"; then
                    with_privileged_term systemctl stop "$t_unit"
                    SCHED_LOADED=false
                    STATUS_MSG="'${t_unit}' 중지 완료."
                fi
            fi
            ;;
        s)
            if [[ "$SCHED_MODE" == "timers" && -n "$target_key" ]]; then
                local t_unit="${target_key%%|*}"
                if prompt_confirm "'${t_unit}' 타이머를 시작(start)하시겠습니까?"; then
                    with_privileged_term systemctl start "$t_unit"
                    SCHED_LOADED=false
                    STATUS_MSG="'${t_unit}' 시작 완료."
                fi
            fi
            ;;
        e)
            if [[ "$SCHED_MODE" == "timers" && -n "$target_key" ]]; then
                local t_unit="${target_key%%|*}"
                local is_en
                is_en=$(systemctl is-enabled "$t_unit" 2>/dev/null || echo "disabled")
                if [[ "$is_en" == "enabled" ]]; then
                    if prompt_confirm "'${t_unit}' 타이머를 비활성화(disable)하시겠습니까?"; then
                        with_privileged_term systemctl disable "$t_unit"
                        SCHED_LOADED=false
                        STATUS_MSG="'${t_unit}' 비활성화 완료."
                    fi
                else
                    if prompt_confirm "'${t_unit}' 타이머를 활성화(enable)하시겠습니까?"; then
                        with_privileged_term systemctl enable "$t_unit"
                        SCHED_LOADED=false
                        STATUS_MSG="'${t_unit}' 활성화 완료."
                    fi
                fi
            fi
            ;;
        t)
            if [[ "$SCHED_MODE" == "cron" && -n "$target_key" ]]; then
                IFS='|' read -r _ _ cmd <<< "${SCHED_ITEMS[$SCHED_CURSOR]}"
                if prompt_confirm "선택한 명령어('${cmd}')를 지금 즉시 테스트 실행하시겠습니까?"; then
                    with_normal_term bash -c "echo '=== [크론 명령어 수동 실행 테스트] ==='; echo '실행 명령: $cmd'; echo ''; $cmd"
                fi
            elif [[ "$SCHED_MODE" == "timers" && -n "$target_key" ]]; then
                local act_svc="${target_key#*|}"
                if [[ -n "$act_svc" && "$act_svc" != "-" ]]; then
                    if prompt_confirm "타이머 대상 서비스('${act_svc}')를 지금 즉시 실행(start)하시겠습니까?"; then
                        with_privileged_term systemctl start "$act_svc"
                        SCHED_LOADED=false
                        STATUS_MSG="'${act_svc}' 수동 트리거 실행 완료."
                    fi
                fi
            fi
            ;;
        E)
            if [[ "$SCHED_MODE" == "cron" ]]; then
                with_normal_term crontab -e
                SCHED_LOADED=false
            fi
            ;;
        ENTER|i)
            if [[ "$SCHED_MODE" == "cron" && -n "$target_key" ]]; then
                IFS='|' read -r owner sched cmd <<< "${SCHED_ITEMS[$SCHED_CURSOR]}"
                with_normal_term bash -c "echo '=== [크론 작업 상세 정보] ==='; echo '소유자/구분 : $owner'; echo '실행 주기   : $sched'; echo '실행 명령어 : $cmd'; echo ''; echo '=== [최근 CRON 실행 로그 (journalctl)] ==='; journalctl -t CRON --no-pager -n 20 2>/dev/null"
            elif [[ "$SCHED_MODE" == "timers" && -n "$target_key" ]]; then
                local t_unit="${target_key%%|*}"
                local act_svc="${target_key#*|}"
                with_normal_term bash -c "echo '=== [타이머 상태: $t_unit] ==='; systemctl status '$t_unit' --no-pager; echo ''; echo '=== [연결된 서비스 최근 로그: $act_svc] ==='; journalctl -u '$act_svc' --no-pager -n 20 2>/dev/null"
            fi
            ;;
    esac
}
