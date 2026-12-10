// [6] 시스템 패키지 관리(brew / apt / dnf / yum) 및 업데이트 탭 모듈
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph, Row, Table, TableState};
use ratatui::Frame;

use crate::i18n::{is_ko, tr};
use crate::sys::{
    command_exists, contains_ci, fit_width, is_macos, run_cmd, run_shell, shell_quote,
};
use crate::tabs::{clamp_cursor, move_cursor, DialogKind, PendingAction, TabNavKey};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PkgManager {
    Brew,
    Apt,
    Dnf,
    Yum,
    Pacman,
    Unknown,
}

impl PkgManager {
    pub fn as_str(self) -> &'static str {
        match self {
            PkgManager::Brew => "BREW",
            PkgManager::Apt => "APT",
            PkgManager::Dnf => "DNF",
            PkgManager::Yum => "YUM",
            PkgManager::Pacman => "PACMAN",
            PkgManager::Unknown => "UNKNOWN",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PkgViewMode {
    Upgradable,
    Installed,
}

#[derive(Debug, Clone)]
pub struct PkgEntry {
    pub name: String,
    pub cur_ver: String,
    pub new_ver: String,
    pub arch: String,
    pub suite: String,
}

pub struct PackagesTab {
    pub cursor: usize,
    pub filter: String,
    pub view_mode: PkgViewMode,
    pub manager: PkgManager,
    pub total_installed: usize,
    pub sec_count: usize,
    pub loaded: bool,
    pub items: Vec<PkgEntry>,
}

impl Default for PackagesTab {
    fn default() -> Self {
        Self::new()
    }
}

impl PackagesTab {
    pub fn new() -> Self {
        Self {
            cursor: 0,
            filter: String::new(),
            view_mode: PkgViewMode::Upgradable,
            manager: PkgManager::Unknown,
            total_installed: 0,
            sec_count: 0,
            loaded: false,
            items: Vec::new(),
        }
    }

    pub fn detect_manager(&mut self) {
        self.manager = if is_macos() && command_exists("brew") {
            PkgManager::Brew
        } else if command_exists("apt") {
            PkgManager::Apt
        } else if command_exists("dnf") {
            PkgManager::Dnf
        } else if command_exists("yum") {
            PkgManager::Yum
        } else if command_exists("pacman") {
            PkgManager::Pacman
        } else if command_exists("brew") {
            PkgManager::Brew
        } else {
            PkgManager::Unknown
        };
    }

    pub fn load(&mut self, force: bool) {
        if self.loaded && !force {
            clamp_cursor(&mut self.cursor, self.items.len());
            return;
        }
        self.detect_manager();
        self.items.clear();
        self.sec_count = 0;

        match self.manager {
            PkgManager::Apt => {
                if self.total_installed == 0 {
                    self.total_installed = run_shell("dpkg-query -f '.\\n' -W 2>/dev/null | wc -l")
                        .and_then(|s| s.trim().parse().ok())
                        .unwrap_or(0);
                }
                match self.view_mode {
                    PkgViewMode::Upgradable => {
                        if let Some(txt) = run_shell("LC_ALL=C apt list --upgradable 2>/dev/null") {
                            for line in txt.lines() {
                                if let Some(entry) = parse_apt_upgradable_line(line) {
                                    if entry.suite.contains("security") {
                                        self.sec_count += 1;
                                    }
                                    if contains_ci(&format!("{} {}", entry.name, entry.suite), &self.filter) {
                                        self.items.push(entry);
                                    }
                                }
                            }
                        }
                    }
                    PkgViewMode::Installed => {
                        if let Some(txt) = run_shell(
                            "dpkg-query -W -f='${Package}|${Version}|${Architecture}|${binary:Summary}\\n' 2>/dev/null | head -n 200",
                        ) {
                            for line in txt.lines() {
                                let cols: Vec<&str> = line.splitn(4, '|').collect();
                                if cols.len() >= 3 && !cols[0].is_empty() {
                                    let desc = cols.get(3).copied().unwrap_or("");
                                    if contains_ci(&format!("{} {}", cols[0], desc), &self.filter) {
                                        self.items.push(PkgEntry {
                                            name: cols[0].to_string(),
                                            cur_ver: cols[1].to_string(),
                                            new_ver: "-".to_string(),
                                            arch: cols[2].to_string(),
                                            suite: desc.to_string(),
                                        });
                                    }
                                }
                            }
                        }
                    }
                }
            }
            PkgManager::Brew => {
                if self.total_installed == 0 {
                    let f_cnt = run_cmd("brew", &["list", "--formula"])
                        .map(|s| s.lines().filter(|l| !l.trim().is_empty()).count())
                        .unwrap_or(0);
                    let c_cnt = run_cmd("brew", &["list", "--cask"])
                        .map(|s| s.lines().filter(|l| !l.trim().is_empty()).count())
                        .unwrap_or(0);
                    self.total_installed = f_cnt + c_cnt;
                }
                match self.view_mode {
                    PkgViewMode::Upgradable => {
                        if let Some(txt) = run_cmd("brew", &["outdated", "--formula", "--verbose"])
                        {
                            for line in txt.lines() {
                                if let Some(entry) = parse_brew_outdated_line(line, false) {
                                    if contains_ci(&entry.name, &self.filter) {
                                        self.items.push(entry);
                                    }
                                }
                            }
                        }
                        if let Some(txt) = run_cmd("brew", &["outdated", "--cask", "--verbose"]) {
                            for line in txt.lines() {
                                if let Some(entry) = parse_brew_outdated_line(line, true) {
                                    if contains_ci(&entry.name, &self.filter) {
                                        self.items.push(entry);
                                    }
                                }
                            }
                        }
                    }
                    PkgViewMode::Installed => {
                        if let Some(txt) =
                            run_shell("brew list --formula --versions 2>/dev/null | head -n 150")
                        {
                            for line in txt.lines() {
                                let cols: Vec<&str> = line.split_whitespace().collect();
                                if cols.len() >= 2 && contains_ci(cols[0], &self.filter) {
                                    self.items.push(PkgEntry {
                                        name: cols[0].to_string(),
                                        cur_ver: cols[1..].join(" "),
                                        new_ver: "-".to_string(),
                                        arch: "formula".to_string(),
                                        suite: "Homebrew Formula".to_string(),
                                    });
                                }
                            }
                        }
                        if let Some(txt) =
                            run_shell("brew list --cask --versions 2>/dev/null | head -n 150")
                        {
                            for line in txt.lines() {
                                let cols: Vec<&str> = line.split_whitespace().collect();
                                if cols.len() >= 2 && contains_ci(cols[0], &self.filter) {
                                    self.items.push(PkgEntry {
                                        name: cols[0].to_string(),
                                        cur_ver: cols[1..].join(" "),
                                        new_ver: "-".to_string(),
                                        arch: "cask".to_string(),
                                        suite: tr(
                                            "Homebrew Cask (GUI App)",
                                            "Homebrew Cask (GUI 앱)",
                                        )
                                        .to_string(),
                                    });
                                }
                            }
                        }
                    }
                }
            }
            PkgManager::Dnf | PkgManager::Yum => {
                let mgr = if self.manager == PkgManager::Dnf {
                    "dnf"
                } else {
                    "yum"
                };
                if let Some(txt) = run_cmd(mgr, &["check-update", "-q"]) {
                    for line in txt.lines() {
                        let cols: Vec<&str> = line.split_whitespace().collect();
                        if cols.len() >= 3
                            && cols[0] != "Last"
                            && cols[0] != "Obsoleting"
                            && contains_ci(cols[0], &self.filter)
                        {
                            self.items.push(PkgEntry {
                                name: cols[0].to_string(),
                                cur_ver: "installed".to_string(),
                                new_ver: cols[1].to_string(),
                                arch: "-".to_string(),
                                suite: cols[2].to_string(),
                            });
                        }
                    }
                }
            }
            _ => {}
        }

        self.loaded = true;
        clamp_cursor(&mut self.cursor, self.items.len());
    }

    pub fn handle_key(&mut self, key: TabNavKey) -> PendingAction {
        let total = self.items.len();
        if move_cursor(&mut self.cursor, total, key) {
            return PendingAction::None;
        }
        let target = self.items.get(self.cursor).map(|p| p.name.clone());

        match key {
            TabNavKey::Char('r') | TabNavKey::Char('R') => {
                self.loaded = false;
                PendingAction::Status(
                    tr("Refreshed package list.", "패키지 목록을 새로고침했습니다.").to_string(),
                )
            }
            TabNavKey::Char('v') => {
                self.view_mode = match self.view_mode {
                    PkgViewMode::Upgradable => PkgViewMode::Installed,
                    PkgViewMode::Installed => PkgViewMode::Upgradable,
                };
                self.cursor = 0;
                self.loaded = false;
                PendingAction::Status(
                    tr(
                        "Switched package view mode.",
                        "패키지 조회 모드를 전환했습니다.",
                    )
                    .to_string(),
                )
            }
            TabNavKey::Char('/') => PendingAction::NeedInput {
                title: tr(
                    "Enter package name to filter (empty for all)",
                    "검색할 패키지 이름 입력 (빈 값이면 전체)",
                )
                .to_string(),
                initial: self.filter.clone(),
                kind: DialogKind::PkgFilter,
            },
            TabNavKey::Char('u') => match self.manager {
                PkgManager::Brew => PendingAction::RunExternal {
                    script: "brew update".to_string(),
                    privileged: false,
                    reload_active_tab: true,
                    status_after: Some(
                        tr(
                            "Homebrew repository updated (brew update).",
                            "Homebrew 저장소 갱신(brew update) 완료.",
                        )
                        .to_string(),
                    ),
                },
                PkgManager::Apt => {
                    PendingAction::NeedSudoThen(Box::new(PendingAction::RunExternal {
                        script: "apt update".to_string(),
                        privileged: true,
                        reload_active_tab: true,
                        status_after: Some(
                            tr("apt update complete.", "apt update 완료.").to_string(),
                        ),
                    }))
                }
                PkgManager::Dnf | PkgManager::Yum => {
                    let mgr = if self.manager == PkgManager::Dnf {
                        "dnf"
                    } else {
                        "yum"
                    };
                    PendingAction::NeedSudoThen(Box::new(PendingAction::RunExternal {
                        script: format!("{} makecache", mgr),
                        privileged: true,
                        reload_active_tab: true,
                        status_after: Some(
                            tr("Package cache refreshed.", "패키지 캐시 갱신 완료.").to_string(),
                        ),
                    }))
                }
                _ => PendingAction::None,
            },
            TabNavKey::Char('U') => PendingAction::NeedConfirm {
                message: if is_ko() {
                    format!(
                        "업그레이드 가능한 전체 패키지({}개)를 일괄 업그레이드하시겠습니까?",
                        total
                    )
                } else {
                    format!("Upgrade all {} upgradable packages?", total)
                },
                kind: DialogKind::PkgUpgradeAll,
            },
            TabNavKey::Char('s') => {
                target.map_or(PendingAction::None, |t| PendingAction::NeedConfirm {
                    message: if is_ko() {
                        format!(
                            "선택한 '{}' 패키지를 최신 버전으로 업데이트하시겠습니까?",
                            t
                        )
                    } else {
                        format!("Upgrade selected package '{}'?", t)
                    },
                    kind: DialogKind::PkgUpgradeOne(t),
                })
            }
            TabNavKey::Char('i') => PendingAction::NeedInput {
                title: tr(
                    "Enter package name(s) to install (space-separated)",
                    "새로 설치할 패키지 이름 입력 (공백 구분 가능)",
                )
                .to_string(),
                initial: String::new(),
                kind: DialogKind::PkgInstall,
            },
            TabNavKey::Char('x') => {
                let def = target.unwrap_or_default();
                PendingAction::NeedInput {
                    title: tr(
                        "Confirm package name to remove",
                        "삭제(remove)할 패키지 이름 확인",
                    )
                    .to_string(),
                    initial: def,
                    kind: DialogKind::PkgRemove,
                }
            }
            TabNavKey::Char('a') => PendingAction::NeedConfirm {
                message: tr(
                    "Clean unused dependencies and package caches?",
                    "불필요한 의존성 패키지 및 캐시를 정리하시겠습니까?",
                )
                .to_string(),
                kind: DialogKind::PkgClean,
            },
            TabNavKey::Enter => {
                if let Some(t) = target {
                    let is_cask = self
                        .items
                        .get(self.cursor)
                        .map(|p| p.arch == "cask")
                        .unwrap_or(false);
                    let qt = shell_quote(&t);
                    let script = if self.manager == PkgManager::Brew {
                        if is_cask {
                            format!("brew info --cask {}", qt)
                        } else {
                            format!("brew info {}", qt)
                        }
                    } else {
                        format!("apt show {} 2>/dev/null || dpkg -s {} 2>/dev/null", qt, qt)
                    };
                    PendingAction::RunExternal {
                        script,
                        privileged: false,
                        reload_active_tab: false,
                        status_after: None,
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
            .constraints([Constraint::Length(4), Constraint::Min(5)])
            .split(area);

        let reboot_needed = std::path::Path::new("/var/run/reboot-required").exists();
        let mode_str = match self.view_mode {
            PkgViewMode::Upgradable => {
                if is_ko() {
                    format!(
                        "[업데이트 가능 ({}개 / 보안 {}개)] (v: 설치됨 보기)",
                        self.items.len(),
                        self.sec_count
                    )
                } else {
                    format!(
                        "[Upgradable ({} / Security {})] (v: Installed)",
                        self.items.len(),
                        self.sec_count
                    )
                }
            }
            PkgViewMode::Installed => {
                if is_ko() {
                    format!(
                        "[설치된 패키지 (전체 {}개 중 상위)] (v: 업데이트 보기)",
                        self.total_installed
                    )
                } else {
                    format!(
                        "[Installed Packages (top of {})] (v: Upgradable)",
                        self.total_installed
                    )
                }
            }
        };
        let header = Paragraph::new(vec![
            Line::from(vec![
                Span::styled(
                    tr(" Installed: ", " 전체 설치: "),
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::raw(if is_ko() {
                    format!("{}개  │  ", self.total_installed)
                } else {
                    format!("{}  │  ", self.total_installed)
                }),
                Span::styled(
                    tr("Reboot: ", "재부팅: "),
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    if reboot_needed {
                        tr("⚠ Required", "⚠ 필요")
                    } else {
                        tr("Not needed", "불필요")
                    },
                    Style::default().fg(if reboot_needed {
                        Color::Red
                    } else {
                        Color::Green
                    }),
                ),
                Span::raw(format!(
                    "  │  {}: {}",
                    tr("Filter", "검색"),
                    if self.filter.is_empty() {
                        tr("None", "없음")
                    } else {
                        &self.filter
                    }
                )),
            ]),
            Line::from(vec![
                Span::styled(
                    tr(" View Mode: ", " 조회 모드: "),
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::raw(mode_str),
            ]),
        ])
        .block(
            Block::default()
                .title(if is_ko() {
                    format!(" 시스템 패키지 관리 ({}) ", self.manager.as_str())
                } else {
                    format!(" System Package Manager ({}) ", self.manager.as_str())
                })
                .borders(Borders::ALL)
                .border_style(Style::default().fg(Color::DarkGray)),
        );
        f.render_widget(header, chunks[0]);

        let rows: Vec<Row> = self
            .items
            .iter()
            .map(|p| {
                let suite_col = if p.suite.contains("security") {
                    Color::Red
                } else {
                    Color::White
                };
                Row::new(vec![
                    ratatui::widgets::Cell::from(fit_width(&p.name, 26)),
                    ratatui::widgets::Cell::from(fit_width(&p.cur_ver, 20)),
                    ratatui::widgets::Cell::from(fit_width(&p.new_ver, 20))
                        .style(Style::default().fg(Color::Green)),
                    ratatui::widgets::Cell::from(fit_width(&p.arch, 8)),
                    ratatui::widgets::Cell::from(p.suite.clone())
                        .style(Style::default().fg(suite_col)),
                ])
            })
            .collect();

        let table = Table::new(
            rows,
            [
                Constraint::Length(26),
                Constraint::Length(20),
                Constraint::Length(20),
                Constraint::Length(8),
                Constraint::Min(15),
            ],
        )
        .header(
            Row::new(vec![
                tr("PACKAGE", "패키지명"),
                tr("CURRENT", "현재 버전"),
                tr("NEW", "새 버전"),
                tr("TYPE/ARCH", "구분/ARCH"),
                tr("REPO / SUMMARY", "저장소/설명"),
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

    pub fn snapshot_lines(&mut self) -> Vec<String> {
        self.load(true);
        let mut out = vec![if is_ko() {
            format!(
                "━━ [6] 패키지 현황 ({}, 업데이트 가능 {}개 / 전체 설치 {}개) ━━",
                self.manager.as_str(),
                self.items.len(),
                self.total_installed
            )
        } else {
            format!(
                "━━ [6] Packages ({}, {} upgradable / {} installed) ━━",
                self.manager.as_str(),
                self.items.len(),
                self.total_installed
            )
        }];
        for p in self.items.iter().take(40) {
            out.push(format!(
                "  • {:<26} {} -> {} [{}]",
                p.name, p.cur_ver, p.new_ver, p.suite
            ));
        }
        out
    }
}

pub fn parse_apt_upgradable_line(line: &str) -> Option<PkgEntry> {
    let clean = line.trim();
    if clean.is_empty() || clean.starts_with("Listing...") || clean.starts_with("열거") {
        return None;
    }
    let mut parts = clean.split_whitespace();
    let pkg_suite = parts.next()?;
    let (pkg, suite) = pkg_suite.split_once('/')?;
    let new_ver = parts.next().unwrap_or("-");
    let arch = parts.next().unwrap_or("-");
    let old_ver = clean
        .rsplit_once(": ")
        .map(|(_, r)| r.trim_end_matches(']'))
        .unwrap_or("-");
    Some(PkgEntry {
        name: pkg.to_string(),
        cur_ver: old_ver.to_string(),
        new_ver: new_ver.to_string(),
        arch: arch.to_string(),
        suite: suite.to_string(),
    })
}

pub fn parse_brew_outdated_line(line: &str, is_cask: bool) -> Option<PkgEntry> {
    let cols: Vec<&str> = line.split_whitespace().collect();
    if cols.is_empty() {
        return None;
    }
    let name = cols[0].to_string();
    let cur_ver = cols
        .get(1)
        .map(|s| s.trim_matches(|c| c == '(' || c == ')'))
        .unwrap_or("-")
        .to_string();
    let new_ver = cols.get(3).copied().unwrap_or("-").to_string();
    Some(PkgEntry {
        name,
        cur_ver,
        new_ver,
        arch: if is_cask { "cask" } else { "formula" }.to_string(),
        suite: if is_cask {
            tr("homebrew-cask (GUI App)", "homebrew-cask (GUI 앱)")
        } else {
            "homebrew"
        }
        .to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_apt_and_brew_lines() {
        let apt = parse_apt_upgradable_line(
            "openssl/jammy-security 3.0.2-0ubuntu1.15 amd64 [upgradable from: 3.0.2-0ubuntu1.14]",
        )
        .unwrap();
        assert_eq!(apt.name, "openssl");
        assert_eq!(apt.suite, "jammy-security");
        assert_eq!(apt.new_ver, "3.0.2-0ubuntu1.15");
        assert_eq!(apt.cur_ver, "3.0.2-0ubuntu1.14");

        let brew = parse_brew_outdated_line("git (2.45.0) < 2.46.0", false).unwrap();
        assert_eq!(brew.name, "git");
        assert_eq!(brew.cur_ver, "2.45.0");
        assert_eq!(brew.new_ver, "2.46.0");
        assert_eq!(brew.arch, "formula");

        let cask = parse_brew_outdated_line("visual-studio-code (1.95.0) != 1.96.0", true).unwrap();
        assert_eq!(cask.name, "visual-studio-code");
        assert_eq!(cask.arch, "cask");
        assert_eq!(cask.new_ver, "1.96.0");
    }
}
