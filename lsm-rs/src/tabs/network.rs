// [4] 네트워크 열린 포트, TCP 연결 상태 및 방화벽(PF/AppFW/UFW) 관리 탭 모듈
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph, Row, Table, TableState};
use ratatui::Frame;

use crate::i18n::{is_ko, tr};
use crate::sudo::SudoManager;
use crate::sys::{command_exists, contains_ci, fit_width, is_macos, run_cmd, run_shell};
use crate::tabs::{clamp_cursor, move_cursor, DialogKind, PendingAction, TabNavKey};

#[derive(Debug, Clone)]
pub struct PortEntry {
    pub proto: String,
    pub state: String,
    pub laddr: String,
    pub raddr: String,
    pub proc_info: String,
}

pub struct NetworkTab {
    pub cursor: usize,
    pub filter: String,
    pub loaded: bool,
    pub listen_cnt: usize,
    pub est_cnt: usize,
    pub tw_cnt: usize,
    pub cw_cnt: usize,
    pub fw_badge: String,
    pub items: Vec<PortEntry>,
}

impl Default for NetworkTab {
    fn default() -> Self {
        Self::new()
    }
}

impl NetworkTab {
    pub fn new() -> Self {
        Self {
            cursor: 0,
            filter: String::new(),
            loaded: false,
            listen_cnt: 0,
            est_cnt: 0,
            tw_cnt: 0,
            cw_cnt: 0,
            fw_badge: String::new(),
            items: Vec::new(),
        }
    }

