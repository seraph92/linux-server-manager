// [7] 시스템 보안 감사 및 취약점 점수 산출 탭 모듈
use std::os::unix::fs::PermissionsExt;

use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Gauge, Paragraph};
use ratatui::Frame;

use crate::i18n::{is_ko, tr};
use crate::sys::{contains_ci, hostname, is_macos, run_cmd, run_shell};
use crate::tabs::{PendingAction, TabNavKey};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FindingLevel {
    Ok,
    Warn,
    Crit,
    Info,
}

#[derive(Debug, Clone)]
pub struct SecurityFinding {
    pub level: FindingLevel,
    pub message: String,
}

pub struct SecurityTab {
    pub score: u16,
    pub findings: Vec<SecurityFinding>,
    pub active_sessions: Vec<String>,
    pub checked_at: String,
    pub loaded: bool,
}

impl Default for SecurityTab {
    fn default() -> Self {
        Self::new()
    }
}

impl SecurityTab {
    pub fn new() -> Self {
        Self {
            score: 100,
            findings: Vec::new(),
            active_sessions: Vec::new(),
            checked_at: String::new(),
            loaded: false,
        }
    }

    pub fn run_checks(&mut self, force: bool) {
        if self.loaded && !force {
            return;
        }
        self.score = 100;
        self.findings.clear();
        self.checked_at = crate::sys::now_hms();

        if is_macos() {
            // 1. SIP
            let sip = run_cmd("csrutil", &["status"]).unwrap_or_default();
            if contains_ci(&sip, "enabled") {
                self.push(
                    FindingLevel::Ok,
                    tr(
                        "SIP (System Integrity Protection) Enabled",
                        "SIP (System Integrity Protection) 활성화됨",
                    ),
                    0,
                );
            } else {
                let msg = if is_ko() {
                    format!(
                        "SIP (System Integrity Protection) 비활성화됨: {}",
                        sip.trim()
                    )
                } else {
                    format!("SIP (System Integrity Protection) Disabled: {}", sip.trim())
                };
                self.push(FindingLevel::Crit, &msg, 25);
            }

            // 2. FileVault
            let fv = run_cmd("fdesetup", &["status"]).unwrap_or_default();
            if contains_ci(&fv, "On") {
                self.push(
                    FindingLevel::Ok,
                    tr(
                        "FileVault Full Disk Encryption Enabled",
                        "FileVault 디스크 전체 암호화 활성화됨",
                    ),
                    0,
                );
            } else {
                let msg = if is_ko() {
                    format!("FileVault 디스크 암호화가 꺼져 있습니다 ({})", fv.trim())
                } else {
                    format!("FileVault Disk Encryption is OFF ({})", fv.trim())
                };
                self.push(FindingLevel::Warn, &msg, 20);
            }

            // 3. Gatekeeper
            let gk = run_cmd("spctl", &["--status"]).unwrap_or_default();
            if contains_ci(&gk, "enabled") {
                self.push(
                    FindingLevel::Ok,
                    tr(
                        "Gatekeeper App Execution Security Enabled",
                        "Gatekeeper 앱 실행 보안 검사 활성화됨",
                    ),
                    0,
                );
            } else {
                self.push(
                    FindingLevel::Warn,
                    tr(
                        "Gatekeeper is disabled",
                        "Gatekeeper가 비활성화되어 있습니다",
                    ),
                    15,
                );
            }

            // 4. App Firewall
            let fw = run_cmd(
                "/usr/libexec/ApplicationFirewall/socketfilterfw",
                &["--getglobalstate"],
            )
            .unwrap_or_default();
            if contains_ci(&fw, "enabled") {
                self.push(
                    FindingLevel::Ok,
                    tr(
                        "macOS Application Firewall Enabled",
                        "macOS 응용 프로그램 방화벽 활성화됨",
                    ),
                    0,
                );
            } else {
                self.push(
                    FindingLevel::Warn,
                    tr(
                        "macOS Application Firewall is disabled",
                        "macOS 응용 프로그램 방화벽이 비활성 상태입니다",
                    ),
                    15,
                );
            }

            // 5. Admin Group
            let admins = run_shell("dscl . -read /Groups/admin GroupMembership 2>/dev/null | sed 's/^GroupMembership: //'")
                .unwrap_or_default();
            let admin_msg = if is_ko() {
                format!("macOS 관리자(admin) 그룹 계정: {}", admins.trim())
            } else {
                format!("macOS admin group members: {}", admins.trim())
            };
            self.push(FindingLevel::Info, &admin_msg, 0);

            // 6. SSH
            let ssh_on = run_cmd("launchctl", &["list", "com.openssh.sshd"])
                .map(|s| !s.trim().is_empty())
                .unwrap_or(false);
            if ssh_on {
                self.push(
                    FindingLevel::Info,
                    tr(
                        "Remote Login (SSH) daemon is enabled",
                        "원격 로그인(SSH) 데몬이 활성화되어 있습니다",
                    ),
                    0,
                );
            } else {
                self.push(
                    FindingLevel::Ok,
                    tr(
                        "Remote Login (SSH) daemon is disabled",
                        "원격 로그인(SSH) 데몬 비활성 상태",
                    ),
                    0,
                );
            }
        } else {
            // Linux 보안 점검
            let passwd = std::fs::read_to_string("/etc/passwd").unwrap_or_default();
            let uid0: Vec<&str> = passwd
                .lines()
                .filter_map(|l| {
                    let cols: Vec<&str> = l.split(':').collect();
                    if cols.get(2) == Some(&"0") {
                        Some(cols[0])
                    } else {
                        None
                    }
                })
                .collect();
            if uid0 == vec!["root"] {
                self.push(
                    FindingLevel::Ok,
                    tr(
                        "UID 0 superuser check: only 'root' exists",
                        "UID 0 슈퍼유저 계정 점검: 오직 'root'만 존재",
                    ),
                    0,
                );
            } else {
                let msg = if is_ko() {
                    format!(
                        "UID 0 슈퍼유저 계정 점검: root 외 계정 발견 ({})",
                        uid0.join(" ")
                    )
                } else {
                    format!(
                        "UID 0 superuser check: non-root accounts found ({})",
                        uid0.join(" ")
                    )
                };
                self.push(FindingLevel::Crit, &msg, 25);
            }

            let sudoers = run_shell(
                "awk -F: '/^(sudo|wheel):/{print $4}' /etc/group 2>/dev/null | tr '\\n' ' '",
            )
            .unwrap_or_default();
            let sudo_msg = if is_ko() {
                format!("관리자(sudo/wheel) 그룹 소속 계정: {}", sudoers.trim())
            } else {
                format!("Admin (sudo/wheel) group members: {}", sudoers.trim())
            };
            self.push(FindingLevel::Info, &sudo_msg, 0);

            if let Ok(sshd) = std::fs::read_to_string("/etc/ssh/sshd_config") {
                let root_login = find_sshd_opt(&sshd, "PermitRootLogin");
                let pass_auth = find_sshd_opt(&sshd, "PasswordAuthentication");
                let empty_pass = find_sshd_opt(&sshd, "PermitEmptyPasswords");

                if matches!(
                    root_login.as_deref(),
                    Some("no") | Some("prohibit-password")
                ) {
                    self.push(
                        FindingLevel::Ok,
                        tr(
                            "SSH Root direct password login restricted",
                            "SSH Root 직접 패스워드 로그인 제한됨",
                        ),
                        0,
                    );
                } else {
                    self.push(
                        FindingLevel::Warn,
                        tr(
                            "SSH Root login setting needs review",
                            "SSH Root 로그인 설정 확인 필요",
                        ),
                        15,
                    );
                }
                if pass_auth.as_deref() == Some("no") {
                    self.push(
                        FindingLevel::Ok,
                        tr(
                            "SSH password authentication disabled (key-only)",
                            "SSH 패스워드 인증 비활성화됨 (키 기반 전용)",
                        ),
                        0,
                    );
                } else {
                    self.push(
                        FindingLevel::Warn,
                        tr(
                            "SSH password authentication is allowed",
                            "SSH 패스워드 인증이 허용되어 있습니다",
                        ),
                        10,
                    );
                }
                if empty_pass.as_deref() == Some("yes") {
                    self.push(
                        FindingLevel::Crit,
                        tr(
                            "SSH empty password login allowed",
                            "SSH 빈 패스워드 로그인이 허용됨",
                        ),
                        25,
                    );
                } else {
                    self.push(
                        FindingLevel::Ok,
                        tr(
                            "SSH empty password login blocked",
                            "SSH 빈 패스워드 로그인 차단됨",
                        ),
                        0,
                    );
                }
            } else {
                self.push(
                    FindingLevel::Info,
                    tr(
                        "SSH config (/etc/ssh/sshd_config) not found or unreadable",
                        "SSH 데몬 설정 파일(/etc/ssh/sshd_config) 미설치 또는 읽기 권한 없음",
                    ),
                    0,
                );
            }

            // /etc/passwd, /etc/shadow 권한
            if let Ok(meta) = std::fs::metadata("/etc/passwd") {
                let mode = meta.permissions().mode() & 0o777;
                if mode <= 0o644 {
                    self.push(
                        FindingLevel::Ok,
                        &format!(
                            "{} ({:o})",
                            tr(
                                "/etc/passwd permissions secure",
                                "/etc/passwd 파일 권한 안전"
                            ),
                            mode
                        ),
                        0,
                    );
                } else {
                    self.push(
                        FindingLevel::Crit,
                        &format!(
                            "{} ({:o})",
                            tr(
                                "/etc/passwd permissions too open",
                                "/etc/passwd 파일 권한 과다"
                            ),
                            mode
                        ),
                        15,
                    );
                }
            }
            if let Ok(meta) = std::fs::metadata("/etc/shadow") {
                let mode = meta.permissions().mode() & 0o777;
                if mode <= 0o640 {
                    self.push(
                        FindingLevel::Ok,
                        &format!(
                            "{} ({:o})",
                            tr(
                                "/etc/shadow permissions secure",
                                "/etc/shadow 파일 권한 안전"
                            ),
                            mode
                        ),
                        0,
                    );
                } else {
                    self.push(
                        FindingLevel::Crit,
                        &format!(
                            "{} ({:o})",
                            tr(
                                "/etc/shadow permissions too open",
                                "/etc/shadow 파일 권한 과다"
                            ),
                            mode
                        ),
                        20,
                    );
                }
            }

            let fw_on = run_shell("(systemctl is-active --quiet ufw || systemctl is-active --quiet firewalld) 2>/dev/null && echo ok")
                .map(|s| s.trim() == "ok")
                .unwrap_or(false);
            if fw_on {
                self.push(
                    FindingLevel::Ok,
                    tr(
                        "Host firewall service (ufw/firewalld) active",
                        "호스트 방화벽 서비스(ufw/firewalld) 실행 중",
                    ),
                    0,
                );
            } else {
                self.push(
                    FindingLevel::Warn,
                    tr(
                        "Host firewall service (ufw/firewalld) inactive",
                        "호스트 방화벽 서비스(ufw/firewalld) 비활성 상태",
                    ),
                    15,
                );
            }

            let fail_cnt: usize = run_shell(
                "journalctl -u ssh -u sshd --since '24 hours ago' --no-pager 2>/dev/null | grep -ciE 'Failed password|Invalid user' || echo 0",
            )
            .and_then(|s| s.trim().parse().ok())
            .unwrap_or(0);
            if fail_cnt == 0 {
                self.push(
                    FindingLevel::Ok,
                    tr(
                        "No failed SSH logins in last 24h (0)",
                        "최근 24시간 내 SSH 로그인 실패 없음 (0건)",
                    ),
                    0,
                );
            } else if fail_cnt < 20 {
                let msg = if is_ko() {
                    format!("최근 24시간 내 SSH 로그인 실패 {}건 감지", fail_cnt)
                } else {
                    format!("Detected {} failed SSH logins in last 24h", fail_cnt)
                };
                self.push(FindingLevel::Warn, &msg, 0);
            } else {
                let msg = if is_ko() {
                    format!("최근 24시간 내 다수 SSH 로그인 실패({}건) 감지!", fail_cnt)
                } else {
                    format!(
                        "High number of failed SSH logins ({}) in last 24h!",
                        fail_cnt
                    )
                };
                self.push(FindingLevel::Crit, &msg, 10);
            }
        }

        self.active_sessions = run_cmd("who", &[])
            .map(|s| s.lines().take(4).map(|l| l.to_string()).collect())
            .unwrap_or_default();
        self.loaded = true;
    }

