#!/usr/bin/env bash
# modules/security.sh - Tab 6: System Security Audit & Hardening Check

SEC_SCORE=100
declare -a SEC_FINDINGS=()

badge_ok()   { printf "${C_GREEN}[양호]${C_RESET}"; }
badge_warn() { printf "${C_YELLOW}[주의]${C_RESET}"; }
badge_crit() { printf "${C_RED}[취약]${C_RESET}"; }
badge_info() { printf "${C_CYAN}[정보]${C_RESET}"; }

run_security_checks() {
    SEC_SCORE=100
    SEC_FINDINGS=()

    if is_macos; then
        # 1. System Integrity Protection (SIP)
        local sip_st
        sip_st=$(csrutil status 2>/dev/null || echo "")
        if contains_ci "$sip_st" "enabled"; then
            SEC_FINDINGS+=("$(badge_ok) SIP (System Integrity Protection) 활성화됨")
        else
            SEC_SCORE=$(( SEC_SCORE - 25 ))
            SEC_FINDINGS+=("$(badge_crit) SIP (System Integrity Protection) 비활성화됨: ${sip_st:-확인 불가}")
        fi

        # 2. FileVault Disk Encryption
        local fv_st
        fv_st=$(fdesetup status 2>/dev/null || echo "")
        if contains_ci "$fv_st" "On"; then
            SEC_FINDINGS+=("$(badge_ok) FileVault 디스크 전체 암호화 활성화됨")
        else
            SEC_SCORE=$(( SEC_SCORE - 20 ))
            SEC_FINDINGS+=("$(badge_warn) FileVault 디스크 암호화가 꺼져 있습니다 (${fv_st:-확인 불가})")
        fi

        # 3. Gatekeeper
        local gk_st
        gk_st=$(spctl --status 2>/dev/null || echo "")
        if contains_ci "$gk_st" "enabled"; then
            SEC_FINDINGS+=("$(badge_ok) Gatekeeper 앱 실행 보안 검사 활성화됨")
        else
            SEC_SCORE=$(( SEC_SCORE - 15 ))
            SEC_FINDINGS+=("$(badge_warn) Gatekeeper가 비활성화되어 있습니다")
        fi

        # 4. Application Firewall
        local fw_st
        fw_st=$(/usr/libexec/ApplicationFirewall/socketfilterfw --getglobalstate 2>/dev/null || echo "")
        if contains_ci "$fw_st" "enabled"; then
            SEC_FINDINGS+=("$(badge_ok) macOS 응용 프로그램 방화벽 활성화됨")
        else
            SEC_SCORE=$(( SEC_SCORE - 15 ))
            SEC_FINDINGS+=("$(badge_warn) macOS 응용 프로그램 방화벽이 비활성 상태입니다")
        fi

        # 5. Admin Group Members
        local admins
        admins=$(dscl . -read /Groups/admin GroupMembership 2>/dev/null | sed 's/^GroupMembership: //')
        SEC_FINDINGS+=("$(badge_info) macOS 관리자(admin) 그룹 계정: ${C_YELLOW}${admins:-확인 불가}${C_RESET}")

        # 6. Remote Login (SSH)
        if launchctl list com.openssh.sshd >/dev/null 2>&1; then
            SEC_FINDINGS+=("$(badge_info) 원격 로그인(SSH) 데몬이 활성화되어 있습니다")
        else
            SEC_FINDINGS+=("$(badge_ok) 원격 로그인(SSH) 데몬 비활성 상태")
        fi

        (( SEC_SCORE < 0 )) && SEC_SCORE=0
        return
    fi

    # Linux Security Checks
    # 1. UID 0 accounts check
    local uid0_users
    uid0_users=$(awk -F: '$3 == 0 {print $1}' /etc/passwd | tr '\n' ' ')
    if [[ "$uid0_users" == "root " ]]; then
        SEC_FINDINGS+=("$(badge_ok) UID 0 슈퍼유저 계정 점검: 오직 'root'만 존재합니다.")
    else
        SEC_SCORE=$(( SEC_SCORE - 25 ))
        SEC_FINDINGS+=("$(badge_crit) UID 0 슈퍼유저 계정 점검: root 외 계정 발견 (${uid0_users})")
    fi

    # 2. Sudoers group members
    local sudo_users
    sudo_users=$(awk -F: '/^(sudo|wheel):/{print $4}' /etc/group | tr '\n' ' ')
    SEC_FINDINGS+=("$(badge_info) 관리자(sudo/wheel) 그룹 소속 계정: ${C_YELLOW}${sudo_users:-없음}${C_RESET}")

    # 3. Login shell accounts (UID >= 1000)
    local login_users
    login_users=$(awk -F: '$3 >= 1000 && $1 != "nobody" && $7 !~ /(nologin|false)/ {print $1}' /etc/passwd | tr '\n' ' ')
    SEC_FINDINGS+=("$(badge_info) 셸 로그인 가능 일반 계정(UID>=1000): ${C_CYAN}${login_users:-없음}${C_RESET}")

    # 4. SSH configuration checks
    if [[ -r /etc/ssh/sshd_config ]]; then
        local root_login pass_auth empty_pass
        root_login=$( grep -iE '^[[:space:]]*PermitRootLogin' /etc/ssh/sshd_config /etc/ssh/sshd_config.d/*.conf 2>/dev/null | tail -n 1 | awk '{print $2}' )
        pass_auth=$( grep -iE '^[[:space:]]*PasswordAuthentication' /etc/ssh/sshd_config /etc/ssh/sshd_config.d/*.conf 2>/dev/null | tail -n 1 | awk '{print $2}' )
        empty_pass=$( grep -iE '^[[:space:]]*PermitEmptyPasswords' /etc/ssh/sshd_config /etc/ssh/sshd_config.d/*.conf 2>/dev/null | tail -n 1 | awk '{print $2}' )

        local root_l pass_l empty_l
        root_l=$(to_lower "$root_login")
        pass_l=$(to_lower "$pass_auth")
        empty_l=$(to_lower "$empty_pass")

        if [[ "$root_l" == "no" || "$root_l" == "prohibit-password" ]]; then
            SEC_FINDINGS+=("$(badge_ok) SSH Root 직접 패스워드 로그인 제한됨 (PermitRootLogin: ${root_login:-prohibit-password})")
        else
            SEC_SCORE=$(( SEC_SCORE - 15 ))
            SEC_FINDINGS+=("$(badge_warn) SSH Root 로그인 설정 확인 필요 (PermitRootLogin: ${root_login:-기본값(prohibit-password)})")
        fi

        if [[ "$pass_l" == "no" ]]; then
            SEC_FINDINGS+=("$(badge_ok) SSH 패스워드 인증 비활성화됨 (키 기반 인증 전용)")
        else
            SEC_SCORE=$(( SEC_SCORE - 10 ))
            SEC_FINDINGS+=("$(badge_warn) SSH 패스워드 인증이 허용되어 있습니다 (Brute-force 방어를 위해 키 인증 권장)")
        fi

        if [[ "$empty_l" == "yes" ]]; then
            SEC_SCORE=$(( SEC_SCORE - 25 ))
            SEC_FINDINGS+=("$(badge_crit) SSH 빈 패스워드 로그인이 허용되어 있습니다 (PermitEmptyPasswords yes)")
        else
            SEC_FINDINGS+=("$(badge_ok) SSH 빈 패스워드 로그인 차단됨")
        fi
    else
        SEC_FINDINGS+=("$(badge_info) SSH 데몬 설정 파일(/etc/ssh/sshd_config) 미설치 또는 읽기 권한 없음")
    fi

    # 5. Critical file permissions
    local p_passwd p_shadow
    p_passwd=$(get_file_perms /etc/passwd || echo 644)
    p_shadow=$(get_file_perms /etc/shadow || echo 640)

    if (( p_passwd <= 644 )); then
        SEC_FINDINGS+=("$(badge_ok) /etc/passwd 파일 권한 안전 (${p_passwd})")
    else
        SEC_SCORE=$(( SEC_SCORE - 15 ))
        SEC_FINDINGS+=("$(badge_crit) /etc/passwd 파일 권한 과다 (${p_passwd} -> 644 권장)")
    fi

    if (( p_shadow <= 640 )); then
        SEC_FINDINGS+=("$(badge_ok) /etc/shadow 파일 권한 안전 (${p_shadow})")
    else
        SEC_SCORE=$(( SEC_SCORE - 20 ))
        SEC_FINDINGS+=("$(badge_crit) /etc/shadow 파일 권한 과다 (${p_shadow} -> 640 이하 권장)")
    fi

    # 6. Firewall & Unattended upgrades check
    if systemctl is-active --quiet ufw 2>/dev/null || systemctl is-active --quiet firewalld 2>/dev/null; then
        SEC_FINDINGS+=("$(badge_ok) 호스트 방화벽 서비스(ufw/firewalld)가 실행 중입니다.")
    else
        SEC_SCORE=$(( SEC_SCORE - 15 ))
        SEC_FINDINGS+=("$(badge_warn) 호스트 방화벽 서비스(ufw/firewalld)가 비활성 상태입니다.")
    fi

    # 7. Recent failed SSH / auth attempts in journal
    local fail_cnt
    fail_cnt=$(journalctl -u ssh -u sshd --since "24 hours ago" --no-pager 2>/dev/null | grep -ciE "Failed password|Invalid user" || true)
    if (( fail_cnt == 0 )); then
        SEC_FINDINGS+=("$(badge_ok) 최근 24시간 내 SSH 로그인 실패(Brute-force 징후) 없음 (0건)")
    elif (( fail_cnt < 20 )); then
        SEC_FINDINGS+=("$(badge_warn) 최근 24시간 내 SSH 로그인 실패 ${fail_cnt}건 감지됨")
    else
        SEC_SCORE=$(( SEC_SCORE - 10 ))
        SEC_FINDINGS+=("$(badge_crit) 최근 24시간 내 다수의 SSH 로그인 실패(${fail_cnt}건) 감지! (u키로 상세 확인)")
    fi

    (( SEC_SCORE < 0 )) && SEC_SCORE=0
}

render_security_tab() {
    run_security_checks

    draw_section_header "시스템 보안 감사 및 취약점 점검 (Security Audit)" "보안 점수: ${SEC_SCORE}/100"
    buf_line " ${C_BOLD}종합 보안 지수:${C_RESET} $(render_bar "$SEC_SCORE" 35)  │ 점검 시각: $(date '+%H:%M:%S')"
    draw_hr "─" "$C_GRAY"

    for item in "${SEC_FINDINGS[@]}"; do
        buf_line " • ${item}"
    done

    draw_section_header "현재 접속 중인 세션 및 최근 로그인 (Active Sessions)"
    local who_out
    who_out=$(who 2>/dev/null | head -n 3)
    if [[ -z "$who_out" ]]; then
        buf_line " ${C_GRAY}(현재 활성화된 TTY/PTS 로그인 세션이 없습니다)${C_RESET}"
    else
        while IFS= read -r wline; do
            buf_line " ${C_CYAN}👤 ${wline}${C_RESET}"
        done <<< "$who_out"
    fi

    draw_bottom_bar "${C_CYAN}[u]${C_WHITE}로그인/실패이력상세 ${C_CYAN}[f]${C_WHITE}SUID및권한심층감사 ${C_CYAN}[w]${C_WHITE}보안리포트파일저장 ${C_CYAN}[r]${C_WHITE}재점검"
    buf_flush
}

handle_security_key() {
    local key="$1"
    case "$key" in
        u)
            with_normal_term bash -c "echo '=== [최근 로그인 성공 이력 (last -n 15)] ==='; last -n 15 2>/dev/null; echo ''; echo '=== [최근 인증 실패 로그 (journalctl / auth.log)] ==='; journalctl -t sshd -t sudo --no-pager -n 30 2>/dev/null | grep -iE 'fail|invalid|error|sudo' || tail -n 25 /var/log/auth.log 2>/dev/null"
            ;;
        f)
            if ensure_sudo; then
                with_normal_term run_privileged_sh "echo '=== [1. /etc 내 World-Writable(누구나 수정 가능한) 위험 파일 검색] ==='; find /etc -maxdepth 2 -perm -0002 -type f 2>/dev/null || echo '발견되지 않음'; echo ''; echo '=== [2. 주요 SUID root 바이너리 목록 (상위 25개)] ==='; find /usr/bin /usr/sbin -perm -4000 -user root 2>/dev/null | head -n 25; echo ''; echo '=== [3. 패스워드 미설정/잠금 계정 확인 (/etc/shadow)] ==='; awk -F: '(\$2 == \"\" || \$2 == \"!\") {print \$1, \$2}' /etc/shadow 2>/dev/null | head -n 20"
            fi
            ;;
        w)
            local report_file="${BASE_DIR}/security-report-$(date +%Y%m%d-%H%M%S).txt"
            {
                echo "===================================================="
                echo " Linux Server Manager (LSM) 보안 감사 리포트"
                echo " 호스트: $(hostname) | 생성일시: $(date '+%Y-%m-%d %H:%M:%S')"
                echo " 종합 보안 점수: ${SEC_SCORE} / 100"
                echo "===================================================="
                echo ""
                for item in "${SEC_FINDINGS[@]}"; do
                    printf "• %b\n" "$item" | strip_ansi
                done
                echo ""
                echo "=== [열린 포트 목록 (ss -tuln)] ==="
                ss -tuln 2>/dev/null
            } > "$report_file"
            STATUS_MSG="보안 점검 리포트가 저장되었습니다: $(basename "$report_file")"
            ;;
    esac
}
