// [5] Docker 컨테이너 및 이미지 조회/제어 탭 모듈
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph, Row, Table, TableState};
use ratatui::Frame;

use crate::i18n::{is_ko, tr};
use crate::sudo::SudoManager;
use crate::sys::{command_exists, fit_width, is_macos, run_cmd, run_cmd_ok, shell_quote};
use crate::tabs::{clamp_cursor, move_cursor, DialogKind, PendingAction, TabNavKey};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockerState {
    NotInstalled,
    DaemonStopped,
    NeedSudo,
    Ok,
}

#[derive(Debug, Clone)]
pub struct DockerContainer {
    pub id: String,
    pub name: String,
    pub image: String,
    pub status: String,
    pub ports: String,
}

pub struct DockerTab {
    pub cursor: usize,
    pub state: DockerState,
    pub loaded: bool,
    pub img_count: usize,
    pub items: Vec<DockerContainer>,
}

impl Default for DockerTab {
    fn default() -> Self {
        Self::new()
    }
}

impl DockerTab {
    pub fn new() -> Self {
        Self {
            cursor: 0,
            state: DockerState::NotInstalled,
            loaded: false,
            img_count: 0,
            items: Vec::new(),
        }
    }

    pub fn load(&mut self, sudo: &mut SudoManager, force: bool) {
        if self.loaded && !force && self.state == DockerState::Ok {
            clamp_cursor(&mut self.cursor, self.items.len());
            return;
        }
        self.items.clear();
        self.img_count = 0;

        if !command_exists("docker") {
            self.state = DockerState::NotInstalled;
            self.loaded = true;
            return;
        }

        let use_sudo = if run_cmd_ok("docker", &["ps"]).is_some() {
            false
        } else if is_macos() {
            self.state = DockerState::DaemonStopped;
            self.loaded = true;
            return;
        } else if sudo.has_access() {
            true
        } else {
            self.state = DockerState::NeedSudo;
            self.loaded = true;
            return;
        };

        let ps_out = if use_sudo {
            sudo.run_privileged(
                "docker",
                &[
                    "ps",
                    "-a",
                    "--format",
                    "{{.ID}}|{{.Names}}|{{.Image}}|{{.Status}}|{{.Ports}}",
                ],
            )
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
        } else {
            run_cmd(
                "docker",
                &[
                    "ps",
                    "-a",
                    "--format",
                    "{{.ID}}|{{.Names}}|{{.Image}}|{{.Status}}|{{.Ports}}",
                ],
            )
        };

        if let Some(txt) = ps_out {
            self.state = DockerState::Ok;
            for line in txt.lines() {
                let cols: Vec<&str> = line.splitn(5, '|').collect();
                if cols.len() < 4 || cols[0].trim().is_empty() {
                    continue;
                }
                self.items.push(DockerContainer {
                    id: cols[0].trim().to_string(),
                    name: cols[1].trim().to_string(),
                    image: cols[2].trim().to_string(),
                    status: cols[3].trim().to_string(),
                    ports: cols.get(4).map(|s| s.trim()).unwrap_or("-").to_string(),
                });
            }
            let imgs = if use_sudo {
                sudo.run_privileged("docker", &["images", "-q"])
                    .ok()
                    .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
            } else {
                run_cmd("docker", &["images", "-q"])
            };
            self.img_count = imgs.map(|s| s.lines().count()).unwrap_or(0);
        } else {
            self.state = DockerState::DaemonStopped;
        }

        self.loaded = true;
        clamp_cursor(&mut self.cursor, self.items.len());
    }

