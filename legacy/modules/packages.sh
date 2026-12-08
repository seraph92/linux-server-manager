#!/usr/bin/env bash
# modules/packages.sh - Tab 6: System Package Management & Updates (APT / DNF / YUM)

PKG_CURSOR=0
PKG_FILTER=""
PKG_VIEW_MODE="upgradable"   # "upgradable" or "installed"
PKG_MANAGER="unknown"
PKG_TOTAL_INSTALLED=0
PKG_SEC_COUNT=0
PKG_LOADED=false
declare -a PKG_ITEMS=()
declare -a PKG_NAMES=()

detect_pkg_manager() {
    if is_macos && command -v brew >/dev/null 2>&1; then
        PKG_MANAGER="brew"
    elif command -v apt >/dev/null 2>&1; then
        PKG_MANAGER="apt"
    elif command -v dnf >/dev/null 2>&1; then
        PKG_MANAGER="dnf"
    elif command -v yum >/dev/null 2>&1; then
        PKG_MANAGER="yum"
    elif command -v pacman >/dev/null 2>&1; then
        PKG_MANAGER="pacman"
    elif command -v brew >/dev/null 2>&1; then
        PKG_MANAGER="brew"
    else
        PKG_MANAGER="unknown"
    fi
}

load_packages_data() {
    local force="${1:-false}"
    if [[ "$PKG_LOADED" == true && "$force" != "true" ]]; then
        local count=${#PKG_ITEMS[@]}
        (( count == 0 )) && PKG_CURSOR=0
        (( count > 0 && PKG_CURSOR >= count )) && PKG_CURSOR=$(( count - 1 ))
        (( PKG_CURSOR < 0 )) && PKG_CURSOR=0
        return
    fi

    detect_pkg_manager
    PKG_ITEMS=()
    PKG_NAMES=()
    PKG_SEC_COUNT=0

    if [[ "$PKG_MANAGER" == "apt" ]]; then
        (( PKG_TOTAL_INSTALLED == 0 )) && PKG_TOTAL_INSTALLED=$(dpkg-query -f '.\n' -W 2>/dev/null | wc -l)

        if [[ "$PKG_VIEW_MODE" == "upgradable" ]]; then
            while IFS= read -r line; do
                line="${line//$'\r'/}"
                [[ "$line" == "Listing..."* || "$line" == "열거"* || -z "$line" ]] && continue
                # Format: pkg/suite new_ver arch [upgradable from: old_ver]
                local pkg_suite rest pkg suite new_ver arch old_ver
                pkg_suite="${line%% *}"
                pkg="${pkg_suite%%/*}"
                suite="${pkg_suite#*/}"
                rest="${line#* }"
                new_ver="${rest%% *}"
                rest="${rest#* }"
                arch="${rest%% *}"
                old_ver="${line##*: }"
                old_ver="${old_ver%]}"

                [[ "$suite" == *"security"* ]] && ((PKG_SEC_COUNT++))

                if [[ -n "$PKG_FILTER" ]] && ! contains_ci "${pkg} ${suite}" "$PKG_FILTER"; then
                    continue
                fi
                PKG_NAMES+=("$pkg")
                PKG_ITEMS+=("${pkg}|${old_ver}|${new_ver}|${arch}|${suite}")
            done < <(LC_ALL=C apt list --upgradable 2>/dev/null)
        else
            while read -r pkg ver arch desc; do
                [[ -z "$pkg" ]] && continue
                if [[ -n "$PKG_FILTER" ]] && ! contains_ci "${pkg} ${desc}" "$PKG_FILTER"; then
                    continue
                fi
                PKG_NAMES+=("$pkg")
                PKG_ITEMS+=("${pkg}|${ver}|-|${arch}|${desc}")
            done < <(dpkg-query -W -f='${Package} ${Version} ${Architecture} ${binary:Summary}\n' 2>/dev/null | head -n 200)
        fi
    elif [[ "$PKG_MANAGER" == "brew" ]]; then
        (( PKG_TOTAL_INSTALLED == 0 )) && PKG_TOTAL_INSTALLED=$(brew list --formula 2>/dev/null | wc -l | tr -d ' ')
        if [[ "$PKG_VIEW_MODE" == "upgradable" ]]; then
            while read -r pkg cur_v _ new_v; do
                [[ -z "$pkg" ]] && continue
                cur_v="${cur_v#(}"
                cur_v="${cur_v%)}"
                if [[ -n "$PKG_FILTER" ]] && ! contains_ci "$pkg" "$PKG_FILTER"; then
                    continue
                fi
                PKG_NAMES+=("$pkg")
                PKG_ITEMS+=("${pkg}|${cur_v}|${new_v}|brew|homebrew")
            done < <(brew outdated --verbose 2>/dev/null)
        else
            while read -r pkg ver; do
                [[ -z "$pkg" ]] && continue
                if [[ -n "$PKG_FILTER" ]] && ! contains_ci "$pkg" "$PKG_FILTER"; then
                    continue
                fi
                PKG_NAMES+=("$pkg")
                PKG_ITEMS+=("${pkg}|${ver}|-|brew|Homebrew Formula")
            done < <(brew list --versions 2>/dev/null | head -n 200)
        fi
    elif [[ "$PKG_MANAGER" == "dnf" || "$PKG_MANAGER" == "yum" ]]; then
        while read -r pkg new_ver repo; do
            [[ -z "$pkg" || "$pkg" == "Last" || "$pkg" == "Obsoleting" ]] && continue
            if [[ -n "$PKG_FILTER" ]] && ! contains_ci "$pkg" "$PKG_FILTER"; then
                continue
            fi
            PKG_NAMES+=("$pkg")
            PKG_ITEMS+=("${pkg}|installed|${new_ver}|-|${repo}")
        done < <($PKG_MANAGER check-update -q 2>/dev/null | awk 'NF>=3 {print $1, $2, $3}')
    fi

    PKG_LOADED=true
    local count=${#PKG_ITEMS[@]}
    if (( count == 0 )); then
        PKG_CURSOR=0
    elif (( PKG_CURSOR >= count )); then
        PKG_CURSOR=$(( count - 1 ))
    elif (( PKG_CURSOR < 0 )); then
        PKG_CURSOR=0
    fi
}

render_packages_tab() {
    load_packages_data
    local total=${#PKG_ITEMS[@]}

    local reboot_badge="${C_GREEN}불필요${C_RESET}"
    if [[ -f /var/run/reboot-required ]]; then
        reboot_badge="${C_RED}⚠ 재부팅 필요${C_RESET}"
    fi

    local last_update="확인 불가"
    if [[ -f /var/cache/apt/pkgcache.bin ]]; then
        last_update=$(get_file_mtime_iso /var/cache/apt/pkgcache.bin)
    elif [[ "$PKG_MANAGER" == "brew" ]]; then
        last_update="Homebrew"
    fi

    local mode_badge
    if [[ "$PKG_VIEW_MODE" == "upgradable" ]]; then
        mode_badge="${BG_TAB_ACTIVE} [업데이트 가능 패키지 (${total}개 / 보안: ${PKG_SEC_COUNT}개)] ${C_RESET} ${C_GRAY}(v키: 설치된 패키지 보기)${C_RESET}"
    else
        mode_badge="${BG_TAB_ACTIVE} [설치된 패키지 목록 (전체 ${PKG_TOTAL_INSTALLED}개 중 상위 표시)] ${C_RESET} ${C_GRAY}(v키: 업데이트 가능 보기)${C_RESET}"
    fi

    local pkg_mgr_up
    pkg_mgr_up=$(to_upper "$PKG_MANAGER")
    draw_section_header "시스템 패키지 업데이트 및 관리 (Package Manager: ${pkg_mgr_up})" "최근 갱신: ${last_update}"
    buf_line " ${C_BOLD}전체 설치됨:${C_RESET} ${C_CYAN}${PKG_TOTAL_INSTALLED}개${C_RESET} │ ${C_BOLD}재부팅 필요:${C_RESET} ${reboot_badge} │ ${C_BOLD}검색 필터:${C_RESET} ${PKG_FILTER:-없음 (/ 키)}"
    buf_line " ${C_BOLD}조회 모드  :${C_RESET} ${mode_badge}"
    draw_hr "─" "$C_GRAY"

    if [[ "$PKG_VIEW_MODE" == "upgradable" ]]; then
        buf_line " ${C_BOLD}${C_CYAN}$(printf "%-26s %-20s %-20s %-8s %s" "패키지명(PACKAGE)" "현재 버전(CURRENT)" "새 버전(NEW)" "ARCH" "저장소/채널(SUITE)")${C_RESET}"
    else
        buf_line " ${C_BOLD}${C_CYAN}$(printf "%-26s %-22s %-8s %s" "패키지명(PACKAGE)" "설치된 버전(VERSION)" "ARCH" "설명(SUMMARY)")${C_RESET}"
    fi

    local list_height=$(( TERM_LINES - 11 ))
    (( list_height < 5 )) && list_height=5

    if (( total == 0 )); then
        set_list_bounds 0 0 0
        if [[ "$PKG_VIEW_MODE" == "upgradable" ]]; then
            buf_line " ${C_GREEN}✔ 모든 패키지가 최신 상태이거나 조건에 맞는 항목이 없습니다. ([u] 키로 저장소 인덱스를 갱신해 보세요)${C_RESET}"
        else
            buf_line " ${C_YELLOW}조건에 맞는 패키지가 없습니다.${C_RESET}"
        fi
    else
        local start_idx=$(( (PKG_CURSOR / list_height) * list_height ))
        local end_idx=$(( start_idx + list_height ))
        (( end_idx > total )) && end_idx=$total
        set_list_bounds 9 "$start_idx" "$end_idx"

        local suite_w=$(( TERM_COLS - 82 ))
        (( suite_w < 10 )) && suite_w=10
        local desc_w=$(( TERM_COLS - 62 ))
        (( desc_w < 10 )) && desc_w=10

        local i
        for (( i = start_idx; i < end_idx; i++ )); do
            IFS='|' read -r pkg old_v new_v arch suite <<< "${PKG_ITEMS[$i]}"
            if (( i == PKG_CURSOR )); then
                if [[ "$PKG_VIEW_MODE" == "upgradable" ]]; then
                    buf_line "${BG_SELECTED}▶ $(fit_str "$pkg" 26) $(fit_str "$old_v" 20) $(fit_str "$new_v" 20) $(fit_str "$arch" 8) $(fit_str "$suite" "$suite_w")${C_RESET}"
                else
                    buf_line "${BG_SELECTED}▶ $(fit_str "$pkg" 26) $(fit_str "$old_v" 22) $(fit_str "$arch" 8) $(fit_str "$suite" "$desc_w")${C_RESET}"
                fi
            else
                if [[ "$PKG_VIEW_MODE" == "upgradable" ]]; then
                    local suite_col="$C_WHITE"
                    [[ "$suite" == *"security"* ]] && suite_col="$C_RED"
                    buf_line "  $(fit_str "$pkg" 26) $(fit_str "$old_v" 20) ${C_GREEN}$(fit_str "$new_v" 20)${C_RESET} $(fit_str "$arch" 8) ${suite_col}$(fit_str "$suite" "$suite_w")${C_RESET}"
                else
                    buf_line "  $(fit_str "$pkg" 26) $(fit_str "$old_v" 22) $(fit_str "$arch" 8) $(fit_str "$suite" "$desc_w")${C_RESET}"
                fi
            fi
        done
    fi

    draw_bottom_bar "${C_CYAN}[↑/↓]${C_WHITE}이동 ${C_CYAN}[u]${C_WHITE}갱신 ${C_CYAN}[U]${C_WHITE}전체업그레이드 ${C_CYAN}[s]${C_WHITE}선택업데이트 ${C_CYAN}[i]${C_WHITE}설치 ${C_CYAN}[x]${C_WHITE}삭제 ${C_CYAN}[a]${C_WHITE}정리 ${C_CYAN}[v]${C_WHITE}모드"
    buf_flush
}

handle_packages_key() {
    local key="$1"
    local total=${#PKG_NAMES[@]}
    local target="${PKG_NAMES[$PKG_CURSOR]:-}"

    case "$key" in
        UP|k) (( PKG_CURSOR > 0 )) && ((PKG_CURSOR--)) ;;
        DOWN|j) (( PKG_CURSOR < total - 1 )) && ((PKG_CURSOR++)) ;;
        PGUP) (( PKG_CURSOR -= 12 )); (( PKG_CURSOR < 0 )) && PKG_CURSOR=0 ;;
        PGDN) (( PKG_CURSOR += 12 )); (( PKG_CURSOR >= total )) && PKG_CURSOR=$(( total > 0 ? total - 1 : 0 )) ;;
        r|R)
            PKG_LOADED=false
            STATUS_MSG="패키지 목록을 새로고침했습니다."
            ;;
        v)
            if [[ "$PKG_VIEW_MODE" == "upgradable" ]]; then
                PKG_VIEW_MODE="installed"
                STATUS_MSG="설치된 패키지 조회 모드로 전환했습니다."
            else
                PKG_VIEW_MODE="upgradable"
                STATUS_MSG="업그레이드 가능 패키지 조회 모드로 전환했습니다."
            fi
            PKG_CURSOR=0
            PKG_LOADED=false
            ;;
        /)
            PKG_FILTER=$(prompt_input "검색할 패키지 이름 입력 (빈 값이면 전체):" "$PKG_FILTER")
            PKG_CURSOR=0
            PKG_LOADED=false
            STATUS_MSG="패키지 검색 필터: '${PKG_FILTER:-전체}'"
            ;;
        u)
            if [[ "$PKG_MANAGER" == "brew" ]]; then
                with_normal_term brew update
                PKG_LOADED=false
                STATUS_MSG="Homebrew 저장소 갱신(brew update)을 완료했습니다."
            elif [[ "$PKG_MANAGER" == "apt" ]]; then
                with_privileged_term apt update
                PKG_LOADED=false
                STATUS_MSG="패키지 저장소 인덱스(apt update) 갱신을 완료했습니다."
            elif [[ "$PKG_MANAGER" == "dnf" || "$PKG_MANAGER" == "yum" ]]; then
                with_privileged_term "$PKG_MANAGER" makecache
                PKG_LOADED=false
                STATUS_MSG="패키지 캐시 갱신을 완료했습니다."
            fi
            ;;
        U)
            if prompt_confirm "업그레이드 가능한 전체 패키지(${total}개)를 일괄 업그레이드하시겠습니까?"; then
                if [[ "$PKG_MANAGER" == "brew" ]]; then
                    with_normal_term brew upgrade
                elif [[ "$PKG_MANAGER" == "apt" ]]; then
                    with_privileged_term apt upgrade -y
                elif [[ "$PKG_MANAGER" == "dnf" || "$PKG_MANAGER" == "yum" ]]; then
                    with_privileged_term "$PKG_MANAGER" upgrade -y
                fi
                PKG_TOTAL_INSTALLED=0
                PKG_LOADED=false
                STATUS_MSG="전체 패키지 업그레이드가 완료되었습니다."
            fi
            ;;
        s)
            if [[ -n "$target" ]]; then
                if prompt_confirm "선택한 '${target}' 패키지를 최신 버전으로 업데이트하시겠습니까?"; then
                    if [[ "$PKG_MANAGER" == "brew" ]]; then
                        with_normal_term brew upgrade "$target"
                    elif [[ "$PKG_MANAGER" == "apt" ]]; then
                        with_privileged_term apt install --only-upgrade -y "$target"
                    else
                        with_privileged_term "$PKG_MANAGER" upgrade -y "$target"
                    fi
                    PKG_LOADED=false
                    STATUS_MSG="'${target}' 패키지 업데이트를 완료했습니다."
                fi
            fi
            ;;
        i)
            local new_pkg
            new_pkg=$(prompt_input "새로 설치할 패키지 이름 입력 (공백 구분으로 여러 개 가능):" "")
            if [[ -n "$new_pkg" ]]; then
                if prompt_confirm "'${new_pkg}' 패키지를 설치(install)하시겠습니까?"; then
                    if [[ "$PKG_MANAGER" == "brew" ]]; then
                        # shellcheck disable=SC2086
                        with_normal_term brew install $new_pkg
                    else
                        # shellcheck disable=SC2086
                        with_privileged_term "$PKG_MANAGER" install -y $new_pkg
                    fi
                    PKG_TOTAL_INSTALLED=0
                    PKG_LOADED=false
                    STATUS_MSG="'${new_pkg}' 설치 작업이 완료되었습니다."
                fi
            fi
            ;;
        x)
            local del_pkg="${target}"
            del_pkg=$(prompt_input "삭제(remove)할 패키지 이름 확인:" "$del_pkg")
            if [[ -n "$del_pkg" ]]; then
                if prompt_confirm "정말로 '${del_pkg}' 패키지를 삭제하시겠습니까?"; then
                    if [[ "$PKG_MANAGER" == "brew" ]]; then
                        with_normal_term brew uninstall "$del_pkg"
                    else
                        with_privileged_term "$PKG_MANAGER" remove -y "$del_pkg"
                    fi
                    PKG_TOTAL_INSTALLED=0
                    PKG_LOADED=false
                    STATUS_MSG="'${del_pkg}' 삭제 작업이 완료되었습니다."
                fi
            fi
            ;;
        a)
            if prompt_confirm "불필요한 의존성 패키지 및 캐시를 정리하시겠습니까?"; then
                if [[ "$PKG_MANAGER" == "brew" ]]; then
                    with_normal_term brew cleanup
                    PKG_TOTAL_INSTALLED=0
                    PKG_LOADED=false
                    STATUS_MSG="Homebrew 캐시 정리를 완료했습니다."
                elif [[ "$PKG_MANAGER" == "apt" ]]; then
                    if ensure_sudo; then
                        with_normal_term run_privileged_sh "apt autoremove -y && apt autoclean"
                        PKG_TOTAL_INSTALLED=0
                        PKG_LOADED=false
                        STATUS_MSG="불필요 패키지 및 캐시 정리를 완료했습니다."
                    fi
                else
                    with_privileged_term "$PKG_MANAGER" autoremove -y
                    PKG_LOADED=false
                fi
            fi
            ;;
        ENTER)
            if [[ -n "$target" ]]; then
                if [[ "$PKG_MANAGER" == "brew" ]]; then
                    with_normal_term brew info "$target"
                else
                    with_normal_term bash -c "echo '=== [${target} 패키지 상세 정보] ==='; apt show '$target' 2>/dev/null || dpkg -s '$target' 2>/dev/null"
                fi
            fi
            ;;
    esac
}
