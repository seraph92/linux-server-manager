// 확인 다이얼로그(Yes/No) 승인 후 실제 작업 실행 — 도메인별로 분리
use super::*;

impl App {
    pub(super) fn complete_confirm_dialog(&mut self, kind: DialogKind) -> PendingAction {
        match kind {
            k @ (DialogKind::SvcStart(..)
            | DialogKind::SvcStop(..)
            | DialogKind::SvcRestart(..)
            | DialogKind::SvcToggleEnable(..)
            | DialogKind::ProcTerm(..)
            | DialogKind::ProcKill(..)) => self.confirm_services(k),
            k @ DialogKind::NetFwToggle(..) => self.confirm_network(k),
            k @ (DialogKind::DockerStartDaemon
            | DialogKind::DockerStart(..)
            | DialogKind::DockerStop(..)
            | DialogKind::DockerRestart(..)
            | DialogKind::DockerPrune
            | DialogKind::DockerInstallDcm) => self.confirm_docker(k),
            k @ (DialogKind::PkgUpgradeAll
            | DialogKind::PkgUpgradeOne(..)
            | DialogKind::PkgClean) => self.confirm_packages(k),
            k @ (DialogKind::StorageVacuumJournal
            | DialogKind::StorageCleanCache
            | DialogKind::StorageDelete(..)
            | DialogKind::CleanupExecute(..)
            | DialogKind::AppUninstallExecute(..)
            | DialogKind::DuplicateDeleteExecute(..)) => self.confirm_storage(k),
            k @ (DialogKind::SchedCronAddConfirm(..)
            | DialogKind::SchedCronDelete(..)
            | DialogKind::SchedCronTest(..)
            | DialogKind::SchedTimerStop(..)
            | DialogKind::SchedTimerStart(..)
            | DialogKind::SchedTimerToggleEnable(..)
            | DialogKind::SchedTimerTrigger(..)) => self.confirm_scheduler(k),
            k @ (DialogKind::HwSmartInstall
            | DialogKind::HwUnmountConfirm(..)
            | DialogKind::HwMountConfirm(..)) => self.confirm_hardware(k),
            DialogKind::SelfUpdateAndRestart => PendingAction::SelfUpdateAndRestart,
            _ => PendingAction::None,
        }
    }

    /// 서비스/프로세스 확인 다이얼로그 실행
    fn confirm_services(&mut self, kind: DialogKind) -> PendingAction {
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
            _ => PendingAction::None,
        }
    }

    /// 네트워크/방화벽 확인 다이얼로그 실행
    fn confirm_network(&mut self, kind: DialogKind) -> PendingAction {
        match kind {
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
            _ => PendingAction::None,
        }
    }

    /// Docker 확인 다이얼로그 실행
    fn confirm_docker(&mut self, kind: DialogKind) -> PendingAction {
        match kind {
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
            DialogKind::DockerInstallDcm => PendingAction::RunExternal {
                script: build_dcm_install_script(),
                privileged: false,
                reload_active_tab: true,
                status_after: Some(
                    tr(
                        "Finished dcm installation. Press [d] to launch.",
                        "dcm 설치 작업을 완료했습니다. [d] 키로 실행할 수 있습니다.",
                    )
                    .to_string(),
                ),
            },
            _ => PendingAction::None,
        }
    }

    /// 패키지 확인 다이얼로그 실행
    fn confirm_packages(&mut self, kind: DialogKind) -> PendingAction {
        match kind {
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
            _ => PendingAction::None,
        }
    }

    /// 스토리지/용량 정리 확인 다이얼로그 실행
    fn confirm_storage(&mut self, kind: DialogKind) -> PendingAction {
        match kind {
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
            _ => PendingAction::None,
        }
    }

    /// 스케줄러(cron/timer) 확인 다이얼로그 실행
    fn confirm_scheduler(&mut self, kind: DialogKind) -> PendingAction {
        match kind {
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
            _ => PendingAction::None,
        }
    }

    /// 하드웨어(SMART/마운트) 확인 다이얼로그 실행
    fn confirm_hardware(&mut self, kind: DialogKind) -> PendingAction {
        match kind {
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
}

/// `dcm` (seraph92/docker-container-manager) 최신 릴리즈 다운로드 및 ~/.local/bin 설치 스크립트
fn build_dcm_install_script() -> String {
    r#"set -euo pipefail
OS="$(uname -s)"
ARCH="$(uname -m)"
TARGET=""
case "${OS}:${ARCH}" in
  Linux:x86_64) TARGET="x86_64-unknown-linux-gnu" ;;
  Darwin:arm64|Darwin:aarch64) TARGET="aarch64-apple-darwin" ;;
  Darwin:x86_64) TARGET="x86_64-apple-darwin" ;;
esac
mkdir -p "$HOME/.local/bin"
URL=""
if [ -n "$TARGET" ] && command -v curl >/dev/null 2>&1; then
  URL="$(curl -fsSL https://api.github.com/repos/seraph92/docker-container-manager/releases/latest \
    | grep -oE "https://[^\"]+${TARGET}\.tar\.gz" | head -n 1 || true)"
fi
if [ -n "$URL" ]; then
  echo "Downloading dcm from: $URL"
  TMP_DIR="$(mktemp -d)"
  trap 'rm -rf "$TMP_DIR"' EXIT
  curl -fL "$URL" -o "$TMP_DIR/dcm.tar.gz"
  tar -xzf "$TMP_DIR/dcm.tar.gz" -C "$TMP_DIR"
  BIN_PATH="$(find "$TMP_DIR" -type f -name dcm | head -n 1)"
  if [ -z "$BIN_PATH" ]; then
    echo "Error: dcm binary not found in archive." >&2
    exit 1
  fi
  INSTALL_DIR="/usr/local/bin"
  if [ "$(id -u)" -eq 0 ] || [ -w "$INSTALL_DIR" ]; then
    install -m 755 "$BIN_PATH" "$INSTALL_DIR/dcm"
  elif command -v sudo >/dev/null 2>&1 \
    && (sudo -n true 2>/dev/null || id -nG 2>/dev/null | grep -qwE 'sudo|wheel|admin') \
    && sudo install -m 755 "$BIN_PATH" "$INSTALL_DIR/dcm"; then
    :
  else
    INSTALL_DIR="$HOME/.local/bin"
    mkdir -p "$INSTALL_DIR"
    install -m 755 "$BIN_PATH" "$INSTALL_DIR/dcm"
  fi
  echo "Installed dcm to $INSTALL_DIR/dcm"
  case ":$PATH:" in
    *":$INSTALL_DIR:"*) ;;
    *)
      if [ "$INSTALL_DIR" = "$HOME/.local/bin" ]; then
        PROFILE_FILE="$HOME/.profile"
        if ! grep -qs '\.local/bin' "$PROFILE_FILE" 2>/dev/null; then
          printf '\nexport PATH="$HOME/.local/bin:$PATH"\n' >> "$PROFILE_FILE"
          echo "Added $INSTALL_DIR to PATH in $PROFILE_FILE"
        fi
        echo "Note: Run 'source ~/.profile' or open a new terminal to run 'dcm' directly."
      fi
      ;;
  esac
elif command -v cargo >/dev/null 2>&1; then
  echo "No matching prebuilt binary for ${OS}/${ARCH}. Installing via cargo..."
  cargo install --git https://github.com/seraph92/docker-container-manager.git
else
  echo "Error: No prebuilt binary for ${OS}/${ARCH} and cargo is not installed." >&2
  exit 1
fi"#
    .to_string()
}
