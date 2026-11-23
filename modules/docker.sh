#!/usr/bin/env bash
# modules/docker.sh - Tab 5: Docker Container Management

DOCKER_CURSOR=0
DOCKER_STATUS_STATE="unknown"
DOCKER_LOADED=false
DOCKER_IMG_COUNT=0
declare -a DOCKER_ITEMS=()
declare -a DOCKER_IDS=()

run_docker() {
    if docker info >/dev/null 2>&1; then
        docker "$@"
    else
        run_privileged docker "$@"
    fi
}

load_docker_containers() {
    local force="${1:-false}"
    if [[ "$DOCKER_LOADED" == true && "$force" != "true" && "$DOCKER_STATUS_STATE" == "ok" ]]; then
        local total=${#DOCKER_ITEMS[@]}
        (( total == 0 )) && DOCKER_CURSOR=0
        (( total > 0 && DOCKER_CURSOR >= total )) && DOCKER_CURSOR=$(( total - 1 ))
        (( DOCKER_CURSOR < 0 )) && DOCKER_CURSOR=0
        return
    fi

    DOCKER_ITEMS=()
    DOCKER_IDS=()

    if ! command -v docker >/dev/null 2>&1; then
        DOCKER_STATUS_STATE="not_installed"
        return
    fi

    if ! is_macos && ! systemctl is-active --quiet docker 2>/dev/null && ! pgrep -x dockerd >/dev/null 2>&1; then
        DOCKER_STATUS_STATE="daemon_stopped"
        return
    fi

    local docker_cmd="docker"
    if ! docker ps >/dev/null 2>&1; then
        if is_macos; then
            DOCKER_STATUS_STATE="daemon_stopped"
            return
        elif has_sudo_access; then
            docker_cmd="run_privileged docker"
        else
            DOCKER_STATUS_STATE="need_sudo"
            return
        fi
    fi

    DOCKER_STATUS_STATE="ok"
    while IFS='|' read -r cid name image status ports; do
        [[ -z "$cid" ]] && continue
        DOCKER_IDS+=("$name")
        DOCKER_ITEMS+=("${cid}|${name}|${image}|${status}|${ports}")
    done < <($docker_cmd ps -a --format '{{.ID}}|{{.Names}}|{{.Image}}|{{.Status}}|{{.Ports}}' 2>/dev/null)

    DOCKER_IMG_COUNT=$($docker_cmd images -q 2>/dev/null | wc -l)
    DOCKER_LOADED=true

    local total=${#DOCKER_ITEMS[@]}
    if (( total == 0 )); then
        DOCKER_CURSOR=0
    elif (( DOCKER_CURSOR >= total )); then
        DOCKER_CURSOR=$(( total - 1 ))
    elif (( DOCKER_CURSOR < 0 )); then
        DOCKER_CURSOR=0
    fi
}

render_docker_tab() {
    load_docker_containers

    draw_section_header "도커 컨테이너 조회 및 제어 (Docker Management)"

    if [[ "$DOCKER_STATUS_STATE" == "not_installed" ]]; then
        buf_line " ${C_RED}✖ 현재 시스템에 Docker CLI가 설치되어 있지 않습니다.${C_RESET}"
        draw_bottom_bar "${C_CYAN}[1-7]${C_WHITE} 탭전환 ${C_CYAN}[q]${C_WHITE} 종료"
        buf_flush
        return
    elif [[ "$DOCKER_STATUS_STATE" == "daemon_stopped" ]]; then
        buf_line " ${C_YELLOW}⚠ Docker 데몬(docker.service)이 현재 중지되어 있습니다.${C_RESET}"
        buf_line " ${C_WHITE}• ${C_CYAN}[D]${C_WHITE} 키를 누르면 관리자(sudo) 비밀번호 입력 후 도커 데몬을 시작합니다."
        draw_bottom_bar "${C_CYAN}[D]${C_WHITE} 도커 데몬 시작(start docker)"
        buf_flush
        return
    elif [[ "$DOCKER_STATUS_STATE" == "need_sudo" ]]; then
        buf_line " ${C_YELLOW}⚠ 현재 사용자($USER)에게 /var/run/docker.sock 접근 권한이 없습니다.${C_RESET}"
        buf_line " ${C_WHITE}• ${C_CYAN}[A]${C_WHITE} 또는 ${C_CYAN}[S]${C_WHITE} 키를 눌러 관리자(sudo) 비밀번호를 입력하면 대시보드에서 즉시 도커를 제어할 수 있습니다."
        draw_bottom_bar "${C_CYAN}[A/S]${C_WHITE} 관리자(sudo) 비밀번호 인증 후 도커 활성화 ${C_CYAN}[D]${C_WHITE} 도커 재시작"
        buf_flush
        return
    fi

    local total=${#DOCKER_ITEMS[@]}
    buf_line " ${C_BOLD}도커 엔진 상태:${C_RESET} ${C_GREEN}● Running${C_RESET} │ 전체 컨테이너: ${C_CYAN}${total}개${C_RESET} │ 로컬 이미지: ${C_YELLOW}${DOCKER_IMG_COUNT}개${C_RESET}"
    draw_hr "─" "$C_GRAY"
    buf_line " ${C_BOLD}${C_CYAN}$(printf "%-14s %-22s %-24s %-22s %s" "CONTAINER ID" "이름(NAME)" "이미지(IMAGE)" "상태(STATUS)" "포트(PORTS)")${C_RESET}"

    local list_height=$(( TERM_LINES - 10 ))
    (( list_height < 5 )) && list_height=5

    if (( total == 0 )); then
        set_list_bounds 0 0 0
        buf_line " ${C_YELLOW}생성된 도커 컨테이너가 없습니다.${C_RESET}"
    else
        local start_idx=$(( (DOCKER_CURSOR / list_height) * list_height ))
        local end_idx=$(( start_idx + list_height ))
        (( end_idx > total )) && end_idx=$total
        set_list_bounds 8 "$start_idx" "$end_idx"

        local ports_w=$(( TERM_COLS - 88 ))
        (( ports_w < 10 )) && ports_w=10

        local i
        for (( i = start_idx; i < end_idx; i++ )); do
            IFS='|' read -r cid name image status ports <<< "${DOCKER_ITEMS[$i]}"
            if (( i == DOCKER_CURSOR )); then
                buf_line "${BG_SELECTED}▶ $(fit_str "$cid" 14) $(fit_str "$name" 22) $(fit_str "$image" 24) $(fit_str "$status" 22) $(fit_str "${ports:--}" "$ports_w")${C_RESET}"
            else
                local st_col="$C_WHITE"
                [[ "$status" == Up* ]] && st_col="$C_GREEN"
                [[ "$status" == Exited* ]] && st_col="$C_RED"
                buf_line "  $(fit_str "$cid" 14) $(fit_str "$name" 22) $(fit_str "$image" 24) ${st_col}$(fit_str "$status" 22)${C_RESET} $(fit_str "${ports:--}" "$ports_w")${C_RESET}"
            fi
        done
    fi

    draw_bottom_bar "${C_CYAN}[↑/↓]${C_WHITE}이동 ${C_CYAN}[s]${C_WHITE}시작 ${C_CYAN}[x]${C_WHITE}중지 ${C_CYAN}[r]${C_WHITE}재시작 ${C_CYAN}[l]${C_WHITE}로그 ${C_CYAN}[e]${C_WHITE}쉘접속 ${C_CYAN}[i/Enter]${C_WHITE}통계 ${C_CYAN}[P]${C_WHITE}정리"
    buf_flush
}

handle_docker_key() {
    local key="$1"
    local total=${#DOCKER_IDS[@]}
    local target="${DOCKER_IDS[$DOCKER_CURSOR]:-}"

    case "$key" in
        UP|k) (( DOCKER_CURSOR > 0 )) && ((DOCKER_CURSOR--)) ;;
        DOWN|j) (( DOCKER_CURSOR < total - 1 )) && ((DOCKER_CURSOR++)) ;;
        PGUP) (( DOCKER_CURSOR -= 10 )); (( DOCKER_CURSOR < 0 )) && DOCKER_CURSOR=0 ;;
        PGDN) (( DOCKER_CURSOR += 10 )); (( DOCKER_CURSOR >= total )) && DOCKER_CURSOR=$(( total > 0 ? total - 1 : 0 )) ;;
        R)
            DOCKER_LOADED=false
            STATUS_MSG="도커 컨테이너 목록을 새로고침했습니다."
            ;;
        D)
            if is_macos; then
                if prompt_confirm "Docker Desktop 앱을 실행하시겠습니까?"; then
                    open -a Docker 2>/dev/null || colima start 2>/dev/null || true
                    STATUS_MSG="Docker 실행을 요청했습니다. 잠시 후 [R] 키로 새로고침하세요."
                fi
            elif prompt_confirm "docker.service 데몬을 시작(start)하시겠습니까?"; then
                with_privileged_term systemctl start docker && STATUS_MSG="Docker 데몬 시작 명령을 수행했습니다."
                DOCKER_LOADED=false
            fi
            ;;
        S)
            ensure_sudo
            DOCKER_LOADED=false
            ;;
        s)
            if [[ -n "$target" ]] && prompt_confirm "컨테이너 '${target}'을(를) 시작(start)하시겠습니까?"; then
                with_normal_term run_docker start "$target"
                DOCKER_LOADED=false
                STATUS_MSG="컨테이너 '${target}' 시작 완료."
            fi
            ;;
        x)
            if [[ -n "$target" ]] && prompt_confirm "컨테이너 '${target}'을(를) 중지(stop)하시겠습니까?"; then
                with_normal_term run_docker stop "$target"
                DOCKER_LOADED=false
                STATUS_MSG="컨테이너 '${target}' 중지 완료."
            fi
            ;;
        r)
            if [[ -n "$target" ]] && prompt_confirm "컨테이너 '${target}'을(를) 재시작(restart)하시겠습니까?"; then
                with_normal_term run_docker restart "$target"
                DOCKER_LOADED=false
                STATUS_MSG="컨테이너 '${target}' 재시작 완료."
            fi
            ;;
        l)
            if [[ -n "$target" ]]; then
                if docker info >/dev/null 2>&1 || ensure_sudo; then
                    with_normal_term run_docker logs --tail 50 -f "$target"
                fi
            fi
            ;;
        e)
            if [[ -n "$target" ]]; then
                if docker info >/dev/null 2>&1 || ensure_sudo; then
                    with_normal_term run_docker exec -it "$target" /bin/sh
                fi
            fi
            ;;
        i|ENTER)
            if docker info >/dev/null 2>&1 || ensure_sudo; then
                with_normal_term run_docker stats --no-stream
            fi
            ;;
        P)
            if prompt_confirm "사용하지 않는 중지된 컨테이너/네트워크/이미지를 정리(docker system prune)하시겠습니까?"; then
                if docker info >/dev/null 2>&1 || ensure_sudo; then
                    with_normal_term run_docker system prune -f
                    DOCKER_LOADED=false
                    STATUS_MSG="Docker 미사용 리소스 정리를 완료했습니다."
                fi
            fi
            ;;
    esac
}
