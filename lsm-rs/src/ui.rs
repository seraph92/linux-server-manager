// ratatui 기반 풀스크린 TUI 상단/하단 바, 탭 본문 및 팝업 모달 렌더러 모듈
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, List, ListItem, ListState, Paragraph, Wrap};
use ratatui::Frame;
use unicode_width::UnicodeWidthStr;

use crate::app::{App, Modal};
use crate::cleanup::RiskLevel;
use crate::i18n::{current_lang, is_ko, tr, Lang};
use crate::sys::{fit_width, format_bytes, hostname, is_macos, now_hms};
use crate::tabs::Tab;

/// 전체 화면 프레임 렌더링 및 마우스 hit-map 갱신
pub fn draw_ui(f: &mut Frame, app: &mut App) {
    let area = f.area();
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1), // 상단 헤더
            Constraint::Length(1), // 10개 탭 바
            Constraint::Min(10),   // 본문
            Constraint::Length(1), // 상태 메시지
            Constraint::Length(1), // 하단 단축키 가이드
        ])
        .split(area);

    draw_top_header(f, chunks[0], app);
    draw_tab_bar(f, chunks[1], app);

    // 본문 렌더링 및 list_area 수집
    let list_area = match app.active_tab {
        Tab::Overview => app.overview.render(f, chunks[2]),
        Tab::Services => app.services.render(f, chunks[2]),
        Tab::Logs => app.logs.render(f, chunks[2], &mut app.sudo),
        Tab::Network => app.network.render(f, chunks[2], &mut app.sudo),
        Tab::Docker => app.docker.render(f, chunks[2], &mut app.sudo),
        Tab::Packages => app.packages.render(f, chunks[2]),
        Tab::Security => app.security.render(f, chunks[2]),
        Tab::Storage => app.storage.render(f, chunks[2], &mut app.sudo),
        Tab::Scheduler => app.scheduler.render(f, chunks[2]),
        Tab::Hardware => app.hardware.render(f, chunks[2]),
    };
    app.hit_map.list_area = list_area;

    draw_footer(f, chunks[3], chunks[4], app);

    if let Some(modal) = app.modal.clone() {
        draw_modal(f, area, &modal);
    }
}

fn draw_top_header(f: &mut Frame, area: Rect, app: &mut App) {
    let title = if is_macos() {
        " MSM (macOS Server Manager) "
    } else {
        " LSM (Linux Server Manager) "
    };
    let host = hostname();
    let now = now_hms();
    let sudo_ok = app.sudo.cached_has_access();
    let sudo_label = if sudo_ok {
        tr(" 🔓 sudo OK ", " 🔓 sudo 인증됨 ")
    } else {
        tr(" 🔒 sudo ([A]) ", " 🔒 sudo 미인증([A]) ")
    };
    let sudo_style = if sudo_ok {
        Style::default()
            .fg(Color::Green)
            .bg(Color::Rgb(40, 40, 45))
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default()
            .fg(Color::Yellow)
            .bg(Color::Rgb(40, 40, 45))
            .add_modifier(Modifier::BOLD)
    };
    let settings_label = tr(" ⚙ Settings([O]) ", " ⚙ 설정([O]) ");

    let host_part = if is_ko() {
        format!("│ 호스트: {} │ ", host)
    } else {
        format!("│ Host: {} │ ", host)
    };
    let left_w = (title.width() + host_part.width()) as u16;
    let badge_w = sudo_label.width() as u16;
    let sep_w = 3u16; // " │ "
    let set_w = settings_label.width() as u16;

    app.hit_map.sudo_badge = Some(Rect {
        x: area.x.saturating_add(left_w),
        y: area.y,
        width: badge_w,
        height: 1,
    });
    app.hit_map.settings_badge = Some(Rect {
        x: area.x.saturating_add(left_w + badge_w + sep_w),
        y: area.y,
        width: set_w,
        height: 1,
    });

    let line = Line::from(vec![
        Span::styled(
            title,
            Style::default()
                .fg(Color::Cyan)
                .bg(Color::Rgb(36, 36, 42))
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            host_part,
            Style::default().fg(Color::White).bg(Color::Rgb(36, 36, 42)),
        ),
        Span::styled(sudo_label, sudo_style),
        Span::styled(
            " │ ",
            Style::default().fg(Color::Gray).bg(Color::Rgb(36, 36, 42)),
        ),
        Span::styled(
            settings_label,
            Style::default()
                .fg(Color::Cyan)
                .bg(Color::Rgb(48, 48, 56))
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!(" │ {}", now),
            Style::default().fg(Color::Gray).bg(Color::Rgb(36, 36, 42)),
        ),
    ]);
    f.render_widget(
        Paragraph::new(line).style(Style::default().bg(Color::Rgb(36, 36, 42))),
        area,
    );
}