    fn push(&mut self, level: FindingLevel, msg: &str, penalty: u16) {
        self.score = self.score.saturating_sub(penalty);
        self.findings.push(SecurityFinding {
            level,
            message: msg.to_string(),
        });
    }

    pub fn handle_key(&mut self, key: TabNavKey) -> PendingAction {
        match key {
            TabNavKey::Char('r') | TabNavKey::Char('R') => {
                self.loaded = false;
                self.run_checks(true);
                PendingAction::Status(
                    tr(
                        "Re-ran security audit checks.",
                        "보안 감사 점검을 다시 수행했습니다.",
                    )
                    .to_string(),
                )
            }
            TabNavKey::Char('u') => {
                let script = if is_macos() {
                    format!(
                        "echo '=== {} ==='; last -15 2>/dev/null",
                        tr(
                            "[Recent Logins (last -15)]",
                            "[최근 로그인 이력 (last -15)]"
                        )
                    )
                } else {
                    format!(
                        "echo '=== {} ==='; last -n 15 2>/dev/null; echo ''; echo '=== {} ==='; journalctl -t sshd -t sudo --no-pager -n 30 2>/dev/null | grep -iE 'fail|invalid|error|sudo' || tail -n 25 /var/log/auth.log 2>/dev/null",
                        tr("[Recent Successful Logins (last -n 15)]", "[최근 로그인 성공 (last -n 15)]"),
                        tr("[Recent Auth Failures]", "[최근 인증 실패 로그]")
                    )
                };
                PendingAction::RunExternal {
                    script,
                    privileged: false,
                    reload_active_tab: false,
                    status_after: None,
                }
            }
            TabNavKey::Char('f') => {
                let script = if is_macos() {
                    format!(
                        "echo '=== {} ==='; find /usr/bin /usr/sbin -perm -4000 2>/dev/null | head -n 25",
                        tr("[Key SUID Binaries (/usr/bin, /usr/sbin)]", "[주요 SUID 바이너리 (/usr/bin, /usr/sbin)]")
                    )
                } else {
                    format!(
                        "echo '=== {} ==='; find /etc -maxdepth 2 -perm -0002 -type f 2>/dev/null || echo 'None'; echo ''; echo '=== {} ==='; find /usr/bin /usr/sbin -perm -4000 -user root 2>/dev/null | head -n 25",
                        tr("[1. World-Writable Files in /etc]", "[1. /etc 내 World-Writable 파일]"),
                        tr("[2. SUID root Binaries]", "[2. SUID root 바이너리]")
                    )
                };
                PendingAction::NeedSudoThen(Box::new(PendingAction::RunExternal {
                    script,
                    privileged: true,
                    reload_active_tab: false,
                    status_after: None,
                }))
            }
            TabNavKey::Char('w') => {
                self.run_checks(false);
                let ts = chrono::Local::now().format("%Y%m%d-%H%M%S");
                let fname = format!("security-report-{}.txt", ts);
                let mut body = if is_ko() {
                    format!(
                        "====================================================\n\
                         LSM/MSM 보안 감사 리포트\n\
                         호스트: {} | 생성일시: {}\n\
                         종합 보안 점수: {} / 100\n\
                         ====================================================\n\n",
                        hostname(),
                        chrono::Local::now().format("%Y-%m-%d %H:%M:%S"),
                        self.score
                    )
                } else {
                    format!(
                        "====================================================\n\
                         LSM/MSM Security Audit Report\n\
                         Host: {} | Generated: {}\n\
                         Overall Security Score: {} / 100\n\
                         ====================================================\n\n",
                        hostname(),
                        chrono::Local::now().format("%Y-%m-%d %H:%M:%S"),
                        self.score
                    )
                };
                for item in &self.findings {
                    body.push_str(&format!("• {} {}\n", badge_text(item.level), item.message));
                }
                match std::fs::write(&fname, body) {
                    Ok(_) => PendingAction::Status(format!(
                        "{}: {}",
                        tr("Security report saved", "보안 점검 리포트가 저장되었습니다"),
                        fname
                    )),
                    Err(e) => PendingAction::Status(format!(
                        "{}: {}",
                        tr("Failed to save report", "리포트 저장 실패"),
                        e
                    )),
                }
            }
            _ => PendingAction::None,
        }
    }