    pub fn handle_key(&mut self, key: TabNavKey) -> PendingAction {
        let total = self.items.len();
        if move_cursor(&mut self.cursor, total, key) {
            return PendingAction::None;
        }
        let target = self.items.get(self.cursor).map(|c| c.name.clone());

        match key {
            TabNavKey::Char('R') | TabNavKey::Char('r') if self.state != DockerState::Ok => {
                self.loaded = false;
                PendingAction::Status(
                    tr("Refreshed Docker status.", "도커 상태를 새로고침했습니다.").to_string(),
                )
            }
            TabNavKey::Char('R') => {
                self.loaded = false;
                PendingAction::Status(
                    tr("Refreshed Docker container list.", "도커 컨테이너 목록을 새로고침했습니다.")
                        .to_string(),
                )
            }
            TabNavKey::Char('D') => PendingAction::NeedConfirm {
                message: if is_macos() {
                    tr(
                        "Launch Docker Desktop / Colima?",
                        "Docker Desktop / Colima를 실행하시겠습니까?",
                    )
                    .to_string()
                } else {
                    tr(
                        "Start docker.service daemon?",
                        "docker.service 데몬을 시작(start)하시겠습니까?",
                    )
                    .to_string()
                },
                kind: DialogKind::DockerStartDaemon,
            },
            TabNavKey::Char('S') => PendingAction::NeedSudoThen(Box::new(PendingAction::Status(
                tr(
                    "Sudo privileges verified. Refreshing Docker list.",
                    "관리자 권한이 확인되었습니다. 도커 목록을 갱신합니다.",
                )
                .to_string(),
            ))),
            TabNavKey::Char('s') => target.map_or(PendingAction::None, |t| PendingAction::NeedConfirm {
                message: if is_ko() {
                    format!("컨테이너 '{}'을(를) 시작(start)하시겠습니까?", t)
                } else {
                    format!("Start container '{}'?", t)
                },
                kind: DialogKind::DockerStart(t),
            }),
            TabNavKey::Char('x') => target.map_or(PendingAction::None, |t| PendingAction::NeedConfirm {
                message: if is_ko() {
                    format!("컨테이너 '{}'을(를) 중지(stop)하시겠습니까?", t)
                } else {
                    format!("Stop container '{}'?", t)
                },
                kind: DialogKind::DockerStop(t),
            }),
            TabNavKey::Char('r') => target.map_or(PendingAction::None, |t| PendingAction::NeedConfirm {
                message: if is_ko() {
                    format!("컨테이너 '{}'을(를) 재시작(restart)하시겠습니까?", t)
                } else {
                    format!("Restart container '{}'?", t)
                },
                kind: DialogKind::DockerRestart(t),
            }),
            TabNavKey::Char('l') => target.map_or(PendingAction::None, |t| {
                let need_priv = run_cmd_ok("docker", &["info"]).is_none();
                let act = PendingAction::RunExternal {
                    script: format!("docker logs --tail 50 -f {}", shell_quote(&t)),
                    privileged: need_priv,
                    reload_active_tab: false,
                    status_after: None,
                };
                if need_priv {
                    PendingAction::NeedSudoThen(Box::new(act))
                } else {
                    act
                }
            }),
            TabNavKey::Char('e') => target.map_or(PendingAction::None, |t| {
                let need_priv = run_cmd_ok("docker", &["info"]).is_none();
                let act = PendingAction::RunExternal {
                    script: format!("docker exec -it {} /bin/sh", shell_quote(&t)),
                    privileged: need_priv,
                    reload_active_tab: false,
                    status_after: None,
                };
                if need_priv {
                    PendingAction::NeedSudoThen(Box::new(act))
                } else {
                    act
                }
            }),
            TabNavKey::Char('i') | TabNavKey::Enter if self.state == DockerState::Ok => {
                let need_priv = run_cmd_ok("docker", &["info"]).is_none();
                let act = PendingAction::RunExternal {
                    script: "docker stats --no-stream".to_string(),
                    privileged: need_priv,
                    reload_active_tab: false,
                    status_after: None,
                };
                if need_priv {
                    PendingAction::NeedSudoThen(Box::new(act))
                } else {
                    act
                }
            }
            TabNavKey::Char('P') => PendingAction::NeedConfirm {
                message: tr(
                    "Prune unused stopped containers, networks, and images (docker system prune)?",
                    "사용하지 않는 중지된 컨테이너/네트워크/이미지를 정리(docker system prune)하시겠습니까?",
                )
                .to_string(),
                kind: DialogKind::DockerPrune,
            },
            TabNavKey::Char('d') => {
                if let Some(dcm_bin) = find_dcm_bin() {
                    PendingAction::RunExternal {
                        script: shell_quote(&dcm_bin),
                        privileged: false,
                        reload_active_tab: true,
                        status_after: Some(
                            tr("Returned from dcm.", "dcm에서 복귀했습니다.").to_string(),
                        ),
                    }
                } else {
                    PendingAction::NeedConfirm {
                        message: tr(
                            "dcm (Docker Container Manager) is not installed. Download & install from GitHub?",
                            "dcm (Docker Container Manager)이 설치되어 있지 않습니다. GitHub에서 다운로드 및 설치하시겠습니까?",
                        )
                        .to_string(),
                        kind: DialogKind::DockerInstallDcm,
                    }
                }
            }
            _ => PendingAction::None,
        }
    }