fn draw_tab_bar(f: &mut Frame, area: Rect, app: &mut App) {
    app.hit_map.tab_rects.clear();
    let mut spans = Vec::new();
    let mut cur_x = area.x;

    // 좁은 터미널에서도 10개 탭이 모두 보이도록 패딩을 반응형으로 조절
    let padded_total: u16 = Tab::ALL
        .iter()
        .map(|t| format!(" {} ", t.label()).width() as u16 + 1)
        .sum();
    let use_compact = padded_total > area.width;

    for tab in Tab::ALL {
        let lbl = if use_compact {
            tab.label().to_string()
        } else {
            format!(" {} ", tab.label())
        };
        let w = lbl.width() as u16;
        if cur_x.saturating_sub(area.x) + w > area.width {
            break;
        }
        let rect = Rect {
            x: cur_x,
            y: area.y,
            width: w,
            height: 1,
        };
        app.hit_map.tab_rects.push((tab, rect));

        let style = if tab == app.active_tab {
            Style::default()
                .fg(Color::White)
                .bg(Color::Rgb(0, 120, 180))
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::Gray).bg(Color::Rgb(48, 48, 54))
        };
        spans.push(Span::styled(lbl, style));
        spans.push(Span::raw(" "));
        cur_x = cur_x.saturating_add(w + 1);
    }

    f.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn draw_footer(f: &mut Frame, status_area: Rect, help_area: Rect, app: &App) {
    let status = Line::from(vec![
        Span::styled(
            tr(" Status: ", " 상태: "),
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(&app.status_msg, Style::default().fg(Color::Yellow)),
    ]);
    f.render_widget(
        Paragraph::new(status).style(Style::default().bg(Color::Rgb(32, 32, 36))),
        status_area,
    );

    let tab_hints = match app.active_tab {
        Tab::Overview => tr(
            "[c]CPU [v]GPU [r]Refresh",
            "[c]CPU상세 [v]GPU상세 [r]새로고침",
        ),
        Tab::Services => tr(
            "[↑/↓]Move [p/v]Mode [/]Filter [s/x/r]Svc [t/K]Kill [Enter]Info",
            "[↑/↓]이동 [p/v]모드전환 [/]검색 [s/x/r]제어 [t/K]시그널 [Enter]상세",
        ),
        Tab::Logs => tr(
            "[s/←/→]Source [↑/↓]Scroll [/]Filter [u]Unit [f]Follow [b]Latest",
            "[s/←/→]소스변경 [↑/↓]스크롤 [/]검색 [u]유닛 [f]Follow [b]최신",
        ),
        Tab::Network => tr(
            "[↑/↓]Move [/]Filter [w]FW Rules [t]FW Toggle [c/Enter]Active",
            "[↑/↓]이동 [/]검색 [w]방화벽규칙 [t]방화벽토글 [c/Enter]상세",
        ),
        Tab::Docker => tr(
            "[↑/↓]Move [s/x/r]Ctrl [l]Logs [e]Shell [i/Enter]Stats [P]Prune [d]dcm",
            "[↑/↓]이동 [s/x/r]제어 [l]로그 [e]쉘 [i/Enter]통계 [P]정리 [d]dcm",
        ),
        Tab::Packages => tr(
            "[↑/↓]Move [v]Mode [/]Filter [u]Update [U]UpgradeAll [s]Upgrade [i/x/a]",
            "[↑/↓]이동 [v]모드 [/]검색 [u]갱신 [U]전체업그레이드 [s]업데이트 [i/x/a]",
        ),
        Tab::Security => tr(
            "[u]LoginHist [f]SUID Audit [w]Export [r]Recheck",
            "[u]로그인이력 [f]SUID감사 [w]리포트저장 [r]재점검",
        ),
        Tab::Storage => tr(
            "[↑/↓]Move [w]Clean [U]Apps [D]Dups [Enter/u]Nav [p]Path [v]Files",
            "[↑/↓]이동 [w]용량확보 [U]앱삭제 [D]중복파일 [Enter/u]진입/상위 [p]경로 [v]대용량",
        ),
        Tab::Scheduler => tr(
            "[↑/↓]Move [v]Mode [a]Add [x]Del [t]Test [E]Edit [Enter]Info",
            "[↑/↓]이동 [v]모드 [a]추가 [x]삭제 [t]테스트 [E]편집 [Enter]상세",
        ),
        Tab::Hardware => tr(
            "[↑/↓]Move [v]Filter [Enter]Info [s]SMART [p]HW [c]CPU [l]USBLog",
            "[↑/↓]이동 [v]필터 [Enter]상세 [s]SMART [p]H/W스펙 [c]CPU [l]USB로그",
        ),
    };

    let help = Line::from(vec![
        Span::styled(" [1-9,0/Tab]", Style::default().fg(Color::Cyan)),
        Span::raw(tr("Tabs ", "탭전환 ")),
        Span::styled("[O]", Style::default().fg(Color::Cyan)),
        Span::raw(tr("Lang ", "언어 ")),
        Span::styled("[A]", Style::default().fg(Color::Cyan)),
        Span::raw("sudo "),
        Span::styled("[g]", Style::default().fg(Color::Cyan)),
        Span::raw(tr("Menu ", "메뉴 ")),
        Span::styled("[q]", Style::default().fg(Color::Cyan)),
        Span::raw(tr("Quit │ ", "종료 │ ")),
        Span::styled(tab_hints, Style::default().fg(Color::White)),
    ]);
    f.render_widget(
        Paragraph::new(help).style(Style::default().bg(Color::Rgb(28, 28, 32))),
        help_area,
    );
}

fn draw_modal(f: &mut Frame, area: Rect, modal: &Modal) {
    match modal {
        Modal::Password { prompt, input, .. } => {
            let popup = centered_rect(70, 22, area);
            f.render_widget(Clear, popup);
            let masked: String = "*".repeat(input.chars().count());
            let body = vec![
                Line::from(Span::styled(prompt, Style::default().fg(Color::Yellow))),
                Line::from(""),
                Line::from(vec![
                    Span::styled(
                        tr(" Password: ", " 비밀번호: "),
                        Style::default().fg(Color::Cyan),
                    ),
                    Span::styled(
                        format!("{}█", masked),
                        Style::default()
                            .fg(Color::White)
                            .add_modifier(Modifier::BOLD),
                    ),
                ]),
                Line::from(""),
                Line::from(Span::styled(
                    tr(
                        " [Enter] Confirm  │  [ESC] Cancel",
                        " [Enter] 확인  │  [ESC] 취소",
                    ),
                    Style::default().fg(Color::DarkGray),
                )),
            ];
            f.render_widget(
                Paragraph::new(body).wrap(Wrap { trim: false }).block(
                    Block::default()
                        .title(tr(
                            " Administrator (sudo) Authentication ",
                            " 관리자(sudo) 인증 ",
                        ))
                        .borders(Borders::ALL)
                        .border_style(Style::default().fg(Color::Yellow)),
                ),
                popup,
            );
        }
        Modal::Input { title, value, .. } => {
            let popup = centered_rect(70, 22, area);
            f.render_widget(Clear, popup);
            let body = vec![
                Line::from(Span::styled(title, Style::default().fg(Color::Cyan))),
                Line::from(""),
                Line::from(vec![
                    Span::raw(" > "),
                    Span::styled(
                        format!("{}█", value),
                        Style::default()
                            .fg(Color::White)
                            .add_modifier(Modifier::BOLD),
                    ),
                ]),
                Line::from(""),
                Line::from(Span::styled(
                    tr(
                        " [Enter] Apply  │  [ESC] Cancel",
                        " [Enter] 적용  │  [ESC] 취소",
                    ),
                    Style::default().fg(Color::DarkGray),
                )),
            ];
            f.render_widget(
                Paragraph::new(body).wrap(Wrap { trim: false }).block(
                    Block::default()
                        .title(tr(" Input Prompt ", " 입력 프롬프트 "))
                        .borders(Borders::ALL)
                        .border_style(Style::default().fg(Color::Cyan)),
                ),
                popup,
            );
        }
        Modal::Confirm { message, .. } => {
            let popup = centered_rect(65, 22, area);
            f.render_widget(Clear, popup);
            let body = vec![
                Line::from(Span::styled(
                    message,
                    Style::default()
                        .fg(Color::Yellow)
                        .add_modifier(Modifier::BOLD),
                )),
                Line::from(""),
                Line::from(Span::styled(
                    tr(
                        " [Y / Enter] Yes (Run)   │   [N / ESC] No (Cancel)",
                        " [Y / Enter] 예 (실행)   │   [N / ESC] 아니오 (취소)",
                    ),
                    Style::default().fg(Color::White),
                )),
            ];
            f.render_widget(
                Paragraph::new(body).wrap(Wrap { trim: false }).block(
                    Block::default()
                        .title(tr(" Confirm Action ", " 작업 확인 "))
                        .borders(Borders::ALL)
                        .border_style(Style::default().fg(Color::Yellow)),
                ),
                popup,
            );
        }
        Modal::QuickMenu { selected } => {
            let popup = centered_rect(65, 68, area);
            f.render_widget(Clear, popup);
            let items_txt = if is_ko() {
                [
                    "1. 대시보드 (CPU / 메모리 / GPU / 디스크 I/O / 네트워크)",
                    "2. 서비스 및 프로세스 제어",
                    "3. 실시간 로그 뷰어 및 검색",
                    "4. 네트워크 열린 포트 및 방화벽 관리",
                    "5. Docker 컨테이너 조회 및 제어",
                    "6. 시스템 패키지 업데이트 및 설치/삭제",
                    "7. 시스템 보안 감사 및 취약점 점검",
                    "8. 스토리지 심층 분석 & 디스크 용량 정리",
                    "9. 스케줄러 관리 (Crontab / Timers / launchd)",
                    "0. 물리 디스크(HDD/SSD/SMART) 및 USB 디바이스",
                    "★ 관리자(sudo) 비밀번호 입력 및 권한 활성화",
                    "★ 전체 패키지 인덱스 갱신 및 일괄 업그레이드",
                    "★ 로그 및 캐시 원클릭 정리",
                    "⚙ 설정 / 언어 변경 (English / 한국어)",
                ]
            } else {
                [
                    "1. Overview (CPU / RAM / GPU / Disk I/O / Network)",
                    "2. Services & Processes Control",
                    "3. Real-Time Log Viewer & Search",
                    "4. Listening Ports & Firewall Management",
                    "5. Docker Containers & Images",
                    "6. System Packages (Homebrew / APT / DNF)",
                    "7. Security Audit & Hardening Score",
                    "8. Storage Deep Analyzer & Cleanup Wizard",
                    "9. Scheduler (Crontab / Timers / launchd)",
                    "0. Physical Disks (SMART) & USB Devices",
                    "★ Authenticate Administrator (sudo) Password",
                    "★ Refresh Index & Upgrade All Packages",
                    "★ One-Click Log & Cache Cleanup",
                    "⚙ Settings / Language (English / 한국어)",
                ]
            };
            let list_items: Vec<ListItem> = items_txt
                .iter()
                .map(|t| ListItem::new(format!(" {}", t)))
                .collect();
            let list = List::new(list_items)
                .block(
                    Block::default()
                        .title(tr(
                            " LSM/MSM Quick Menu (↑/↓ Move, Enter Select, ESC Close) ",
                            " LSM/MSM 빠른 작업 메뉴 (↑/↓ 이동, Enter 선택, ESC 닫기) ",
                        ))
                        .borders(Borders::ALL)
                        .border_style(Style::default().fg(Color::Cyan)),
                )
                .highlight_style(
                    Style::default()
                        .bg(Color::Rgb(0, 120, 180))
                        .fg(Color::White)
                        .add_modifier(Modifier::BOLD),
                )
                .highlight_symbol("▶ ");
            let mut state = ListState::default();
            state.select(Some(*selected));
            f.render_stateful_widget(list, popup, &mut state);
        }
        Modal::Settings { selected } => {
            let popup = centered_rect(56, 36, area);
            f.render_widget(Clear, popup);
            let chunks = Layout::default()
                .direction(Direction::Vertical)
                .constraints([Constraint::Min(4), Constraint::Length(3)])
                .split(popup);

            let cur = current_lang();
            let langs = [Lang::En, Lang::Ko];
            let list_items: Vec<ListItem> = langs
                .iter()
                .map(|&l| {
                    let mark = if cur == l { "●" } else { "○" };
                    ListItem::new(format!(" {}  {}", mark, l.display_name()))
                })
                .collect();
            let list = List::new(list_items)
                .block(
                    Block::default()
                        .title(tr(
                            " ⚙ Settings — UI Language ",
                            " ⚙ 설정 — 화면 언어 (Language) ",
                        ))
                        .borders(Borders::ALL)
                        .border_style(Style::default().fg(Color::Cyan)),
                )
                .highlight_style(
                    Style::default()
                        .bg(Color::Rgb(0, 120, 180))
                        .fg(Color::White)
                        .add_modifier(Modifier::BOLD),
                )
                .highlight_symbol("▶ ");
            let mut state = ListState::default();
            state.select(Some(*selected));
            f.render_stateful_widget(list, chunks[0], &mut state);

            f.render_widget(
                Paragraph::new(Line::from(vec![
                    Span::styled(" [↑/↓]", Style::default().fg(Color::Cyan)),
                    Span::raw(tr("Select ", "선택 ")),
                    Span::styled("[Space/Enter]", Style::default().fg(Color::Cyan)),
                    Span::raw(tr("Apply & Save ", "적용 및 저장 ")),
                    Span::styled("[u]", Style::default().fg(Color::Cyan)),
                    Span::raw(tr("Update ", "업데이트 ")),
                    Span::styled("[ESC]", Style::default().fg(Color::Cyan)),
                    Span::raw(tr("Close", "닫기")),
                ]))
                .block(
                    Block::default()
                        .borders(Borders::ALL)
                        .border_style(Style::default().fg(Color::DarkGray)),
                ),
                chunks[1],
            );
        }
        Modal::Detail {
            title,
            lines,
            scroll,
        } => {
            let popup = centered_rect(86, 82, area);
            f.render_widget(Clear, popup);
            let slice: Vec<Line> = lines
                .iter()
                .skip(*scroll)
                .map(|l| Line::from(format!(" {}", l)))
                .collect();
            f.render_widget(
                Paragraph::new(slice).block(
                    Block::default()
                        .title(if is_ko() {
                            format!(" {} (↑/↓/PgUp/PgDn 스크롤, ESC/Enter 닫기) ", title)
                        } else {
                            format!(" {} (↑/↓/PgUp/PgDn Scroll, ESC/Enter Close) ", title)
                        })
                        .borders(Borders::ALL)
                        .border_style(Style::default().fg(Color::Cyan)),
                ),
                popup,
            );
        }
        Modal::CleanupWizard {
            loading,
            spinner_tick,
            items,
            cursor,
            preview,
        } => {
            let popup = centered_rect(82, 76, area);
            f.render_widget(Clear, popup);

            if *loading {
                const SPINNER: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
                let spin = SPINNER[*spinner_tick % SPINNER.len()];
                let body = vec![
                    Line::from(""),
                    Line::from(vec![
                        Span::styled(
                            format!(" {} ", spin),
                            Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD),
                        ),
                        Span::styled(
                            tr(
                                "Scanning reclaimable caches, logs, temp files & snapshots...",
                                "정리 가능한 캐시, 로그, 임시 파일 및 스냅샷 용량을 스캔하고 있습니다...",
                            ),
                            Style::default().fg(Color::Yellow),
                        ),
                    ]),
                    Line::from(""),
                    Line::from(Span::styled(
                        tr("   [ESC] Cancel", "   [ESC] 취소"),
                        Style::default().fg(Color::DarkGray),
                    )),
                ];
                f.render_widget(
                    Paragraph::new(body).block(
                        Block::default()
                            .title(tr(
                                " 🧹 Disk Cleanup Wizard ",
                                " 🧹 디스크 용량 확보 마법사 (Cleanup Wizard) ",
                            ))
                            .borders(Borders::ALL)
                            .border_style(Style::default().fg(Color::Cyan)),
                    ),
                    popup,
                );
                return;
            }

            let chunks = Layout::default()
                .direction(Direction::Vertical)
                .constraints([
                    Constraint::Min(5),
                    Constraint::Length(2),
                    Constraint::Length(3),
                ])
                .split(popup);

            let list_items: Vec<ListItem> = items
                .iter()
                .map(|it| {
                    let check = if it.selected { "[x]" } else { "[ ]" };
                    let (badge, b_col) = match it.risk {
                        RiskLevel::Safe => (tr("[Safe]", "[안전]"), Color::Green),
                        RiskLevel::Confirm => (tr("[Ask] ", "[확인]"), Color::Yellow),
                        RiskLevel::Caution => (tr("[Warn]", "[주의]"), Color::Red),
                    };
                    let sz_txt = if it.size_bytes > 0 {
                        format_bytes(it.size_bytes)
                    } else {
                        it.extra_badge.clone().unwrap_or_else(|| "0 B".to_string())
                    };
                    ListItem::new(Line::from(vec![
                        Span::raw(format!(" {} ", check)),
                        Span::styled(
                            format!("{} ", badge),
                            Style::default().fg(b_col).add_modifier(Modifier::BOLD),
                        ),
                        Span::raw(format!("{} ", fit_width(&it.title, 44))),
                        Span::styled(format!("{:>12}", sz_txt), Style::default().fg(Color::Cyan)),
                    ]))
                })
                .collect();

            let list = List::new(list_items)
                .block(
                    Block::default()
                        .title(tr(
                            " 🧹 Disk Cleanup Wizard (Select with Space, Enter to Clean) ",
                            " 🧹 디스크 용량 확보 마법사 (체크 후 Enter로 정리) ",
                        ))
                        .borders(Borders::ALL)
                        .border_style(Style::default().fg(Color::Cyan)),
                )
                .highlight_style(
                    Style::default()
                        .bg(Color::Rgb(25, 65, 110))
                        .fg(Color::White)
                        .add_modifier(Modifier::BOLD),
                )
                .highlight_symbol("▶");
            let mut state = ListState::default();
            if !items.is_empty() {
                state.select(Some(*cursor));
            }
            f.render_stateful_widget(list, chunks[0], &mut state);

            let detail_txt = items
                .get(*cursor)
                .map(|it| it.detail.as_str())
                .unwrap_or("");
            f.render_widget(
                Paragraph::new(Line::from(vec![
                    Span::styled(
                        " 설명: ",
                        Style::default()
                            .fg(Color::Cyan)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(detail_txt, Style::default().fg(Color::Gray)),
                ])),
                chunks[1],
            );

            let selected_bytes: u64 = items
                .iter()
                .filter(|i| i.selected)
                .map(|i| i.size_bytes)
                .sum();
            let selected_cnt = items.iter().filter(|i| i.selected).count();
            let footer = Paragraph::new(Line::from(vec![
                Span::styled(
                    if is_ko() {
                        format!(
                            " 선택: {}건 (약 {}) ",
                            selected_cnt,
                            format_bytes(selected_bytes)
                        )
                    } else {
                        format!(
                            " Selected: {} (~{}) ",
                            selected_cnt,
                            format_bytes(selected_bytes)
                        )
                    },
                    Style::default()
                        .fg(Color::Green)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::raw("│ "),
                Span::styled("[Space]", Style::default().fg(Color::Cyan)),
                Span::raw(tr("Toggle ", "선택 ")),
                Span::styled("[d]", Style::default().fg(Color::Cyan)),
                Span::raw(tr("Preview ", "대상미리보기 ")),
                Span::styled("[a]", Style::default().fg(Color::Cyan)),
                Span::raw(tr("AllSafe ", "안전전체 ")),
                Span::styled("[Enter]", Style::default().fg(Color::Cyan)),
                Span::raw(tr("Clean ", "실행 ")),
                Span::styled("[ESC]", Style::default().fg(Color::Cyan)),
                Span::raw(tr("Close", "닫기")),
            ]))
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(Color::DarkGray)),
            );
            f.render_widget(footer, chunks[2]);

            if let Some((pv_title, pv_lines, pv_scroll)) = preview {
                let pv_popup = centered_rect(88, 84, area);
                f.render_widget(Clear, pv_popup);
                let slice: Vec<Line> = pv_lines
                    .iter()
                    .skip(*pv_scroll)
                    .map(|l| Line::from(format!(" {}", l)))
                    .collect();
                f.render_widget(
                    Paragraph::new(slice).block(
                        Block::default()
                            .title(if is_ko() {
                                format!(" 대상 미리보기: {} (↑/↓/PgUp/PgDn 스크롤, ESC/Enter/d 닫기) ", pv_title)
                            } else {
                                format!(" Target Preview: {} (↑/↓/PgUp/PgDn Scroll, ESC/Enter/d Close) ", pv_title)
                            })
                            .borders(Borders::ALL)
                            .border_style(Style::default().fg(Color::Yellow)),
                    ),
                    pv_popup,
                );
            }
        }
        Modal::AppUninstaller {
            loading,
            spinner_tick,
            apps,
            cursor,
            preview,
        } => {
            let popup = centered_rect(84, 78, area);
            f.render_widget(Clear, popup);

            if *loading {
                const SPINNER: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
                let spin = SPINNER[*spinner_tick % SPINNER.len()];
                f.render_widget(
                    Paragraph::new(vec![
                        Line::from(""),
                        Line::from(vec![
                            Span::styled(format!(" {} ", spin), Style::default().fg(Color::Cyan)),
                            Span::styled(
                                tr(
                                    "Scanning installed apps (.app) and related ~/Library files...",
                                    "설치된 앱(.app) 및 연관 Library 파일 용량을 스캔 중입니다...",
                                ),
                                Style::default().fg(Color::Yellow),
                            ),
                        ]),
                    ])
                    .block(
                        Block::default()
                            .title(tr(
                                " 🗑  Smart App Uninstaller ",
                                " 🗑  앱 완전 삭제기 (Smart App Uninstaller) ",
                            ))
                            .borders(Borders::ALL)
                            .border_style(Style::default().fg(Color::Cyan)),
                    ),
                    popup,
                );
                return;
            }

            let chunks = Layout::default()
                .direction(Direction::Vertical)
                .constraints([Constraint::Min(5), Constraint::Length(3)])
                .split(popup);

            let list_items: Vec<ListItem> = apps
                .iter()
                .map(|a| {
                    let rel_sz: u64 = a.related_paths.iter().map(|(_, s)| *s).sum();
                    ListItem::new(Line::from(vec![
                        Span::raw(format!(" {} ", fit_width(&a.name, 28))),
                        Span::styled(
                            format!("{:>10} ", format_bytes(a.total_bytes)),
                            Style::default()
                                .fg(Color::Cyan)
                                .add_modifier(Modifier::BOLD),
                        ),
                        Span::styled(
                            if is_ko() {
                                format!(
                                    "(본체 {} + 연관 {}개 {})",
                                    format_bytes(a.app_bytes),
                                    a.related_paths.len(),
                                    format_bytes(rel_sz)
                                )
                            } else {
                                format!(
                                    "(App {} + {} related {})",
                                    format_bytes(a.app_bytes),
                                    a.related_paths.len(),
                                    format_bytes(rel_sz)
                                )
                            },
                            Style::default().fg(Color::Gray),
                        ),
                    ]))
                })
                .collect();

            let list = List::new(list_items)
                .block(
                    Block::default()
                        .title(if is_ko() {
                            format!(" 🗑  앱 완전 삭제기 (총 {}개 앱, 용량순) ", apps.len())
                        } else {
                            format!(" 🗑  Smart App Uninstaller ({} apps, by size) ", apps.len())
                        })
                        .borders(Borders::ALL)
                        .border_style(Style::default().fg(Color::Cyan)),
                )
                .highlight_style(
                    Style::default()
                        .bg(Color::Rgb(25, 65, 110))
                        .fg(Color::White)
                        .add_modifier(Modifier::BOLD),
                )
                .highlight_symbol("▶ ");
            let mut state = ListState::default();
            if !apps.is_empty() {
                state.select(Some(*cursor));
            }
            f.render_stateful_widget(list, chunks[0], &mut state);

            f.render_widget(
                Paragraph::new(Line::from(vec![
                    Span::styled(" [↑/↓]", Style::default().fg(Color::Cyan)),
                    Span::raw(tr("Move ", "이동 ")),
                    Span::styled("[d]", Style::default().fg(Color::Cyan)),
                    Span::raw(tr("RelatedFiles ", "연관파일미리보기 ")),
                    Span::styled(
                        "[Enter]",
                        Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
                    ),
                    Span::raw(tr("Uninstall ", "완전삭제 ")),
                    Span::styled("[ESC]", Style::default().fg(Color::Cyan)),
                    Span::raw(tr("Close", "닫기")),
                ]))
                .block(
                    Block::default()
                        .borders(Borders::ALL)
                        .border_style(Style::default().fg(Color::DarkGray)),
                ),
                chunks[1],
            );

            if let Some((pv_title, pv_lines, pv_scroll)) = preview {
                let pv_popup = centered_rect(88, 84, area);
                f.render_widget(Clear, pv_popup);
                let slice: Vec<Line> = pv_lines
                    .iter()
                    .skip(*pv_scroll)
                    .map(|l| Line::from(format!(" {}", l)))
                    .collect();
                f.render_widget(
                    Paragraph::new(slice).block(
                        Block::default()
                            .title(if is_ko() {
                                format!(" 연관 삭제 경로: {} (ESC/d 닫기) ", pv_title)
                            } else {
                                format!(" Related Paths: {} (ESC/d Close) ", pv_title)
                            })
                            .borders(Borders::ALL)
                            .border_style(Style::default().fg(Color::Yellow)),
                    ),
                    pv_popup,
                );
            }
        }
        Modal::DuplicateFinder {
            loading,
            spinner_tick,
            groups,
            cursor,
            preview,
        } => {
            let popup = centered_rect(84, 78, area);
            f.render_widget(Clear, popup);

            if *loading {
                const SPINNER: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
                let spin = SPINNER[*spinner_tick % SPINNER.len()];
                f.render_widget(
                    Paragraph::new(vec![
                        Line::from(""),
                        Line::from(vec![
                            Span::styled(format!(" {} ", spin), Style::default().fg(Color::Cyan)),
                            Span::styled(
                                tr(
                                    "Scanning ~/Downloads, ~/Documents, ~/Desktop for duplicate files (SHA-256)...",
                                    "~/Downloads, ~/Documents, ~/Desktop 내 중복 파일(SHA-256)을 스캔 중입니다...",
                                ),
                                Style::default().fg(Color::Yellow),
                            ),
                        ]),
                    ])
                    .block(
                        Block::default()
                            .title(tr(" 📑 Duplicate Finder ", " 📑 중복 파일 탐지기 (Duplicate Finder) "))
                            .borders(Borders::ALL)
                            .border_style(Style::default().fg(Color::Cyan)),
                    ),
                    popup,
                );
                return;
            }

            let chunks = Layout::default()
                .direction(Direction::Vertical)
                .constraints([Constraint::Min(5), Constraint::Length(3)])
                .split(popup);

            let list_items: Vec<ListItem> = if groups.is_empty() {
                vec![ListItem::new(tr(
                    " No duplicate files >= 1MB found.",
                    " 1MB 이상 중복 파일이 발견되지 않았습니다.",
                ))]
            } else {
                groups
                    .iter()
                    .map(|g| {
                        let check = if g.selected { "[x]" } else { "[ ]" };
                        let first_name = g
                            .paths
                            .first()
                            .and_then(|p| p.file_name())
                            .and_then(|n| n.to_str())
                            .unwrap_or("file");
                        ListItem::new(Line::from(vec![
                            Span::raw(format!(" {} ", check)),
                            Span::styled(
                                format!("{:>10} ", format_bytes(g.wasted_bytes())),
                                Style::default()
                                    .fg(Color::Yellow)
                                    .add_modifier(Modifier::BOLD),
                            ),
                            Span::raw(if is_ko() {
                                format!(
                                    "({}개 동일, 각 {})  {}",
                                    g.paths.len(),
                                    format_bytes(g.file_size),
                                    fit_width(first_name, 34)
                                )
                            } else {
                                format!(
                                    "({} copies, {} each)  {}",
                                    g.paths.len(),
                                    format_bytes(g.file_size),
                                    fit_width(first_name, 34)
                                )
                            }),
                        ]))
                    })
                    .collect()
            };

            let list = List::new(list_items)
                .block(
                    Block::default()
                        .title(if is_ko() {
                            format!(
                                " 📑 중복 파일 탐지기 (총 {}개 그룹, 각 그룹 원본 1개 보존) ",
                                groups.len()
                            )
                        } else {
                            format!(
                                " 📑 Duplicate Finder ({} groups, 1 original preserved each) ",
                                groups.len()
                            )
                        })
                        .borders(Borders::ALL)
                        .border_style(Style::default().fg(Color::Cyan)),
                )
                .highlight_style(
                    Style::default()
                        .bg(Color::Rgb(25, 65, 110))
                        .fg(Color::White)
                        .add_modifier(Modifier::BOLD),
                )
                .highlight_symbol("▶ ");
            let mut state = ListState::default();
            if !groups.is_empty() {
                state.select(Some(*cursor));
            }
            f.render_stateful_widget(list, chunks[0], &mut state);

            let sel_bytes: u64 = groups
                .iter()
                .filter(|g| g.selected)
                .map(|g| g.wasted_bytes())
                .sum();
            let sel_cnt = groups.iter().filter(|g| g.selected).count();
            f.render_widget(
                Paragraph::new(Line::from(vec![
                    Span::styled(
                        if is_ko() {
                            format!(" 선택: {}그룹 (절약 {}) ", sel_cnt, format_bytes(sel_bytes))
                        } else {
                            format!(
                                " Selected: {} groups (save {}) ",
                                sel_cnt,
                                format_bytes(sel_bytes)
                            )
                        },
                        Style::default()
                            .fg(Color::Green)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::raw("│ "),
                    Span::styled("[Space]", Style::default().fg(Color::Cyan)),
                    Span::raw(tr("Toggle ", "선택 ")),
                    Span::styled("[d]", Style::default().fg(Color::Cyan)),
                    Span::raw(tr("Paths ", "경로미리보기 ")),
                    Span::styled("[Enter]", Style::default().fg(Color::Cyan)),
                    Span::raw(tr("DeleteCopies ", "사본삭제 ")),
                    Span::styled("[ESC]", Style::default().fg(Color::Cyan)),
                    Span::raw(tr("Close", "닫기")),
                ]))
                .block(
                    Block::default()
                        .borders(Borders::ALL)
                        .border_style(Style::default().fg(Color::DarkGray)),
                ),
                chunks[1],
            );

            if let Some((pv_title, pv_lines, pv_scroll)) = preview {
                let pv_popup = centered_rect(88, 84, area);
                f.render_widget(Clear, pv_popup);
                let slice: Vec<Line> = pv_lines
                    .iter()
                    .skip(*pv_scroll)
                    .map(|l| Line::from(format!(" {}", l)))
                    .collect();
                f.render_widget(
                    Paragraph::new(slice).block(
                        Block::default()
                            .title(if is_ko() {
                                format!(" {} (ESC/d 닫기) ", pv_title)
                            } else {
                                format!(" {} (ESC/d Close) ", pv_title)
                            })
                            .borders(Borders::ALL)
                            .border_style(Style::default().fg(Color::Yellow)),
                    ),
                    pv_popup,
                );
            }
        }
    }
}

fn centered_rect(percent_x: u16, percent_y: u16, r: Rect) -> Rect {
    let popup_layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - percent_y) / 2),
            Constraint::Percentage(percent_y),
            Constraint::Percentage((100 - percent_y) / 2),
        ])
        .split(r);

    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ])
        .split(popup_layout[1])[1]
}
