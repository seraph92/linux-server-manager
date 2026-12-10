// [3] 실시간 로그 뷰어 및 검색 탭 모듈 (macOS log / Linux journalctl & syslog)
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};
use ratatui::Frame;

use crate::i18n::{is_ko, tr};
use crate::sudo::SudoManager;
use crate::sys::{contains_ci, is_macos, run_cmd, run_shell, shell_quote};
use crate::tabs::{DialogKind, PendingAction, TabNavKey};

#[derive(Debug, Clone)]
struct LogSource {
    id: &'static str,
    name_en: &'static str,
    name_ko: &'static str,
}

impl LogSource {
    fn label(&self) -> &'static str {
        tr(self.name_en, self.name_ko)
    }
}

pub struct LogsTab {
    sources: Vec<LogSource>,
    pub source_idx: usize,
    pub unit_name: String,
    pub grep: String,
    pub scroll: usize,
    pub lines: Vec<String>,
    pub loaded: bool,
}

impl Default for LogsTab {
    fn default() -> Self {
        Self::new()
    }
}

impl LogsTab {
    pub fn new() -> Self {
        let (sources, unit_name) = if is_macos() {
            (
                vec![
                    LogSource {
                        id: "mac:all",
                        name_en: "Unified Log (log show 5m)",
                        name_ko: "통합 로그(log show 5m)",
                    },
                    LogSource {
                        id: "mac:err",
                        name_en: "Error Log (Error/Fault)",
                        name_ko: "에러 로그(Error/Fault)",
                    },
                    LogSource {
                        id: "mac:kernel",
                        name_en: "Kernel Log (kernel)",
                        name_ko: "커널 로그(kernel)",
                    },
                    LogSource {
                        id: "mac:proc",
                        name_en: "Process Log",
                        name_ko: "특정 프로세스 로그",
                    },
                    LogSource {
                        id: "file:/var/log/system.log",
                        name_en: "/var/log/system.log",
                        name_ko: "/var/log/system.log",
                    },
                    LogSource {
                        id: "file:/var/log/install.log",
                        name_en: "/var/log/install.log",
                        name_ko: "/var/log/install.log",
                    },
                ],
                "sshd".to_string(),
            )
        } else {
            (
                vec![
                    LogSource {
                        id: "journal:all",
                        name_en: "System All (journalctl)",
                        name_ko: "시스템 전체(journalctl)",
                    },
                    LogSource {
                        id: "journal:err",
                        name_en: "Error/Critical (-p err)",
                        name_ko: "에러/치명적 로그(-p err)",
                    },
                    LogSource {
                        id: "journal:kernel",
                        name_en: "Kernel Log (dmesg/-k)",
                        name_ko: "커널 로그(dmesg/-k)",
                    },
                    LogSource {
                        id: "journal:unit",
                        name_en: "Specific Unit (-u)",
                        name_ko: "특정 유닛 로그(-u)",
                    },
                    LogSource {
                        id: "file:/var/log/syslog",
                        name_en: "/var/log/syslog",
                        name_ko: "/var/log/syslog",
                    },
                    LogSource {
                        id: "file:/var/log/auth.log",
                        name_en: "/var/log/auth.log",
                        name_ko: "/var/log/auth.log",
                    },
                ],
                "ssh.service".to_string(),
            )
        };
        Self {
            sources,
            source_idx: 0,
            unit_name,
            grep: String::new(),
            scroll: 0,
            lines: Vec::new(),
            loaded: false,
        }
    }

