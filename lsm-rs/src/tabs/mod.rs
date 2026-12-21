// 10개 탭 정의 및 탭/앱 간 공통 액션 인터페이스 모듈
pub mod docker;
pub mod hardware;
pub mod logs;
pub mod network;
pub mod overview;
pub mod packages;
pub mod scheduler;
pub mod security;
pub mod services;
pub mod storage;

/// 상단 탭 바에 표시되는 10개 관리 탭
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Overview,
    Services,
    Logs,
    Network,
    Docker,
    Packages,
    Security,
    Storage,
    Scheduler,
    Hardware,
}

impl Tab {
    /// 상단 탭 바 표시 순서 (1~9, 0)
    pub const ALL: [Tab; 10] = [
        Tab::Overview,
        Tab::Services,
        Tab::Logs,
        Tab::Network,
        Tab::Docker,
        Tab::Packages,
        Tab::Security,
        Tab::Storage,
        Tab::Scheduler,
        Tab::Hardware,
    ];

    /// 단축 숫자 키 반환
    #[allow(dead_code)]
    pub const fn digit(self) -> u8 {
        match self {
            Tab::Overview => 1,
            Tab::Services => 2,
            Tab::Logs => 3,
            Tab::Network => 4,
            Tab::Docker => 5,
            Tab::Packages => 6,
            Tab::Security => 7,
            Tab::Storage => 8,
            Tab::Scheduler => 9,
            Tab::Hardware => 0,
        }
    }

    /// 숫자 키(0~9)로부터 탭 변환
    pub const fn from_digit(d: u8) -> Option<Tab> {
        match d {
            1 => Some(Tab::Overview),
            2 => Some(Tab::Services),
            3 => Some(Tab::Logs),
            4 => Some(Tab::Network),
            5 => Some(Tab::Docker),
            6 => Some(Tab::Packages),
            7 => Some(Tab::Security),
            8 => Some(Tab::Storage),
            9 => Some(Tab::Scheduler),
            0 => Some(Tab::Hardware),
            _ => None,
        }
    }

    /// 탭 바에 표시할 짧은 라벨 (현재 언어 기준)
    pub fn label(self) -> &'static str {
        if crate::i18n::is_ko() {
            match self {
                Tab::Overview => "1:요약",
                Tab::Services => "2:서비스",
                Tab::Logs => "3:로그",
                Tab::Network => "4:네트워크",
                Tab::Docker => "5:도커",
                Tab::Packages => "6:패키지",
                Tab::Security => "7:보안",
                Tab::Storage => "8:스토리지",
                Tab::Scheduler => "9:스케줄",
                Tab::Hardware => "0:HDD/USB",
            }
        } else {
            match self {
                Tab::Overview => "1:Overview",
                Tab::Services => "2:Services",
                Tab::Logs => "3:Logs",
                Tab::Network => "4:Network",
                Tab::Docker => "5:Docker",
                Tab::Packages => "6:Packages",
                Tab::Security => "7:Security",
                Tab::Storage => "8:Storage",
                Tab::Scheduler => "9:Sched",
                Tab::Hardware => "0:HW/USB",
            }
        }
    }

    /// 다음 탭으로 순환 이동
    pub fn next(self) -> Tab {
        let idx = Self::ALL.iter().position(|&t| t == self).unwrap_or(0);
        Self::ALL[(idx + 1) % Self::ALL.len()]
    }

    /// 이전 탭으로 순환 이동
    pub fn prev(self) -> Tab {
        let idx = Self::ALL.iter().position(|&t| t == self).unwrap_or(0);
        Self::ALL[(idx + Self::ALL.len() - 1) % Self::ALL.len()]
    }
}