    pub fn load(&mut self, sudo: &mut SudoManager, force: bool) {
        if self.loaded && !force {
            clamp_cursor(&mut self.cursor, self.items.len());
            return;
        }
        self.items.clear();

        if is_macos() {
            let out = if sudo.has_access() {
                sudo.run_privileged("lsof", &["-iTCP", "-sTCP:LISTEN", "-nP"])
                    .ok()
                    .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
            } else {
                run_cmd("lsof", &["-iTCP", "-sTCP:LISTEN", "-nP"])
            };
            if let Some(txt) = out {
                for line in txt.lines().skip(1) {
                    let cols: Vec<&str> = line.split_whitespace().collect();
                    if cols.len() < 9 {
                        continue;
                    }
                    let cmd = cols[0];
                    let pid = cols[1];
                    let name = cols[8];
                    let entry = PortEntry {
                        proto: "tcp".to_string(),
                        state: "LISTEN".to_string(),
                        laddr: name.to_string(),
                        raddr: "*".to_string(),
                        proc_info: format!("{}(pid:{})", cmd, pid),
                    };
                    let joined = format!("{} {} {}", entry.proto, entry.laddr, entry.proc_info);
                    if contains_ci(&joined, &self.filter) {
                        self.items.push(entry);
                    }
                }
            }
        } else {
            let out = if sudo.has_access() {
                sudo.run_privileged("ss", &["-tulnp"])
                    .ok()
                    .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
            } else {
                run_cmd("ss", &["-tulnp"])
            };
            if let Some(txt) = out {
                for line in txt.lines().skip(1) {
                    let cols: Vec<&str> = line.split_whitespace().collect();
                    if cols.len() < 5 {
                        continue;
                    }
                    let entry = PortEntry {
                        proto: cols[0].to_string(),
                        state: cols[1].to_string(),
                        laddr: cols[4].to_string(),
                        raddr: cols.get(5).copied().unwrap_or("*").to_string(),
                        proc_info: cols
                            .get(6)
                            .copied()
                            .unwrap_or(tr("sudo req ([A])", "권한필요(A키:sudo인증)"))
                            .to_string(),
                    };
                    let joined = format!(
                        "{} {} {} {}",
                        entry.proto, entry.laddr, entry.raddr, entry.proc_info
                    );
                    if contains_ci(&joined, &self.filter) {
                        self.items.push(entry);
                    }
                }
            }
        }

        // TCP 상태 카운트
        self.listen_cnt = 0;
        self.est_cnt = 0;
        self.tw_cnt = 0;
        self.cw_cnt = 0;
        if is_macos() {
            let ns_txt = run_shell("netstat -an -p tcp 2>/dev/null").unwrap_or_default();
            let (l, e, t, c) = parse_macos_netstat_counts(&ns_txt);
            if l + e + t + c > 0 {
                self.listen_cnt = l;
                self.est_cnt = e;
                self.tw_cnt = t;
                self.cw_cnt = c;
            } else if let Some(lsof_all) = run_cmd("lsof", &["-iTCP", "-nP"]) {
                let (l, e, c) = parse_macos_lsof_tcp_counts(&lsof_all);
                self.listen_cnt = l;
                self.est_cnt = e;
                self.cw_cnt = c;
            }
        } else if let Some(txt) = run_cmd("ss", &["-tan"]) {
            for line in txt.lines().skip(1) {
                let st = line.split_whitespace().next().unwrap_or("");
                match st {
                    "ESTAB" => self.est_cnt += 1,
                    "TIME-WAIT" => self.tw_cnt += 1,
                    "LISTEN" => self.listen_cnt += 1,
                    "CLOSE-WAIT" => self.cw_cnt += 1,
                    _ => {}
                }
            }
        }

        // 방화벽 상태
        self.fw_badge = if is_macos() {
            let st = run_cmd(
                "/usr/libexec/ApplicationFirewall/socketfilterfw",
                &["--getglobalstate"],
            )
            .unwrap_or_default();
            if contains_ci(&st, "enabled") {
                tr(
                    "● macOS Application Firewall Enabled",
                    "● macOS 응용 프로그램 방화벽 활성화됨",
                )
                .to_string()
            } else if !st.trim().is_empty() {
                if is_ko() {
                    format!("○ macOS 응용 프로그램 방화벽 비활성 ({})", st.trim())
                } else {
                    format!("○ macOS Application Firewall Disabled ({})", st.trim())
                }
            } else {
                tr(
                    "sudo required to check ([A] or [w])",
                    "확인에 sudo 권한 필요 ([A] 또는 [w] 키)",
                )
                .to_string()
            }
        } else if sudo.has_access() && command_exists("ufw") {
            let ufw_st = sudo
                .run_privileged("ufw", &["status"])
                .ok()
                .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
                .unwrap_or_default();
            let first = ufw_st.lines().next().unwrap_or("").trim();
            if first.contains("active") && !first.contains("inactive") {
                format!("● {} ({})", tr("UFW Enabled", "UFW 활성화됨"), first)
            } else {
                format!("○ {} ({})", tr("UFW Disabled", "UFW 비활성화됨"), first)
            }
        } else if run_shell("systemctl is-active --quiet ufw 2>/dev/null && echo ok")
            .map(|s| s.trim() == "ok")
            .unwrap_or(false)
        {
            tr(
                "● UFW running (authenticate sudo with [A] for details)",
                "● UFW 서비스 실행 중 ([A]키로 sudo 인증 시 상세 표시)",
            )
            .to_string()
        } else if run_shell("systemctl is-active --quiet firewalld 2>/dev/null && echo ok")
            .map(|s| s.trim() == "ok")
            .unwrap_or(false)
        {
            tr("● firewalld running", "● firewalld 실행 중").to_string()
        } else {
            tr("○ UFW/firewalld inactive", "○ UFW/firewalld 비활성").to_string()
        };

        self.loaded = true;
        clamp_cursor(&mut self.cursor, self.items.len());
    }

