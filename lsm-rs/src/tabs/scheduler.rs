// [9] 스케줄러 관리(Crontab & launchd/systemd Timers) 탭 모듈
use std::path::Path;

use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph, Row, Table, TableState};
use ratatui::Frame;

use crate::i18n::{is_ko, tr};
use crate::sys::{current_user, fit_width, is_macos, run_cmd, run_shell, shell_quote};
use crate::tabs::{clamp_cursor, move_cursor, DialogKind, PendingAction, TabNavKey};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchedMode {
    Cron,
    Timers,
}

#[derive(Debug, Clone)]
pub struct SchedItem {
    pub key_kind: String, // "user", "system", "crond", or timer unit / label
    pub key_val: String,  // raw line or activates / plist path
    pub col1: String,
    pub col2: String,
    pub col3: String,
    pub col4: String,
}

pub struct SchedulerTab {
    pub cursor: usize,
    pub mode: SchedMode,
    pub loaded: bool,
    pub items: Vec<SchedItem>,
}

impl Default for SchedulerTab {
    fn default() -> Self {
        Self::new()
    }
}

impl SchedulerTab {
    pub fn new() -> Self {
        Self {
            cursor: 0,
            mode: SchedMode::Cron,
            loaded: false,
            items: Vec::new(),
        }
    }

    pub fn load(&mut self, force: bool) {
        if self.loaded && !force {
            clamp_cursor(&mut self.cursor, self.items.len());
            return;
        }
        self.items.clear();
        let user = current_user();

        match self.mode {
            SchedMode::Cron => {
                if let Some(txt) = run_cmd("crontab", &["-l"]) {
                    for line in txt.lines() {
                        if let Some((sched, cmd)) = parse_user_cron_line(line) {
                            self.items.push(SchedItem {
                                key_kind: "user".to_string(),
                                key_val: line.trim().to_string(),
                                col1: format!("{}({})", tr("user", "사용자"), user),
                                col2: sched,
                                col3: cmd,
                                col4: String::new(),
                            });
                        }
                    }
                }
                if let Ok(sys_cron) = std::fs::read_to_string("/etc/crontab") {
                    for line in sys_cron.lines() {
                        if let Some((usr, sched, cmd)) = parse_system_cron_line(line) {
                            self.items.push(SchedItem {
                                key_kind: "system".to_string(),
                                key_val: cmd.clone(),
                                col1: format!("{}({})", tr("sys", "시스템"), usr),
                                col2: sched,
                                col3: cmd,
                                col4: String::new(),
                            });
                        }
                    }
                }
                if let Ok(entries) = std::fs::read_dir("/etc/cron.d") {
                    for e in entries.flatten() {
                        let p = e.path();
                        if p.is_file()
                            && p.file_name().and_then(|n| n.to_str()) != Some(".placeholder")
                        {
                            if let Ok(txt) = std::fs::read_to_string(&p) {
                                for line in txt.lines() {
                                    if let Some((usr, sched, cmd)) = parse_system_cron_line(line) {
                                        self.items.push(SchedItem {
                                            key_kind: "crond".to_string(),
                                            key_val: cmd.clone(),
                                            col1: format!("cron.d({})", usr),
                                            col2: sched,
                                            col3: cmd,
                                            col4: String::new(),
                                        });
                                    }
                                }
                            }
                        }
                    }
                }
            }
            SchedMode::Timers => {
                if is_macos() {
                    let home = std::env::var("HOME").unwrap_or_default();
                    let dirs = [
                        format!("{}/Library/LaunchAgents", home),
                        "/Library/LaunchAgents".to_string(),
                        "/Library/LaunchDaemons".to_string(),
                    ];
                    for d in dirs {
                        if let Ok(entries) = std::fs::read_dir(&d) {
                            for e in entries.flatten() {
                                let p = e.path();
                                if p.extension().and_then(|x| x.to_str()) == Some("plist") {
                                    let label = p
                                        .file_stem()
                                        .and_then(|x| x.to_str())
                                        .unwrap_or("")
                                        .to_string();
                                    let active = run_cmd("launchctl", &["list", &label])
                                        .map(|s| !s.trim().is_empty())
                                        .unwrap_or(false);
                                    self.items.push(SchedItem {
                                        key_kind: label.clone(),
                                        key_val: p.to_string_lossy().to_string(),
                                        col1: label,
                                        col2: p.to_string_lossy().to_string(),
                                        col3: if active {
                                            tr("Active/Loaded", "실행/로드됨")
                                        } else {
                                            tr("Inactive", "비활성")
                                        }
                                        .to_string(),
                                        col4: "launchd".to_string(),
                                    });
                                }
                            }
                        }
                    }
                } else if let Some(txt) = run_shell(if is_ko() {
                    "LC_ALL=C systemctl list-timers --all --no-pager --no-legend 2>/dev/null | awk 'NF>=2 {unit=$(NF-1); act=$NF; next_t=($1==\"-\"?\"비활성(-)\":$2\" \"$3); printf \"%s|%s|%s\\n\", unit, act, next_t}'"
                } else {
                    "LC_ALL=C systemctl list-timers --all --no-pager --no-legend 2>/dev/null | awk 'NF>=2 {unit=$(NF-1); act=$NF; next_t=($1==\"-\"?\"Inactive(-)\":$2\" \"$3); printf \"%s|%s|%s\\n\", unit, act, next_t}'"
                }) {
                    for line in txt.lines() {
                        let cols: Vec<&str> = line.splitn(3, '|').collect();
                        if cols.len() == 3 {
                            self.items.push(SchedItem {
                                key_kind: cols[0].to_string(),
                                key_val: cols[1].to_string(),
                                col1: cols[0].to_string(),
                                col2: cols[2].to_string(),
                                col3: "-".to_string(),
                                col4: cols[1].to_string(),
                            });
                        }
                    }
                }
            }
        }

        self.loaded = true;
        clamp_cursor(&mut self.cursor, self.items.len());
    }

