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
use zeroize::Zeroizing;

/// sudo 비밀번호 입력 버퍼 최대 바이트 수 (재할당 방지용 고정 용량)
const PASSWORD_BUF_CAP: usize = 256;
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

    fn handle_modal_key<B: Backend>(&mut self, key: KeyEvent, terminal: &mut Terminal<B>) {
        let modal = match self.modal.take() {
            Some(m) => m,
            None => return,
        };

        match modal {
            Modal::Password {
                mut input,
                attempts,
                on_success,
                prompt,
            } => match key.code {
                KeyCode::Esc => {
                    self.status_msg = tr(
                        "Administrator (sudo) password entry cancelled.",
                        "관리자(sudo) 비밀번호 입력이 취소되었습니다.",
                    )
                    .to_string();
                }
                KeyCode::Enter => {
                    if self.sudo.verify_and_store(&input) {
                        self.status_msg = tr(
                            "Administrator (sudo) authentication complete.",
                            "관리자(sudo) 권한 인증이 완료되었습니다.",
                        )
                        .to_string();
                        self.invalidate_active_tab();
                        if let Some(next) = on_success {
                            self.apply_action(next, terminal);
                        }
                    } else if attempts < 3 {
                        self.status_msg = tr(
                            "Incorrect password. Please try again.",
                            "비밀번호가 올바르지 않습니다. 다시 시도해 주세요.",
                        )
                        .to_string();
                        self.open_password_modal(attempts + 1, on_success);
                    } else {
                        self.status_msg = tr(
                            "Administrator (sudo) authentication failed 3 times; cancelled.",
                            "관리자(sudo) 인증에 3회 실패하여 작업이 취소되었습니다.",
                        )
                        .to_string();
                    }
                }
                KeyCode::Backspace => {
                    input.pop();
                    self.modal = Some(Modal::Password {
                        prompt,
                        input,
                        attempts,
                        on_success,
                    });
                }
                KeyCode::Char(c) => {
                    if input.len() + c.len_utf8() <= PASSWORD_BUF_CAP {
                        input.push(c);
                    }
                    self.modal = Some(Modal::Password {
                        prompt,
                        input,
                        attempts,
                        on_success,
                    });
                }
                _ => {
                    self.modal = Some(Modal::Password {
                        prompt,
                        input,
                        attempts,
                        on_success,
                    });
                }
            },
            Modal::Input {
                title,
                mut value,
                kind,
            } => match key.code {
                KeyCode::Esc => {
                    self.status_msg = tr("Input cancelled.", "입력이 취소되었습니다.").to_string();
                }
                KeyCode::Enter => {
                    let act = self.complete_input_dialog(kind, value);
                    self.apply_action(act, terminal);
                }
                KeyCode::Backspace => {
                    value.pop();
                    self.modal = Some(Modal::Input { title, value, kind });
                }
                KeyCode::Char(c) => {
                    value.push(c);
                    self.modal = Some(Modal::Input { title, value, kind });
                }
                _ => {
                    self.modal = Some(Modal::Input { title, value, kind });
                }
            },
            Modal::Confirm { message, kind } => match key.code {
                KeyCode::Char('y') | KeyCode::Char('Y') | KeyCode::Enter => {
                    let act = self.complete_confirm_dialog(kind);
                    self.apply_action(act, terminal);
                }
                KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc => {
                    self.status_msg = tr("Action cancelled.", "작업이 취소되었습니다.").to_string();
                }
                _ => {
                    self.modal = Some(Modal::Confirm { message, kind });
                }
            },
            Modal::Detail {
                title,
                lines,
                mut scroll,
            } => match key.code {
                KeyCode::Esc | KeyCode::Enter | KeyCode::Char('q') => {}
                KeyCode::Up | KeyCode::Char('k') => {
                    scroll = scroll.saturating_sub(1);
                    self.modal = Some(Modal::Detail {
                        title,
                        lines,
                        scroll,
                    });
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    if scroll + 1 < lines.len() {
                        scroll += 1;
                    }
                    self.modal = Some(Modal::Detail {
                        title,
                        lines,
                        scroll,
                    });
                }
                KeyCode::PageUp => {
                    scroll = scroll.saturating_sub(15);
                    self.modal = Some(Modal::Detail {
                        title,
                        lines,
                        scroll,
                    });
                }
                KeyCode::PageDown => {
                    scroll = (scroll + 15).min(lines.len().saturating_sub(1));
                    self.modal = Some(Modal::Detail {
                        title,
                        lines,
                        scroll,
                    });
                }
                _ => {
                    self.modal = Some(Modal::Detail {
                        title,
                        lines,
                        scroll,
                    });
                }
            },
            Modal::QuickMenu { mut selected } => {
                const MENU_LEN: usize = 14;
                match key.code {
                    KeyCode::Esc | KeyCode::Char('q') => {}
                    KeyCode::Up | KeyCode::Char('k') => {
                        selected = selected.saturating_sub(1);
                        self.modal = Some(Modal::QuickMenu { selected });
                    }
                    KeyCode::Down | KeyCode::Char('j') => {
                        if selected + 1 < MENU_LEN {
                            selected += 1;
                        }
                        self.modal = Some(Modal::QuickMenu { selected });
                    }
                    KeyCode::Enter => {
                        if selected < 10 {
                            let tab = Tab::ALL[selected];
                            self.switch_tab(tab);
                            self.status_msg = if is_ko() {
                                format!("[{}] 탭으로 이동했습니다.", tab.label())
                            } else {
                                format!("Switched to [{}] tab.", tab.label())
                            };
                        } else if selected == 10 {
                            if self.sudo.has_access() {
                                self.status_msg = tr(
                                    "Administrator (sudo) privilege is already authenticated.",
                                    "이미 관리자(sudo) 권한이 인증되어 있습니다.",
                                )
                                .to_string();
                            } else {
                                self.open_password_modal(1, None);
                            }
                        } else if selected == 11 {
                            let act = if is_macos() {
                                PendingAction::RunExternal {
                                    script: "brew update && brew upgrade".to_string(),
                                    privileged: false,
                                    reload_active_tab: true,
                                    status_after: Some(
                                        tr(
                                            "Homebrew upgrade completed.",
                                            "Homebrew 전체 업그레이드가 완료되었습니다.",
                                        )
                                        .to_string(),
                                    ),
                                }
                            } else {
                                PendingAction::NeedSudoThen(Box::new(PendingAction::RunExternal {
                                    script: "apt update && apt upgrade -y".to_string(),
                                    privileged: true,
                                    reload_active_tab: true,
                                    status_after: Some(
                                        tr(
                                            "Package upgrade completed.",
                                            "패키지 전체 업그레이드가 완료되었습니다.",
                                        )
                                        .to_string(),
                                    ),
                                }))
                            };
                            self.apply_action(act, terminal);
                        } else if selected == 12 {
                            let act = if is_macos() {
                                PendingAction::RunExternal {
                                    script: "brew cleanup; find /tmp -mindepth 1 -mtime +7 -delete 2>/dev/null || true".to_string(),
                                    privileged: false,
                                    reload_active_tab: true,
                                    status_after: Some(
                                        tr("macOS cache & temp cleanup completed.", "macOS 캐시 및 임시 파일 정리를 완료했습니다.").to_string(),
                                    ),
                                }
                            } else {
                                PendingAction::NeedSudoThen(Box::new(PendingAction::RunExternal {
                                    script: "journalctl --vacuum-time=7d && apt-get clean"
                                        .to_string(),
                                    privileged: true,
                                    reload_active_tab: true,
                                    status_after: Some(
                                        tr(
                                            "Journal log & APT cache cleanup completed.",
                                            "저널 로그 및 APT 캐시 정리를 완료했습니다.",
                                        )
                                        .to_string(),
                                    ),
                                }))
                            };
                            self.apply_action(act, terminal);
                        } else if selected == 13 {
                            let sel = if is_ko() { 1 } else { 0 };
                            self.modal = Some(Modal::Settings { selected: sel });
                        }
                    }
                    _ => {
                        self.modal = Some(Modal::QuickMenu { selected });
                    }
                }
            }
            Modal::Settings { mut selected } => match key.code {
                KeyCode::Esc | KeyCode::Char('q') => {}
                KeyCode::Up | KeyCode::Char('k') => {
                    selected = selected.saturating_sub(1);
                    self.modal = Some(Modal::Settings { selected });
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    if selected < 1 {
                        selected += 1;
                    }
                    self.modal = Some(Modal::Settings { selected });
                }
                KeyCode::Char(' ') => {
                    let lang = if selected == 1 { Lang::Ko } else { Lang::En };
                    set_current_lang(lang);
                    let _ = save_lang_to_config(lang);
                    self.invalidate_all_tabs();
                    self.status_msg = if lang == Lang::Ko {
                        "언어가 한국어로 변경 및 저장되었습니다.".to_string()
                    } else {
                        "Language switched to English and saved.".to_string()
                    };
                    self.modal = Some(Modal::Settings { selected });
                }
                KeyCode::Enter => {
                    let lang = if selected == 1 { Lang::Ko } else { Lang::En };
                    set_current_lang(lang);
                    let _ = save_lang_to_config(lang);
                    self.invalidate_all_tabs();
                    self.status_msg = if lang == Lang::Ko {
                        "언어가 한국어로 변경 및 저장되었습니다.".to_string()
                    } else {
                        "Language switched to English and saved.".to_string()
                    };
                }
                _ => {
                    self.modal = Some(Modal::Settings { selected });
                }
            },
            Modal::CleanupWizard {
                loading,
                spinner_tick,
                mut items,
                mut cursor,
                mut preview,
            } => {
                if loading {
                    match key.code {
                        KeyCode::Esc | KeyCode::Char('q') => {
                            self.cleanup_rx = None;
                            self.status_msg =
                                tr("Cleanup scan cancelled.", "용량 확보 스캔을 취소했습니다.")
                                    .to_string();
                        }
                        _ => {
                            self.modal = Some(Modal::CleanupWizard {
                                loading,
                                spinner_tick,
                                items,
                                cursor,
                                preview,
                            });
                        }
                    }
                    return;
                }

                // 대상 미리보기 오버레이가 열려 있으면 오버레이 스크롤/닫기만 처리
                if let Some((pv_title, pv_lines, mut pv_scroll)) = preview.take() {
                    match key.code {
                        KeyCode::Esc
                        | KeyCode::Enter
                        | KeyCode::Char('q')
                        | KeyCode::Char('d')
                        | KeyCode::Char('i') => {}
                        KeyCode::Up | KeyCode::Char('k') => {
                            pv_scroll = pv_scroll.saturating_sub(1);
                            preview = Some((pv_title, pv_lines, pv_scroll));
                        }
                        KeyCode::Down | KeyCode::Char('j') => {
                            if pv_scroll + 1 < pv_lines.len() {
                                pv_scroll += 1;
                            }
                            preview = Some((pv_title, pv_lines, pv_scroll));
                        }
                        KeyCode::PageUp => {
                            pv_scroll = pv_scroll.saturating_sub(15);
                            preview = Some((pv_title, pv_lines, pv_scroll));
                        }
                        KeyCode::PageDown => {
                            pv_scroll = (pv_scroll + 15).min(pv_lines.len().saturating_sub(1));
                            preview = Some((pv_title, pv_lines, pv_scroll));
                        }
                        _ => {
                            preview = Some((pv_title, pv_lines, pv_scroll));
                        }
                    }
                    self.modal = Some(Modal::CleanupWizard {
                        loading,
                        spinner_tick,
                        items,
                        cursor,
                        preview,
                    });
                    return;
                }

                match key.code {
                    KeyCode::Esc | KeyCode::Char('q') => {
                        self.status_msg =
                            tr("Closed Cleanup Wizard.", "용량 확보 마법사를 닫았습니다.")
                                .to_string();
                    }
                    KeyCode::Up | KeyCode::Char('k') => {
                        cursor = cursor.saturating_sub(1);
                        self.modal = Some(Modal::CleanupWizard {
                            loading,
                            spinner_tick,
                            items,
                            cursor,
                            preview: None,
                        });
                    }
                    KeyCode::Down | KeyCode::Char('j') => {
                        if cursor + 1 < items.len() {
                            cursor += 1;
                        }
                        self.modal = Some(Modal::CleanupWizard {
                            loading,
                            spinner_tick,
                            items,
                            cursor,
                            preview: None,
                        });
                    }
                    KeyCode::Char(' ') => {
                        if let Some(it) = items.get_mut(cursor) {
                            it.selected = !it.selected;
                        }
                        self.modal = Some(Modal::CleanupWizard {
                            loading,
                            spinner_tick,
                            items,
                            cursor,
                            preview: None,
                        });
                    }
                    KeyCode::Char('d') | KeyCode::Char('i') => {
                        let pv = items.get(cursor).map(|it| {
                            let lines = if it.preview_lines.is_empty() {
                                vec![tr(
                                    " (No files/folders to preview or size is 0 B)",
                                    " (미리보기할 세부 파일/폴더가 없거나 용량이 0 B입니다)",
                                )
                                .to_string()]
                            } else {
                                it.preview_lines.clone()
                            };
                            (it.title.clone(), lines, 0)
                        });
                        self.modal = Some(Modal::CleanupWizard {
                            loading,
                            spinner_tick,
                            items,
                            cursor,
                            preview: pv,
                        });
                    }
                    KeyCode::Char('a') | KeyCode::Char('A') => {
                        let any_unselected_safe = items
                            .iter()
                            .any(|i| i.risk == RiskLevel::Safe && !i.selected);
                        for it in &mut items {
                            if it.risk == RiskLevel::Safe {
                                it.selected = any_unselected_safe;
                            }
                        }
                        self.modal = Some(Modal::CleanupWizard {
                            loading,
                            spinner_tick,
                            items,
                            cursor,
                            preview: None,
                        });
                    }
                    KeyCode::Enter => {
                        let sel_cnt = items.iter().filter(|i| i.selected).count();
                        if sel_cnt == 0 {
                            self.status_msg = tr(
                                "No cleanup items selected. Press [Space] to select.",
                                "선택된 정리 항목이 없습니다. [Space]로 항목을 선택하세요.",
                            )
                            .to_string();
                            self.modal = Some(Modal::CleanupWizard {
                                loading,
                                spinner_tick,
                                items,
                                cursor,
                                preview: None,
                            });
                        } else {
                            let est: u64 = items
                                .iter()
                                .filter(|i| i.selected)
                                .map(|i| i.size_bytes)
                                .sum();
                            let need_sudo = items.iter().any(|i| i.selected && i.needs_sudo);
                            let sudo_note = if need_sudo {
                                tr(" (sudo required)", " (sudo 권한 필요)")
                            } else {
                                ""
                            };
                            self.modal = Some(Modal::Confirm {
                                message: if is_ko() {
                                    format!(
                                        "선택한 {}건(약 {})을 정리하시겠습니까?{}",
                                        sel_cnt,
                                        crate::sys::format_bytes(est),
                                        sudo_note
                                    )
                                } else {
                                    format!(
                                        "Clean {} selected item(s) (~{})?{}",
                                        sel_cnt,
                                        crate::sys::format_bytes(est),
                                        sudo_note
                                    )
                                },
                                kind: DialogKind::CleanupExecute(items),
                            });
                        }
                    }
                    _ => {
                        self.modal = Some(Modal::CleanupWizard {
                            loading,
                            spinner_tick,
                            items,
                            cursor,
                            preview: None,
                        });
                    }
                }
            }
            Modal::AppUninstaller {
                loading,
                spinner_tick,
                apps,
                mut cursor,
                mut preview,
            } => {
                if loading {
                    match key.code {
                        KeyCode::Esc | KeyCode::Char('q') => {
                            self.apps_rx = None;
                            self.status_msg =
                                tr("App scan cancelled.", "앱 목록 스캔을 취소했습니다.")
                                    .to_string();
                        }
                        _ => {
                            self.modal = Some(Modal::AppUninstaller {
                                loading,
                                spinner_tick,
                                apps,
                                cursor,
                                preview,
                            });
                        }
                    }
                    return;
                }

                if let Some((pv_title, pv_lines, mut pv_scroll)) = preview.take() {
                    match key.code {
                        KeyCode::Esc
                        | KeyCode::Enter
                        | KeyCode::Char('q')
                        | KeyCode::Char('d')
                        | KeyCode::Char('i') => {}
                        KeyCode::Up | KeyCode::Char('k') => {
                            pv_scroll = pv_scroll.saturating_sub(1);
                            preview = Some((pv_title, pv_lines, pv_scroll));
                        }
                        KeyCode::Down | KeyCode::Char('j') => {
                            if pv_scroll + 1 < pv_lines.len() {
                                pv_scroll += 1;
                            }
                            preview = Some((pv_title, pv_lines, pv_scroll));
                        }
                        KeyCode::PageUp => {
                            pv_scroll = pv_scroll.saturating_sub(15);
                            preview = Some((pv_title, pv_lines, pv_scroll));
                        }
                        KeyCode::PageDown => {
                            pv_scroll = (pv_scroll + 15).min(pv_lines.len().saturating_sub(1));
                            preview = Some((pv_title, pv_lines, pv_scroll));
                        }
                        _ => {
                            preview = Some((pv_title, pv_lines, pv_scroll));
                        }
                    }
                    self.modal = Some(Modal::AppUninstaller {
                        loading,
                        spinner_tick,
                        apps,
                        cursor,
                        preview,
                    });
                    return;
                }

                match key.code {
                    KeyCode::Esc | KeyCode::Char('q') => {
                        self.status_msg = tr(
                            "Closed Smart App Uninstaller.",
                            "앱 완전 삭제기를 닫았습니다.",
                        )
                        .to_string();
                    }
                    KeyCode::Up | KeyCode::Char('k') => {
                        cursor = cursor.saturating_sub(1);
                        self.modal = Some(Modal::AppUninstaller {
                            loading,
                            spinner_tick,
                            apps,
                            cursor,
                            preview: None,
                        });
                    }
                    KeyCode::Down | KeyCode::Char('j') => {
                        if cursor + 1 < apps.len() {
                            cursor += 1;
                        }
                        self.modal = Some(Modal::AppUninstaller {
                            loading,
                            spinner_tick,
                            apps,
                            cursor,
                            preview: None,
                        });
                    }
                    KeyCode::Char('d') | KeyCode::Char('i') => {
                        let pv = apps
                            .get(cursor)
                            .map(|a| (a.name.clone(), a.preview_lines(), 0));
                        self.modal = Some(Modal::AppUninstaller {
                            loading,
                            spinner_tick,
                            apps,
                            cursor,
                            preview: pv,
                        });
                    }
                    KeyCode::Enter => {
                        if let Some(app_info) = apps.get(cursor).cloned() {
                            self.modal = Some(Modal::Confirm {
                                message: if is_ko() {
                                    format!(
                                        "⚠ '{}' 앱 본체 및 연관 파일 {}개(총 {})를 완전 삭제하시겠습니까?",
                                        app_info.name,
                                        app_info.related_paths.len(),
                                        crate::sys::format_bytes(app_info.total_bytes)
                                    )
                                } else {
                                    format!(
                                        "⚠ Completely uninstall '{}' and {} related file(s) (Total {})?",
                                        app_info.name,
                                        app_info.related_paths.len(),
                                        crate::sys::format_bytes(app_info.total_bytes)
                                    )
                                },
                                kind: DialogKind::AppUninstallExecute(app_info),
                            });
                        }
                    }
                    _ => {
                        self.modal = Some(Modal::AppUninstaller {
                            loading,
                            spinner_tick,
                            apps,
                            cursor,
                            preview: None,
                        });
                    }
                }
            }
            Modal::DuplicateFinder {
                loading,
                spinner_tick,
                mut groups,
                mut cursor,
                mut preview,
            } => {
                if loading {
                    match key.code {
                        KeyCode::Esc | KeyCode::Char('q') => {
                            self.dup_rx = None;
                            self.status_msg = tr(
                                "Duplicate scan cancelled.",
                                "중복 파일 스캔을 취소했습니다.",
                            )
                            .to_string();
                        }
                        _ => {
                            self.modal = Some(Modal::DuplicateFinder {
                                loading,
                                spinner_tick,
                                groups,
                                cursor,
                                preview,
                            });
                        }
                    }
                    return;
                }

                if let Some((pv_title, pv_lines, mut pv_scroll)) = preview.take() {
                    match key.code {
                        KeyCode::Esc
                        | KeyCode::Enter
                        | KeyCode::Char('q')
                        | KeyCode::Char('d')
                        | KeyCode::Char('i') => {}
                        KeyCode::Up | KeyCode::Char('k') => {
                            pv_scroll = pv_scroll.saturating_sub(1);
                            preview = Some((pv_title, pv_lines, pv_scroll));
                        }
                        KeyCode::Down | KeyCode::Char('j') => {
                            if pv_scroll + 1 < pv_lines.len() {
                                pv_scroll += 1;
                            }
                            preview = Some((pv_title, pv_lines, pv_scroll));
                        }
                        _ => {
                            preview = Some((pv_title, pv_lines, pv_scroll));
                        }
                    }
                    self.modal = Some(Modal::DuplicateFinder {
                        loading,
                        spinner_tick,
                        groups,
                        cursor,
                        preview,
                    });
                    return;
                }

                match key.code {
                    KeyCode::Esc | KeyCode::Char('q') => {
                        self.status_msg =
                            tr("Closed Duplicate Finder.", "중복 파일 탐지기를 닫았습니다.")
                                .to_string();
                    }
                    KeyCode::Up | KeyCode::Char('k') => {
                        cursor = cursor.saturating_sub(1);
                        self.modal = Some(Modal::DuplicateFinder {
                            loading,
                            spinner_tick,
                            groups,
                            cursor,
                            preview: None,
                        });
                    }
                    KeyCode::Down | KeyCode::Char('j') => {
                        if cursor + 1 < groups.len() {
                            cursor += 1;
                        }
                        self.modal = Some(Modal::DuplicateFinder {
                            loading,
                            spinner_tick,
                            groups,
                            cursor,
                            preview: None,
                        });
                    }
                    KeyCode::Char(' ') => {
                        if let Some(g) = groups.get_mut(cursor) {
                            g.selected = !g.selected;
                        }
                        self.modal = Some(Modal::DuplicateFinder {
                            loading,
                            spinner_tick,
                            groups,
                            cursor,
                            preview: None,
                        });
                    }
                    KeyCode::Char('d') | KeyCode::Char('i') => {
                        let pv = groups.get(cursor).map(|g| {
                            (
                                format!(
                                    "{} ({})",
                                    tr("Duplicate Files", "중복 파일"),
                                    crate::sys::format_bytes(g.file_size)
                                ),
                                g.preview_lines(),
                                0,
                            )
                        });
                        self.modal = Some(Modal::DuplicateFinder {
                            loading,
                            spinner_tick,
                            groups,
                            cursor,
                            preview: pv,
                        });
                    }
                    KeyCode::Enter => {
                        let sel_cnt = groups.iter().filter(|g| g.selected).count();
                        if sel_cnt == 0 {
                            self.status_msg = tr(
                                "No duplicate groups selected. Press [Space] to select.",
                                "선택된 중복 그룹이 없습니다. [Space]로 선택하세요.",
                            )
                            .to_string();
                            self.modal = Some(Modal::DuplicateFinder {
                                loading,
                                spinner_tick,
                                groups,
                                cursor,
                                preview: None,
                            });
                        } else {
                            let est: u64 = groups
                                .iter()
                                .filter(|g| g.selected)
                                .map(|g| g.wasted_bytes())
                                .sum();
                            self.modal = Some(Modal::Confirm {
                                message: if is_ko() {
                                    format!(
                                        "선택한 {}개 그룹의 중복 사본(약 {})을 삭제하시겠습니까? (각 그룹 원본 1개 보존)",
                                        sel_cnt,
                                        crate::sys::format_bytes(est)
                                    )
                                } else {
                                    format!(
                                        "Delete duplicate copies in {} group(s) (~{})? (1 original kept per group)",
                                        sel_cnt,
                                        crate::sys::format_bytes(est)
                                    )
                                },
                                kind: DialogKind::DuplicateDeleteExecute(groups),
                            });
                        }
                    }
                    _ => {
                        self.modal = Some(Modal::DuplicateFinder {
                            loading,
                            spinner_tick,
                            groups,
                            cursor,
                            preview: None,
                        });
                    }
                }
            }
        }
    }

    fn complete_input_dialog(&mut self, kind: DialogKind, val: String) -> PendingAction {
        let trimmed = val.trim().to_string();
        match kind {
            DialogKind::SvcFilter => {
                self.services.filter = trimmed.clone();
                self.services.cursor = 0;
                self.services.loaded = false;
                PendingAction::Status(format!(
                    "{}: '{}'",
                    tr("Filter applied", "필터 적용"),
                    if trimmed.is_empty() {
                        tr("All", "전체")
                    } else {
                        &trimmed
                    }
                ))
            }
            DialogKind::LogFilter => {
                self.logs.grep = trimmed.clone();
                self.logs.scroll = 0;
                self.logs.loaded = false;
                PendingAction::Status(format!(
                    "{}: '{}'",
                    tr("Log filter", "로그 검색 필터"),
                    if trimmed.is_empty() {
                        tr("None", "없음")
                    } else {
                        &trimmed
                    }
                ))
            }
            DialogKind::LogUnit => {
                if !trimmed.is_empty() {
                    self.logs.unit_name = trimmed.clone();
                    self.logs.source_idx = 3;
                    self.logs.scroll = 0;
                    self.logs.loaded = false;
                    PendingAction::Status(if is_ko() {
                        format!("'{}' 로그를 조회합니다.", trimmed)
                    } else {
                        format!("Viewing logs for '{}'.", trimmed)
                    })
                } else {
                    PendingAction::None
                }
            }
            DialogKind::NetFilter => {
                self.network.filter = trimmed.clone();
                self.network.cursor = 0;
                self.network.loaded = false;
                PendingAction::Status(format!(
                    "{}: '{}'",
                    tr("Port filter applied", "포트 필터 적용"),
                    if trimmed.is_empty() {
                        tr("All", "전체")
                    } else {
                        &trimmed
                    }
                ))
            }
            DialogKind::NetFwAllow => {
                if trimmed.is_empty() {
                    return PendingAction::None;
                }
                let q = shell_quote(&trimmed);
                PendingAction::NeedSudoThen(Box::new(PendingAction::RunExternal {
                    script: format!("ufw allow {}", q),
                    privileged: true,
                    reload_active_tab: true,
                    status_after: Some(if is_ko() {
                        format!("UFW 허용 규칙('{}') 적용 완료.", trimmed)
                    } else {
                        format!("Applied UFW allow rule ('{}').", trimmed)
                    }),
                }))
            }
            DialogKind::NetFwDeny => {
                if trimmed.is_empty() {
                    return PendingAction::None;
                }
                let q = shell_quote(&trimmed);
                PendingAction::NeedSudoThen(Box::new(PendingAction::RunExternal {
                    script: format!("ufw deny {}", q),
                    privileged: true,
                    reload_active_tab: true,
                    status_after: Some(if is_ko() {
                        format!("UFW 차단 규칙('{}') 적용 완료.", trimmed)
                    } else {
                        format!("Applied UFW deny rule ('{}').", trimmed)
                    }),
                }))
            }
            DialogKind::PkgFilter => {
                self.packages.filter = trimmed.clone();
                self.packages.cursor = 0;
                self.packages.loaded = false;
                PendingAction::Status(format!(
                    "{}: '{}'",
                    tr("Package filter", "패키지 검색 필터"),
                    if trimmed.is_empty() {
                        tr("All", "전체")
                    } else {
                        &trimmed
                    }
                ))
            }
            DialogKind::PkgInstall => {
                if trimmed.is_empty() {
                    return PendingAction::None;
                }
                let is_brew = matches!(
                    self.packages.manager,
                    crate::tabs::packages::PkgManager::Brew
                );
                let script = if is_brew {
                    format!("brew install {}", trimmed)
                } else {
                    format!("apt install -y {}", trimmed)
                };
                let done_msg = if is_ko() {
                    format!("'{}' 설치 완료.", trimmed)
                } else {
                    format!("Installed '{}'.", trimmed)
                };
                if is_brew {
                    PendingAction::RunExternal {
                        script,
                        privileged: false,
                        reload_active_tab: true,
                        status_after: Some(done_msg),
                    }
                } else {
                    PendingAction::NeedSudoThen(Box::new(PendingAction::RunExternal {
                        script,
                        privileged: true,
                        reload_active_tab: true,
                        status_after: Some(done_msg),
                    }))
                }
            }
            DialogKind::PkgRemove => {
                if trimmed.is_empty() {
                    return PendingAction::None;
                }
                let is_brew = matches!(
                    self.packages.manager,
                    crate::tabs::packages::PkgManager::Brew
                );
                let q = shell_quote(&trimmed);
                let done_msg = if is_ko() {
                    format!("'{}' 삭제 완료.", trimmed)
                } else {
                    format!("Removed '{}'.", trimmed)
                };
                if is_brew {
                    PendingAction::RunExternal {
                        script: format!("brew uninstall {}", q),
                        privileged: false,
                        reload_active_tab: true,
                        status_after: Some(done_msg),
                    }
                } else {
                    PendingAction::NeedSudoThen(Box::new(PendingAction::RunExternal {
                        script: format!("apt remove -y {}", q),
                        privileged: true,
                        reload_active_tab: true,
                        status_after: Some(done_msg),
                    }))
                }
            }
            DialogKind::StoragePath => {
                if std::path::Path::new(&trimmed).is_dir() {
                    self.storage.path = trimmed.clone();
                    self.storage.cursor = 0;
                    self.storage.invalidate();
                    PendingAction::Status(format!(
                        "{}: {}",
                        tr("Scan path changed", "탐색 경로 변경"),
                        trimmed
                    ))
                } else {
                    PendingAction::Status(format!(
                        "{}: {}",
                        tr(
                            "Not a valid directory path",
                            "유효한 디렉터리 경로가 아닙니다"
                        ),
                        trimmed
                    ))
                }
            }
            DialogKind::SchedCronSchedule => {
                if trimmed.is_empty() {
                    return PendingAction::None;
                }
                PendingAction::NeedInput {
                    title: tr(
                        "Enter full command or script path to execute",
                        "실행할 명령어 또는 스크립트 전체 경로 입력",
                    )
                    .to_string(),
                    initial: String::new(),
                    kind: DialogKind::SchedCronCommand(trimmed),
                }
            }
            DialogKind::SchedCronCommand(sched) => {
                if trimmed.is_empty() {
                    return PendingAction::None;
                }
                PendingAction::NeedConfirm {
                    message: if is_ko() {
                        format!("크론 작업 '{} {}'을(를) 등록하시겠습니까?", sched, trimmed)
                    } else {
                        format!("Register cron job '{} {}'?", sched, trimmed)
                    },
                    kind: DialogKind::SchedCronAddConfirm(sched, trimmed),
                }
            }
            DialogKind::HwMountPartInput => {
                if trimmed.is_empty() {
                    return PendingAction::None;
                }
                let cur_mp = run_shell(&format!(
                    "lsblk -no MOUNTPOINT {} 2>/dev/null | head -n 1",
                    shell_quote(&trimmed)
                ))
                .map(|s| s.trim().to_string())
                .unwrap_or_default();
                if !cur_mp.is_empty() {
                    PendingAction::NeedConfirm {
                        message: if is_ko() {
                            format!("'{}' (마운트: {})를 언마운트하시겠습니까?", trimmed, cur_mp)
                        } else {
                            format!("Unmount '{}' (mounted at {})?", trimmed, cur_mp)
                        },
                        kind: DialogKind::HwUnmountConfirm(trimmed),
                    }
                } else {
                    PendingAction::NeedInput {
                        title: tr(
                            "Enter target mount directory (e.g. /mnt/usb)",
                            "마운트할 대상 디렉터리 입력 (예: /mnt/usb)",
                        )
                        .to_string(),
                        initial: "/mnt/usb".to_string(),
                        kind: DialogKind::HwMountDirInput(trimmed),
                    }
                }
            }
            DialogKind::HwMountDirInput(part) => {
                if trimmed.is_empty() {
                    return PendingAction::None;
                }
                PendingAction::NeedConfirm {
                    message: if is_ko() {
                        format!("'{}'을(를) '{}'에 마운트하시겠습니까?", part, trimmed)
                    } else {
                        format!("Mount '{}' at '{}'?", part, trimmed)
                    },
                    kind: DialogKind::HwMountConfirm(part, trimmed),
                }
            }
            _ => PendingAction::None,
        }
    }

    fn complete_confirm_dialog(&mut self, kind: DialogKind) -> PendingAction {
        match kind {
            DialogKind::SvcStart(t) => {
                let q = shell_quote(&t);
                let msg = if is_ko() {
                    format!("'{}' 시작 완료.", t)
                } else {
                    format!("Started '{}'.", t)
                };
                if is_macos() {
                    PendingAction::RunExternal {
                        script: format!("launchctl start {}", q),
                        privileged: false,
                        reload_active_tab: true,
                        status_after: Some(msg),
                    }
                } else {
                    PendingAction::NeedSudoThen(Box::new(PendingAction::RunExternal {
                        script: format!("systemctl start {}", q),
                        privileged: true,
                        reload_active_tab: true,
                        status_after: Some(msg),
                    }))
                }
            }
            DialogKind::SvcStop(t) => {
                let q = shell_quote(&t);
                let msg = if is_ko() {
                    format!("'{}' 중지 완료.", t)
                } else {
                    format!("Stopped '{}'.", t)
                };
                if is_macos() {
                    PendingAction::RunExternal {
                        script: format!("launchctl stop {}", q),
                        privileged: false,
                        reload_active_tab: true,
                        status_after: Some(msg),
                    }
                } else {
                    PendingAction::NeedSudoThen(Box::new(PendingAction::RunExternal {
                        script: format!("systemctl stop {}", q),
                        privileged: true,
                        reload_active_tab: true,
                        status_after: Some(msg),
                    }))
                }
            }
            DialogKind::SvcRestart(t) => {
                let q = shell_quote(&t);
                let msg = if is_ko() {
                    format!("'{}' 재시작 완료.", t)
                } else {
                    format!("Restarted '{}'.", t)
                };
                if is_macos() {
                    PendingAction::RunExternal {
                        script: format!("launchctl stop {}; launchctl start {}", q, q),
                        privileged: false,
                        reload_active_tab: true,
                        status_after: Some(msg),
                    }
                } else {
                    PendingAction::NeedSudoThen(Box::new(PendingAction::RunExternal {
                        script: format!("systemctl restart {}", q),
                        privileged: true,
                        reload_active_tab: true,
                        status_after: Some(msg),
                    }))
                }
            }
            DialogKind::SvcToggleEnable(t, is_en) => {
                let sub = if is_en { "disable" } else { "enable" };
                PendingAction::NeedSudoThen(Box::new(PendingAction::RunExternal {
                    script: format!("systemctl {} {}", sub, shell_quote(&t)),
                    privileged: true,
                    reload_active_tab: true,
                    status_after: Some(if is_ko() {
                        format!("'{}' {} 완료.", t, sub)
                    } else {
                        format!("{}d '{}'.", sub, t)
                    }),
                }))
            }
            DialogKind::ProcTerm(pid) => {
                let res = send_signal(&pid, "TERM");
                self.services.loaded = false;
                PendingAction::Status(match res {
                    Ok(()) if is_ko() => format!("PID {}에 SIGTERM을 전송했습니다.", pid),
                    Ok(()) => format!("Sent SIGTERM to PID {}.", pid),
                    Err(e) => format!(
                        "{} (PID {}): {}",
                        tr("Signal failed", "시그널 전송 실패"),
                        pid,
                        e
                    ),
                })
            }
            DialogKind::ProcKill(pid) => {
                let res = send_signal(&pid, "KILL");
                self.services.loaded = false;
                PendingAction::Status(match res {
                    Ok(()) if is_ko() => format!("PID {}에 SIGKILL을 전송했습니다.", pid),
                    Ok(()) => format!("Sent SIGKILL to PID {}.", pid),
                    Err(e) => format!(
                        "{} (PID {}): {}",
                        tr("Signal failed", "시그널 전송 실패"),
                        pid,
                        e
                    ),
                })
            }
            DialogKind::NetFwToggle(active) => {
                if is_macos() {
                    let st = if active { "off" } else { "on" };
                    PendingAction::NeedSudoThen(Box::new(PendingAction::RunExternal {
                        script: format!(
                            "/usr/libexec/ApplicationFirewall/socketfilterfw --setglobalstate {}",
                            st
                        ),
                        privileged: true,
                        reload_active_tab: true,
                        status_after: Some(if is_ko() {
                            format!("macOS 방화벽 상태 변경({}) 완료.", st)
                        } else {
                            format!("Changed macOS firewall state ({}).", st)
                        }),
                    }))
                } else {
                    let script = if active {
                        "ufw disable"
                    } else {
                        "ufw --force enable"
                    };
                    PendingAction::NeedSudoThen(Box::new(PendingAction::RunExternal {
                        script: script.to_string(),
                        privileged: true,
                        reload_active_tab: true,
                        status_after: Some(
                            tr(
                                "UFW firewall state updated.",
                                "UFW 방화벽 상태를 변경했습니다.",
                            )
                            .to_string(),
                        ),
                    }))
                }
            }
            DialogKind::DockerStartDaemon => {
                if is_macos() {
                    let _ =
                        run_shell("open -a Docker 2>/dev/null || colima start 2>/dev/null || true");
                    PendingAction::Status(
                        tr(
                            "Requested Docker launch. Press [R] shortly to refresh.",
                            "Docker 실행을 요청했습니다. 잠시 후 [R] 키로 새로고침하세요.",
                        )
                        .to_string(),
                    )
                } else {
                    PendingAction::NeedSudoThen(Box::new(PendingAction::RunExternal {
                        script: "systemctl start docker".to_string(),
                        privileged: true,
                        reload_active_tab: true,
                        status_after: Some(
                            tr("Docker daemon started.", "Docker 데몬 시작 완료.").to_string(),
                        ),
                    }))
                }
            }
            DialogKind::DockerStart(t) => PendingAction::RunExternal {
                script: format!("docker start {}", shell_quote(&t)),
                privileged: false,
                reload_active_tab: true,
                status_after: Some(if is_ko() {
                    format!("컨테이너 '{}' 시작 완료.", t)
                } else {
                    format!("Started container '{}'.", t)
                }),
            },
            DialogKind::DockerStop(t) => PendingAction::RunExternal {
                script: format!("docker stop {}", shell_quote(&t)),
                privileged: false,
                reload_active_tab: true,
                status_after: Some(if is_ko() {
                    format!("컨테이너 '{}' 중지 완료.", t)
                } else {
                    format!("Stopped container '{}'.", t)
                }),
            },
            DialogKind::DockerRestart(t) => PendingAction::RunExternal {
                script: format!("docker restart {}", shell_quote(&t)),
                privileged: false,
                reload_active_tab: true,
                status_after: Some(if is_ko() {
                    format!("컨테이너 '{}' 재시작 완료.", t)
                } else {
                    format!("Restarted container '{}'.", t)
                }),
            },
            DialogKind::DockerPrune => PendingAction::RunExternal {
                script: "docker system prune -f".to_string(),
                privileged: false,
                reload_active_tab: true,
                status_after: Some(
                    tr(
                        "Pruned unused Docker resources.",
                        "Docker 미사용 리소스 정리를 완료했습니다.",
                    )
                    .to_string(),
                ),
            },
            DialogKind::PkgUpgradeAll => {
                let done_msg =
                    tr("All packages upgraded.", "전체 패키지 업그레이드 완료.").to_string();
                if matches!(
                    self.packages.manager,
                    crate::tabs::packages::PkgManager::Brew
                ) {
                    PendingAction::RunExternal {
                        script: "brew upgrade".to_string(),
                        privileged: false,
                        reload_active_tab: true,
                        status_after: Some(done_msg),
                    }
                } else {
                    PendingAction::NeedSudoThen(Box::new(PendingAction::RunExternal {
                        script: "apt upgrade -y".to_string(),
                        privileged: true,
                        reload_active_tab: true,
                        status_after: Some(done_msg),
                    }))
                }
            }
            DialogKind::PkgUpgradeOne(t) => {
                let is_cask = self
                    .packages
                    .items
                    .iter()
                    .find(|p| p.name == t)
                    .map(|p| p.arch == "cask")
                    .unwrap_or(false);
                let q = shell_quote(&t);
                let done_msg = if is_ko() {
                    format!("'{}' 업데이트 완료.", t)
                } else {
                    format!("Updated '{}'.", t)
                };
                if matches!(
                    self.packages.manager,
                    crate::tabs::packages::PkgManager::Brew
                ) {
                    let cmd = if is_cask {
                        format!("brew upgrade --cask {}", q)
                    } else {
                        format!("brew upgrade {}", q)
                    };
                    PendingAction::RunExternal {
                        script: cmd,
                        privileged: false,
                        reload_active_tab: true,
                        status_after: Some(done_msg),
                    }
                } else {
                    PendingAction::NeedSudoThen(Box::new(PendingAction::RunExternal {
                        script: format!("apt install --only-upgrade -y {}", q),
                        privileged: true,
                        reload_active_tab: true,
                        status_after: Some(done_msg),
                    }))
                }
            }
            DialogKind::PkgClean => {
                if matches!(
                    self.packages.manager,
                    crate::tabs::packages::PkgManager::Brew
                ) {
                    PendingAction::RunExternal {
                        script: "brew cleanup".to_string(),
                        privileged: false,
                        reload_active_tab: true,
                        status_after: Some(
                            tr("Homebrew cache cleaned.", "Homebrew 캐시 정리 완료.").to_string(),
                        ),
                    }
                } else {
                    PendingAction::NeedSudoThen(Box::new(PendingAction::RunExternal {
                        script: "apt autoremove -y && apt autoclean".to_string(),
                        privileged: true,
                        reload_active_tab: true,
                        status_after: Some(
                            tr("Packages & cache cleaned.", "패키지 및 캐시 정리 완료.")
                                .to_string(),
                        ),
                    }))
                }
            }
            DialogKind::StorageVacuumJournal => {
                if is_macos() {
                    let _ = run_shell(
                        "find \"$HOME/Library/Logs\" -type f -mtime +7 -delete 2>/dev/null || true",
                    );
                    self.storage.invalidate();
                    PendingAction::Status(
                        tr(
                            "Cleaned user logs older than 7 days.",
                            "7일 이상 된 사용자 로그 정리를 완료했습니다.",
                        )
                        .to_string(),
                    )
                } else {
                    PendingAction::NeedSudoThen(Box::new(PendingAction::RunExternal {
                        script: "journalctl --vacuum-time=7d".to_string(),
                        privileged: true,
                        reload_active_tab: true,
                        status_after: Some(
                            tr(
                                "System journal logs vacuumed.",
                                "시스템 저널 로그 정리 완료.",
                            )
                            .to_string(),
                        ),
                    }))
                }
            }
            DialogKind::StorageCleanCache => {
                if is_macos() {
                    let _ =
                        run_shell("find /tmp -mindepth 1 -mtime +7 -delete 2>/dev/null || true");
                    self.storage.invalidate();
                    PendingAction::Status(
                        tr(
                            "Cleaned old /tmp temporary files.",
                            "/tmp 임시 파일 정리 완료.",
                        )
                        .to_string(),
                    )
                } else {
                    PendingAction::NeedSudoThen(Box::new(PendingAction::RunExternal {
                        script: "apt-get clean 2>/dev/null || true; find /tmp -mindepth 1 -mtime +7 -delete 2>/dev/null || true".to_string(),
                        privileged: true,
                        reload_active_tab: true,
                        status_after: Some(
                            tr(
                                "APT cache & temporary files cleaned.",
                                "APT 캐시 및 임시 파일 정리 완료.",
                            )
                            .to_string(),
                        ),
                    }))
                }
            }
            DialogKind::StorageDelete(path) => {
                PendingAction::NeedSudoThen(Box::new(PendingAction::RunExternal {
                    script: format!("rm -rf {}", shell_quote(&path)),
                    privileged: true,
                    reload_active_tab: true,
                    status_after: Some(if is_ko() {
                        format!("'{}' 항목을 삭제했습니다.", path)
                    } else {
                        format!("Deleted '{}'.", path)
                    }),
                }))
            }
            DialogKind::CleanupExecute(items) => {
                let need_sudo = items.iter().any(|i| i.selected && i.needs_sudo);
                if need_sudo && !self.sudo.has_access() {
                    return PendingAction::NeedSudoThen(Box::new(PendingAction::NeedConfirm {
                        message: tr(
                            "sudo verified. Run selected cleanup tasks now?",
                            "sudo 인증 완료. 선택한 용량 확보 정리를 지금 실행할까요?",
                        )
                        .to_string(),
                        kind: DialogKind::CleanupExecute(items),
                    }));
                }
                let report = execute_cleanup(&items, &mut self.sudo);
                self.storage.invalidate();
                self.status_msg = if is_ko() {
                    format!(
                        "용량 정리 완료: 성공 {}건 / 실패 {}건",
                        report.executed, report.failed
                    )
                } else {
                    format!(
                        "Cleanup complete: {} succeeded / {} failed",
                        report.executed, report.failed
                    )
                };
                PendingAction::ShowDetail {
                    title: tr("Disk Cleanup Result", "용량 확보 정리 결과").to_string(),
                    content: format_report_text(&report),
                }
            }
            DialogKind::AppUninstallExecute(app_info) => {
                let report = uninstall_app_completely(&app_info, &mut self.sudo);
                self.storage.invalidate();
                self.status_msg = if is_ko() {
                    format!("'{}' 앱 완전 삭제가 완료되었습니다.", app_info.name)
                } else {
                    format!("Uninstalled '{}' completely.", app_info.name)
                };
                PendingAction::ShowDetail {
                    title: format!(
                        "{}: {}",
                        tr("App Uninstall Result", "앱 완전 삭제 결과"),
                        app_info.name
                    ),
                    content: report,
                }
            }
            DialogKind::DuplicateDeleteExecute(groups) => {
                let report = delete_selected_duplicates(&groups);
                self.storage.invalidate();
                self.status_msg = tr(
                    "Selected duplicate files cleaned.",
                    "선택된 중복 파일 정리가 완료되었습니다.",
                )
                .to_string();
                PendingAction::ShowDetail {
                    title: tr("Duplicate Cleanup Result", "중복 파일 정리 결과").to_string(),
                    content: report,
                }
            }
            DialogKind::SchedCronAddConfirm(sched, cmd) => {
                let entry = format!("{} {}", sched, cmd);
                let res = read_user_crontab()
                    .and_then(|cur| write_user_crontab(&append_cron_line(&cur, &entry)));
                self.scheduler.loaded = false;
                match res {
                    Ok(()) => PendingAction::Status(format!(
                        "{}: {}",
                        tr("Registered cron job", "새 크론 작업 등록"),
                        entry
                    )),
                    Err(e) => PendingAction::Status(format!(
                        "{}: {}",
                        tr("Failed to register cron job", "크론 작업 등록 실패"),
                        e
                    )),
                }
            }
            DialogKind::SchedCronDelete(line) => {
                let res = read_user_crontab().and_then(|cur| match remove_cron_line(&cur, &line) {
                    Some(next) => write_user_crontab(&next),
                    None => Err(tr(
                        "selected entry no longer exists in crontab",
                        "선택한 항목이 crontab에 더 이상 없습니다",
                    )
                    .to_string()),
                });
                self.scheduler.loaded = false;
                match res {
                    Ok(()) => PendingAction::Status(
                        tr(
                            "Deleted selected user cron job.",
                            "선택한 사용자 크론 작업을 삭제했습니다.",
                        )
                        .to_string(),
                    ),
                    Err(e) => PendingAction::Status(format!(
                        "{}: {}",
                        tr("Failed to delete cron job", "크론 작업 삭제 실패"),
                        e
                    )),
                }
            }
            DialogKind::SchedCronTest(cmd) => PendingAction::RunExternal {
                script: cmd,
                privileged: false,
                reload_active_tab: false,
                status_after: Some(
                    tr("Cron test command finished.", "크론 명령 테스트 실행 완료.").to_string(),
                ),
            },
            DialogKind::SchedTimerStop(u) => {
                PendingAction::NeedSudoThen(Box::new(PendingAction::RunExternal {
                    script: format!("systemctl stop {}", shell_quote(&u)),
                    privileged: true,
                    reload_active_tab: true,
                    status_after: Some(if is_ko() {
                        format!("'{}' 중지 완료.", u)
                    } else {
                        format!("Stopped '{}'.", u)
                    }),
                }))
            }
            DialogKind::SchedTimerStart(u) => {
                PendingAction::NeedSudoThen(Box::new(PendingAction::RunExternal {
                    script: format!("systemctl start {}", shell_quote(&u)),
                    privileged: true,
                    reload_active_tab: true,
                    status_after: Some(if is_ko() {
                        format!("'{}' 시작 완료.", u)
                    } else {
                        format!("Started '{}'.", u)
                    }),
                }))
            }
            DialogKind::SchedTimerToggleEnable(u, is_en) => {
                let sub = if is_en { "disable" } else { "enable" };
                PendingAction::NeedSudoThen(Box::new(PendingAction::RunExternal {
                    script: format!("systemctl {} {}", sub, shell_quote(&u)),
                    privileged: true,
                    reload_active_tab: true,
                    status_after: Some(if is_ko() {
                        format!("'{}' {} 완료.", u, sub)
                    } else {
                        format!("{}d '{}'.", sub, u)
                    }),
                }))
            }
            DialogKind::SchedTimerTrigger(svc) => {
                PendingAction::NeedSudoThen(Box::new(PendingAction::RunExternal {
                    script: format!("systemctl start {}", shell_quote(&svc)),
                    privileged: true,
                    reload_active_tab: true,
                    status_after: Some(if is_ko() {
                        format!("'{}' 수동 트리거 실행 완료.", svc)
                    } else {
                        format!("Triggered '{}'.", svc)
                    }),
                }))
            }
            DialogKind::HwSmartInstall => {
                PendingAction::NeedSudoThen(Box::new(PendingAction::RunExternal {
                    script: "apt install -y smartmontools".to_string(),
                    privileged: true,
                    reload_active_tab: true,
                    status_after: Some(
                        tr("smartmontools installed.", "smartmontools 설치 완료.").to_string(),
                    ),
                }))
            }
            DialogKind::HwUnmountConfirm(part) => {
                PendingAction::NeedSudoThen(Box::new(PendingAction::RunExternal {
                    script: format!("umount {}", shell_quote(&part)),
                    privileged: true,
                    reload_active_tab: true,
                    status_after: Some(if is_ko() {
                        format!("'{}' 언마운트 완료.", part)
                    } else {
                        format!("Unmounted '{}'.", part)
                    }),
                }))
            }
            DialogKind::HwMountConfirm(part, mp) => {
                PendingAction::NeedSudoThen(Box::new(PendingAction::RunExternal {
                    script: format!(
                        "mkdir -p {} && mount {} {} && df -h {}",
                        shell_quote(&mp),
                        shell_quote(&part),
                        shell_quote(&mp),
                        shell_quote(&mp)
                    ),
                    privileged: true,
                    reload_active_tab: true,
                    status_after: Some(if is_ko() {
                        format!("'{}' -> '{}' 마운트 완료.", part, mp)
                    } else {
                        format!("Mounted '{}' -> '{}'.", part, mp)
                    }),
                }))
            }
            _ => PendingAction::None,
        }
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