    pub fn handle_key(&mut self, key: TabNavKey) -> PendingAction {
        let total = self.items.len();
        if move_cursor(&mut self.cursor, total, key) {
            return PendingAction::None;
        }
        match key {
            TabNavKey::Char('r') | TabNavKey::Char('R') => {
                self.loaded = false;
                PendingAction::Status(
                    tr(
                        "Refreshed network and firewall status.",
                        "네트워크 및 방화벽 상태를 새로고침했습니다.",
                    )
                    .to_string(),
                )
            }
            TabNavKey::Char('/') => PendingAction::NeedInput {
                title: tr(
                    "Enter port number or process name (empty for all)",
                    "검색할 포트 번호 또는 프로세스명 입력 (빈 값이면 전체)",
                )
                .to_string(),
                initial: self.filter.clone(),
                kind: DialogKind::NetFilter,
            },
            TabNavKey::Char('w') => {
                let script = if is_macos() {
                    format!(
                        "echo '=== [macOS Application Firewall] ==='; /usr/libexec/ApplicationFirewall/socketfilterfw --getglobalstate --listapps; echo ''; echo '=== {} ==='; pfctl -s info 2>/dev/null; pfctl -sr 2>/dev/null",
                        tr("[macOS PF Status & Rules]", "[macOS PF 상태 및 규칙]")
                    )
                } else {
                    format!(
                        "echo '=== {} ==='; ufw status numbered; echo ''; echo '=== {} ==='; iptables -L -n -v --line-numbers | head -n 35",
                        tr("[UFW Firewall Status & Rules]", "[UFW 방화벽 상태 및 규칙]"),
                        tr("[iptables Filter Summary]", "[iptables Filter 요약]")
                    )
                };
                PendingAction::NeedSudoThen(Box::new(PendingAction::RunExternal {
                    script,
                    privileged: true,
                    reload_active_tab: false,
                    status_after: None,
                }))
            }
            TabNavKey::Char('a') if !is_macos() => PendingAction::NeedInput {
                title: tr(
                    "Enter port/protocol to ALLOW in UFW (e.g. 80/tcp, 443/tcp, 22)",
                    "UFW 허용할 포트/프로토콜 입력 (예: 80/tcp, 443/tcp, 22)",
                )
                .to_string(),
                initial: String::new(),
                kind: DialogKind::NetFwAllow,
            },
            TabNavKey::Char('d') if !is_macos() => PendingAction::NeedInput {
                title: tr(
                    "Enter port/protocol to DENY in UFW (e.g. 8080/tcp)",
                    "UFW 차단할 포트/프로토콜 입력 (예: 8080/tcp)",
                )
                .to_string(),
                initial: String::new(),
                kind: DialogKind::NetFwDeny,
            },
            TabNavKey::Char('t') => {
                let is_active = self.fw_badge.starts_with('●');
                let msg = if is_active {
                    tr(
                        "Firewall is currently active. Disable it?",
                        "현재 방화벽이 활성 상태입니다. 비활성화하시겠습니까?",
                    )
                } else {
                    tr(
                        "Firewall is currently inactive. Enable it?",
                        "현재 방화벽이 비활성 상태입니다. 활성화하시겠습니까?",
                    )
                };
                PendingAction::NeedSudoThen(Box::new(PendingAction::NeedConfirm {
                    message: msg.to_string(),
                    kind: DialogKind::NetFwToggle(is_active),
                }))
            }
            TabNavKey::Char('c') | TabNavKey::Enter => {
                if is_macos() {
                    PendingAction::RunExternal {
                        script: format!(
                            "echo '=== {} ==='; lsof -iTCP -sTCP:LISTEN -nP 2>/dev/null; echo ''; echo '=== {} ==='; netstat -an -p tcp | grep ESTABLISHED | head -n 30",
                            tr("[macOS Listening Ports (lsof)]", "[macOS 리스닝 포트 (lsof)]"),
                            tr("[ESTABLISHED Connections]", "[ESTABLISHED 연결]")
                        ),
                        privileged: false,
                        reload_active_tab: false,
                        status_after: None,
                    }
                } else {
                    PendingAction::NeedSudoThen(Box::new(PendingAction::RunExternal {
                        script: format!(
                            "echo '=== {} ==='; ss -tulnp; echo ''; echo '=== {} ==='; ss -tanp state established | head -n 30",
                            tr("[Listening Ports (ss -tulnp)]", "[리스닝 포트 (ss -tulnp)]"),
                            tr("[ESTABLISHED Connections]", "[ESTABLISHED 연결]")
                        ),
                        privileged: true,
                        reload_active_tab: false,
                        status_after: None,
                    }))
                }
            }
            _ => PendingAction::None,
        }
    }

