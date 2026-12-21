// TUI 메인 애플리케이션 상태 머신, 키/마우스 이벤트 및 모달 제어 모듈
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::backend::Backend;
use ratatui::layout::Rect;
use ratatui::Terminal;

use crate::cleanup::{
    execute_cleanup, format_report_text, scan_cleanup_items, CleanupItem, RiskLevel,
};
use crate::duplicates::{delete_selected_duplicates, scan_duplicates, DuplicateGroup};
use crate::i18n::{is_ko, save_lang_to_config, set_current_lang, tr, Lang};
use crate::sudo::SudoManager;
use crate::sys::{current_user, is_macos, run_shell, send_signal, shell_quote};
use crate::tabs::docker::DockerTab;
use crate::tabs::hardware::HardwareTab;
use crate::tabs::logs::LogsTab;
use crate::tabs::network::NetworkTab;
use crate::tabs::overview::OverviewTab;
use crate::tabs::packages::PackagesTab;
use crate::tabs::scheduler::{
    append_cron_line, read_user_crontab, remove_cron_line, write_user_crontab, SchedulerTab,
};
use crate::tabs::security::SecurityTab;
use crate::tabs::services::{ProcSort, ServicesTab, SvcSubMode};
use crate::tabs::storage::StorageTab;
use crate::tabs::{DialogKind, PendingAction, Tab, TabNavKey};
use crate::uninstaller::{scan_installed_apps, uninstall_app_completely, InstalledAppInfo};
use zeroize::Zeroizing;

mod confirm_dialogs;
mod input_dialogs;
mod modal_keys;
mod storage_tools;

/// sudo 비밀번호 입력 버퍼 최대 바이트 수 (재할당 방지용 고정 용량)
const PASSWORD_BUF_CAP: usize = 256;

/// 화면 내 팝업 모달 종류
#[derive(Debug, Clone)]
pub enum Modal {
    Password {
        prompt: String,
        /// 메모리 해제 시 자동으로 0으로 덮어쓰는 비밀번호 입력 버퍼
        input: Zeroizing<String>,
        attempts: u8,
        on_success: Option<PendingAction>,
    },
    Input {
        title: String,
        value: String,
        kind: DialogKind,
    },
    Confirm {
        message: String,
        kind: DialogKind,
    },
    QuickMenu {
        selected: usize,
    },
    Detail {
        title: String,
        lines: Vec<String>,
        scroll: usize,
    },
    CleanupWizard {
        loading: bool,
        spinner_tick: usize,
        items: Vec<CleanupItem>,
        cursor: usize,
        preview: Option<(String, Vec<String>, usize)>,
    },
    AppUninstaller {
        loading: bool,
        spinner_tick: usize,
        apps: Vec<InstalledAppInfo>,
        cursor: usize,
        preview: Option<(String, Vec<String>, usize)>,
    },
    DuplicateFinder {
        loading: bool,
        spinner_tick: usize,
        groups: Vec<DuplicateGroup>,
        cursor: usize,
        preview: Option<(String, Vec<String>, usize)>,
    },
    Settings {
        selected: usize,
    },
}

/// 마우스 hit-testing용 렌더링 좌표 캐시
#[derive(Debug, Default, Clone)]
pub struct HitMap {
    pub sudo_badge: Option<Rect>,
    pub settings_badge: Option<Rect>,
    pub tab_rects: Vec<(Tab, Rect)>,
    pub list_area: Option<Rect>,
}

/// 전체 TUI 상태 컨테이너
pub struct App {
    pub active_tab: Tab,
    pub running: bool,
    pub status_msg: String,
    pub sudo: SudoManager,
    pub modal: Option<Modal>,
    pub cleanup_rx: Option<Receiver<Vec<CleanupItem>>>,
    pub apps_rx: Option<Receiver<Vec<InstalledAppInfo>>>,
    pub dup_rx: Option<Receiver<Vec<DuplicateGroup>>>,
    pub update_rx: Option<Receiver<Option<String>>>,
    pub hit_map: HitMap,
    pub last_overview_tick: Instant,

    pub overview: OverviewTab,
    pub services: ServicesTab,
    pub logs: LogsTab,
    pub network: NetworkTab,
    pub docker: DockerTab,
    pub packages: PackagesTab,
    pub security: SecurityTab,
    pub storage: StorageTab,
    pub scheduler: SchedulerTab,
    pub hardware: HardwareTab,
}

