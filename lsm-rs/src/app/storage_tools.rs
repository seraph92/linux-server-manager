// 스토리지 도구 모달 키 입력 처리 (용량 정리 마법사 / 앱 완전 삭제 / 중복 파일 찾기)
use super::*;

impl App {
    pub(super) fn handle_storage_tool_key(&mut self, modal: Modal, key: KeyEvent) {
        match modal {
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
            other => self.modal = Some(other),
        }
    }
}
