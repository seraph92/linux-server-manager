// macOS 설치된 앱(.app) 및 연관 Library 잔여물 완전 삭제기 모듈
use std::path::{Path, PathBuf};

use crate::cleanup::{parse_du_sk_kb, root_free_bytes};
use crate::sudo::SudoManager;
use crate::sys::{fit_width, format_bytes, is_macos, run_cmd, run_shell, shell_quote};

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
                "앱 본체 : {:>10}  {}",
                format_bytes(self.app_bytes),
                self.app_path.display()
            ),
            format!(
                "번들 ID : {}",
                self.bundle_id.as_deref().unwrap_or("(없음)")
            ),
            String::new(),
            format!("[연관 잔여 경로 ({}개)]", self.related_paths.len()),
        ];
        if self.related_paths.is_empty() {
            lines.push("  (탐지된 연관 Library 파일 없음)".to_string());
        } else {
            for (p, sz) in &self.related_paths {
                lines.push(format!("  {:>10}  {}", format_bytes(*sz), p.display()));
            }
        }
        lines
    }
}

fn dir_or_file_bytes(path: &Path) -> u64 {
    if !path.exists() {
        return 0;
    }
    if path.is_file() {
        return std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    }
    let q = shell_quote(&path.to_string_lossy());
    run_shell(&format!("du -sk {} 2>/dev/null", q))
        .map(|s| parse_du_sk_kb(&s))
        .unwrap_or(0)
}

/// `/Applications` 및 `~/Applications`의 앱과 연관 Library 파일 스캔 (시스템 기본 앱 제외)
pub fn scan_installed_apps() -> Vec<InstalledAppInfo> {
    if !is_macos() {
        return Vec::new();
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".to_string());
    let home_path = Path::new(&home);
    let app_roots = [PathBuf::from("/Applications"), home_path.join("Applications")];

    let mut result = Vec::new();
    for root in &app_roots {
        let Ok(entries) = std::fs::read_dir(root) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.extension().and_then(|e| e.to_str()) != Some("app") {
                continue;
            }
            let app_name = p
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("App")
                .to_string();
            let plist = p.join("Contents/Info.plist");
            let bundle_id = if plist.is_file() {
                run_cmd(
                    "plutil",
                    &["-extract", "CFBundleIdentifier", "raw", "-o", "-", &plist.to_string_lossy()],
                )
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
            } else {
                None
            };

            let app_bytes = dir_or_file_bytes(&p);
            let related = find_related_paths(home_path, &app_name, bundle_id.as_deref());
            let rel_sum: u64 = related.iter().map(|(_, s)| *s).sum();
            result.push(InstalledAppInfo {
                name: app_name,
                bundle_id,
                app_path: p,
                app_bytes,
                related_paths: related,
                total_bytes: app_bytes.saturating_add(rel_sum),
            });
        }
    }

    result.sort_by(|a, b| b.total_bytes.cmp(&a.total_bytes));
    result
}

/// 앱 이름과 번들 ID를 기반으로 연관된 ~/Library 경로 수집
pub fn find_related_paths(
    home_path: &Path,
    app_name: &str,
    bundle_id: Option<&str>,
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
        let saved = home_path.join(format!("Library/Saved Application State/{}.savedState", bid));
        if saved.exists() {
            candidates.push(saved);
        }
        // Group Containers / LaunchAgents 내 정확히 bundle_id가 포함된 항목
        for extra_sub in ["Library/Group Containers", "Library/LaunchAgents"] {
            if let Ok(entries) = std::fs::read_dir(home_path.join(extra_sub)) {
                for e in entries.flatten() {
                    let ep = e.path();
                    if let Some(fname) = ep.file_name().and_then(|n| n.to_str()) {
                        if fname.contains(bid) && !candidates.contains(&ep) {
                            candidates.push(ep);
                        }
                    }
                }
            }
        }
    }

    let mut out = Vec::new();
    for p in candidates {
        let sz = dir_or_file_bytes(&p);
        out.push((p, sz));
    }
    out.sort_by(|a, b| b.1.cmp(&a.1));
    out
}

/// 선택한 앱 본체와 연관 잔여 파일 일괄 삭제
pub fn uninstall_app_completely(app: &InstalledAppInfo, sudo: &mut SudoManager) -> String {
    let before = root_free_bytes();
    let mut logs = Vec::new();
    let mut ok_cnt = 0usize;
    let mut fail_cnt = 0usize;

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
                logs.push(format!("✔ 삭제 완료: {}", target.display()));
            }
            Err(_) => {
                // /Applications 권한 필요 시 sudo로 재시도
                let q = shell_quote(&target.to_string_lossy());
                match sudo.run_privileged_sh(&format!("rm -rf {}", q)) {
                    Ok(out) if out.status.success() => {
                        ok_cnt += 1;
                        logs.push(format!("✔ (sudo) 삭제 완료: {}", target.display()));
                    }
                    Ok(_) | Err(_) => {
                        fail_cnt += 1;
                        logs.push(format!("✖ 삭제 실패: {}", target.display()));
                    }
                }
            }
        }
    }

    let after = root_free_bytes();
    let freed = after.saturating_sub(before);
    let mut report = format!(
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
    );
    for l in logs {
        report.push_str(&format!("  {}\n", l));
    }
    report
}

/// CLI `lsm-rs apps` 출력
pub fn run_apps_cli() {
    if !is_macos() {
        println!("앱 완전 삭제기(apps)는 macOS(.app 번들) 전용 기능입니다.");
        return;
    }
    println!("━━ 설치된 앱 및 연관 Library 용량 스캔 중... ━━");
    let apps = scan_installed_apps();
    println!(
        "\n{:<30} {:>10} {:>10} {:>10}  {}",
        "앱 이름", "본체", "연관파일", "총합", "번들 ID"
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
    println!("\n(TUI 대화형 완전 삭제는 `lsm-rs --tab 8` 후 [U] 키를 누르세요.)");
}

#[cfg(test)]
mod tests {
    use super::*;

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