impl App {
    pub fn new(start_tab: Tab) -> Self {
        let mut overview = OverviewTab::new();
        overview.refresh();
        let (up_tx, up_rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = up_tx.send(crate::updater::check_available_update());
        });
        Self {
            active_tab: start_tab,
            running: true,
            status_msg: tr(
                "Welcome! Use [1-9,0], [Tab], or mouse click to switch tabs. ([g] Quick Menu, [O] Settings, [A] sudo)",
                "환영합니다! 숫자키 [1~9, 0], [Tab] 또는 마우스 클릭으로 탭을 전환하세요. ([g] 빠른메뉴, [O] 설정, [A] sudo)",
            )
            .to_string(),
            sudo: SudoManager::new(),
            modal: None,
            cleanup_rx: None,
            apps_rx: None,
            dup_rx: None,
            update_rx: Some(up_rx),
            hit_map: HitMap::default(),
            last_overview_tick: Instant::now(),
            overview,
            services: ServicesTab::new(),
            logs: LogsTab::new(),
            network: NetworkTab::new(),
            docker: DockerTab::new(),
            packages: PackagesTab::new(),
            security: SecurityTab::new(),
            storage: StorageTab::new(),
            scheduler: SchedulerTab::new(),
            hardware: HardwareTab::new(),
        }
    }

    pub fn invalidate_active_tab(&mut self) {
        match self.active_tab {
            Tab::Overview => self.overview.refresh(),
            Tab::Services => self.services.loaded = false,
            Tab::Logs => self.logs.loaded = false,
            Tab::Network => self.network.loaded = false,
            Tab::Docker => self.docker.loaded = false,
            Tab::Packages => self.packages.loaded = false,
            Tab::Security => self.security.loaded = false,
            Tab::Storage => self.storage.invalidate(),
            Tab::Scheduler => self.scheduler.loaded = false,
            Tab::Hardware => self.hardware.loaded = false,
        }
    }

    pub fn invalidate_all_tabs(&mut self) {
        self.overview.gpus.clear();
        self.overview.net_ifaces.clear();
        self.overview.refresh();
        self.services.loaded = false;
        self.logs.loaded = false;
        self.network.loaded = false;
        self.docker.loaded = false;
        self.packages.loaded = false;
        self.security.loaded = false;
        self.storage.invalidate();
        self.scheduler.loaded = false;
        self.hardware.loaded = false;
    }

    pub fn switch_tab(&mut self, tab: Tab) {
        if self.active_tab != tab {
            self.active_tab = tab;
            if tab == Tab::Overview {
                self.overview.refresh();
            }
        }
    }

    pub fn periodic_tick(&mut self) {
        if self.modal.is_none() {
            if let Some(rx) = &self.update_rx {
                match rx.try_recv() {
                    Ok(Some(latest_tag)) => {
                        self.update_rx = None;
                        self.modal = Some(Modal::Confirm {
                            message: if is_ko() {
                                format!(
                                    "새 버전 {}이(가) 출시되었습니다 (현재: v{}). 다운로드 후 재시작할까요?",
                                    latest_tag,
                                    crate::updater::CURRENT_VERSION
                                )
                            } else {
                                format!(
                                    "New version {} is available (current: v{}). Download and restart now?",
                                    latest_tag,
                                    crate::updater::CURRENT_VERSION
                                )
                            },
                            kind: DialogKind::SelfUpdateAndRestart,
                        });
                    }
                    Ok(None) | Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        self.update_rx = None;
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => {}
                }
            }
        }
        if let Some(Modal::CleanupWizard {
            loading,
            spinner_tick,
            items,
            ..
        }) = &mut self.modal
        {
            if *loading {
                *spinner_tick = spinner_tick.wrapping_add(1);
                if let Some(rx) = &self.cleanup_rx {
                    if let Ok(scanned) = rx.try_recv() {
                        *items = scanned;
                        *loading = false;
                        self.cleanup_rx = None;
                    }
                }
            }
        }
        if let Some(Modal::AppUninstaller {
            loading,
            spinner_tick,
            apps,
            ..
        }) = &mut self.modal
        {
            if *loading {
                *spinner_tick = spinner_tick.wrapping_add(1);
                if let Some(rx) = &self.apps_rx {
                    if let Ok(scanned) = rx.try_recv() {
                        *apps = scanned;
                        *loading = false;
                        self.apps_rx = None;
                    }
                }
            }
        }
        if let Some(Modal::DuplicateFinder {
            loading,
            spinner_tick,
            groups,
            ..
        }) = &mut self.modal
        {
            if *loading {
                *spinner_tick = spinner_tick.wrapping_add(1);
                if let Some(rx) = &self.dup_rx {
                    if let Ok(scanned) = rx.try_recv() {
                        *groups = scanned;
                        *loading = false;
                        self.dup_rx = None;
                    }
                }
            }
        }
        if self.modal.is_none() && self.active_tab == Tab::Storage {
            self.storage.poll_async();
        }
        if self.modal.is_none()
            && self.active_tab == Tab::Overview
            && self.last_overview_tick.elapsed() >= Duration::from_secs(2)
        {
            self.overview.refresh();
            self.last_overview_tick = Instant::now();
        }
    }

    /// 키보드 입력 처리
    pub fn handle_key<B: Backend>(&mut self, key: KeyEvent, terminal: &mut Terminal<B>) {
        // Ctrl+C 즉시 종료
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            self.running = false;
            return;
        }

        // 모달이 열려 있으면 모달 우선 처리
        if self.modal.is_some() {
            self.handle_modal_key(key, terminal);
            return;
        }

        // 전역 단축키
        match key.code {
            KeyCode::Char('q') | KeyCode::Char('Q') => {
                self.running = false;
                return;
            }
            KeyCode::Tab => {
                self.switch_tab(self.active_tab.next());
                return;
            }
            KeyCode::BackTab => {
                self.switch_tab(self.active_tab.prev());
                return;
            }
            KeyCode::Char(c @ '0'..='9') => {
                if let Some(t) = Tab::from_digit(c as u8 - b'0') {
                    self.switch_tab(t);
                }
                return;
            }
            KeyCode::Char('A') => {
                if self.sudo.has_access() {
                    self.status_msg = tr(
                        "Administrator (sudo) privilege is already authenticated.",
                        "이미 관리자(sudo) 권한이 인증되어 있습니다.",
                    )
                    .to_string();
                } else {
                    self.open_password_modal(1, None);
                }
                return;
            }
            KeyCode::Char('g') => {
                self.modal = Some(Modal::QuickMenu { selected: 0 });
                return;
            }
            KeyCode::Char('O') => {
                let sel = if is_ko() { 1 } else { 0 };
                self.modal = Some(Modal::Settings { selected: sel });
                return;
            }
            _ => {}
        }

        let nav = match key.code {
            KeyCode::Up => TabNavKey::Up,
            KeyCode::Down => TabNavKey::Down,
            KeyCode::Left => TabNavKey::Left,
            KeyCode::Right => TabNavKey::Right,
            KeyCode::PageUp => TabNavKey::PageUp,
            KeyCode::PageDown => TabNavKey::PageDown,
            KeyCode::Enter => TabNavKey::Enter,
            KeyCode::Char(c) => TabNavKey::Char(c),
            _ => return,
        };

        let action = self.dispatch_tab_key(nav);
        self.apply_action(action, terminal);
    }

    /// 마우스 이벤트 처리 (Moved / Drag / Up 이벤트는 완전히 무시하여 macOS 메뉴 꼬임 방지)
    pub fn handle_mouse<B: Backend>(&mut self, mouse: MouseEvent, terminal: &mut Terminal<B>) {
        match mouse.kind {
            MouseEventKind::Moved | MouseEventKind::Drag(_) | MouseEventKind::Up(_) => {
                return;
            }
            MouseEventKind::ScrollUp => {
                match &mut self.modal {
                    Some(Modal::Detail { scroll, .. }) => {
                        *scroll = scroll.saturating_sub(3);
                    }
                    Some(Modal::QuickMenu { selected }) => {
                        *selected = selected.saturating_sub(1);
                    }
                    Some(Modal::Settings { selected }) => {
                        *selected = selected.saturating_sub(1);
                    }
                    Some(Modal::CleanupWizard {
                        loading,
                        cursor,
                        preview,
                        ..
                    }) if !*loading => {
                        if let Some((_, _, pv_scroll)) = preview {
                            *pv_scroll = pv_scroll.saturating_sub(3);
                        } else {
                            *cursor = cursor.saturating_sub(1);
                        }
                    }
                    Some(Modal::AppUninstaller {
                        loading,
                        cursor,
                        preview,
                        ..
                    }) if !*loading => {
                        if let Some((_, _, pv_scroll)) = preview {
                            *pv_scroll = pv_scroll.saturating_sub(3);
                        } else {
                            *cursor = cursor.saturating_sub(1);
                        }
                    }
                    Some(Modal::DuplicateFinder {
                        loading,
                        cursor,
                        preview,
                        ..
                    }) if !*loading => {
                        if let Some((_, _, pv_scroll)) = preview {
                            *pv_scroll = pv_scroll.saturating_sub(3);
                        } else {
                            *cursor = cursor.saturating_sub(1);
                        }
                    }
                    None => {
                        let act = self.dispatch_tab_key(TabNavKey::Up);
                        self.apply_action(act, terminal);
                    }
                    _ => {}
                }
                return;
            }
            MouseEventKind::ScrollDown => {
                match &mut self.modal {
                    Some(Modal::Detail { lines, scroll, .. }) => {
                        if *scroll + 3 < lines.len() {
                            *scroll += 3;
                        }
                    }
                    Some(Modal::QuickMenu { selected }) => {
                        if *selected + 1 < 14 {
                            *selected += 1;
                        }
                    }
                    Some(Modal::Settings { selected }) => {
                        if *selected < 1 {
                            *selected += 1;
                        }
                    }
                    Some(Modal::CleanupWizard {
                        loading,
                        items,
                        cursor,
                        preview,
                        ..
                    }) if !*loading => {
                        if let Some((_, pv_lines, pv_scroll)) = preview {
                            if *pv_scroll + 3 < pv_lines.len() {
                                *pv_scroll += 3;
                            }
                        } else if *cursor + 1 < items.len() {
                            *cursor += 1;
                        }
                    }
                    Some(Modal::AppUninstaller {
                        loading,
                        apps,
                        cursor,
                        preview,
                        ..
                    }) if !*loading => {
                        if let Some((_, pv_lines, pv_scroll)) = preview {
                            if *pv_scroll + 3 < pv_lines.len() {
                                *pv_scroll += 3;
                            }
                        } else if *cursor + 1 < apps.len() {
                            *cursor += 1;
                        }
                    }
                    Some(Modal::DuplicateFinder {
                        loading,
                        groups,
                        cursor,
                        preview,
                        ..
                    }) if !*loading => {
                        if let Some((_, pv_lines, pv_scroll)) = preview {
                            if *pv_scroll + 3 < pv_lines.len() {
                                *pv_scroll += 3;
                            }
                        } else if *cursor + 1 < groups.len() {
                            *cursor += 1;
                        }
                    }
                    None => {
                        let act = self.dispatch_tab_key(TabNavKey::Down);
                        self.apply_action(act, terminal);
                    }
                    _ => {}
                }
                return;
            }
            MouseEventKind::Down(MouseButton::Left) => {}
            _ => return,
        }

        // 모달이 열려 있으면 메인 UI 클릭 무시
        if self.modal.is_some() {
            return;
        }

        let col = mouse.column;
        let row = mouse.row;

        // 1. 상단 sudo 배지 클릭
        if let Some(r) = self.hit_map.sudo_badge {
            if rect_contains(r, col, row) {
                if self.sudo.has_access() {
                    self.status_msg = tr(
                        "Administrator (sudo) privilege is already authenticated.",
                        "이미 관리자(sudo) 권한이 인증되어 있습니다.",
                    )
                    .to_string();
                } else {
                    self.open_password_modal(1, None);
                }
                return;
            }
        }

        // 1-2. 상단 Settings 배지 클릭
        if let Some(r) = self.hit_map.settings_badge {
            if rect_contains(r, col, row) {
                let sel = if is_ko() { 1 } else { 0 };
                self.modal = Some(Modal::Settings { selected: sel });
                return;
            }
        }

        // 2. 상단 탭 바 클릭
        for &(tab, r) in &self.hit_map.tab_rects {
            if rect_contains(r, col, row) {
                self.switch_tab(tab);
                self.status_msg = if is_ko() {
                    format!("[{}] 탭으로 이동했습니다.", tab.label())
                } else {
                    format!("Switched to [{}] tab.", tab.label())
                };
                return;
            }
        }

        // 3. 본문 리스트 행 클릭 (선택 이동, 이미 선택된 행이면 Enter 실행)
        if let Some(la) = self.hit_map.list_area {
            if rect_contains(la, col, row) {
                let rel_row = (row - la.y) as usize;
                let view_h = la.height.max(1) as usize;
                if let Some(trigger_enter) = self.click_list_row(rel_row, view_h) {
                    if trigger_enter {
                        let act = self.dispatch_tab_key(TabNavKey::Enter);
                        self.apply_action(act, terminal);
                    }
                }
            }
        }
    }

    fn click_list_row(&mut self, rel_row: usize, view_h: usize) -> Option<bool> {
        let (cursor, len) = match self.active_tab {
            Tab::Services => (&mut self.services.cursor, self.services.items.len()),
            Tab::Network => (&mut self.network.cursor, self.network.items.len()),
            Tab::Docker => (&mut self.docker.cursor, self.docker.items.len()),
            Tab::Packages => (&mut self.packages.cursor, self.packages.items.len()),
            Tab::Storage => (&mut self.storage.cursor, self.storage.items.len()),
            Tab::Scheduler => (&mut self.scheduler.cursor, self.scheduler.items.len()),
            Tab::Hardware => (&mut self.hardware.cursor, self.hardware.items.len()),
            _ => return None,
        };
        if len == 0 {
            return None;
        }
        // ratatui TableState 기본 스크롤 윈도우 근사: 현재 커서가 보이는 페이지 시작 계산
        let offset = if *cursor >= view_h {
            *cursor - view_h + 1
        } else {
            0
        };
        let clicked = offset + rel_row;
        if clicked >= len {
            return None;
        }
        if *cursor == clicked {
            Some(true)
        } else {
            *cursor = clicked;
            Some(false)
        }
    }

    fn dispatch_tab_key(&mut self, nav: TabNavKey) -> PendingAction {
        match self.active_tab {
            Tab::Overview => self.overview.handle_key(nav, &mut self.sudo),
            Tab::Services => self.services.handle_key(nav, &mut self.sudo),
            Tab::Logs => self.logs.handle_key(nav),
            Tab::Network => self.network.handle_key(nav),
            Tab::Docker => self.docker.handle_key(nav),
            Tab::Packages => self.packages.handle_key(nav),
            Tab::Security => self.security.handle_key(nav),
            Tab::Storage => self.storage.handle_key(nav),
            Tab::Scheduler => self.scheduler.handle_key(nav),
            Tab::Hardware => self.hardware.handle_key(nav, &mut self.sudo),
        }
    }

    fn open_password_modal(&mut self, attempts: u8, on_success: Option<PendingAction>) {
        let user = current_user();
        self.modal = Some(Modal::Password {
            prompt: if is_ko() {
                format!(
                    "[sudo] {} 계정의 관리자 비밀번호 입력 (시도 {}/3, 취소: ESC):",
                    user, attempts
                )
            } else {
                format!(
                    "[sudo] Enter password for {} (attempt {}/3, ESC to cancel):",
                    user, attempts
                )
            },
            // 재할당 시 이전 버퍼가 지워지지 않고 남는 것을 막기 위해 충분한 용량을 미리 확보
            input: Zeroizing::new(String::with_capacity(PASSWORD_BUF_CAP)),
            attempts,
            on_success,
        });
    }

    fn apply_action<B: Backend>(&mut self, action: PendingAction, terminal: &mut Terminal<B>) {
        match action {
            PendingAction::None => {}
            PendingAction::Status(msg) => {
                self.status_msg = msg;
            }
            PendingAction::NeedInput {
                title,
                initial,
                kind,
            } => {
                self.modal = Some(Modal::Input {
                    title,
                    value: initial,
                    kind,
                });
            }
            PendingAction::NeedConfirm { message, kind } => {
                self.modal = Some(Modal::Confirm { message, kind });
            }
            PendingAction::NeedSudoThen(next) => {
                if self.sudo.has_access() {
                    self.apply_action(*next, terminal);
                } else {
                    self.open_password_modal(1, Some(*next));
                }
            }
            PendingAction::RunExternal {
                script,
                privileged,
                reload_active_tab,
                status_after,
            } => {
                if privileged && !self.sudo.has_access() {
                    self.open_password_modal(
                        1,
                        Some(PendingAction::RunExternal {
                            script,
                            privileged,
                            reload_active_tab,
                            status_after,
                        }),
                    );
                    return;
                }
                let _ = self
                    .sudo
                    .run_in_normal_terminal(terminal, &script, privileged);
                if reload_active_tab {
                    self.invalidate_active_tab();
                }
                if let Some(msg) = status_after {
                    self.status_msg = msg;
                }
            }
            PendingAction::ShowDetail { title, content } => {
                let lines: Vec<String> = content.lines().map(|l| l.to_string()).collect();
                self.modal = Some(Modal::Detail {
                    title,
                    lines,
                    scroll: 0,
                });
            }
            PendingAction::OpenCleanupWizard => {
                self.open_cleanup_wizard();
            }
            PendingAction::OpenAppUninstaller => {
                if !is_macos() {
                    self.status_msg = tr(
                        "Smart App Uninstaller is only available on macOS (.app bundles).",
                        "앱 완전 삭제기는 macOS(.app 번들) 전용 기능입니다.",
                    )
                    .to_string();
                } else {
                    self.open_app_uninstaller();
                }
            }
            PendingAction::OpenDuplicateFinder => {
                self.open_duplicate_finder();
            }
            PendingAction::SelfUpdateAndRestart => {
                use std::io::{Read, Write};
                let _ = crossterm::terminal::disable_raw_mode();
                let _ = std::io::stdout().write_all(b"\x1b[?1000l\x1b[?1006l");
                let _ = std::io::stdout().flush();
                let _ = crossterm::execute!(
                    std::io::stdout(),
                    crossterm::event::DisableMouseCapture,
                    crossterm::terminal::LeaveAlternateScreen
                );
                print!("\x1b[2J\x1b[H");
                let _ = std::io::stdout().flush();

                println!(
                    "{}",
                    tr(
                        "Updating lsm-rs to latest release...",
                        "lsm-rs를 최신 버전으로 업데이트합니다..."
                    )
                );
                match crate::updater::install_latest_release() {
                    Ok(tag) => {
                        println!(
                            "{} {} — {}",
                            tr("Updated to", "업데이트 완료:"),
                            tag,
                            tr("Restarting...", "재시작 중...")
                        );
                        let err = crate::updater::restart_self();
                        eprintln!("{}", err);
                    }
                    Err(e) => {
                        eprintln!("{}", e);
                    }
                }
                println!(
                    "\n\x1b[1;36m[{}]\x1b[0m",
                    tr(
                        "Press any key to return to the dashboard...",
                        "아무 키나 누르면 대시보드로 돌아갑니다..."
                    )
                );
                let _ = std::io::stdout().flush();
                let _ = crossterm::terminal::enable_raw_mode();
                let mut buf = [0u8; 1];
                let _ = std::io::stdin().read(&mut buf);
                let _ = crossterm::terminal::disable_raw_mode();

                let _ = crossterm::terminal::enable_raw_mode();
                let _ = crossterm::execute!(
                    std::io::stdout(),
                    crossterm::terminal::EnterAlternateScreen
                );
                let _ = std::io::stdout().write_all(b"\x1b[?1000h\x1b[?1006h");
                let _ = std::io::stdout().flush();
                let _ = terminal.clear();
            }
        }
    }

    /// 비동기로 설치된 앱 + 연관 잔여물 스캔 시작
    pub fn open_app_uninstaller(&mut self) {
        let (tx, rx) = mpsc::channel();
        self.apps_rx = Some(rx);
        self.modal = Some(Modal::AppUninstaller {
            loading: true,
            spinner_tick: 0,
            apps: Vec::new(),
            cursor: 0,
            preview: None,
        });
        std::thread::spawn(move || {
            let _ = tx.send(scan_installed_apps());
        });
    }

    /// 비동기로 1MB+ 중복 파일(SHA-256) 스캔 시작
    pub fn open_duplicate_finder(&mut self) {
        let (tx, rx) = mpsc::channel();
        self.dup_rx = Some(rx);
        self.modal = Some(Modal::DuplicateFinder {
            loading: true,
            spinner_tick: 0,
            groups: Vec::new(),
            cursor: 0,
            preview: None,
        });
        std::thread::spawn(move || {
            let _ = tx.send(scan_duplicates(1024 * 1024));
        });
    }

    /// 비동기로 용량 확보 마법사 스캔 시작 및 모달 오픈
    pub fn open_cleanup_wizard(&mut self) {
        let (tx, rx) = mpsc::channel();
        self.cleanup_rx = Some(rx);
        self.modal = Some(Modal::CleanupWizard {
            loading: true,
            spinner_tick: 0,
            items: Vec::new(),
            cursor: 0,
            preview: None,
        });
        std::thread::spawn(move || {
            let items = scan_cleanup_items();
            let _ = tx.send(items);
        });
    }

    /// 활성 탭 목록 모드 보조 변경 (Services 탭 등에서 빠른 메뉴 사용 시)
    #[allow(dead_code)]
    pub fn set_services_mode(&mut self, sub: SvcSubMode, sort: ProcSort) {
        self.services.submode = sub;
        self.services.proc_sort = sort;
        self.services.loaded = false;
    }
}