    pub fn render(&mut self, f: &mut Frame, area: Rect, sudo: &mut SudoManager) -> Option<Rect> {
        self.load(sudo, false);
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Length(4), Constraint::Min(5)])
            .split(area);

        let filter_str = if self.filter.is_empty() {
            tr("None (/ to filter)", "없음 (/ 키)").to_string()
        } else {
            format!("'{}'", self.filter)
        };
        let header = Paragraph::new(vec![
            Line::from(vec![
                Span::styled(
                    tr(" TCP Summary: ", " TCP 요약: "),
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    format!("LISTEN {} ", self.listen_cnt),
                    Style::default().fg(Color::Cyan),
                ),
                Span::raw("│ "),
                Span::styled(
                    format!("ESTAB {} ", self.est_cnt),
                    Style::default().fg(Color::Green),
                ),
                Span::raw("│ "),
                Span::styled(
                    format!("TIME-WAIT {} ", self.tw_cnt),
                    Style::default().fg(Color::Yellow),
                ),
                Span::raw("│ "),
                Span::styled(
                    format!("CLOSE-WAIT {}", self.cw_cnt),
                    Style::default().fg(Color::Red),
                ),
            ]),
            Line::from(vec![
                Span::styled(
                    tr(" Firewall   : ", " 방화벽  : "),
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::raw(&self.fw_badge),
                Span::raw(tr("  │  Filter: ", "  │  검색: ")),
                Span::styled(filter_str, Style::default().fg(Color::Yellow)),
            ]),
        ])
        .block(
            Block::default()
                .title(if is_ko() {
                    format!(" 네트워크 연결 및 방화벽 (총 {}개 소켓) ", self.items.len())
                } else {
                    format!(
                        " Network Connections & Firewall ({} sockets) ",
                        self.items.len()
                    )
                })
                .borders(Borders::ALL)
                .border_style(Style::default().fg(Color::DarkGray)),
        );
        f.render_widget(header, chunks[0]);

        let rows: Vec<Row> = self
            .items
            .iter()
            .map(|p| {
                Row::new(vec![
                    p.proto.clone(),
                    p.state.clone(),
                    fit_width(&p.laddr, 28),
                    fit_width(&p.raddr, 20),
                    p.proc_info.clone(),
                ])
            })
            .collect();

        let table = Table::new(
            rows,
            [
                Constraint::Length(7),
                Constraint::Length(10),
                Constraint::Length(28),
                Constraint::Length(20),
                Constraint::Min(20),
            ],
        )
        .header(
            Row::new(vec![
                "PROTO",
                "STATE",
                tr("LOCAL ADDR:PORT", "로컬 주소:포트"),
                tr("REMOTE ADDR", "원격 주소"),
                tr("PROCESS/PID", "프로세스/PID"),
            ])
            .style(
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
        )
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(Color::DarkGray)),
        )
        .row_highlight_style(
            Style::default()
                .bg(Color::Rgb(25, 65, 110))
                .fg(Color::White)
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("▶ ");

        let mut state = TableState::default();
        if !self.items.is_empty() {
            state.select(Some(self.cursor));
        }
        f.render_stateful_widget(table, chunks[1], &mut state);

        Some(Rect {
            x: chunks[1].x + 1,
            y: chunks[1].y + 2,
            width: chunks[1].width.saturating_sub(2),
            height: chunks[1].height.saturating_sub(3),
        })
    }

    pub fn snapshot_lines(&mut self, sudo: &mut SudoManager) -> Vec<String> {
        self.load(sudo, true);
        let mut out = vec![
            if is_ko() {
                format!(
                    "━━ [4] 네트워크 및 방화벽 (총 {}개 리스닝 소켓) ━━",
                    self.items.len()
                )
            } else {
                format!(
                    "━━ [4] Network & Firewall ({} listening sockets) ━━",
                    self.items.len()
                )
            },
            format!(
                "{} : LISTEN={} ESTAB={} TIME-WAIT={} CLOSE-WAIT={}",
                tr("TCP Summary", "TCP 요약"),
                self.listen_cnt,
                self.est_cnt,
                self.tw_cnt,
                self.cw_cnt
            ),
            format!("{} : {}", tr("Firewall", "방화벽  "), self.fw_badge),
        ];
        for p in self.items.iter().take(40) {
            out.push(format!(
                "  • {:<6} {:<8} {:<26} {:<16} {}",
                p.proto, p.state, p.laddr, p.raddr, p.proc_info
            ));
        }
        out
    }
}