    pub fn handle_key(&mut self, key: TabNavKey) -> PendingAction {
        let total = self.items.len();
        if move_cursor(&mut self.cursor, total, key) {
            return PendingAction::None;
        }
        let target = self.items.get(self.cursor).cloned();

        match key {
            TabNavKey::Char('r') | TabNavKey::Char('R') => {
                self.loaded = false;
                PendingAction::Status(
                    tr(
                        "Refreshed schedule list.",
                        "스케줄 목록을 새로고침했습니다.",
                    )
                    .to_string(),
                )
            }
            TabNavKey::Char('v') => {
                self.mode = match self.mode {
                    SchedMode::Cron => SchedMode::Timers,
                    SchedMode::Timers => SchedMode::Cron,
                };
                self.cursor = 0;
                self.loaded = false;
                PendingAction::Status(
                    tr(
                        "Switched scheduler view mode.",
                        "스케줄 조회 모드를 전환했습니다.",
                    )
                    .to_string(),
                )
            }
            TabNavKey::Char('a') if self.mode == SchedMode::Cron => PendingAction::NeedInput {
                title: tr(
                    "Enter cron schedule (e.g. '0 3 * * *' or '@reboot')",
                    "크론 주기 입력 (예: '0 3 * * *' 또는 '@reboot')",
                )
                .to_string(),
                initial: "0 3 * * *".to_string(),
                kind: DialogKind::SchedCronSchedule,
            },
            TabNavKey::Char('x') => {
                if let Some(t) = target {
                    if self.mode == SchedMode::Cron {
                        if t.key_kind == "user" {
                            PendingAction::NeedConfirm {
                                message: if is_ko() {
                                    format!("사용자 크론 작업('{}')을 삭제하시겠습니까?", t.key_val)
                                } else {
                                    format!("Delete user cron job '{}'?", t.key_val)
                                },
                                kind: DialogKind::SchedCronDelete(t.key_val),
                            }
                        } else {
                            PendingAction::Status(
                                tr(
                                    "Edit system cron (/etc/crontab, /etc/cron.d) with an admin editor.",
                                    "시스템 크론(/etc/crontab, /etc/cron.d)은 관리자 편집기에서 수정하세요.",
                                )
                                .to_string(),
                            )
                        }
                    } else if !is_macos() {
                        PendingAction::NeedConfirm {
                            message: if is_ko() {
                                format!("'{}' 타이머를 중지(stop)하시겠습니까?", t.key_kind)
                            } else {
                                format!("Stop timer '{}'?", t.key_kind)
                            },
                            kind: DialogKind::SchedTimerStop(t.key_kind),
                        }
                    } else {
                        PendingAction::None
                    }
                } else {
                    PendingAction::None
                }
            }
            TabNavKey::Char('s') if self.mode == SchedMode::Timers && !is_macos() => {
                target.map_or(PendingAction::None, |t| PendingAction::NeedConfirm {
                    message: if is_ko() {
                        format!("'{}' 타이머를 시작(start)하시겠습니까?", t.key_kind)
                    } else {
                        format!("Start timer '{}'?", t.key_kind)
                    },
                    kind: DialogKind::SchedTimerStart(t.key_kind),
                })
            }
            TabNavKey::Char('e') if self.mode == SchedMode::Timers && !is_macos() => {
                if let Some(t) = target {
                    let is_en = run_cmd("systemctl", &["is-enabled", &t.key_kind])
                        .map(|s| s.trim() == "enabled")
                        .unwrap_or(false);
                    let verb = if is_en {
                        tr("Disable", "비활성화")
                    } else {
                        tr("Enable", "활성화")
                    };
                    PendingAction::NeedConfirm {
                        message: if is_ko() {
                            format!("'{}' 타이머를 {}하시겠습니까?", t.key_kind, verb)
                        } else {
                            format!("{} timer '{}'?", verb, t.key_kind)
                        },
                        kind: DialogKind::SchedTimerToggleEnable(t.key_kind, is_en),
                    }
                } else {
                    PendingAction::None
                }
            }
            TabNavKey::Char('t') => {
                if let Some(t) = target {
                    if self.mode == SchedMode::Cron {
                        PendingAction::NeedConfirm {
                            message: if is_ko() {
                                format!(
                                    "선택한 명령어('{}')를 지금 즉시 테스트 실행하시겠습니까?",
                                    t.col3
                                )
                            } else {
                                format!("Test-run command '{}' right now?", t.col3)
                            },
                            kind: DialogKind::SchedCronTest(t.col3),
                        }
                    } else if !is_macos() && t.key_val != "-" && !t.key_val.is_empty() {
                        PendingAction::NeedConfirm {
                            message: if is_ko() {
                                format!(
                                    "타이머 대상 서비스('{}')를 지금 즉시 실행하시겠습니까?",
                                    t.key_val
                                )
                            } else {
                                format!("Trigger target service '{}' right now?", t.key_val)
                            },
                            kind: DialogKind::SchedTimerTrigger(t.key_val),
                        }
                    } else {
                        PendingAction::None
                    }
                } else {
                    PendingAction::None
                }
            }
            TabNavKey::Char('E') if self.mode == SchedMode::Cron => PendingAction::RunExternal {
                script: "crontab -e".to_string(),
                privileged: false,
                reload_active_tab: true,
                status_after: Some(
                    tr("Finished editing crontab.", "crontab 편집을 마쳤습니다.").to_string(),
                ),
            },
            TabNavKey::Enter | TabNavKey::Char('i') => {
                if let Some(t) = target {
                    let content = if self.mode == SchedMode::Cron {
                        if is_ko() {
                            format!(
                                "소유자/구분 : {}\n실행 주기   : {}\n실행 명령어 : {}\n",
                                t.col1, t.col2, t.col3
                            )
                        } else {
                            format!(
                                "Owner/Type : {}\nSchedule   : {}\nCommand    : {}\n",
                                t.col1, t.col2, t.col3
                            )
                        }
                    } else if is_macos() && Path::new(&t.key_val).exists() {
                        std::fs::read_to_string(&t.key_val).unwrap_or_else(|_| {
                            format!(
                                "{}: {}",
                                tr("Unable to read file", "파일을 읽을 수 없습니다"),
                                t.key_val
                            )
                        })
                    } else {
                        let qk = shell_quote(&t.key_kind);
                        let qv = shell_quote(&t.key_val);
                        run_shell(&format!(
                            "systemctl status {} --no-pager 2>&1; echo ''; journalctl -u {} --no-pager -n 20 2>&1",
                            qk, qv
                        ))
                        .unwrap_or_default()
                    };
                    PendingAction::ShowDetail {
                        title: format!("{}: {}", tr("Schedule Details", "스케줄 상세"), t.col1),
                        content,
                    }
                } else {
                    PendingAction::None
                }
            }
            _ => PendingAction::None,
        }
    }

