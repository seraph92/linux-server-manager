// TUI 모달 키 입력 처리 (비밀번호/입력/확인/상세/빠른 메뉴/설정)
use super::*;

impl App {
    pub(super) fn handle_modal_key<B: Backend>(
        &mut self,
        key: KeyEvent,
        terminal: &mut Terminal<B>,
    ) {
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
                KeyCode::Char('u') | KeyCode::Char('U') => {
                    let exe = std::env::current_exe()
                        .map(|p| p.to_string_lossy().to_string())
                        .unwrap_or_else(|_| "lsm-rs".to_string());
                    let cmd = format!("{} update", crate::sys::shell_quote(&exe));
                    let _ = self.sudo.run_in_normal_terminal(terminal, &cmd, false);
                }
                _ => {
                    self.modal = Some(Modal::Settings { selected });
                }
            },
            m @ (Modal::CleanupWizard { .. }
            | Modal::AppUninstaller { .. }
            | Modal::DuplicateFinder { .. }) => self.handle_storage_tool_key(m, key),
        }
    }
}
