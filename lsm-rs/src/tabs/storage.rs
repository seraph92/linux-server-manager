// [8] 스토리지 심층 분석, 대용량 파일 탐색 및 캐시/저널 용량 정리 탭 모듈
use std::path::Path;
use std::sync::mpsc::{self, Receiver};

use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph, Row, Table, TableState};
use ratatui::Frame;

use crate::i18n::{is_ko, tr};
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

#[derive(Debug, Clone)]
pub struct StorageLoadResult {
    pub generation: u64,
    pub journal_size: String,
    pub cache_size: String,
    pub items: Vec<StorageItem>,
}

pub struct StorageTab {
    pub cursor: usize,
    pub mode: StorageMode,
    pub path: String,
    pub loaded: bool,
    pub loading: bool,
    pub generation: u64,
    pub spinner_tick: usize,
    rx: Option<Receiver<StorageLoadResult>>,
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
            loading: false,
            generation: 0,
            spinner_tick: 0,
            rx: None,
            journal_size: tr("Checking", "확인 중").to_string(),
            cache_size: tr("Checking", "확인 중").to_string(),
            partitions: Vec::new(),
            items: Vec::new(),
        }
    }

    /// 기존 캐시 및 진행 중인 백그라운드 로딩 결과를 무효화
    pub fn invalidate(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.loaded = false;
        self.loading = false;
        self.rx = None;
    }

    /// 빠른 파티션 요약(df)만 즉시 로드
    fn load_partitions(&mut self) {
        let df_script = if is_macos() {
            "df -h -l 2>/dev/null | grep -vE 'devfs|map ' | awk 'NR>1 {print $1, $2, $3, $4, $5, $NF}' | head -n 3"
        } else {
            "df -hP -x tmpfs -x devtmpfs -x squashfs -x overlay -x efivarfs 2>/dev/null | awk 'NR>1 {print $1, $2, $3, $4, $5, $NF}' | head -n 3"
        };
        self.partitions = run_shell(df_script)
            .map(|s| s.lines().filter_map(format_partition_line).collect())
            .unwrap_or_default();
    }

    /// UI 스레드를 블로킹하지 않고 백그라운드 스레드에서 스토리지 용량 분석 시작
    pub fn start_async_load(&mut self, force: bool) {
        if !force && (self.loaded || self.loading) {
            clamp_cursor(&mut self.cursor, self.items.len());
            return;
        }
        if force {
            self.generation = self.generation.wrapping_add(1);
        }
        self.loaded = false;
        self.loading = true;
        self.items.clear();
        self.journal_size = tr("Analyzing...", "분석 중...").to_string();
        self.cache_size = tr("Analyzing...", "분석 중...").to_string();
        self.load_partitions();

        let generation = self.generation;
        let path = self.path.clone();
        let mode = self.mode;
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);

        std::thread::spawn(move || {
            let can_sudo_nopass = std::process::Command::new("sudo")
                .args(["-n", "true"])
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .map(|s| s.success())
                .unwrap_or(false);
            let res = collect_storage_data(generation, &path, mode, can_sudo_nopass, None);
            let _ = tx.send(res);
        });
    }

    /// 백그라운드 스레드 완료 여부 폴링
    pub fn poll_async(&mut self) {
        if self.loading {
            self.spinner_tick = self.spinner_tick.wrapping_add(1);
        }
        if let Some(rx) = &self.rx {
            if let Ok(res) = rx.try_recv() {
                self.apply_result(res);
            }
        }
    }

    /// 수신한 결과를 generation 검사 후 반영 (테스트 가능하도록 분리)
    pub fn apply_result(&mut self, res: StorageLoadResult) {
        if res.generation != self.generation {
            return;
        }
        self.journal_size = res.journal_size;
        self.cache_size = res.cache_size;
        self.items = res.items;
        self.loading = false;
        self.loaded = true;
        self.rx = None;
        clamp_cursor(&mut self.cursor, self.items.len());
    }

    /// CLI 스냅샷 전용 동기 로드
    pub fn load_sync(&mut self, sudo: &mut SudoManager) {
        self.invalidate();
        self.load_partitions();
        let can_sudo = sudo.has_access();
        let res =
            collect_storage_data(self.generation, &self.path, self.mode, can_sudo, Some(sudo));
        self.apply_result(res);
    }

    pub fn handle_key(&mut self, key: TabNavKey) -> PendingAction {
        let total = self.items.len();
        if move_cursor(&mut self.cursor, total, key) {
            return PendingAction::None;
        }
        let target = self.items.get(self.cursor).map(|i| i.path.clone());

        match key {
            TabNavKey::Char('r') | TabNavKey::Char('R') => {
                self.invalidate();
                self.start_async_load(true);
                PendingAction::Status(
                    tr(
                        "Refreshing storage analytics in background...",
                        "스토리지 분석 데이터를 백그라운드에서 새로고침합니다.",
                    )
                    .to_string(),
                )
            }
            TabNavKey::Char('v') => {
                self.mode = match self.mode {
                    StorageMode::Dirs => StorageMode::Files,
                    StorageMode::Files => StorageMode::Dirs,
                };
                self.cursor = 0;
                self.invalidate();
                self.start_async_load(true);
                PendingAction::Status(
                    tr(
                        "Switched storage analysis mode.",
                        "스토리지 분석 모드를 전환했습니다.",
                    )
                    .to_string(),
                )
            }
            TabNavKey::Char('w') | TabNavKey::Char('W') => PendingAction::OpenCleanupWizard,
            TabNavKey::Char('U') => PendingAction::OpenAppUninstaller,
            TabNavKey::Char('D') => PendingAction::OpenDuplicateFinder,
            TabNavKey::Char('p') => PendingAction::NeedInput {
                title: tr(
                    "Enter base directory path to analyze (e.g. /var, /home, /)",
                    "분석할 기준 디렉터리 경로 입력 (예: /var, /home, /)",
                )
                .to_string(),
                initial: self.path.clone(),
                kind: DialogKind::StoragePath,
            },
            TabNavKey::Enter => {
                if let Some(t) = target {
                    if Path::new(&t).is_dir() && t != self.path {
                        self.path = t.clone();
                        self.cursor = 0;
                        self.invalidate();
                        self.start_async_load(true);
                        PendingAction::Status(if is_ko() {
                            format!("'{}' 하위 디렉터리로 이동했습니다.", t)
                        } else {
                            format!("Entered directory '{}'.", t)
                        })
                    } else {
                        let qt = shell_quote(&t);
                        PendingAction::RunExternal {
                            script: format!(
                                "stat {} 2>/dev/null; echo ''; ls -lh {} 2>/dev/null | head -n 30",
                                qt, qt
                            ),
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
                        self.invalidate();
                        self.start_async_load(true);
                        return PendingAction::Status(if is_ko() {
                            format!("상위 디렉터리('{}')로 이동했습니다.", p_str)
                        } else {
                            format!("Moved to parent directory '{}'.", p_str)
                        });
                    }
                }
                PendingAction::None
            }
            TabNavKey::Char('l') | TabNavKey::Char('J') => PendingAction::NeedConfirm {
                message: if is_macos() {
                    tr(
                        "Clean files older than 7 days in ~/Library/Logs?",
                        "사용자 로그 캐시(~/Library/Logs) 내 7일 이상 된 파일을 정리하시겠습니까?",
                    )
                    .to_string()
                } else {
                    tr(
                        "Vacuum system journal logs older than 7 days (journalctl --vacuum-time=7d)?",
                        "7일 이전 시스템 저널 로그(journalctl --vacuum-time=7d)를 정리하시겠습니까?",
                    )
                    .to_string()
                },
                kind: DialogKind::StorageVacuumJournal,
            },
            TabNavKey::Char('c') => PendingAction::NeedConfirm {
                message: if is_macos() {
                    tr(
                        "Clean temporary files older than 7 days in /tmp?",
                        "/tmp 내 7일 이상 된 임시 파일을 정리하시겠습니까?",
                    )
                    .to_string()
                } else {
                    tr(
                        "Clean APT cache and temporary files older than 7 days in /tmp?",
                        "APT 캐시 및 /tmp 내 7일 이상 된 임시 파일을 정리하시겠습니까?",
                    )
                    .to_string()
                },
                kind: DialogKind::StorageCleanCache,
            },
            TabNavKey::Char('x') => {
                if let Some(t) = target {
                    if ["/", "/var", "/home", "/etc", "/usr", "/System", "/Library"]
                        .contains(&t.as_str())
                        || t == self.path
                    {
                        return PendingAction::Status(
                            tr(
                                "Cannot delete system root or current base directory directly.",
                                "시스템 최상위 또는 현재 기준 폴더는 직접 삭제할 수 없습니다.",
                            )
                            .to_string(),
                        );
                    }
                    PendingAction::NeedConfirm {
                        message: if is_ko() {
                            format!("⚠ 정말로 '{}' 항목을 영구 삭제(rm -rf)하시겠습니까?", t)
                        } else {
                            format!("⚠ Permanently delete '{}' (rm -rf)?", t)
                        },
                        kind: DialogKind::StorageDelete(t),
                    }
                } else {
                    PendingAction::None
                }
            }
            TabNavKey::Char('b') => {
                let script = if is_macos() {
                    format!(
                        "echo '=== {} ==='; diskutil list; echo ''; echo '=== {} ==='; df -i -l",
                        tr(
                            "[macOS Disk/APFS Layout (diskutil list)]",
                            "[macOS 디스크/APFS 구조 (diskutil list)]"
                        ),
                        tr("[Inode Details (df -i -l)]", "[Inode 상세 (df -i -l)]")
                    )
                } else {
                    format!(
                        "echo '=== {} ==='; lsblk -o NAME,SIZE,TYPE,FSTYPE,FSUSE%,MOUNTPOINT,MODEL 2>/dev/null; echo ''; echo '=== {} ==='; df -iP -x tmpfs -x devtmpfs",
                        tr("[Block Device Tree (lsblk)]", "[블록 디바이스 트리 (lsblk)]"),
                        tr("[Inode Details]", "[Inode 상세]")
                    )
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

    pub fn render(&mut self, f: &mut Frame, area: Rect, _sudo: &mut SudoManager) -> Option<Rect> {
        self.poll_async();
        if !self.loaded && !self.loading {
            self.start_async_load(false);
        }

        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(4),
                Constraint::Length(2 + self.partitions.len().max(1) as u16),
                Constraint::Min(5),
            ])
            .split(area);

        let mode_str = match self.mode {
            StorageMode::Dirs => tr(
                "[Directory Size Ranking (du -xh)] (v: Large Files >20MB)",
                "[디렉터리별 용량 순위 (du -xh)] (v: 대용량 파일 >20MB)",
            ),
            StorageMode::Files => tr(
                "[Large Files (>20MB) Explorer] (v: Directory Ranking)",
                "[대용량 파일(>20MB) 탐색] (v: 디렉터리 순위)",
            ),
        };
        let header = Paragraph::new(vec![
            Line::from(vec![
                Span::styled(
                    tr(" Scan Path: ", " 탐색 경로: "),
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(&self.path, Style::default().fg(Color::Yellow)),
                Span::raw(if is_ko() {
                    format!(
                        "  │  로그: {}  │  캐시: {}",
                        self.journal_size, self.cache_size
                    )
                } else {
                    format!(
                        "  │  Logs: {}  │  Caches: {}",
                        self.journal_size, self.cache_size
                    )
                }),
            ]),
            Line::from(vec![
                Span::styled(
                    tr(" Mode     : ", " 분석 모드: "),
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::raw(mode_str),
            ]),
        ])
        .block(
            Block::default()
                .title(tr(
                    " Storage Deep Analyzer & Cleanup ",
                    " 스토리지 심층 분석 및 용량 정리 (Storage) ",
                ))
                .borders(Borders::ALL)
                .border_style(Style::default().fg(Color::DarkGray)),
        );
        f.render_widget(header, chunks[0]);

        let part_lines: Vec<Line> = if self.partitions.is_empty() {
            vec![Line::from(tr(" No partition info", " 파티션 정보 없음"))]
        } else {
            self.partitions
                .iter()
                .map(|p| Line::from(format!(" • {}", p)))
                .collect()
        };
        f.render_widget(
            Paragraph::new(part_lines).block(
                Block::default()
                    .title(tr(" Partitions (df) ", " 파티션 현황 (df) "))
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(Color::DarkGray)),
            ),
            chunks[1],
        );

        if self.loading {
            const SPINNER: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
            let spin = SPINNER[self.spinner_tick % SPINNER.len()];
            let loading_msg = Paragraph::new(vec![
                Line::from(""),
                Line::from(vec![
                    Span::styled(format!(" {} ", spin), Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD)),
                    Span::styled(
                        if is_ko() {
                            format!("'{}' 경로의 스토리지 용량을 백그라운드에서 분석하고 있습니다...", self.path)
                        } else {
                            format!("Analyzing storage usage under '{}' in background...", self.path)
                        },
                        Style::default().fg(Color::Yellow),
                    ),
                ]),
                Line::from(Span::styled(
                    tr(
                        "   (You can switch tabs, press [p] to change path, or [q] to quit anytime)",
                        "   (분석 중에도 다른 탭 이동, [p] 경로 변경, [q] 종료가 즉시 가능합니다)",
                    ),
                    Style::default().fg(Color::DarkGray),
                )),
            ])
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(Color::DarkGray)),
            );
            f.render_widget(loading_msg, chunks[2]);
            return None;
        }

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
                    ratatui::widgets::Cell::from(fit_width(&item.size, 11))
                        .style(Style::default().fg(sz_col)),
                    ratatui::widgets::Cell::from(fit_width(&item.kind, 6))
                        .style(Style::default().fg(Color::Cyan)),
                    ratatui::widgets::Cell::from(fit_width(&item.mtime, 11)),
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
            Row::new(vec![
                tr("SIZE", "용량(SIZE)"),
                tr("TYPE", "유형"),
                tr("MTIME", "수정일"),
                tr(
                    "PATH [Enter: Open / u: Up]",
                    "경로(PATH) [Enter: 진입 / u: 상위]",
                ),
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
        f.render_stateful_widget(table, chunks[2], &mut state);

        Some(Rect {
            x: chunks[2].x + 1,
            y: chunks[2].y + 2,
            width: chunks[2].width.saturating_sub(2),
            height: chunks[2].height.saturating_sub(3),
        })
    }

    pub fn snapshot_lines(&mut self, sudo: &mut SudoManager) -> Vec<String> {
        self.load_sync(sudo);
        let mut out = vec![
            if is_ko() {
                format!("━━ [8] 스토리지 분석 (경로: {}) ━━", self.path)
            } else {
                format!("━━ [8] Storage Analysis (Path: {}) ━━", self.path)
            },
            if is_ko() {
                format!(
                    "로그 점유: {} | 캐시 점유: {}",
                    self.journal_size, self.cache_size
                )
            } else {
                format!("Logs: {} | Caches: {}", self.journal_size, self.cache_size)
            },
        ];
        for item in self.items.iter().take(25) {
            out.push(format!(
                "  • {:>10}  [{:<4}]  {}",
                item.size, item.kind, item.path
            ));
        }
        out
    }
}

fn collect_storage_data(
    generation: u64,
    path: &str,
    mode: StorageMode,
    use_sudo: bool,
    mut sudo_opt: Option<&mut SudoManager>,
) -> StorageLoadResult {
    let (journal_size, cache_size) = if is_macos() {
        let j = run_shell("du -sh \"$HOME/Library/Logs\" 2>/dev/null | awk '{print $1}'")
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "N/A".to_string());
        let c = run_shell("du -sh \"$HOME/Library/Caches\" 2>/dev/null | awk '{print $1}'")
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "N/A".to_string());
        (j, c)
    } else {
        let j = run_shell(
            "journalctl --disk-usage 2>/dev/null | sed -E 's/.*take up ([0-9.]+[A-Za-z]+).*/\\1/'",
        )
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "N/A".to_string());
        let c = run_shell("du -sh /var/cache/apt/archives 2>/dev/null | awk '{print $1}'")
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "0 KB".to_string());
        (j, c)
    };

    let q_path = shell_quote(path);
    let mut items = Vec::new();
    match mode {
        StorageMode::Dirs => {
            let flag = if is_macos() { "-d 1" } else { "--max-depth=1" };
            let script = format!(
                "du -xh {} {} 2>/dev/null | sort -hr | head -n 60",
                flag, q_path
            );
            let out = if let Some(ref mut s) = sudo_opt {
                if use_sudo {
                    s.run_privileged_sh(&script)
                        .ok()
                        .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
                } else {
                    run_shell(&script)
                }
            } else if use_sudo {
                run_shell(&format!("sudo -n bash -c {}", shell_quote(&script)))
            } else {
                run_shell(&script)
            };
            if let Some(txt) = out {
                for line in txt.lines() {
                    if let Some((sz, p)) = line.split_once('\t') {
                        let kind = if Path::new(p).is_file() {
                            "FILE"
                        } else {
                            "DIR"
                        };
                        items.push(StorageItem {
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
            let out = if let Some(ref mut s) = sudo_opt {
                if use_sudo {
                    s.run_privileged_sh(&script)
                        .ok()
                        .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
                } else {
                    run_shell(&script)
                }
            } else if use_sudo {
                run_shell(&format!("sudo -n bash -c {}", shell_quote(&script)))
            } else {
                run_shell(&script)
            };
            if let Some(txt) = out {
                for line in txt.lines() {
                    let cols: Vec<&str> = line.splitn(3, '|').collect();
                    if cols.len() == 3 {
                        let bytes = cols[0].trim().parse::<u64>().unwrap_or(0);
                        items.push(StorageItem {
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

    StorageLoadResult {
        generation,
        journal_size,
        cache_size,
        items,
    }
}

/// `df` 출력 한 줄을 정렬된 파티션 요약 문자열로 포맷
pub fn format_partition_line(line: &str) -> Option<String> {
    let cols: Vec<&str> = line.split_whitespace().collect();
    if cols.len() < 6 {
        return None;
    }
    let fs = cols[0];
    let size = cols[1];
    let used = cols[2];
    let avail = cols[3];
    let pct = cols[4];
    let mount = cols[5..].join(" ");
    Some(if is_ko() {
        format!(
            "{}  {:>6} / {:<6} (여유 {:>6}, 사용률 {:>4})  [{}]",
            fit_width(&mount, 22),
            used,
            size,
            avail,
            pct,
            fs
        )
    } else {
        format!(
            "{}  {:>6} / {:<6} (Free {:>6}, Used {:>4})  [{}]",
            fit_width(&mount, 22),
            used,
            size,
            avail,
            pct,
            fs
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_storage_invalidate_ignores_stale_async_result() {
        let mut tab = StorageTab::new();
        tab.loading = true;
        let stale_gen = tab.generation;
        tab.invalidate();
        assert_ne!(tab.generation, stale_gen);

        // 이전 generation 결과는 무시되어야 함
        tab.apply_result(StorageLoadResult {
            generation: stale_gen,
            journal_size: "1G".to_string(),
            cache_size: "2G".to_string(),
            items: vec![StorageItem {
                size: "1G".to_string(),
                kind: "DIR".to_string(),
                mtime: "-".to_string(),
                path: "/tmp".to_string(),
            }],
        });
        assert!(!tab.loaded);
        assert!(tab.items.is_empty());

        // 현재 generation 결과는 정상 반영되어야 함
        tab.apply_result(StorageLoadResult {
            generation: tab.generation,
            journal_size: "500M".to_string(),
            cache_size: "1G".to_string(),
            items: vec![StorageItem {
                size: "500M".to_string(),
                kind: "DIR".to_string(),
                mtime: "-".to_string(),
                path: "/var".to_string(),
            }],
        });
        assert!(tab.loaded);
        assert_eq!(tab.items.len(), 1);
    }

    #[test]
    fn test_format_partition_line_alignment() {
        let formatted = format_partition_line("/dev/disk3s1s1 460Gi 382Gi 75Gi 84% /").unwrap();
        assert!(formatted.contains("382Gi / 460Gi"));
        assert!(formatted.contains("84%"));
        assert!(formatted.contains("[/dev/disk3s1s1]"));
    }
}