    pub fn render(&mut self, f: &mut Frame, area: Rect) -> Option<Rect> {
        self.load(false);
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Length(3), Constraint::Min(5)])
            .split(area);

        let mode_str = match self.mode {
            SchedMode::Cron => {
                if is_ko() {
                    format!(
                        "[Crontab 스케줄 모드 ({}개)] (v: 타이머/launchd 보기)",
                        self.items.len()
                    )
                } else {
                    format!("[Crontab Mode ({})] (v: Timers/launchd)", self.items.len())
                }
            }
            SchedMode::Timers => {
                if is_macos() {
                    if is_ko() {
                        format!(
                            "[macOS launchd plist 모드 ({}개)] (v: Crontab 보기)",
                            self.items.len()
                        )
                    } else {
                        format!("[macOS launchd plists ({})] (v: Crontab)", self.items.len())
                    }
                } else if is_ko() {
                    format!(
                        "[systemd Timers 모드 ({}개)] (v: Crontab 보기)",
                        self.items.len()
                    )
                } else {
                    format!("[systemd Timers ({})] (v: Crontab)", self.items.len())
                }
            }
        };
        f.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled(
                    tr(" Mode: ", " 조회 모드: "),
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::raw(mode_str),
            ]))
            .block(
                Block::default()
                    .title(tr(
                        " Scheduler & Automation (Crontab / Timers) ",
                        " 스케줄러 및 자동화 작업 관리 (Scheduler) ",
                    ))
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(Color::DarkGray)),
            ),
            chunks[0],
        );

        let (headers, widths) = match self.mode {
            SchedMode::Cron => (
                vec![
                    tr("OWNER", "구분(OWNER)"),
                    tr("SCHEDULE", "실행 주기(SCHEDULE)"),
                    tr("COMMAND", "실행 명령어(COMMAND)"),
                ],
                vec![
                    Constraint::Length(20),
                    Constraint::Length(22),
                    Constraint::Min(20),
                ],
            ),
            SchedMode::Timers => (
                vec![
                    tr("TIMER/LABEL", "타이머/라벨"),
                    tr("PATH / NEXT", "경로 / 다음 실행"),
                    tr("STATE / LAST", "상태 / 마지막"),
                    tr("TARGET", "구분/대상"),
                ],
                vec![
                    Constraint::Length(34),
                    Constraint::Length(34),
                    Constraint::Length(14),
                    Constraint::Min(12),
                ],
            ),
        };

        let rows: Vec<Row> = self
            .items
            .iter()
            .map(|item| {
                if self.mode == SchedMode::Cron {
                    Row::new(vec![
                        ratatui::widgets::Cell::from(fit_width(&item.col1, 20))
                            .style(Style::default().fg(Color::Green)),
                        ratatui::widgets::Cell::from(fit_width(&item.col2, 22))
                            .style(Style::default().fg(Color::Yellow)),
                        ratatui::widgets::Cell::from(item.col3.clone()),
                    ])
                } else {
                    Row::new(vec![
                        ratatui::widgets::Cell::from(fit_width(&item.col1, 34)),
                        ratatui::widgets::Cell::from(fit_width(&item.col2, 34)),
                        ratatui::widgets::Cell::from(fit_width(&item.col3, 14)),
                        ratatui::widgets::Cell::from(item.col4.clone()),
                    ])
                }
            })
            .collect();

        let table = Table::new(rows, widths)
            .header(
                Row::new(headers).style(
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

    pub fn snapshot_lines(&mut self) -> Vec<String> {
        self.load(true);
        let mut out = vec![if is_ko() {
            format!("━━ [9] 스케줄러 현황 (총 {}개) ━━", self.items.len())
        } else {
            format!("━━ [9] Scheduler (Total {}) ━━", self.items.len())
        }];
        for item in &self.items {
            out.push(format!(
                "  • {:<18} {:<18} {}",
                item.col1, item.col2, item.col3
            ));
        }
        out
    }
}

/// 현재 사용자 crontab 원문을 읽음. crontab이 아직 없으면 빈 문자열, 그 외 실패는 Err (빈 크론탭으로 덮어쓰기 방지)
pub fn read_user_crontab() -> Result<String, String> {
    let out = std::process::Command::new("crontab")
        .arg("-l")
        .output()
        .map_err(|e| format!("crontab -l: {}", e))?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).to_string());
    }
    let err = String::from_utf8_lossy(&out.stderr).to_string();
    if err.to_lowercase().contains("no crontab") {
        Ok(String::new())
    } else {
        Err(format!("crontab -l: {}", err.trim()))
    }
}