    pub fn load(&mut self, sudo: &mut SudoManager, force: bool) {
        if self.loaded && !force {
            return;
        }
        let src = self.sources[self.source_idx].id;
        let fetch_count = 200;
        let q_unit = shell_quote(&self.unit_name);

        let raw_output = match src {
            "mac:all" => run_shell(&format!("log show --last 5m --style compact 2>/dev/null | tail -n {}", fetch_count)),
            "mac:err" => run_shell(&format!(
                "log show --last 30m --predicate 'messageType == error OR messageType == fault' --style compact 2>/dev/null | tail -n {}",
                fetch_count
            )),
            "mac:kernel" => run_shell(&format!(
                "log show --last 15m --predicate 'process == \"kernel\"' --style compact 2>/dev/null | tail -n {}",
                fetch_count
            )),
            "mac:proc" => {
                // 셸을 거치지 않고 인자 배열로 직접 실행 (프로세스명에 따옴표 등이 있어도 안전)
                let predicate = mac_proc_predicate(&self.unit_name);
                run_cmd(
                    "log",
                    &["show", "--last", "30m", "--predicate", &predicate, "--style", "compact"],
                )
                .map(|out| tail_lines(&out, fetch_count))
            }
            "journal:all" => run_shell(&format!("journalctl -n {} --no-pager -o short-iso 2>/dev/null", fetch_count)),
            "journal:err" => run_shell(&format!("journalctl -p err..emerg -n {} --no-pager -o short-iso 2>/dev/null", fetch_count)),
            "journal:kernel" => run_shell(&format!("journalctl -k -n {} --no-pager -o short-iso 2>/dev/null", fetch_count)),
            "journal:unit" => run_shell(&format!(
                "journalctl -u {} -n {} --no-pager -o short-iso 2>/dev/null",
                q_unit, fetch_count
            )),
            s if s.starts_with("file:") => {
                let path = &s[5..];
                if let Ok(content) = std::fs::read_to_string(path) {
                    let tail: Vec<&str> = content.lines().rev().take(fetch_count).collect();
                    Some(tail.into_iter().rev().collect::<Vec<_>>().join("\n"))
                } else if sudo.has_access() {
                    let cmd = format!("tail -n {} {}", fetch_count, shell_quote(path));
                    sudo.run_privileged_sh(&cmd)
                        .ok()
                        .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
                } else {
                    Some(if is_ko() {
                        format!(
                            "[안내] {} 파일 조회에는 관리자 권한이 필요합니다. [A] 키로 sudo 인증 후 [R] 키로 새로고침하세요.",
                            path
                        )
                    } else {
                        format!(
                            "[Notice] Root privileges required to read {}. Press [A] to authenticate sudo, then [R] to refresh.",
                            path
                        )
                    })
                }
            }
            _ => None,
        };

        let text = raw_output.unwrap_or_default();
        self.lines = text
            .lines()
            .filter(|l| !l.trim().is_empty())
            .filter(|l| contains_ci(l, &self.grep))
            .map(|l| l.to_string())
            .collect();
        self.loaded = true;
    }