    pub fn render(&mut self, f: &mut Frame, area: Rect) -> Option<Rect> {
        self.run_checks(false);
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(4),
                Constraint::Min(6),
                Constraint::Length(6),
            ])
            .split(area);

        let score_col = if self.score >= 80 {
            Color::Green
        } else if self.score >= 60 {
            Color::Yellow
        } else {
            Color::Red
        };
        let gauge_block = Block::default()
            .title(if is_ko() {
                format!(
                    " 시스템 보안 감사 및 취약점 점검 (점수: {}/100, 점검시각: {}) ",
                    self.score, self.checked_at
                )
            } else {
                format!(
                    " System Security Audit & Hardening (Score: {}/100, Checked: {}) ",
                    self.score, self.checked_at
                )
            })
            .borders(Borders::ALL)
            .border_style(Style::default().fg(Color::DarkGray));
        let inner = gauge_block.inner(chunks[0]);
        f.render_widget(gauge_block, chunks[0]);
        let g = Gauge::default()
            .gauge_style(Style::default().fg(score_col).bg(Color::DarkGray))
            .percent(self.score.min(100))
            .label(if is_ko() {
                format!("종합 보안 지수: {} / 100", self.score)
            } else {
                format!("Overall Security Score: {} / 100", self.score)
            });
        f.render_widget(g, inner);

        let lines: Vec<Line> = self
            .findings
            .iter()
            .map(|item| {
                let (badge, col) = match item.level {
                    FindingLevel::Ok => (tr("[OK]  ", "[양호]"), Color::Green),
                    FindingLevel::Warn => (tr("[WARN]", "[주의]"), Color::Yellow),
                    FindingLevel::Crit => (tr("[CRIT]", "[취약]"), Color::Red),
                    FindingLevel::Info => (tr("[INFO]", "[정보]"), Color::Cyan),
                };
                Line::from(vec![
                    Span::raw(" • "),
                    Span::styled(badge, Style::default().fg(col).add_modifier(Modifier::BOLD)),
                    Span::raw(format!(" {}", item.message)),
                ])
            })
            .collect();
        f.render_widget(
            Paragraph::new(lines).block(
                Block::default()
                    .title(tr(" Audit Findings ", " 점검 항목 상세 "))
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(Color::DarkGray)),
            ),
            chunks[1],
        );

        let sess_lines: Vec<Line> = if self.active_sessions.is_empty() {
            vec![Line::from(Span::styled(
                tr(
                    " (No active TTY/PTS login sessions)",
                    " (현재 활성화된 로그인 세션이 없습니다)",
                ),
                Style::default().fg(Color::DarkGray),
            ))]
        } else {
            self.active_sessions
                .iter()
                .map(|s| {
                    Line::from(Span::styled(
                        format!(" 👤 {}", s),
                        Style::default().fg(Color::Cyan),
                    ))
                })
                .collect()
        };
        f.render_widget(
            Paragraph::new(sess_lines).block(
                Block::default()
                    .title(tr(
                        " Active Sessions ",
                        " 현재 접속 중인 세션 (Active Sessions) ",
                    ))
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(Color::DarkGray)),
            ),
            chunks[2],
        );
        None
    }

    pub fn snapshot_lines(&mut self) -> Vec<String> {
        self.run_checks(true);
        let mut out = vec![if is_ko() {
            format!("━━ [7] 시스템 보안 감사 (종합 점수: {}/100) ━━", self.score)
        } else {
            format!(
                "━━ [7] Security Audit (Overall Score: {}/100) ━━",
                self.score
            )
        }];
        for item in &self.findings {
            out.push(format!("  • {} {}", badge_text(item.level), item.message));
        }
        out
    }
}

fn badge_text(lvl: FindingLevel) -> &'static str {
    match lvl {
        FindingLevel::Ok => tr("[OK]", "[양호]"),
        FindingLevel::Warn => tr("[WARN]", "[주의]"),
        FindingLevel::Crit => tr("[CRIT]", "[취약]"),
        FindingLevel::Info => tr("[INFO]", "[정보]"),
    }
}

fn find_sshd_opt(content: &str, key: &str) -> Option<String> {
    let key_low = key.to_lowercase();
    let mut found = None;
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut cols = trimmed.split_whitespace();
        if let (Some(k), Some(v)) = (cols.next(), cols.next()) {
            if k.to_lowercase() == key_low {
                found = Some(v.to_lowercase());
            }
        }
    }
    found
}