/// macOS `netstat -an -p tcp` 출력에서 TCP 상태별 연결 수 집계 (LISTEN, ESTABLISHED, TIME_WAIT, CLOSE_WAIT)
pub fn parse_macos_netstat_counts(txt: &str) -> (usize, usize, usize, usize) {
    let mut listen = 0usize;
    let mut estab = 0usize;
    let mut tw = 0usize;
    let mut cw = 0usize;
    for line in txt.lines() {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.is_empty() || !cols[0].starts_with("tcp") {
            continue;
        }
        if let Some(&st) = cols.last() {
            match st {
                "LISTEN" => listen += 1,
                "ESTABLISHED" => estab += 1,
                "TIME_WAIT" => tw += 1,
                "CLOSE_WAIT" => cw += 1,
                _ => {}
            }
        }
    }
    (listen, estab, tw, cw)
}

/// macOS `lsof -iTCP -nP` 출력에서 TCP 상태별 연결 수 집계 (LISTEN, ESTABLISHED, CLOSE_WAIT)
pub fn parse_macos_lsof_tcp_counts(txt: &str) -> (usize, usize, usize) {
    let mut listen = 0usize;
    let mut estab = 0usize;
    let mut cw = 0usize;
    for line in txt.lines().skip(1) {
        if let Some(last) = line.split_whitespace().last() {
            match last {
                "(LISTEN)" => listen += 1,
                "(ESTABLISHED)" => estab += 1,
                "(CLOSE_WAIT)" => cw += 1,
                _ => {}
            }
        }
    }
    (listen, estab, cw)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_macos_netstat_and_lsof_counts() {
        let sample = "\
Active Internet connections (including servers)
Proto Recv-Q Send-Q  Local Address          Foreign Address        (state)
tcp4       0      0  192.168.45.101.55833   172.217.117.4.443      ESTABLISHED
tcp4       0      0  *.7000                 *.*                    LISTEN
tcp6       0      0  *.7000                 *.*                    LISTEN
tcp4       0      0  127.0.0.1.8080         127.0.0.1.54321        TIME_WAIT
tcp4       0      0  127.0.0.1.9000         127.0.0.1.54322        CLOSE_WAIT
";
        assert_eq!(parse_macos_netstat_counts(sample), (2, 1, 1, 1));

        let lsof_sample = "\
COMMAND   PID USER   FD   TYPE DEVICE SIZE/OFF NODE NAME
rapportd  738 user    4u  IPv4 0x1234      0t0  TCP *:65297 (LISTEN)
Chrome    999 user   12u  IPv4 0x5678      0t0  TCP 192.168.0.2:5555->1.1.1.1:443 (ESTABLISHED)
app       111 user    8u  IPv4 0x9999      0t0  TCP 127.0.0.1:8080->127.0.0.1:1234 (CLOSE_WAIT)
";
        assert_eq!(parse_macos_lsof_tcp_counts(lsof_sample), (1, 1, 1));
    }
}