    pub fn handle_key(&mut self, key: TabNavKey) -> PendingAction {
        match key {
            TabNavKey::Char('s') | TabNavKey::Right => {
                self.source_idx = (self.source_idx + 1) % self.sources.len();
                self.scroll = 0;
                self.loaded = false;
                PendingAction::Status(format!(
                    "{}: {}",
                    tr("Log source changed", "로그 소스 변경"),
                    self.sources[self.source_idx].label()
                ))
            }
            TabNavKey::Left => {
                self.source_idx = (self.source_idx + self.sources.len() - 1) % self.sources.len();
                self.scroll = 0;
                self.loaded = false;
                PendingAction::Status(format!(
                    "{}: {}",
                    tr("Log source changed", "로그 소스 변경"),
                    self.sources[self.source_idx].label()
                ))
            }
            TabNavKey::Up | TabNavKey::Char('k') => {
                self.scroll = self.scroll.saturating_add(3);
                PendingAction::None
            }
            TabNavKey::Down | TabNavKey::Char('j') => {
                self.scroll = self.scroll.saturating_sub(3);
                PendingAction::None
            }
            TabNavKey::PageUp => {
                self.scroll = self.scroll.saturating_add(15);
                PendingAction::None
            }
            TabNavKey::PageDown => {
                self.scroll = self.scroll.saturating_sub(15);
                PendingAction::None
            }
            TabNavKey::Char('b') => {
                self.scroll = 0;
                PendingAction::Status(
                    tr(
                        "Jumped to latest log entries.",
                        "가장 최신 로그 위치로 이동했습니다.",
                    )
                    .to_string(),
                )
            }
            TabNavKey::Char('r') | TabNavKey::Char('R') => {
                self.loaded = false;
                PendingAction::Status(tr("Refreshed logs.", "로그를 새로고침했습니다.").to_string())
            }
            TabNavKey::Char('/') => PendingAction::NeedInput {
                title: tr(
                    "Enter log filter keyword (empty to clear)",
                    "로그 내 검색할 키워드 입력 (초기화하려면 빈 값 입력)",
                )
                .to_string(),
                initial: self.grep.clone(),
                kind: DialogKind::LogFilter,
            },
            TabNavKey::Char('u') => PendingAction::NeedInput {
                title: tr(
                    "Enter service/process name (e.g. ssh.service / sshd)",
                    "조회할 서비스/프로세스 이름 입력 (예: ssh.service / sshd)",
                )
                .to_string(),
                initial: self.unit_name.clone(),
                kind: DialogKind::LogUnit,
            },
            TabNavKey::Char('f') => {
                let src = self.sources[self.source_idx].id;
                let qu = shell_quote(&self.unit_name);
                let (script, privileged) = match src {
                    "mac:all" => (format!("echo '=== {} ==='; log stream --style compact", tr("macOS Live Log (Ctrl+C to exit)", "macOS 실시간 로그 (Ctrl+C 종료)")), false),
                    "mac:err" => (format!("echo '=== {} ==='; log stream --level error --style compact", tr("macOS Live Error Log (Ctrl+C to exit)", "macOS 실시간 에러 로그 (Ctrl+C 종료)")), false),
                    "mac:kernel" => (format!("echo '=== {} ==='; log stream --predicate 'process == \"kernel\"' --style compact", tr("macOS Live Kernel Log (Ctrl+C to exit)", "macOS 실시간 커널 로그 (Ctrl+C 종료)")), false),
                    "mac:proc" => (
                        format!(
                            "echo {}; log stream --predicate {} --style compact",
                            shell_quote(&format!("=== macOS {} (Ctrl+C) ===", self.unit_name)),
                            shell_quote(&mac_proc_predicate(&self.unit_name))
                        ),
                        false,
                    ),
                    "journal:all" => (format!("echo '=== {} ==='; journalctl -f", tr("Live Log (Ctrl+C to exit)", "실시간 로그 (Ctrl+C 종료)")), false),
                    "journal:err" => (format!("echo '=== {} ==='; journalctl -p err..emerg -f", tr("Live Error Log (Ctrl+C to exit)", "실시간 에러 로그 (Ctrl+C 종료)")), false),
                    "journal:kernel" => (format!("echo '=== {} ==='; journalctl -k -f", tr("Live Kernel Log (Ctrl+C to exit)", "실시간 커널 로그 (Ctrl+C 종료)")), false),
                    "journal:unit" => (
                        format!(
                            "echo {}; journalctl -u {} -f",
                            shell_quote(&format!("=== {} (Ctrl+C) ===", self.unit_name)),
                            qu
                        ),
                        false,
                    ),
                    s if s.starts_with("file:") => (format!("tail -f {}", shell_quote(&s[5..])), true),
                    _ => return PendingAction::None,
                };
                if privileged {
                    PendingAction::NeedSudoThen(Box::new(PendingAction::RunExternal {
                        script,
                        privileged: true,
                        reload_active_tab: false,
                        status_after: None,
                    }))
                } else {
                    PendingAction::RunExternal {
                        script,
                        privileged: false,
                        reload_active_tab: false,
                        status_after: None,
                    }
                }
            }
            _ => PendingAction::None,
        }
    }