/// crontab 원문을 stdin으로 `crontab -`에 기록
pub fn write_user_crontab(content: &str) -> Result<(), String> {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let mut child = Command::new("crontab")
        .arg("-")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("crontab -: {}", e))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(content.as_bytes())
            .map_err(|e| format!("crontab -: {}", e))?;
    }
    let out = child
        .wait_with_output()
        .map_err(|e| format!("crontab -: {}", e))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(format!(
            "crontab -: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}

/// crontab 원문 끝에 한 줄 추가 (개행 보정)
pub fn append_cron_line(content: &str, entry: &str) -> String {
    let mut out = content.to_string();
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(entry.trim());
    out.push('\n');
    out
}

/// trim 기준으로 정확히 일치하는 첫 번째 줄만 제거. 일치 항목이 없으면 None
pub fn remove_cron_line(content: &str, target: &str) -> Option<String> {
    let target = target.trim();
    let lines: Vec<&str> = content.lines().collect();
    let idx = lines.iter().position(|l| l.trim() == target)?;
    let mut out: String = lines
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != idx)
        .map(|(_, l)| *l)
        .collect::<Vec<_>>()
        .join("\n");
    if !out.is_empty() {
        out.push('\n');
    }
    Some(out)
}

pub fn parse_user_cron_line(line: &str) -> Option<(String, String)> {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.starts_with('#') {
        return None;
    }
    if let Some((lhs, _)) = trimmed.split_once('=') {
        if !lhs.contains(char::is_whitespace)
            && lhs.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        {
            return None;
        }
    }
    if trimmed.starts_with('@') {
        let mut cols = trimmed.splitn(2, char::is_whitespace);
        let sched = cols.next()?.to_string();
        let cmd = cols.next()?.trim().to_string();
        if cmd.is_empty() {
            return None;
        }
        return Some((sched, cmd));
    }
    let cols: Vec<&str> = trimmed.split_whitespace().collect();
    if cols.len() < 6 {
        return None;
    }
    Some((cols[..5].join(" "), cols[5..].join(" ")))
}

pub fn parse_system_cron_line(line: &str) -> Option<(String, String, String)> {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.starts_with('#') {
        return None;
    }
    if trimmed.starts_with('@') {
        let cols: Vec<&str> = trimmed.split_whitespace().collect();
        if cols.len() < 3 {
            return None;
        }
        return Some((
            cols[1].to_string(),
            cols[0].to_string(),
            cols[2..].join(" "),
        ));
    }
    let cols: Vec<&str> = trimmed.split_whitespace().collect();
    if cols.len() < 7 {
        return None;
    }
    Some((
        cols[5].to_string(),
        cols[..5].join(" "),
        cols[6..].join(" "),
    ))
}

#[cfg(test)]
mod tests {
    #[test]
    fn remove_cron_line_exact_match_only() {
        let src = "0 3 * * * backup.sh\n0 3 * * * backup.sh --full\n# 0 3 * * * backup.sh\n";
        let out = remove_cron_line(src, "0 3 * * * backup.sh").unwrap();
        assert_eq!(out, "0 3 * * * backup.sh --full\n# 0 3 * * * backup.sh\n");
        assert!(remove_cron_line(src, "0 4 * * * nope").is_none());
    }

    #[test]
    fn remove_cron_line_only_first_duplicate() {
        let src = "@reboot a\n@reboot a\n";
        assert_eq!(remove_cron_line(src, "@reboot a").unwrap(), "@reboot a\n");
        assert_eq!(remove_cron_line("@reboot a", "@reboot a").unwrap(), "");
    }

    #[test]
    fn append_cron_line_fixes_newline() {
        assert_eq!(append_cron_line("", "@reboot a"), "@reboot a\n");
        assert_eq!(append_cron_line("x", "@reboot a"), "x\n@reboot a\n");
        assert_eq!(append_cron_line("x\n", "@reboot a"), "x\n@reboot a\n");
    }

    use super::*;

    #[test]
    fn test_cron_parsers() {
        assert_eq!(parse_user_cron_line("# comment"), None);
        assert_eq!(parse_user_cron_line("PATH=/usr/bin"), None);
        assert_eq!(
            parse_user_cron_line("0 3 * * * /usr/local/bin/backup.sh --full"),
            Some((
                "0 3 * * *".to_string(),
                "/usr/local/bin/backup.sh --full".to_string()
            ))
        );
        assert_eq!(
            parse_user_cron_line("@reboot /usr/bin/init-job"),
            Some(("@reboot".to_string(), "/usr/bin/init-job".to_string()))
        );
        assert_eq!(
            parse_system_cron_line("15 * * * * root run-parts /etc/cron.hourly"),
            Some((
                "root".to_string(),
                "15 * * * *".to_string(),
                "run-parts /etc/cron.hourly".to_string()
            ))
        );
    }
}
