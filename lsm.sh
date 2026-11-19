#!/usr/bin/env bash
# ==============================================================================
# LSM (Linux Server Manager) - Full-Screen TUI Dashboard for Linux Servers
# Pure Bash + Standard Linux CLI Utilities (Zero External Build Dependencies)
# ==============================================================================

set -u

BASE_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

# Load core libraries and modules
source "${BASE_DIR}/lib/utils.sh"
source "${BASE_DIR}/lib/ui.sh"
source "${BASE_DIR}/modules/overview.sh"
source "${BASE_DIR}/modules/services.sh"
source "${BASE_DIR}/modules/logs.sh"
source "${BASE_DIR}/modules/network.sh"
source "${BASE_DIR}/modules/docker.sh"
source "${BASE_DIR}/modules/packages.sh"
source "${BASE_DIR}/modules/security.sh"
source "${BASE_DIR}/modules/storage.sh"
source "${BASE_DIR}/modules/scheduler.sh"
source "${BASE_DIR}/modules/hardware.sh"

ACTIVE_TAB=1
STATUS_MSG="환영합니다! 숫자키 [1~9, 0] 또는 [Tab]으로 이동하세요. 관리자 기능 실행 시 자동으로 sudo 비밀번호 입력창이 표시됩니다."
RUNNING=true

# Cleanup handler on exit
cleanup_term() {
    LSM_SUDO_PASS=""
    printf "\033[?7h\033[0m" 2>/dev/null || true
    tput rmcup 2>/dev/null || true
    tput cnorm 2>/dev/null || true
    stty echo icanon 2>/dev/null || true
    printf "\n"
}

show_help() {
    cat <<EOF
사용법: $(basename "$0") [옵션]

리눅스 서버 관리를 위한 풀스크린 TUI 대시보드 (LSM - Linux Server Manager)

옵션:
  -t, --tab <0-9>     시작할 탭 번호 지정
                      (1:요약, 2:서비스, 3:로그, 4:방화벽, 5:도커, 6:패키지, 7:보안, 8:스토리지, 9:스케줄러, 0:HDD/USB)
  -s, --snapshot      대화형 모드 대신 지정한 탭의 현재 상태를 즉시 출력 (비대화형)
  -h, --help          도움말 출력

주요 단축키 (TUI 내부):
  1 ~ 9, 0 / Tab      탭 전환 (1:요약, 2:서비스, 3:로그, 4:방화벽, 5:도커, 6:패키지, 7:보안, 8:스토리지, 9:스케줄, 0:HDD/USB)
  A                   관리자(sudo) 비밀번호 즉시 인증 (또는 관리자 기능 실행 시 자동 프롬프트)
  ↑ / ↓ (j / k)       목록 위/아래 이동
  PgUp / PgDn         목록 페이지 단위 이동
  /                   현재 목록 또는 로그 실시간 검색/필터링
  Enter               선택 항목 상세 정보 조회 / 하위 디렉터리 진입
  g                   whiptail 팝업 빠른 작업 메뉴
  q                   프로그램 종료
EOF
}

# Non-interactive snapshot output for quick CLI check or verification
run_snapshot() {
    update_term_size
    sample_cpu_and_net
    sleep 0.2
    sample_cpu_and_net
    buf_reset
    draw_top_bar "$ACTIVE_TAB"
    case "$ACTIVE_TAB" in
        1) render_overview_tab ;;
        2) render_services_tab ;;
        3) render_logs_tab ;;
        4) render_network_tab ;;
        5) render_docker_tab ;;
        6) render_packages_tab ;;
        7) render_security_tab ;;
        8) render_storage_tab ;;
        9) render_scheduler_tab ;;
        0) render_hardware_tab ;;
    esac
    printf "\033[?7h\033[0m\n"
}

# Quick action dialog using whiptail
open_quick_menu() {
    if ! command -v whiptail >/dev/null 2>&1; then
        STATUS_MSG="whiptail이 설치되어 있지 않습니다."
        return
    fi
    local choice
    choice=$(whiptail --title "LSM 빠른 작업 메뉴 (Quick Actions)" --menu "실행할 서버 관리 작업을 선택하세요:" 23 76 13 \
        "1" "대시보드 (CPU / 메모리 / GPU / 디스크 I/O / 네트워크)" \
        "2" "서비스 및 프로세스 제어 (systemd / kill)" \
        "3" "실시간 로그 뷰어 및 검색 (journalctl / syslog)" \
        "4" "네트워크 열린 포트 및 UFW 방화벽 관리" \
        "5" "Docker 컨테이너 조회 및 제어" \
        "6" "시스템 패키지 업데이트 및 설치/삭제 관리 (APT/DNF)" \
        "7" "시스템 보안 감사 및 취약점 점검" \
        "8" "스토리지 심층 분석 & 디스크 용량 정리 (대용량 파일/저널 정리)" \
        "9" "스케줄러 관리 (Crontab 및 systemd 타이머 통합 관리)" \
        "0" "물리 디스크(HDD/SSD/SMART) 및 USB 외부 디바이스 상세 조회" \
        "sudo" "관리자(sudo) 비밀번호 입력 및 권한 활성화" \
        "upgrade" "패키지 인덱스 갱신 및 전체 업그레이드 즉시 실행" \
        "clean" "시스템 저널 로그(7일) 및 APT 캐시 원클릭 정리" \
        3>&1 1>&2 2>&3) || return 0

    case "$choice" in
        [0-9])
            ACTIVE_TAB="$choice"
            STATUS_MSG="${choice}번 탭으로 이동했습니다."
            ;;
        sudo)
            ensure_sudo
            ;;
        upgrade)
            if ensure_sudo; then
                with_normal_term run_privileged_sh "apt update && apt upgrade -y"
                PKG_LOADED=false
                STATUS_MSG="패키지 업데이트 및 업그레이드를 완료했습니다."
            fi
            ;;
        clean)
            if ensure_sudo; then
                with_normal_term run_privileged_sh "journalctl --vacuum-time=7d && apt-get clean"
                STORAGE_LOADED=false
                STATUS_MSG="저널 로그 및 패키지 캐시 정리를 완료했습니다."
            fi
            ;;
    esac
}