fn rect_contains(r: Rect, col: u16, row: u16) -> bool {
    col >= r.x
        && col < r.x.saturating_add(r.width)
        && row >= r.y
        && row < r.y.saturating_add(r.height)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
    use ratatui::backend::TestBackend;

    #[test]
    fn test_mouse_moved_drag_up_ignored_and_clicks_work() {
        let mut app = App::new(Tab::Overview);
        app.hit_map.tab_rects = vec![
            (Tab::Overview, Rect::new(0, 1, 8, 1)),
            (Tab::Services, Rect::new(9, 1, 16, 1)),
            (Tab::Network, Rect::new(26, 1, 12, 1)),
        ];
        app.hit_map.list_area = Some(Rect::new(1, 5, 80, 10));

        let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();

        // 1. 마우스 이동/드래그/릴리즈 이벤트는 탭 전환이나 어떤 상태도 변경하지 않아야 함
        for kind in [
            MouseEventKind::Moved,
            MouseEventKind::Drag(MouseButton::Left),
            MouseEventKind::Up(MouseButton::Left),
        ] {
            app.handle_mouse(
                MouseEvent {
                    kind,
                    column: 12,
                    row: 1,
                    modifiers: KeyModifiers::NONE,
                },
                &mut terminal,
            );
            assert_eq!(app.active_tab, Tab::Overview);
        }

        // 2. 탭 바 왼쪽 클릭 시 해당 탭으로 전환
        app.handle_mouse(
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: 12,
                row: 1,
                modifiers: KeyModifiers::NONE,
            },
            &mut terminal,
        );
        assert_eq!(app.active_tab, Tab::Services);

        // 3. 목록에서 스크롤 다운/업 동작 검증
        app.services.items = (0..5)
            .map(|i| crate::tabs::services::SvcEntry {
                key: format!("svc{}", i),
                col1: format!("svc{}", i),
                col2: "loaded".into(),
                col3: "active".into(),
                col4: "running".into(),
                col5: "desc".into(),
                col6: String::new(),
            })
            .collect();
        app.services.loaded = true;
        app.services.cursor = 0;

        app.handle_mouse(
            MouseEvent {
                kind: MouseEventKind::ScrollDown,
                column: 10,
                row: 8,
                modifiers: KeyModifiers::NONE,
            },
            &mut terminal,
        );
        assert_eq!(app.services.cursor, 1);

        app.handle_mouse(
            MouseEvent {
                kind: MouseEventKind::ScrollUp,
                column: 10,
                row: 8,
                modifiers: KeyModifiers::NONE,
            },
            &mut terminal,
        );
        assert_eq!(app.services.cursor, 0);

        // 4. 리스트 3번째 행(row = 5 + 2) 클릭 시 커서 2로 이동
        app.handle_mouse(
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: 10,
                row: 7,
                modifiers: KeyModifiers::NONE,
            },
            &mut terminal,
        );
        assert_eq!(app.services.cursor, 2);

        // 5. AppUninstaller 모달에서도 마우스 휠 스크롤이 동작해야 함
        app.modal = Some(Modal::AppUninstaller {
            loading: false,
            spinner_tick: 0,
            apps: (0..3)
                .map(|i| InstalledAppInfo {
                    name: format!("App{}", i),
                    bundle_id: None,
                    app_path: std::path::PathBuf::from(format!("/Applications/App{}.app", i)),
                    app_bytes: 100,
                    related_paths: vec![],
                    total_bytes: 100,
                })
                .collect(),
            cursor: 0,
            preview: None,
        });
        app.handle_mouse(
            MouseEvent {
                kind: MouseEventKind::ScrollDown,
                column: 20,
                row: 10,
                modifiers: KeyModifiers::NONE,
            },
            &mut terminal,
        );
        if let Some(Modal::AppUninstaller { cursor, .. }) = app.modal {
            assert_eq!(cursor, 1);
        } else {
            panic!("AppUninstaller modal expected");
        }
    }
}
