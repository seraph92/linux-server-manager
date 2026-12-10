// 입력 다이얼로그(필터/패키지명/경로/크론 등) 완료 처리
use super::*;

impl App {
    pub(super) fn complete_input_dialog(&mut self, kind: DialogKind, val: String) -> PendingAction {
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
}