# Read single key or escape sequence with timeout
read_key() {
    local key=""
    local timeout_sec="2"
    [[ "$ACTIVE_TAB" != "1" && "$ACTIVE_TAB" != "8" ]] && timeout_sec="5"

    if ! IFS= read -rsn1 -t "$timeout_sec" key; then
        echo "TIMEOUT"
        return
    fi

    if [[ "$key" == $'\x1b' ]]; then
        local seq=""
        IFS= read -rsn2 -t 0.05 seq || true
        case "$seq" in
            "[A") echo "UP" ;;
            "[B") echo "DOWN" ;;
            "[C") echo "RIGHT" ;;
            "[D") echo "LEFT" ;;
            "[5") IFS= read -rsn1 -t 0.02 _ || true; echo "PGUP" ;;
            "[6") IFS= read -rsn1 -t 0.02 _ || true; echo "PGDN" ;;
            "[Z") echo "SHIFT_TAB" ;;
            *)    echo "ESC" ;;
        esac
    elif [[ "$key" == $'\t' ]]; then
        echo "TAB"
    elif [[ "$key" == "" ]]; then
        echo "ENTER"
    else
        echo "$key"
    fi
}

reset_tab_caches() {
    DOCKER_LOADED=false
    PKG_LOADED=false
    STORAGE_LOADED=false
    SCHED_LOADED=false
    HW_LOADED=false
}

# Parse CLI flags
SNAPSHOT_MODE=false
while (( $# > 0 )); do
    case "$1" in
        -t|--tab)
            ACTIVE_TAB="${2:-1}"
            shift 2
            ;;
        -s|--snapshot)
            SNAPSHOT_MODE=true
            shift
            ;;
        -h|--help)
            show_help
            exit 0
            ;;
        *)
            echo "알 수 없는 옵션: $1"
            show_help
            exit 1
            ;;
    esac
done

if [[ "$SNAPSHOT_MODE" == true ]]; then
    run_snapshot
    exit 0
fi

# Initialize terminal for full-screen TUI
trap cleanup_term EXIT INT TERM
trap update_term_size WINCH

update_term_size
sample_cpu_and_net
tput smcup 2>/dev/null || true
tput civis 2>/dev/null || true
stty -echo -icanon 2>/dev/null || true

# Main Event Loop
while [[ "$RUNNING" == true ]]; do
    update_term_size
    buf_reset
    draw_top_bar "$ACTIVE_TAB"

    case "$ACTIVE_TAB" in
        1) render_overview_tab ;;
        2) render_services_tab ;;
        3) render_logs_tab ;;
        4) render_network_tab ;;
        5) render_docker_tab ;;
        6) render_packages_tab ;;
        7) render_security_tab ;;
        8) render_storage_tab ;;
        9) render_scheduler_tab ;;
        0) render_hardware_tab ;;
        *) ACTIVE_TAB=1; render_overview_tab ;;
    esac

    KEY=$(read_key)
    [[ "$KEY" == "TIMEOUT" ]] && continue

    # Global navigation hotkeys (tabs order: 1 -> 2 -> 3 -> 4 -> 5 -> 6 -> 7 -> 8 -> 9 -> 0 -> 1)
    case "$KEY" in
        q|Q)
            RUNNING=false
            continue
            ;;
        [0-9])
            ACTIVE_TAB="$KEY"
            reset_tab_caches
            STATUS_MSG=""
            continue
            ;;
        TAB)
            if (( ACTIVE_TAB == 9 )); then
                ACTIVE_TAB=0
            elif (( ACTIVE_TAB == 0 )); then
                ACTIVE_TAB=1
            else
                ACTIVE_TAB=$(( ACTIVE_TAB + 1 ))
            fi
            reset_tab_caches
            STATUS_MSG=""
            continue
            ;;
        SHIFT_TAB)
            if (( ACTIVE_TAB == 1 )); then
                ACTIVE_TAB=0
            elif (( ACTIVE_TAB == 0 )); then
                ACTIVE_TAB=9
            else
                ACTIVE_TAB=$(( ACTIVE_TAB - 1 ))
            fi
            reset_tab_caches
            STATUS_MSG=""
            continue
            ;;
        A)
            if has_sudo_access; then
                STATUS_MSG="이미 관리자(sudo) 권한이 인증되어 있습니다."
            else
                ensure_sudo
                reset_tab_caches
            fi
            continue
            ;;
        g|G)
            open_quick_menu
            continue
            ;;
    esac

    # Dispatch key to active tab handler
    case "$ACTIVE_TAB" in
        1) handle_overview_key "$KEY" ;;
        2) handle_services_key "$KEY" ;;
        3) handle_logs_key "$KEY" ;;
        4) handle_network_key "$KEY" ;;
        5) handle_docker_key "$KEY" ;;
        6) handle_packages_key "$KEY" ;;
        7) handle_security_key "$KEY" ;;
        8) handle_storage_key "$KEY" ;;
        9) handle_scheduler_key "$KEY" ;;
        0) handle_hardware_key "$KEY" ;;
    esac
done
