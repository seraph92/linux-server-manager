// [8] 스토리지 심층 분석, 대용량 파일 탐색 및 캐시/저널 용량 정리 탭 모듈
use std::path::Path;

use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph, Row, Table, TableState};
use ratatui::Frame;

use crate::sudo::SudoManager;
use crate::sys::{fit_width, format_bytes, is_macos, run_shell, shell_quote};
use crate::tabs::{clamp_cursor, move_cursor, DialogKind, PendingAction, TabNavKey};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StorageMode {
    Dirs,
    Files,
}

#[derive(Debug, Clone)]
pub struct StorageItem {
    pub size: String,
    pub kind: String,
    pub mtime: String,
    pub path: String,
}

pub struct StorageTab {
    pub cursor: usize,
    pub mode: StorageMode,
    pub path: String,
    pub loaded: bool,
    pub journal_size: String,
    pub cache_size: String,
    pub partitions: Vec<String>,
    pub items: Vec<StorageItem>,
}

impl Default for StorageTab {
    fn default() -> Self {
        Self::new()
    }
}

impl StorageTab {
    pub fn new() -> Self {
        let default_path = if is_macos() {
            std::env::var("HOME").unwrap_or_else(|_| "/Users".to_string())
        } else {
            "/var".to_string()
        };
        Self {
            cursor: 0,
            mode: StorageMode::Dirs,
            path: default_path,
            loaded: false,
            journal_size: "확인 중".to_string(),
            cache_size: "0 KB".to_string(),
            partitions: Vec::new(),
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
            self.journal_size = run_shell("du -sh \"$HOME/Library/Logs\" 2>/dev/null | awk '{print $1}'")
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "N/A".to_string());
            self.cache_size = run_shell("du -sh \"$HOME/Library/Caches\" 2>/dev/null | awk '{print $1}'")
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "N/A".to_string());
        } else {
            self.journal_size = run_shell("journalctl --disk-usage 2>/dev/null | sed -E 's/.*take up ([0-9.]+[A-Za-z]+).*/\\1/'")
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "N/A".to_string());
            self.cache_size = run_shell("du -sh /var/cache/apt/archives 2>/dev/null | awk '{print $1}'")
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "0 KB".to_string());
        }

        // 파티션 요약
        let df_script = if is_macos() {
            "df -h -l 2>/dev/null | grep -vE 'devfs|map ' | awk 'NR>1 {print $1, $2, $3, $4, $5, $NF}' | head -n 3"
        } else {
            "df -hP -x tmpfs -x devtmpfs -x squashfs -x overlay -x efivarfs 2>/dev/null | awk 'NR>1 {print $1, $2, $3, $4, $5, $NF}' | head -n 3"
        };
        self.partitions = run_shell(df_script)
            .map(|s| s.lines().map(|l| l.to_string()).collect())
            .unwrap_or_default();

        let q_path = shell_quote(&self.path);
        match self.mode {
            StorageMode::Dirs => {
                let flag = if is_macos() { "-d 1" } else { "--max-depth=1" };
                let script = format!("du -xh {} {} 2>/dev/null | sort -hr | head -n 60", flag, q_path);
                let out = if sudo.has_access() {
                    sudo.run_privileged_sh(&script)
                        .ok()
                        .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
                } else {
                    run_shell(&script)
                };
                if let Some(txt) = out {
                    for line in txt.lines() {
                        if let Some((sz, p)) = line.split_once('\t') {
                            let kind = if Path::new(p).is_file() { "FILE" } else { "DIR" };
                            self.items.push(StorageItem {
                                size: sz.trim().to_string(),
                                kind: kind.to_string(),
                                mtime: "-".to_string(),
                                path: p.trim().to_string(),
                            });
                        }
                    }
                }
            }
            StorageMode::Files => {
                let script = if is_macos() {
                    format!(
                        "find {} -xdev -type f -size +20M -exec stat -f \"%z|%Sm|%N\" -t \"%Y-%m-%d\" {{}} + 2>/dev/null | sort -t'|' -k1 -nr | head -n 60",
                        q_path
                    )
                } else {
                    format!(
                        "find {} -xdev -type f -size +20M -printf '%s|%TY-%Tm-%Td|%p\\n' 2>/dev/null | sort -t'|' -k1 -nr | head -n 60",
                        q_path
                    )
                };
                let out = if sudo.has_access() {
                    sudo.run_privileged_sh(&script)
                        .ok()
                        .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
                } else {
                    run_shell(&script)
                };
                if let Some(txt) = out {
                    for line in txt.lines() {
                        let cols: Vec<&str> = line.splitn(3, '|').collect();
                        if cols.len() == 3 {
                            let bytes = cols[0].trim().parse::<u64>().unwrap_or(0);
                            self.items.push(StorageItem {
                                size: format_bytes(bytes),
                                kind: "FILE".to_string(),
                                mtime: cols[1].trim().to_string(),
                                path: cols[2].trim().to_string(),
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
        let target = self.items.get(self.cursor).map(|i| i.path.clone());

        match key {
            TabNavKey::Char('r') | TabNavKey::Char('R') => {
                self.loaded = false;
                PendingAction::Status("스토리지 분석 데이터를 새로고침했습니다.".to_string())
            }
            TabNavKey::Char('v') => {
                self.mode = match self.mode {
                    StorageMode::Dirs => StorageMode::Files,
                    StorageMode::Files => StorageMode::Dirs,
                };
                self.cursor = 0;
                self.loaded = false;
                PendingAction::Status("스토리지 분석 모드를 전환했습니다.".to_string())
            }
            TabNavKey::Char('p') => PendingAction::NeedInput {
                title: "분석할 기준 디렉터리 경로 입력 (예: /var, /home, /)".to_string(),
                initial: self.path.clone(),
                kind: DialogKind::StoragePath,
            },
            TabNavKey::Enter => {
                if let Some(t) = target {
                    if Path::new(&t).is_dir() && t != self.path {
                        self.path = t.clone();
                        self.cursor = 0;
                        self.loaded = false;
                        PendingAction::Status(format!("'{}' 하위 디렉터리로 이동했습니다.", t))
                    } else {
                        let qt = shell_quote(&t);
                        PendingAction::RunExternal {
                            script: format!("stat {} 2>/dev/null; echo ''; ls -lh {} 2>/dev/null | head -n 30", qt, qt),
                            privileged: false,
                            reload_active_tab: false,
                            status_after: None,
                        }
                    }
                } else {
                    PendingAction::None
                }
            }
            TabNavKey::Char('u') => {
                if let Some(parent) = Path::new(&self.path).parent() {
                    let p_str = parent.to_string_lossy().to_string();
                    if !p_str.is_empty() {
                        self.path = p_str.clone();
                        self.cursor = 0;
                        self.loaded = false;
                        return PendingAction::Status(format!("상위 디렉터리('{}')로 이동했습니다.", p_str));
                    }
                }
                PendingAction::None
            }
            TabNavKey::Char('l') | TabNavKey::Char('J') => PendingAction::NeedConfirm {
                message: if is_macos() {
                    "사용자 로그 캐시(~/Library/Logs) 내 7일 이상 된 파일을 정리하시겠습니까?".to_string()
                } else {
                    "7일 이전 시스템 저널 로그(journalctl --vacuum-time=7d)를 정리하시겠습니까?".to_string()
                },
                kind: DialogKind::StorageVacuumJournal,
            },
            TabNavKey::Char('c') => PendingAction::NeedConfirm {
                message: if is_macos() {
                    "/tmp 내 7일 이상 된 임시 파일을 정리하시겠습니까?".to_string()
                } else {
                    "APT 캐시 및 /tmp 내 7일 이상 된 임시 파일을 정리하시겠습니까?".to_string()
                },
                kind: DialogKind::StorageCleanCache,
            },
            TabNavKey::Char('x') => {
                if let Some(t) = target {
                    if ["/", "/var", "/home", "/etc", "/usr", "/System", "/Library"].contains(&t.as_str()) || t == self.path {
                        return PendingAction::Status("시스템 최상위 또는 현재 기준 폴더는 직접 삭제할 수 없습니다.".to_string());
                    }
                    PendingAction::NeedConfirm {
                        message: format!("⚠ 정말로 '{}' 항목을 영구 삭제(rm -rf)하시겠습니까?", t),
                        kind: DialogKind::StorageDelete(t),
                    }
                } else {
                    PendingAction::None
                }
            }
            TabNavKey::Char('b') => {
                let script = if is_macos() {
                    "echo '=== [macOS 디스크/APFS 구조 (diskutil list)] ==='; diskutil list; echo ''; echo '=== [Inode 상세 (df -i -l)] ==='; df -i -l".to_string()
                } else {
                    "echo '=== [블록 디바이스 트리 (lsblk)] ==='; lsblk -o NAME,SIZE,TYPE,FSTYPE,FSUSE%,MOUNTPOINT,MODEL 2>/dev/null; echo ''; echo '=== [Inode 상세] ==='; df -iP -x tmpfs -x devtmpfs".to_string()
                };
                PendingAction::RunExternal {
                    script,
                    privileged: false,
                    reload_active_tab: false,
                    status_after: None,
                }
            }
            _ => PendingAction::None,
        }
    }

    pub fn render(&mut self, f: &mut Frame, area: Rect, sudo: &mut SudoManager) -> Option<Rect> {
        self.load(sudo, false);
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(4),
                Constraint::Length(2 + self.partitions.len().max(1) as u16),
                Constraint::Min(5),
            ])
            .split(area);

        let mode_str = match self.mode {
            StorageMode::Dirs => "[디렉터리별 용량 순위 (du -xh)] (v: 대용량 파일 >20MB)",
            StorageMode::Files => "[대용량 파일(>20MB) 탐색] (v: 디렉터리 순위)",
        };
        let header = Paragraph::new(vec![
            Line::from(vec![
                Span::styled(" 탐색 경로: ", Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD)),
                Span::styled(&self.path, Style::default().fg(Color::Yellow)),
                Span::raw(format!("  │  로그: {}  │  캐시: {}", self.journal_size, self.cache_size)),
            ]),
            Line::from(vec![
                Span::styled(" 분석 모드: ", Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD)),
                Span::raw(mode_str),
            ]),
        ])
        .block(
            Block::default()
                .title(" 스토리지 심층 분석 및 용량 정리 (Storage) ")
                .borders(Borders::ALL)
                .border_style(Style::default().fg(Color::DarkGray)),
        );
        f.render_widget(header, chunks[0]);

        let part_lines: Vec<Line> = if self.partitions.is_empty() {
            vec![Line::from(" 파티션 정보 없음")]
        } else {
            self.partitions
                .iter()
                .map(|p| Line::from(format!(" • {}", p)))
                .collect()
        };
        f.render_widget(
            Paragraph::new(part_lines).block(
                Block::default()
                    .title(" 파티션 현황 (df) ")
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(Color::DarkGray)),
            ),
            chunks[1],
        );

        let rows: Vec<Row> = self
            .items
            .iter()
            .map(|item| {
                let sz_col = if item.size.contains('G') {
                    Color::Red
                } else if item.size.contains('M') {
                    Color::Yellow
                } else {
                    Color::White
                };
                Row::new(vec![
                    ratatui::widgets::Cell::from(fit_width(&item.size, 12)).style(Style::default().fg(sz_col)),
                    ratatui::widgets::Cell::from(fit_width(&item.kind, 6)).style(Style::default().fg(Color::Cyan)),
                    ratatui::widgets::Cell::from(fit_width(&item.mtime, 12)),
                    ratatui::widgets::Cell::from(item.path.clone()),
                ])
            })
            .collect();

        let table = Table::new(
            rows,
            [
                Constraint::Length(12),
                Constraint::Length(7),
                Constraint::Length(12),
                Constraint::Min(20),
            ],
        )
        .header(
            Row::new(vec!["용량(SIZE)", "유형", "수정일", "경로(PATH) [Enter: 진입 / u: 상위]"])
                .style(Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD)),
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
        f.render_stateful_widget(table, chunks[2], &mut state);

        Some(Rect {
            x: chunks[2].x + 1,
            y: chunks[2].y + 2,
            width: chunks[2].width.saturating_sub(2),
            height: chunks[2].height.saturating_sub(3),
        })
    }

    pub fn snapshot_lines(&mut self, sudo: &mut SudoManager) -> Vec<String> {
        self.load(sudo, true);
        let mut out = vec![
            format!("━━ [8] 스토리지 분석 (경로: {}) ━━", self.path),
            format!("로그 점유: {} | 캐시 점유: {}", self.journal_size, self.cache_size),
        ];
        for item in self.items.iter().take(25) {
            out.push(format!("  • {:>10}  [{:<4}]  {}", item.size, item.kind, item.path));
        }
        out
    }
}