    pub fn render(&mut self, f: &mut Frame, area: Rect, sudo: &mut SudoManager) -> Option<Rect> {
        self.load(sudo, false);
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Length(3), Constraint::Min(5)])
            .split(area);

        let src = &self.sources[self.source_idx];
        let unit_info = if src.id == "journal:unit" || src.id == "mac:proc" {
            format!(" ({})", self.unit_name)
        } else {
            String::new()
        };
        let grep_str = if self.grep.is_empty() {
            tr("None (/ to filter)", "없음 (/ 키)").to_string()
        } else {
            format!("'{}'", self.grep)
        };
        let header = Paragraph::new(Line::from(vec![
            Span::styled(
                tr(" Source: ", " 소스: "),
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!("{}{}", src.label(), unit_info),
                Style::default().fg(Color::White).bg(Color::Blue),
            ),
            Span::raw("  │  "),
            Span::styled(
                tr("Filter: ", "검색어: "),
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(grep_str, Style::default().fg(Color::Yellow)),
            Span::raw(if is_ko() {
                format!("  │  오프셋: 위로 {}줄", self.scroll)
            } else {
                format!("  │  Offset: {} lines up", self.scroll)
            }),
        ]))
        .block(
            Block::default()
                .title(tr(
                    " Real-Time Log Viewer [s/←/→: Switch Source] ",
                    " 실시간 로그 뷰어 및 검색 (Logs) [s/←/→: 소스 전환] ",
                ))
                .borders(Borders::ALL)
                .border_style(Style::default().fg(Color::DarkGray)),
        );
        f.render_widget(header, chunks[0]);

        let view_h = chunks[1].height.saturating_sub(2) as usize;
        let total = self.lines.len();
        let max_scroll = total.saturating_sub(view_h);
        if self.scroll > max_scroll {
            self.scroll = max_scroll;
        }
        let end = total.saturating_sub(self.scroll);
        let start = end.saturating_sub(view_h);

        let view_lines: Vec<Line> = if total == 0 {
            vec![Line::from(Span::styled(
                tr(
                    " No log entries to display.",
                    " 표시할 로그 항목이 없습니다.",
                ),
                Style::default().fg(Color::Yellow),
            ))]
        } else {
            self.lines[start..end]
                .iter()
                .map(|l| {
                    let low = l.to_lowercase();
                    let style = if low.contains("error")
                        || low.contains("fail")
                        || low.contains("crit")
                        || low.contains("denied")
                        || low.contains("fault")
                    {
                        Style::default().fg(Color::Red)
                    } else if low.contains("warn") {
                        Style::default().fg(Color::Yellow)
                    } else {
                        Style::default().fg(Color::White)
                    };
                    Line::from(Span::styled(format!(" {}", l), style))
                })
                .collect()
        };

        let log_widget = Paragraph::new(view_lines).block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(Color::DarkGray)),
        );
        f.render_widget(log_widget, chunks[1]);
        None
    }

    pub fn snapshot_lines(&mut self, sudo: &mut SudoManager) -> Vec<String> {
        self.load(sudo, true);
        let mut out = vec![format!(
            "{} ({}) ━━",
            tr("━━ [3] Log Snapshot", "━━ [3] 로그 스냅샷"),
            self.sources[self.source_idx].label()
        )];
        for l in self.lines.iter().rev().take(30).rev() {
            out.push(format!("  {}", l));
        }
        out
    }
}

/// macOS `log show` NSPredicate용 프로세스명 문자열 리터럴 생성 (역슬래시/큰따옴표 이스케이프)
pub fn mac_proc_predicate(name: &str) -> String {
    let escaped = name.replace('\\', "\\\\").replace('"', "\\\"");
    format!("process == \"{}\"", escaped)
}

/// 문자열의 마지막 n줄만 반환
pub fn tail_lines(text: &str, n: usize) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.len().saturating_sub(n);
    lines[start..].join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mac_proc_predicate_escapes_quotes() {
        assert_eq!(mac_proc_predicate("kernel"), "process == \"kernel\"");
        assert_eq!(
            mac_proc_predicate("a\"b'c\\"),
            "process == \"a\\\"b'c\\\\\""
        );
        assert_eq!(tail_lines("1\n2\n3", 2), "2\n3");
        assert_eq!(tail_lines("1", 5), "1");
    }
}