    pub fn render(&mut self, f: &mut Frame, area: Rect, sudo: &mut SudoManager) -> Option<Rect> {
        self.load(sudo, false);

        if self.state != DockerState::Ok {
            let msg = match self.state {
                DockerState::NotInstalled => tr(
                    "✖ Docker CLI is not installed on this system.",
                    "✖ 현재 시스템에 Docker CLI가 설치되어 있지 않습니다.",
                ),
                DockerState::DaemonStopped => tr(
                    "⚠ Docker daemon is currently stopped. Press [D] to start.",
                    "⚠ Docker 데몬이 현재 중지되어 있습니다. [D] 키로 시작할 수 있습니다.",
                ),
                DockerState::NeedSudo => tr(
                    "⚠ No permission to access /var/run/docker.sock. Press [A] or [S] for sudo auth.",
                    "⚠ /var/run/docker.sock 접근 권한이 없습니다. [A] 또는 [S] 키로 sudo 인증하세요.",
                ),
                DockerState::Ok => "",
            };
            let dcm_hint = if find_dcm_bin().is_some() {
                tr(" │ [d] Launch dcm", " │ [d] dcm 실행")
            } else {
                tr(" │ [d] Install dcm", " │ [d] dcm 설치")
            };
            let p = Paragraph::new(Line::from(vec![
                Span::styled(format!(" {}", msg), Style::default().fg(Color::Yellow)),
                Span::styled(dcm_hint, Style::default().fg(Color::Cyan)),
            ]))
            .block(
                Block::default()
                    .title(tr(
                        " Docker Containers & Images ",
                        " 도커 컨테이너 관리 (Docker) ",
                    ))
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(Color::DarkGray)),
            );
            f.render_widget(p, area);
            return None;
        }

        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Length(3), Constraint::Min(5)])
            .split(area);

        let header = Paragraph::new(Line::from(vec![
            Span::styled(
                tr(" Engine: ", " 도커 상태: "),
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled("● Running", Style::default().fg(Color::Green)),
            Span::raw(if is_ko() {
                format!(
                    "  │  컨테이너: {}개  │  로컬 이미지: {}개",
                    self.items.len(),
                    self.img_count
                )
            } else {
                format!(
                    "  │  Containers: {}  │  Images: {}",
                    self.items.len(),
                    self.img_count
                )
            }),
            Span::styled(
                if find_dcm_bin().is_some() {
                    tr("  │  [d] dcm", "  │  [d] dcm 전환")
                } else {
                    tr("  │  [d] Install dcm", "  │  [d] dcm 설치")
                },
                Style::default().fg(Color::Cyan),
            ),
        ]))
        .block(
            Block::default()
                .title(tr(
                    " Docker Containers & Control ",
                    " 도커 컨테이너 조회 및 제어 (Docker) ",
                ))
                .borders(Borders::ALL)
                .border_style(Style::default().fg(Color::DarkGray)),
        );
        f.render_widget(header, chunks[0]);

        let rows: Vec<Row> = self
            .items
            .iter()
            .map(|c| {
                let st_col = if c.status.starts_with("Up") {
                    Color::Green
                } else if c.status.starts_with("Exited") {
                    Color::Red
                } else {
                    Color::White
                };
                Row::new(vec![
                    ratatui::widgets::Cell::from(fit_width(&c.id, 14)),
                    ratatui::widgets::Cell::from(fit_width(&c.name, 22)),
                    ratatui::widgets::Cell::from(fit_width(&c.image, 24)),
                    ratatui::widgets::Cell::from(fit_width(&c.status, 22))
                        .style(Style::default().fg(st_col)),
                    ratatui::widgets::Cell::from(
                        if c.ports.is_empty() { "-" } else { &c.ports }.to_string(),
                    ),
                ])
            })
            .collect();

        let table = Table::new(
            rows,
            [
                Constraint::Length(14),
                Constraint::Length(22),
                Constraint::Length(24),
                Constraint::Length(22),
                Constraint::Min(15),
            ],
        )
        .header(
            Row::new(vec![
                "CONTAINER ID",
                tr("NAME", "이름(NAME)"),
                tr("IMAGE", "이미지(IMAGE)"),
                tr("STATUS", "상태(STATUS)"),
                tr("PORTS", "포트(PORTS)"),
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
        let mut out = vec![format!(
            "{} ({:?}) ━━",
            tr("━━ [5] Docker Status", "━━ [5] 도커 현황"),
            self.state
        )];
        for c in &self.items {
            out.push(format!(
                "  • {} ({}) [{}] {}",
                c.name, c.image, c.status, c.ports
            ));
        }
        out
    }
}

/// 시스템 PATH 또는 기본 설치 경로(~/.local/bin, /usr/local/bin, ~/.cargo/bin)에서 `dcm` 탐색
pub fn find_dcm_bin() -> Option<String> {
    if command_exists("dcm") {
        return Some("dcm".to_string());
    }
    let sys_bin = std::path::Path::new("/usr/local/bin/dcm");
    if sys_bin.is_file() {
        return Some(sys_bin.to_string_lossy().to_string());
    }
    if let Ok(home) = std::env::var("HOME") {
        let home_path = std::path::PathBuf::from(home);
        for rel in [".local/bin/dcm", ".cargo/bin/dcm"] {
            let cand = home_path.join(rel);
            if cand.is_file() {
                return Some(cand.to_string_lossy().to_string());
            }
        }
    }
    None
}
