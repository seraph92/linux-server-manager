// macOS 설치된 앱(.app) 및 연관 Library 잔여물 완전 삭제기 모듈 (고속 병렬 스캔)
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use crate::cleanup::root_free_bytes;
use crate::i18n::{is_ko, tr};
use crate::sudo::SudoManager;
use crate::sys::{fit_width, format_bytes, is_macos, run_cmd};

/// 설치된 앱 및 연관 잔여 경로 정보
#[derive(Debug, Clone)]
pub struct InstalledAppInfo {
    pub name: String,
    pub bundle_id: Option<String>,
    pub app_path: PathBuf,
    pub app_bytes: u64,
    pub related_paths: Vec<(PathBuf, u64)>,
    pub total_bytes: u64,
}

impl InstalledAppInfo {
    /// 삭제 대상 전체 경로(앱 본체 + 연관 파일) 목록을 미리보기 문자열로 반환
    pub fn preview_lines(&self) -> Vec<String> {
        let mut lines = vec![
            format!(
                "{:<10}: {:>10}  {}",
                tr("App Bundle", "앱 본체"),
                format_bytes(self.app_bytes),
                self.app_path.display()
            ),
            format!(
                "{:<10}: {}",
                tr("Bundle ID", "번들 ID"),
                self.bundle_id.as_deref().unwrap_or(tr("(None)", "(없음)"))
            ),
            String::new(),
            if is_ko() {
                format!("[연관 잔여 경로 ({}개)]", self.related_paths.len())
            } else {
                format!("[Related Residual Paths ({})]", self.related_paths.len())
            },
        ];
        if self.related_paths.is_empty() {
            lines.push(
                tr(
                    "  (No related Library files found)",
                    "  (탐지된 연관 Library 파일 없음)",
                )
                .to_string(),
            );
        } else {
            for (p, sz) in &self.related_paths {
                lines.push(format!("  {:>10}  {}", format_bytes(*sz), p.display()));
            }
        }
        lines
    }
}

/// 외부 `du` 포크 없이 순수 Rust `read_dir` + `blocks()`로 디스크 점유 바이트 고속 계산
fn fast_dir_or_file_bytes(path: &Path) -> u64 {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return 0;
    };
    if meta.file_type().is_symlink() {
        return 0;
    }
    if meta.is_file() {
        return meta.blocks().saturating_mul(512);
    }
    if !meta.is_dir() {
        return 0;
    }
    let mut total = 0u64;
    let mut stack = vec![path.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            let Ok(m) = std::fs::symlink_metadata(&p) else {
                continue;
            };
            if m.file_type().is_symlink() {
                continue;
            }
            if m.is_dir() {
                stack.push(p);
            } else {
                total = total.saturating_add(m.blocks().saturating_mul(512));
            }
        }
    }
    total
}

/// XML Info.plist에서 `plutil` 포크 없이 `CFBundleIdentifier` 추출 (바이너리 plist만 `plutil` 폴백)
fn extract_bundle_id_fast(plist_path: &Path) -> Option<String> {
    if !plist_path.is_file() {
        return None;
    }
    if let Ok(bytes) = std::fs::read(plist_path) {
        if !bytes.starts_with(b"bplist") {
            let txt = String::from_utf8_lossy(&bytes);
            if let Some(idx) = txt.find("<key>CFBundleIdentifier</key>") {
                let after = &txt[idx + "<key>CFBundleIdentifier</key>".len()..];
                if let Some(s1) = after.find("<string>") {
                    let val_start = &after[s1 + "<string>".len()..];
                    if let Some(s2) = val_start.find("</string>") {
                        let bid = val_start[..s2].trim().to_string();
                        if !bid.is_empty() {
                            return Some(bid);
                        }
                    }
                }
            }
            return None;
        }
    }
    run_cmd(
        "plutil",
        &[
            "-extract",
            "CFBundleIdentifier",
            "raw",
            "-o",
            "-",
            &plist_path.to_string_lossy(),
        ],
    )
    .map(|s| s.trim().to_string())
    .filter(|s| !s.is_empty())
}

