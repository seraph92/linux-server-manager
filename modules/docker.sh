#!/usr/bin/env bash
# modules/docker.sh - Tab 5: Docker Container Management

DOCKER_CURSOR=0
DOCKER_STATUS_STATE="unknown"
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
    DOCKER_ITEMS=()
    DOCKER_IDS=()

    if ! command -v docker >/dev/null 2>&1; then
        DOCKER_STATUS_STATE="not_installed"
        return
    fi

    if ! systemctl is-active --quiet docker 2>/dev/null && ! pgrep -x dockerd >/dev/null 2>&1; then
        DOCKER_STATUS_STATE="daemon_stopped"
        return
    fi

    local docker_cmd="docker"
    if ! docker ps >/dev/null 2>&1; then
        if has_sudo_access; then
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
    local img_count
    img_count=$(run_docker images -q 2>/dev/null | wc -l)
    buf_line " ${C_BOLD}도커 엔진 상태:${C_RESET} ${C_GREEN}● Running${C_RESET} │ 전체 컨테이너: ${C_CYAN}${total}개${C_RESET} │ 로컬 이미지: ${C_YELLOW}${img_count}개${C_RESET}"
    draw_hr "─" "$C_GRAY"
    buf_line " ${C_BOLD}${C_CYAN}$(printf "%-14s %-22s %-24s %-22s %s" "CONTAINER ID" "이름(NAME)" "이미지(IMAGE)" "상태(STATUS)" "포트(PORTS)")${C_RESET}"

    local list_height=$(( TERM_LINES - 10 ))
    (( list_height < 5 )) && list_height=5

    if (( total == 0 )); then
        buf_line " ${C_YELLOW}생성된 도커 컨테이너가 없습니다.${C_RESET}"
    else
        local start_idx=$(( (DOCKER_CURSOR / list_height) * list_height ))
        local end_idx=$(( start_idx + list_height ))
        (( end_idx > total )) && end_idx=$total

        local i
        for (( i = start_idx; i < end_idx; i++ )); do
            IFS='|' read -r cid name image status ports <<< "${DOCKER_ITEMS[$i]}"
            local prefix="  "
            local style=""
            if (( i == DOCKER_CURSOR )); then
                prefix="▶ "
                style="$BG_SELECTED"
            fi
            local st_col="$C_WHITE"
            if (( i != DOCKER_CURSOR )); then
                [[ "$status" == Up* ]] && st_col="$C_GREEN"
                [[ "$status" == Exited* ]] && st_col="$C_RED"
            fi
            buf_line "${style}${prefix}$(fit_str "$cid" 14) $(fit_str "$name" 22) $(fit_str "$image" 24) ${st_col}$(fit_str "$status" 22)${style} $(fit_str "${ports:--}" $((TERM_COLS - 88)))${C_RESET}"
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
        D)
            if prompt_confirm "docker.service 데몬을 시작(start)하시겠습니까?"; then
                with_privileged_term systemctl start docker && STATUS_MSG="Docker 데몬 시작 명령을 수행했습니다."
            fi
            ;;
        S)
            ensure_sudo
            ;;
        s)
            if [[ -n "$target" ]] && prompt_confirm "컨테이너 '${target}'을(를) 시작(start)하시겠습니까?"; then
                with_normal_term run_docker start "$target"
                STATUS_MSG="컨테이너 '${target}' 시작 완료."
            fi
            ;;
        x)
            if [[ -n "$target" ]] && prompt_confirm "컨테이너 '${target}'을(를) 중지(stop)하시겠습니까?"; then
                with_normal_term run_docker stop "$target"
                STATUS_MSG="컨테이너 '${target}' 중지 완료."
            fi
            ;;
        r)
            if [[ -n "$target" ]] && prompt_confirm "컨테이너 '${target}'을(를) 재시작(restart)하시겠습니까?"; then
                with_normal_term run_docker restart "$target"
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
                    STATUS_MSG="Docker 미사용 리소스 정리를 완료했습니다."
                fi
            fi
            ;;
    esac
}
