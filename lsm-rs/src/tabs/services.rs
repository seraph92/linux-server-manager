// [2] 서비스(launchctl/systemd) 및 프로세스 제어 탭 모듈
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph, Row, Table, TableState};
use ratatui::Frame;

use crate::i18n::{is_ko, tr};
use crate::sudo::SudoManager;
use crate::sys::{contains_ci, fit_width, is_macos, run_cmd, run_shell, shell_quote};
use crate::tabs::{clamp_cursor, move_cursor, DialogKind, PendingAction, TabNavKey};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SvcSubMode {
    Services,
    Processes,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProcSort {
    Cpu,
    Mem,
}

#[derive(Debug, Clone)]
pub struct SvcEntry {
    pub key: String,
    pub col1: String,
    pub col2: String,
    pub col3: String,
    pub col4: String,
    pub col5: String,
    pub col6: String,
}

pub struct ServicesTab {
    pub submode: SvcSubMode,
    pub proc_sort: ProcSort,
    pub filter: String,
    pub cursor: usize,
    pub loaded: bool,
    pub items: Vec<SvcEntry>,
}

impl Default for ServicesTab {
    fn default() -> Self {
        Self::new()
    }
}

impl ServicesTab {
    pub fn new() -> Self {
        Self {
            submode: SvcSubMode::Services,
            proc_sort: ProcSort::Cpu,
            filter: String::new(),
            cursor: 0,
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

        match self.submode {
            SvcSubMode::Services => {
                if is_macos() {
                    if let Some(out) = run_cmd("launchctl", &["list"]) {
                        for line in out.lines().take(150) {
                            let cols: Vec<&str> = line.split_whitespace().collect();
                            if cols.len() < 3 || cols[2] == "Label" {
                                continue;
                            }
                            let pid = cols[0];
                            let exit_code = cols[1];
                            let label = cols[2];
                            if !contains_ci(label, &self.filter) {
                                continue;
                            }
                            let (active, sub) = if pid != "-" {
                                ("active".to_string(), format!("running({})", pid))
                            } else {
                                ("loaded".to_string(), "idle".to_string())
                            };
                            self.items.push(SvcEntry {
                                key: label.to_string(),
                                col1: label.to_string(),
                                col2: "launchd".to_string(),
                                col3: active,
                                col4: sub,
                                col5: format!("Exit:{}", exit_code),
                                col6: String::new(),
                            });
                        }
                    }
                } else if let Some(out) = run_cmd(
                    "systemctl",
                    &[
                        "list-units",
                        "--type=service",
                        "--all",
                        "--no-legend",
                        "--no-pager",
                    ],
                ) {
                    for line in out.lines().take(150) {
                        let cleaned = line.trim_start_matches(|c: char| {
                            c == '●' || c == '*' || c.is_whitespace()
                        });
                        let cols: Vec<&str> = cleaned.splitn(5, char::is_whitespace).collect();
                        if cols.len() < 4 {
                            continue;
                        }
                        let unit = cols[0].trim();
                        let load = cols[1].trim();
                        let active = cols[2].trim();
                        let sub = cols[3].trim();
                        let desc = cols.get(4).map(|s| s.trim()).unwrap_or("");
                        if !contains_ci(&format!("{} {}", unit, desc), &self.filter) {
                            continue;
                        }
                        self.items.push(SvcEntry {
                            key: unit.to_string(),
                            col1: unit.to_string(),
                            col2: load.to_string(),
                            col3: active.to_string(),
                            col4: sub.to_string(),
                            col5: desc.to_string(),
                            col6: String::new(),
                        });
                    }
                }
            }
            SvcSubMode::Processes => {
                let script = if is_macos() {
                    match self.proc_sort {
                        ProcSort::Mem => "ps -Amcwwwxo pid,user,%cpu,%mem,state,comm 2>/dev/null | tail -n +2 | head -n 120",
                        ProcSort::Cpu => "ps -Arcwwwxo pid,user,%cpu,%mem,state,comm 2>/dev/null | tail -n +2 | head -n 120",
                    }
                } else {
                    match self.proc_sort {
                        ProcSort::Mem => "ps -eo pid,user,%cpu,%mem,stat,args --sort=-%mem --no-headers 2>/dev/null | head -n 120",
                        ProcSort::Cpu => "ps -eo pid,user,%cpu,%mem,stat,args --sort=-%cpu --no-headers 2>/dev/null | head -n 120",
                    }
                };
                if let Some(out) = run_shell(script) {
                    for line in out.lines() {
                        if let Some(entry) = parse_ps_process_line(line) {
                            if contains_ci(
                                &format!("{} {} {}", entry.col1, entry.col2, entry.col6),
                                &self.filter,
                            ) {
                                self.items.push(entry);
                            }
                        }
                    }
                }
            }
        }

        self.loaded = true;
        clamp_cursor(&mut self.cursor, self.items.len());
    }

    pub fn handle_key(&mut self, key: TabNavKey, sudo: &mut SudoManager) -> PendingAction {
        let total = self.items.len();
        if move_cursor(&mut self.cursor, total, key) {
            return PendingAction::None;
        }
        let target = self.items.get(self.cursor).map(|i| i.key.clone());

        match key {
            TabNavKey::Char('p') => {
                self.submode = SvcSubMode::Processes;
                self.cursor = 0;
                self.loaded = false;
                PendingAction::Status(
                    tr(
                        "Switched to Process Management mode.",
                        "프로세스 관리 모드로 전환했습니다.",
                    )
                    .to_string(),
                )
            }
            TabNavKey::Char('v') => {
                self.submode = SvcSubMode::Services;
                self.cursor = 0;
                self.loaded = false;
                PendingAction::Status(
                    tr(
                        "Switched to Service Management mode.",
                        "서비스 관리 모드로 전환했습니다.",
                    )
                    .to_string(),
                )
            }
            TabNavKey::Char('/') => PendingAction::NeedInput {
                title: tr(
                    "Enter service/process name to filter (empty for all)",
                    "검색할 서비스/프로세스 이름 입력 (빈 값이면 전체 보기)",
                )
                .to_string(),
                initial: self.filter.clone(),
                kind: DialogKind::SvcFilter,
            },
            TabNavKey::Char('c') if self.submode == SvcSubMode::Processes => {
                self.proc_sort = ProcSort::Cpu;
                self.loaded = false;
                PendingAction::Status(
                    tr("Sorting by CPU usage.", "CPU 사용률 순으로 정렬합니다.").to_string(),
                )
            }
            TabNavKey::Char('m') if self.submode == SvcSubMode::Processes => {
                self.proc_sort = ProcSort::Mem;
                self.loaded = false;
                PendingAction::Status(
                    tr(
                        "Sorting by Memory usage.",
                        "메모리 사용률 순으로 정렬합니다.",
                    )
                    .to_string(),
                )
            }
            TabNavKey::Char('R') => {
                self.loaded = false;
                PendingAction::Status(tr("Refreshed list.", "목록을 새로고침했습니다.").to_string())
            }
            TabNavKey::Char('s') if self.submode == SvcSubMode::Services => {
                if let Some(t) = target {
                    PendingAction::NeedConfirm {
                        message: if is_ko() {
                            format!("'{}' 서비스를 시작(start)하시겠습니까?", t)
                        } else {
                            format!("Start service '{}'?", t)
                        },
                        kind: DialogKind::SvcStart(t),
                    }
                } else {
                    PendingAction::None
                }
            }
            TabNavKey::Char('x') if self.submode == SvcSubMode::Services => {
                if let Some(t) = target {
                    PendingAction::NeedConfirm {
                        message: if is_ko() {
                            format!("'{}' 서비스를 중지(stop)하시겠습니까?", t)
                        } else {
                            format!("Stop service '{}'?", t)
                        },
                        kind: DialogKind::SvcStop(t),
                    }
                } else {
                    PendingAction::None
                }
            }
            TabNavKey::Char('r') if self.submode == SvcSubMode::Services => {
                if let Some(t) = target {
                    PendingAction::NeedConfirm {
                        message: if is_ko() {
                            format!("'{}' 서비스를 재시작(restart)하시겠습니까?", t)
                        } else {
                            format!("Restart service '{}'?", t)
                        },
                        kind: DialogKind::SvcRestart(t),
                    }
                } else {
                    PendingAction::None
                }
            }
            TabNavKey::Char('e') if self.submode == SvcSubMode::Services && !is_macos() => {
                if let Some(t) = target {
                    let is_en = run_cmd("systemctl", &["is-enabled", &t])
                        .map(|s| s.trim() == "enabled")
                        .unwrap_or(false);
                    let verb = if is_en {
                        tr("disable", "비활성화(disable)")
                    } else {
                        tr("enable", "활성화(enable)")
                    };
                    PendingAction::NeedConfirm {
                        message: if is_ko() {
                            format!("'{}' 자동 시작을 {}하시겠습니까?", t, verb)
                        } else {
                            format!("{} auto-start for '{}'?", verb, t)
                        },
                        kind: DialogKind::SvcToggleEnable(t, is_en),
                    }
                } else {
                    PendingAction::None
                }
            }
            TabNavKey::Char('t') if self.submode == SvcSubMode::Processes => {
                if let Some(t) = target {
                    PendingAction::NeedConfirm {
                        message: if is_ko() {
                            format!("PID {} 프로세스에 종료 신호(SIGTERM)를 보내시겠습니까?", t)
                        } else {
                            format!("Send SIGTERM to process PID {}?", t)
                        },
                        kind: DialogKind::ProcTerm(t),
                    }
                } else {
                    PendingAction::None
                }
            }
            TabNavKey::Char('K') if self.submode == SvcSubMode::Processes => {
                if let Some(t) = target {
                    PendingAction::NeedConfirm {
                        message: if is_ko() {
                            format!("PID {} 프로세스를 강제 종료(SIGKILL -9)하시겠습니까?", t)
                        } else {
                            format!("Force kill (SIGKILL -9) process PID {}?", t)
                        },
                        kind: DialogKind::ProcKill(t),
                    }
                } else {
                    PendingAction::None
                }
            }
            TabNavKey::Enter | TabNavKey::Char('i') => {
                if let Some(t) = target {
                    let qt = shell_quote(&t);
                    let script = if self.submode == SvcSubMode::Services {
                        if is_macos() {
                            format!("launchctl list {} 2>/dev/null || launchctl print system/{} 2>/dev/null", qt, qt)
                        } else {
                            format!("systemctl status {} --no-pager -l 2>&1", qt)
                        }
                    } else {
                        format!(
                            "echo '=== {} (PID: {}) ==='; ps -fp {}; echo ''; lsof -p {} 2>/dev/null | head -n 25",
                            tr("Process Details", "프로세스 상세 정보"),
                            t,
                            qt,
                            qt
                        )
                    };
                    let content = run_shell(&script).unwrap_or_else(|| {
                        tr(
                            "Unable to fetch details.",
                            "상세 정보를 가져올 수 없습니다.",
                        )
                        .to_string()
                    });
                    let _ = sudo;
                    PendingAction::ShowDetail {
                        title: format!("{}: {}", tr("Details", "상세 정보"), t),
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

        let mode_str = match self.submode {
            SvcSubMode::Services => {
                if is_macos() {
                    tr(
                        "[launchd Services] (p: Switch to Processes)",
                        "[launchd 서비스 모드] (p키: 프로세스 모드로 전환)",
                    )
                } else {
                    tr(
                        "[systemd Services] (p: Switch to Processes)",
                        "[systemd 서비스 모드] (p키: 프로세스 모드로 전환)",
                    )
                }
            }
            SvcSubMode::Processes => match self.proc_sort {
                ProcSort::Cpu => tr(
                    "[Processes (Sort: CPU%)] (v: Services)",
                    "[프로세스 모드 (정렬: CPU%)] (v키: 서비스 모드)",
                ),
                ProcSort::Mem => tr(
                    "[Processes (Sort: MEM%)] (v: Services)",
                    "[프로세스 모드 (정렬: MEM%)] (v키: 서비스 모드)",
                ),
            },
        };
        let filter_str = if self.filter.is_empty() {
            tr("None (/ to filter)", "없음 (/ 키로 검색)").to_string()
        } else if is_ko() {
            format!("'{}' (/ 키로 초기화)", self.filter)
        } else {
            format!("'{}' (/ to clear)", self.filter)
        };
        let header = Paragraph::new(Line::from(vec![
            Span::styled(
                tr(" Mode: ", " 모드: "),
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw(mode_str),
            Span::raw("  │  "),
            Span::styled(
                tr("Filter: ", "검색: "),
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(filter_str, Style::default().fg(Color::Yellow)),
            Span::raw(if is_ko() {
                format!("  │  총 {}개", self.items.len())
            } else {
                format!("  │  Total {}", self.items.len())
            }),
        ]))
        .block(
            Block::default()
                .title(tr(
                    " Services & Processes Control ",
                    " 서비스 및 프로세스 제어 (Services & Processes) ",
                ))
                .borders(Borders::ALL)
                .border_style(Style::default().fg(Color::DarkGray)),
        );
        f.render_widget(header, chunks[0]);

        let (headers, widths) = match self.submode {
            SvcSubMode::Services => (
                vec![
                    tr("UNIT", "서비스(UNIT)"),
                    "LOAD",
                    "ACTIVE",
                    "SUB",
                    tr("DESCRIPTION", "설명(DESCRIPTION)"),
                ],
                vec![
                    Constraint::Length(34),
                    Constraint::Length(10),
                    Constraint::Length(10),
                    Constraint::Length(14),
                    Constraint::Min(15),
                ],
            ),
            SvcSubMode::Processes => (
                vec![
                    "PID",
                    "USER",
                    "CPU%",
                    "MEM%",
                    "STAT",
                    tr("COMMAND", "명령어(COMMAND)"),
                ],
                vec![
                    Constraint::Length(8),
                    Constraint::Length(14),
                    Constraint::Length(8),
                    Constraint::Length(8),
                    Constraint::Length(7),
                    Constraint::Min(20),
                ],
            ),
        };

        let rows: Vec<Row> = self
            .items
            .iter()
            .map(|item| {
                let st_color = match item.col3.as_str() {
                    "active" => Color::Green,
                    "failed" => Color::Red,
                    "inactive" => Color::DarkGray,
                    _ => Color::White,
                };
                match self.submode {
                    SvcSubMode::Services => Row::new(vec![
                        ratatui::widgets::Cell::from(fit_width(&item.col1, 33)),
                        ratatui::widgets::Cell::from(fit_width(&item.col2, 10)),
                        ratatui::widgets::Cell::from(fit_width(&item.col3, 10))
                            .style(Style::default().fg(st_color)),
                        ratatui::widgets::Cell::from(fit_width(&item.col4, 14)),
                        ratatui::widgets::Cell::from(item.col5.clone()),
                    ]),
                    SvcSubMode::Processes => Row::new(vec![
                        ratatui::widgets::Cell::from(fit_width(&item.col1, 7)),
                        ratatui::widgets::Cell::from(fit_width(&item.col2, 13)),
                        ratatui::widgets::Cell::from(fit_width(&item.col3, 7))
                            .style(Style::default().fg(Color::Yellow)),
                        ratatui::widgets::Cell::from(fit_width(&item.col4, 7))
                            .style(Style::default().fg(Color::Cyan)),
                        ratatui::widgets::Cell::from(fit_width(&item.col5, 6)),
                        ratatui::widgets::Cell::from(item.col6.clone()),
                    ]),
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

        // 테두리(1) + 헤더(1) 제외 실제 데이터 행 영역 반환
        let list_area = Rect {
            x: chunks[1].x + 1,
            y: chunks[1].y + 2,
            width: chunks[1].width.saturating_sub(2),
            height: chunks[1].height.saturating_sub(3),
        };
        Some(list_area)
    }

    pub fn snapshot_lines(&mut self) -> Vec<String> {
        self.load(true);
        let mut out = vec![if is_ko() {
            format!(
                "━━ [2] 서비스 및 프로세스 목록 (총 {}개) ━━",
                self.items.len()
            )
        } else {
            format!(
                "━━ [2] Services & Processes (Total {}) ━━",
                self.items.len()
            )
        }];
        for item in self.items.iter().take(40) {
            if self.submode == SvcSubMode::Processes {
                out.push(format!(
                    "  • {:<8} {:<14} {:<8} {:<8} {:<7} {}",
                    fit_width(&item.col1, 7),
                    fit_width(&item.col2, 13),
                    item.col3,
                    item.col4,
                    fit_width(&item.col5, 6),
                    item.col6
                ));
            } else {
                out.push(format!(
                    "  • {:<32} {:<8} {:<10} {:<12} {}",
                    fit_width(&item.col1, 32),
                    item.col2,
                    item.col3,
                    item.col4,
                    item.col5
                ));
            }
        }
        out
    }
}

/// `ps` 출력 한 줄을 프로세스 `SvcEntry`로 파싱 (STAT과 명령어 칼럼 분리)
pub fn parse_ps_process_line(line: &str) -> Option<SvcEntry> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    let cols: Vec<&str> = trimmed.split_whitespace().collect();
    if cols.len() < 6 {
        return None;
    }
    Some(SvcEntry {
        key: cols[0].to_string(),
        col1: cols[0].to_string(),
        col2: cols[1].to_string(),
        col3: format!("{}%", cols[2]),
        col4: format!("{}%", cols[3]),
        col5: cols[4].to_string(),
        col6: cols[5..].join(" "),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_ps_process_line_separates_stat_and_command() {
        let entry = parse_ps_process_line("92469 alice 44.6 0.8 S Google Chrome Helper (Renderer)")
            .unwrap();
        assert_eq!(entry.col1, "92469");
        assert_eq!(entry.col2, "alice");
        assert_eq!(entry.col3, "44.6%");
        assert_eq!(entry.col4, "0.8%");
        assert_eq!(entry.col5, "S");
        assert_eq!(entry.col6, "Google Chrome Helper (Renderer)");
    }
}