/// `/Applications` 및 `~/Applications`의 앱과 연관 Library 파일 병렬 고속 스캔
pub fn scan_installed_apps() -> Vec<InstalledAppInfo> {
    if !is_macos() {
        return Vec::new();
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".to_string());
    let home_path = Path::new(&home);
    let app_roots = [
        PathBuf::from("/Applications"),
        home_path.join("Applications"),
    ];

    let mut app_paths = Vec::new();
    for root in &app_roots {
        let Ok(entries) = std::fs::read_dir(root) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.extension().and_then(|e| e.to_str()) == Some("app") {
                app_paths.push(p);
            }
        }
    }

    if app_paths.is_empty() {
        return Vec::new();
    }

    // Group Containers / LaunchAgents 목록을 1회만 읽어 캐시
    let extra_entries: Vec<(String, PathBuf)> =
        ["Library/Group Containers", "Library/LaunchAgents"]
            .iter()
            .flat_map(|sub| {
                std::fs::read_dir(home_path.join(sub))
                    .ok()
                    .into_iter()
                    .flatten()
                    .flatten()
                    .filter_map(|e| {
                        let p = e.path();
                        let name = p.file_name()?.to_str()?.to_string();
                        Some((name, p))
                    })
            })
            .collect();

    // CPU 코어 수에 맞춰 스레드 병렬 스캔
    let workers = std::thread::available_parallelism()
        .map(|n| n.get().min(8))
        .unwrap_or(4)
        .max(1);
    let chunk_size = app_paths.len().div_ceil(workers);

    let mut result = Vec::new();
    std::thread::scope(|s| {
        let mut handles = Vec::new();
        for chunk in app_paths.chunks(chunk_size.max(1)) {
            let extra_ref = &extra_entries;
            handles.push(s.spawn(move || {
                let mut local = Vec::with_capacity(chunk.len());
                for p in chunk {
                    let app_name = p
                        .file_stem()
                        .and_then(|st| st.to_str())
                        .unwrap_or("App")
                        .to_string();
                    let bundle_id = extract_bundle_id_fast(&p.join("Contents/Info.plist"));
                    let app_bytes = fast_dir_or_file_bytes(p);
                    let related = find_related_paths_cached(
                        home_path,
                        &app_name,
                        bundle_id.as_deref(),
                        extra_ref,
                    );
                    let rel_sum: u64 = related.iter().map(|(_, sz)| *sz).sum();
                    local.push(InstalledAppInfo {
                        name: app_name,
                        bundle_id,
                        app_path: p.clone(),
                        app_bytes,
                        related_paths: related,
                        total_bytes: app_bytes.saturating_add(rel_sum),
                    });
                }
                local
            }));
        }
        for h in handles {
            if let Ok(mut part) = h.join() {
                result.append(&mut part);
            }
        }
    });

    result.sort_by_key(|a| std::cmp::Reverse(a.total_bytes));
    result
}

fn find_related_paths_cached(
    home_path: &Path,
    app_name: &str,
    bundle_id: Option<&str>,
    extra_entries: &[(String, PathBuf)],
) -> Vec<(PathBuf, u64)> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    let mut keys: Vec<String> = Vec::new();
    if let Some(bid) = bundle_id {
        if !bid.is_empty() {
            keys.push(bid.to_string());
        }
    }
    if !app_name.is_empty() && !keys.iter().any(|k| k.eq_ignore_ascii_case(app_name)) {
        keys.push(app_name.to_string());
    }

    let subdirs = [
        "Library/Application Support",
        "Library/Caches",
        "Library/Containers",
        "Library/Logs",
    ];
    for sub in subdirs {
        let dir = home_path.join(sub);
        for k in &keys {
            let cand = dir.join(k);
            if cand.exists() && !candidates.contains(&cand) {
                candidates.push(cand);
            }
        }
    }

    if let Some(bid) = bundle_id {
        let plist = home_path.join(format!("Library/Preferences/{}.plist", bid));
        if plist.exists() {
            candidates.push(plist);
        }
        let saved = home_path.join(format!(
            "Library/Saved Application State/{}.savedState",
            bid
        ));
        if saved.exists() {
            candidates.push(saved);
        }
        for (fname, ep) in extra_entries {
            if fname.contains(bid) && !candidates.contains(ep) {
                candidates.push(ep.clone());
            }
        }
    }

    let mut out = Vec::new();
    for p in candidates {
        let sz = fast_dir_or_file_bytes(&p);
        out.push((p, sz));
    }
    out.sort_by_key(|a| std::cmp::Reverse(a.1));
    out
}

/// sudo 재시도 허용 여부: 사용자 홈 밖에 있는 `.app` 번들(예: /Applications/Foo.app)만 허용
fn needs_sudo_fallback(target: &Path, home: &Path) -> bool {
    let is_app_bundle = target
        .extension()
        .map(|e| e.eq_ignore_ascii_case("app"))
        .unwrap_or(false);
    let in_home = !home.as_os_str().is_empty() && target.starts_with(home);
    is_app_bundle && !in_home
}