/// 입력/확인 모달 완료 후 수행할 작업 식별자
#[derive(Debug, Clone)]
pub enum DialogKind {
    // Services 탭
    SvcFilter,
    SvcStart(String),
    SvcStop(String),
    SvcRestart(String),
    SvcToggleEnable(String, bool),
    ProcTerm(String),
    ProcKill(String),
    // Logs 탭
    LogFilter,
    LogUnit,
    // Network 탭
    NetFilter,
    NetFwAllow,
    NetFwDeny,
    NetFwToggle(bool),
    // Docker 탭
    DockerStartDaemon,
    DockerStart(String),
    DockerStop(String),
    DockerRestart(String),
    DockerPrune,
    DockerInstallDcm,
    // Packages 탭
    PkgFilter,
    PkgUpgradeAll,
    PkgUpgradeOne(String),
    PkgInstall,
    PkgRemove,
    PkgClean,
    // Storage 탭
    StoragePath,
    StorageVacuumJournal,
    StorageCleanCache,
    StorageDelete(String),
    CleanupExecute(Vec<crate::cleanup::CleanupItem>),
    AppUninstallExecute(crate::uninstaller::InstalledAppInfo),
    DuplicateDeleteExecute(Vec<crate::duplicates::DuplicateGroup>),
    // Scheduler 탭
    SchedCronSchedule,
    SchedCronCommand(String),
    SchedCronAddConfirm(String, String),
    SchedCronDelete(String),
    SchedCronTest(String),
    SchedTimerStop(String),
    SchedTimerStart(String),
    SchedTimerToggleEnable(String, bool),
    SchedTimerTrigger(String),
    // Hardware 탭
    HwSmartInstall,
    HwMountPartInput,
    HwMountDirInput(String),
    HwUnmountConfirm(String),
    HwMountConfirm(String, String),
    // 자체 업데이트
    SelfUpdateAndRestart,
}

/// 탭 키/마우스 핸들러가 메인 App 루프에 요청하는 후속 작업
#[derive(Debug, Clone)]
pub enum PendingAction {
    None,
    Status(String),
    NeedInput {
        title: String,
        initial: String,
        kind: DialogKind,
    },
    NeedConfirm {
        message: String,
        kind: DialogKind,
    },
    NeedSudoThen(Box<PendingAction>),
    RunExternal {
        script: String,
        privileged: bool,
        reload_active_tab: bool,
        status_after: Option<String>,
    },
    ShowDetail {
        title: String,
        content: String,
    },
    OpenCleanupWizard,
    OpenAppUninstaller,
    OpenDuplicateFinder,
    SelfUpdateAndRestart,
}

/// 공통 목록 네비게이션 키 이벤트
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabNavKey {
    Up,
    Down,
    Left,
    Right,
    PageUp,
    PageDown,
    Enter,
    Char(char),
}

/// 리스트 커서 안전 이동 헬퍼
pub fn move_cursor(cursor: &mut usize, total: usize, key: TabNavKey) -> bool {
    if total == 0 {
        *cursor = 0;
        return false;
    }
    match key {
        TabNavKey::Up | TabNavKey::Char('k') => {
            if *cursor > 0 {
                *cursor -= 1;
            }
            true
        }
        TabNavKey::Down | TabNavKey::Char('j') => {
            if *cursor + 1 < total {
                *cursor += 1;
            }
            true
        }
        TabNavKey::PageUp => {
            *cursor = cursor.saturating_sub(12);
            true
        }
        TabNavKey::PageDown => {
            *cursor = (*cursor + 12).min(total - 1);
            true
        }
        _ => false,
    }
}

/// 커서 범위를 목록 길이에 맞게 보정
pub fn clamp_cursor(cursor: &mut usize, total: usize) {
    if total == 0 {
        *cursor = 0;
    } else if *cursor >= total {
        *cursor = total - 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tab_mapping_and_cycle() {
        assert_eq!(Tab::from_digit(1), Some(Tab::Overview));
        assert_eq!(Tab::from_digit(0), Some(Tab::Hardware));
        assert_eq!(Tab::Overview.prev(), Tab::Hardware);
        assert_eq!(Tab::Hardware.next(), Tab::Overview);
        for t in Tab::ALL {
            assert_eq!(Tab::from_digit(t.digit()), Some(t));
        }
    }

    #[test]
    fn test_all_tab_labels_fit_in_100_cols() {
        use unicode_width::UnicodeWidthStr;
        let prev = crate::i18n::current_lang();
        for lang in [crate::i18n::Lang::En, crate::i18n::Lang::Ko] {
            crate::i18n::set_current_lang(lang);
            let compact_total: usize = Tab::ALL.iter().map(|t| t.label().width() + 1).sum();
            assert!(
                compact_total <= 100,
                "{:?} 10개 탭 라벨 폭({})이 100칼럼을 초과함",
                lang,
                compact_total
            );
        }
        crate::i18n::set_current_lang(prev);
    }
}