/// 선택한 앱 본체와 연관 잔여 파일 일괄 삭제
pub fn uninstall_app_completely(app: &InstalledAppInfo, sudo: &mut SudoManager) -> String {
    let before = root_free_bytes();
    let mut logs = Vec::new();
    let mut ok_cnt = 0usize;
    let mut fail_cnt = 0usize;

    let home_path = PathBuf::from(std::env::var("HOME").unwrap_or_default());
    let mut all_targets = vec![app.app_path.clone()];
    for (rp, _) in &app.related_paths {
        all_targets.push(rp.clone());
    }

    for target in all_targets {
        let res = if target.is_dir() {
            std::fs::remove_dir_all(&target)
        } else {
            std::fs::remove_file(&target)
        };
        match res {
            Ok(_) => {
                ok_cnt += 1;
                logs.push(format!(
                    "✔ {}: {}",
                    tr("Deleted", "삭제 완료"),
                    target.display()
                ));
            }
            Err(e) if !needs_sudo_fallback(&target, &home_path) => {
                // 홈 디렉터리 내부 잔여 파일은 sudo로 강제 삭제하지 않음
                fail_cnt += 1;
                logs.push(format!(
                    "✖ {}: {} ({})",
                    tr("Delete failed", "삭제 실패"),
                    target.display(),
                    e
                ));
            }
            Err(_) => {
                let path_str = target.to_string_lossy().to_string();
                match sudo.run_privileged("rm", &["-rf", "--", &path_str]) {
                    Ok(out) if out.status.success() => {
                        ok_cnt += 1;
                        logs.push(format!(
                            "✔ (sudo) {}: {}",
                            tr("Deleted", "삭제 완료"),
                            target.display()
                        ));
                    }
                    Ok(_) | Err(_) => {
                        fail_cnt += 1;
                        logs.push(format!(
                            "✖ {}: {}",
                            tr("Delete failed", "삭제 실패"),
                            target.display()
                        ));
                    }
                }
            }
        }
    }

    let after = root_free_bytes();
    let freed = after.saturating_sub(before);
    let mut report = if is_ko() {
        format!(
            "━━ 앱 완전 삭제 결과: {} ━━\n\n\
             • 처리: 성공 {}건 / 실패 {}건\n\
             • 예상 용량: {}\n\
             • 여유 공간: {} → {} (실제 확보: +{})\n\n[세부 내역]\n",
            app.name,
            ok_cnt,
            fail_cnt,
            format_bytes(app.total_bytes),
            format_bytes(before),
            format_bytes(after),
            format_bytes(freed)
        )
    } else {
        format!(
            "━━ App Uninstall Result: {} ━━\n\n\
             • Result     : {} succeeded / {} failed\n\
             • Est. Size  : {}\n\
             • Free Space : {} → {} (Freed: +{})\n\n[Details]\n",
            app.name,
            ok_cnt,
            fail_cnt,
            format_bytes(app.total_bytes),
            format_bytes(before),
            format_bytes(after),
            format_bytes(freed)
        )
    };
    for l in logs {
        report.push_str(&format!("  {}\n", l));
    }
    report
}

/// CLI `lsm-rs apps` 출력
pub fn run_apps_cli() {
    if !is_macos() {
        println!(
            "{}",
            tr(
                "Smart App Uninstaller is only available on macOS (.app bundles).",
                "앱 완전 삭제기(apps)는 macOS(.app 번들) 전용 기능입니다."
            )
        );
        return;
    }
    println!(
        "{}",
        tr(
            "━━ Scanning installed apps & related ~/Library usage... ━━",
            "━━ 설치된 앱 및 연관 Library 용량 스캔 중... ━━"
        )
    );
    let apps = scan_installed_apps();
    println!(
        "\n{:<30} {:>10} {:>10} {:>10}  {}",
        tr("App Name", "앱 이름"),
        tr("Bundle", "본체"),
        tr("Related", "연관파일"),
        tr("Total", "총합"),
        tr("Bundle ID", "번들 ID")
    );
    println!("{}", "─".repeat(86));
    for a in apps.iter().take(40) {
        let rel_sz: u64 = a.related_paths.iter().map(|(_, s)| *s).sum();
        println!(
            "{} {:>10} {:>10} {:>10}  {}",
            fit_width(&a.name, 30),
            format_bytes(a.app_bytes),
            format_bytes(rel_sz),
            format_bytes(a.total_bytes),
            a.bundle_id.as_deref().unwrap_or("-")
        );
    }
    println!(
        "\n{}",
        if is_ko() {
            "(TUI 대화형 완전 삭제는 `lsm-rs --tab 8` 후 [U] 키를 누르세요.)"
        } else {
            "(For interactive uninstall, run `lsm-rs --tab 8` and press [U].)"
        }
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sudo_fallback_only_for_app_bundles_outside_home() {
        let home = Path::new("/Users/u");
        assert!(needs_sudo_fallback(
            Path::new("/Applications/Foo.app"),
            home
        ));
        assert!(!needs_sudo_fallback(
            Path::new("/Users/u/Applications/Foo.app"),
            home
        ));
        assert!(!needs_sudo_fallback(
            Path::new("/Users/u/Library/Caches/Foo"),
            home
        ));
        assert!(!needs_sudo_fallback(Path::new("/Library/Foo"), home));
        assert!(needs_sudo_fallback(
            Path::new("/Applications/Foo.app"),
            Path::new("")
        ));
    }

    #[test]
    fn test_app_preview_lines_format() {
        let info = InstalledAppInfo {
            name: "SampleApp".to_string(),
            bundle_id: Some("com.example.SampleApp".to_string()),
            app_path: PathBuf::from("/Applications/SampleApp.app"),
            app_bytes: 50 * 1024 * 1024,
            related_paths: vec![(
                PathBuf::from("/Users/test/Library/Caches/com.example.SampleApp"),
                10 * 1024 * 1024,
            )],
            total_bytes: 60 * 1024 * 1024,
        };
        let lines = info.preview_lines();
        assert!(lines.iter().any(|l| l.contains("com.example.SampleApp")));
        assert!(lines.iter().any(|l| l.contains("50.0 MB")));
    }
}
