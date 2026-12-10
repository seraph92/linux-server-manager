// macOS 및 Linux 디스크 용량 확보 스캐너, 안전 정리 실행기 및 CLI 리포트 모듈
use std::collections::HashSet;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use sysinfo::Disks;

use crate::i18n::{is_ko, tr};
use crate::sudo::SudoManager;
use crate::sys::{
    command_exists, fit_width, format_bytes, is_macos, run_cmd, run_cmd_ok, run_shell, shell_quote,
};

/// 정리 항목의 안전 등급
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RiskLevel {
    /// 자동 재생성되므로 안전하게 바로 정리 가능한 항목
    Safe,
    /// 사용자 확인 후 선택 정리를 권장하는 항목
    Confirm,
    /// sudo 권한이 필요하거나 시스템 동작에 유의가 필요한 항목
    Caution,
}

impl RiskLevel {
    pub fn badge(self) -> &'static str {
        match self {
            RiskLevel::Safe => tr("[Safe]", "[안전]"),
            RiskLevel::Confirm => tr("[Ask] ", "[확인]"),
            RiskLevel::Caution => tr("[Warn]", "[주의]"),
        }
    }
}

/// 용량 확보 대상 항목
#[derive(Debug, Clone)]
pub struct CleanupItem {
    #[allow(dead_code)]
    pub id: &'static str,
    pub title: String,
    pub detail: String,
    pub risk: RiskLevel,
    pub size_bytes: u64,
    pub extra_badge: Option<String>,
    pub selected: bool,
    pub needs_sudo: bool,
    pub command: String,
    pub preview_lines: Vec<String>,
}

impl CleanupItem {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        id: &'static str,
        title: impl Into<String>,
        detail: impl Into<String>,
        risk: RiskLevel,
        size_bytes: u64,
        extra_badge: Option<String>,
        needs_sudo: bool,
        command: impl Into<String>,
    ) -> Self {
        let selected = risk == RiskLevel::Safe && (size_bytes > 0 || extra_badge.is_some());
        Self {
            id,
            title: title.into(),
            detail: detail.into(),
            risk,
            size_bytes,
            extra_badge,
            selected,
            needs_sudo,
            command: command.into(),
            preview_lines: Vec::new(),
        }
    }

    pub fn with_preview(mut self, lines: Vec<String>) -> Self {
        self.preview_lines = lines;
        self
    }
}

/// 정리 작업 실행 후 결과 리포트
#[derive(Debug, Clone)]
pub struct CleanupReport {
    pub executed: usize,
    pub failed: usize,
    pub estimated_bytes: u64,
    pub before_free_bytes: u64,
    pub after_free_bytes: u64,
    pub logs: Vec<String>,
}

/// 루트 파일시스템(macOS는 /System/Volumes/Data 우선)의 현재 여유 공간(바이트) 조회
pub fn root_free_bytes() -> u64 {
    let disks = Disks::new_with_refreshed_list();
    if is_macos() {
        if let Some(d) = disks
            .list()
            .iter()
            .find(|d| d.mount_point().to_string_lossy() == "/System/Volumes/Data")
        {
            return d.available_space();
        }
    }
    disks
        .list()
        .iter()
        .find(|d| d.mount_point().to_string_lossy() == "/")
        .map(|d| d.available_space())
        .unwrap_or(0)
}

/// `du -sk <path>` 출력에서 KB 값을 파싱해 바이트 단위로 변환
pub fn parse_du_sk_kb(output: &str) -> u64 {
    output
        .split_whitespace()
        .next()
        .and_then(|s| s.parse::<u64>().ok())
        .map(|kb| kb.saturating_mul(1024))
        .unwrap_or(0)
}

/// `tmutil listlocalsnapshots /` 출력에서 스냅샷 개수 파싱
pub fn parse_tmutil_snapshot_count(output: &str) -> usize {
    output
        .lines()
        .filter(|l| l.trim().starts_with("com.apple.TimeMachine."))
        .count()
}

fn dir_size_bytes(path: &Path) -> u64 {
    if !path.exists() {
        return 0;
    }
    run_cmd("du", &["-sk", &path.to_string_lossy()])
        .map(|s| parse_du_sk_kb(&s))
        .unwrap_or(0)
}

fn find_files_size_bytes(script: &str) -> u64 {
    run_shell(script)
        .and_then(|s| s.trim().parse::<u64>().ok())
        .unwrap_or(0)
}

/// 현재 OS 환경에 맞는 정리 가능 항목과 예상 용량 스캔
pub fn scan_cleanup_items() -> Vec<CleanupItem> {
    let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".to_string());
    let home_path = Path::new(&home);
    let mut items = Vec::new();

    if is_macos() {
        // 1. Homebrew 캐시
        if command_exists("brew") {
            let brew_cache = home_path.join("Library/Caches/Homebrew");
            let sz = dir_size_bytes(&brew_cache);
            let mut pv = Vec::new();
            if sz > 0 {
                pv.push(format!(
                    "{:>10}  {}",
                    format_bytes(sz),
                    brew_cache.display()
                ));
            }
            items.push(
                CleanupItem::new(
                    "brew_cache",
                    tr(
                        "Homebrew Cache (brew cleanup)",
                        "Homebrew 캐시 정리 (brew cleanup)",
                    ),
                    tr(
                        "Remove outdated downloaded Formula/Cask archives",
                        "다운로드된 구버전 Formula/Cask 설치 캐시 제거",
                    ),
                    RiskLevel::Safe,
                    sz,
                    None,
                    false,
                    "brew cleanup --prune=all -s 2>/dev/null || true",
                )
                .with_preview(pv),
            );
        }

        // 2. 개발자 패키지 매니저 캐시 (npm / uv / pip / gradle / cargo)
        let dev_dirs = [
            home_path.join(".npm"),
            home_path.join(".cache/pip"),
            home_path.join(".cache/uv"),
            home_path.join(".gradle/caches"),
            home_path.join(".cargo/registry/cache"),
        ];
        let mut dev_sz = 0u64;
        let mut dev_pv = Vec::new();
        for p in &dev_dirs {
            let s = dir_size_bytes(p);
            if s > 0 {
                dev_sz = dev_sz.saturating_add(s);
                dev_pv.push(format!("{:>10}  {}", format_bytes(s), p.display()));
            }
        }
        items.push(
            CleanupItem::new(
                "dev_caches",
                tr(
                    "Developer Caches (npm/uv/pip/gradle/cargo)",
                    "개발자 캐시 정리 (npm/uv/pip/gradle/cargo)",
                ),
                tr(
                    "Clean re-downloadable build & package caches",
                    "재다운로드 가능한 빌드·패키지 캐시 정리",
                ),
                RiskLevel::Safe,
                dev_sz,
                None,
                false,
                "command -v npm >/dev/null 2>&1 && npm cache clean --force 2>/dev/null || true; \
                 command -v uv >/dev/null 2>&1 && uv cache clean 2>/dev/null || true; \
                 command -v pip3 >/dev/null 2>&1 && pip3 cache purge 2>/dev/null || true; \
                 rm -rf \"$HOME/.gradle/caches\" \"$HOME/.cargo/registry/cache\" 2>/dev/null || true",
            )
            .with_preview(dev_pv),
        );

        // 3. 사용자 로그 & 크래시 리포트 (7일+)
        let (log_sz, log_pv) = scan_find_preview(
            "find \"$HOME/Library/Logs\" -type f -mtime +7 -exec stat -f '%z|%Sm|%N' -t '%Y-%m-%d' {} + 2>/dev/null",
            50,
        );
        items.push(
            CleanupItem::new(
                "user_logs",
                tr(
                    "User Logs & Crash Reports (7d+)",
                    "사용자 로그 & 크래시 리포트 (7일 이상)",
                ),
                tr(
                    "Delete log files older than 7 days in ~/Library/Logs",
                    "~/Library/Logs 내 7일 지난 오래된 로그 파일 삭제",
                ),
                RiskLevel::Safe,
                log_sz,
                None,
                false,
                "find \"$HOME/Library/Logs\" -type f -mtime +7 -delete 2>/dev/null || true",
            )
            .with_preview(log_pv),
        );

        // 4. 휴지통 비우기
        let trash_dir = home_path.join(".Trash");
        let trash_sz = dir_size_bytes(&trash_dir);
        let trash_pv = run_shell("du -sh \"$HOME/.Trash\"/* 2>/dev/null | sort -hr | head -n 40")
            .map(|s| s.lines().map(|l| format!("  {}", l)).collect())
            .unwrap_or_default();
        items.push(
            CleanupItem::new(
                "trash",
                tr("Empty Trash (~/.Trash)", "휴지통 비우기 (~/.Trash)"),
                tr(
                    "Permanently delete items remaining in Trash",
                    "휴지통에 남아 있는 삭제 대기 파일 영구 제거",
                ),
                RiskLevel::Safe,
                trash_sz,
                None,
                false,
                "find \"$HOME/.Trash\" -mindepth 1 -maxdepth 1 -exec rm -rf {} + 2>/dev/null || true",
            )
            .with_preview(trash_pv),
        );

        // 5. /tmp 오래된 사용자 임시 파일
        let (tmp_sz, tmp_pv) = scan_find_preview(
            "find /tmp -mindepth 1 -type f -mtime +7 -user \"$USER\" -exec stat -f '%z|%Sm|%N' -t '%Y-%m-%d' {} + 2>/dev/null",
            40,
        );
        items.push(
            CleanupItem::new(
                "tmp_old",
                tr(
                    "/tmp Old Temporary Files (7d+)",
                    "/tmp 오래된 임시 파일 (7일 이상)",
                ),
                tr(
                    "Delete unused temporary files owned by you (7d+)",
                    "현재 사용자 소유의 7일 이상 미사용 임시 파일 삭제",
                ),
                RiskLevel::Safe,
                tmp_sz,
                None,
                false,
                "find /tmp -mindepth 1 -mtime +7 -user \"$USER\" -delete 2>/dev/null || true",
            )
            .with_preview(tmp_pv),
        );

        // 6. ~/Downloads 오래된 설치 파일 (.dmg/.pkg/.zip, 30일+)
        let (dl_sz, dl_pv) = scan_find_preview(
            "find \"$HOME/Downloads\" -maxdepth 2 -type f -mtime +30 \\( -iname '*.dmg' -o -iname '*.pkg' -o -iname '*.zip' \\) -exec stat -f '%z|%Sm|%N' -t '%Y-%m-%d' {} + 2>/dev/null",
            80,
        );
        items.push(
            CleanupItem::new(
                "downloads_installers",
                tr(
                    "Downloads Old Installers (30d+ .dmg/.pkg/.zip)",
                    "Downloads 오래된 설치 파일 (30일+ .dmg/.pkg/.zip)",
                ),
                tr(
                    "Installers/archives older than 30 days in ~/Downloads ([d] to preview)",
                    "~/Downloads 내 30일 이상 지난 설치 이미지/압축 파일 ([d]키로 목록 확인)",
                ),
                RiskLevel::Confirm,
                dl_sz,
                None,
                false,
                "find \"$HOME/Downloads\" -maxdepth 2 -type f -mtime +30 \\( -iname '*.dmg' -o -iname '*.pkg' -o -iname '*.zip' \\) -delete 2>/dev/null || true",
            )
            .with_preview(dl_pv),
        );

        // 7. Xcode DerivedData & 미사용 시뮬레이터
        let derived_dir = home_path.join("Library/Developer/Xcode/DerivedData");
        if derived_dir.exists() || command_exists("xcrun") {
            let xcode_sz = dir_size_bytes(&derived_dir);
            if xcode_sz > 0 || derived_dir.exists() {
                let xcode_pv = run_shell("du -sh \"$HOME/Library/Developer/Xcode/DerivedData\"/* 2>/dev/null | sort -hr | head -n 40")
                    .map(|s| s.lines().map(|l| format!("  {}", l)).collect())
                    .unwrap_or_default();
                items.push(
                    CleanupItem::new(
                        "xcode_derived",
                        tr(
                            "Xcode DerivedData & Unavailable Simulators",
                            "Xcode DerivedData & 미사용 시뮬레이터",
                        ),
                        tr(
                            "Remove DerivedData build artifacts & unavailable simulators",
                            "빌드 중간 산출물(DerivedData) 및 사용 불가 시뮬레이터 제거",
                        ),
                        RiskLevel::Confirm,
                        xcode_sz,
                        None,
                        false,
                        "rm -rf \"$HOME/Library/Developer/Xcode/DerivedData\"/* 2>/dev/null || true; \
                         command -v xcrun >/dev/null 2>&1 && xcrun simctl delete unavailable 2>/dev/null || true",
                    )
                    .with_preview(xcode_pv),
                );
            }
        }

        // 8. ~/Library/Caches 14일+ 미사용 앱 캐시 파일 (앱 폴더별 합산 미리보기 포함)
        let (old_cache_sz, old_cache_pv) = scan_old_caches_by_app(home_path);
        items.push(
            CleanupItem::new(
                "user_app_caches_old",
                tr(
                    "Old App Caches (~/Library/Caches 14d+)",
                    "앱 캐시 오래된 파일 정리 (~/Library/Caches 14일+)",
                ),
                tr(
                    "Delete app cache files untouched for 14+ days ([d] for breakdown)",
                    "14일 이상 미접근 앱 캐시 파일 선별 삭제 ([d]키로 앱별 용량 확인)",
                ),
                RiskLevel::Confirm,
                old_cache_sz,
                None,
                false,
                "find \"$HOME/Library/Caches\" -type f -mtime +14 -delete 2>/dev/null || true",
            )
            .with_preview(old_cache_pv),
        );

        // 9. 브라우저 캐시 & Service Worker
        if let Some(browser_item) = scan_browser_caches(home_path) {
            items.push(browser_item);
        }

        // 10. 삭제된 앱 잔여물 (App Leftovers)
        if let Some(leftover_item) = scan_app_leftovers(home_path) {
            items.push(leftover_item);
        }

        // 11. 오래된 프로젝트 빌드 산출물 (30일+ target/node_modules/.venv)
        if let Some(build_item) = scan_old_build_artifacts(home_path) {
            items.push(build_item);
        }

        // 12. Docker 미사용 이미지/빌드 캐시
        if command_exists("docker") && run_cmd_ok("docker", &["info"]).is_some() {
            items.push(CleanupItem::new(
                "docker_prune",
                tr(
                    "Docker Unused Images & Build Cache (system prune -af)",
                    "Docker 미사용 이미지/빌드 캐시 (system prune -af)",
                ),
                tr(
                    "Clean stopped containers, unused networks/images/build cache",
                    "중지된 컨테이너, 미사용 네트워크/이미지/빌드 캐시 정리",
                ),
                RiskLevel::Confirm,
                0,
                Some(tr("Docker active", "Docker 활성").to_string()),
                false,
                "docker system prune -af 2>/dev/null || true",
            ));
        }

        // 13. APFS Time Machine 로컬 스냅샷 (sudo 필요)
        if let Some(snaps) = run_cmd("tmutil", &["listlocalsnapshots", "/"]) {
            let cnt = parse_tmutil_snapshot_count(&snaps);
            if cnt > 0 {
                let snap_pv: Vec<String> = snaps
                    .lines()
                    .filter(|l| l.trim().starts_with("com.apple.TimeMachine."))
                    .map(|l| format!("  • {}", l.trim()))
                    .collect();
                items.push(
                    CleanupItem::new(
                        "apfs_snapshots",
                        tr(
                            "APFS Time Machine Local Snapshots (tmutil)",
                            "APFS Time Machine 로컬 스냅샷 정리 (tmutil)",
                        ),
                        tr(
                            "Thin local snapshots occupying System Data (up to 10GB)",
                            "시스템 데이터 용량을 점유하는 로컬 스냅샷 축소(최대 10GB)",
                        ),
                        RiskLevel::Caution,
                        0,
                        Some(if is_ko() {
                            format!("스냅샷 {}개", cnt)
                        } else {
                            format!("{} snapshots", cnt)
                        }),
                        true,
                        "tmutil thinlocalsnapshots / 10000000000 4",
                    )
                    .with_preview(snap_pv),
                );
            }
        }
    } else {
        // Linux 항목
        if command_exists("apt-get") {
            let apt_sz = dir_size_bytes(Path::new("/var/cache/apt/archives"));
            items.push(CleanupItem::new(
                "apt_cache",
                tr(
                    "APT Package Cache & Autoremove",
                    "APT 패키지 캐시 및 불필요 의존성 정리",
                ),
                "apt-get clean && apt-get autoremove -y",
                RiskLevel::Safe,
                apt_sz,
                None,
                true,
                "apt-get clean && apt-get autoremove -y",
            ));
        }

        if command_exists("journalctl") {
            items.push(CleanupItem::new(
                "journal_vacuum",
                tr(
                    "systemd Journal Vacuum (older than 7d)",
                    "systemd 저널 로그 정리 (7일 이전)",
                ),
                "journalctl --vacuum-time=7d",
                RiskLevel::Safe,
                0,
                Some(tr("7d+", "7일+").to_string()),
                true,
                "journalctl --vacuum-time=7d",
            ));
        }

        let dev_dirs = [
            home_path.join(".npm"),
            home_path.join(".cache/pip"),
            home_path.join(".cache/uv"),
            home_path.join(".gradle/caches"),
            home_path.join(".cargo/registry/cache"),
        ];
        let dev_sz: u64 = dev_dirs.iter().map(|p| dir_size_bytes(p)).sum();
        items.push(CleanupItem::new(
            "dev_caches",
            tr(
                "Developer Caches (npm/uv/pip/gradle/cargo)",
                "개발자 캐시 정리 (npm/uv/pip/gradle/cargo)",
            ),
            tr(
                "Clean re-downloadable build & package caches",
                "재다운로드 가능한 빌드·패키지 캐시 정리",
            ),
            RiskLevel::Safe,
            dev_sz,
            None,
            false,
            "command -v npm >/dev/null 2>&1 && npm cache clean --force 2>/dev/null || true; \
             command -v uv >/dev/null 2>&1 && uv cache clean 2>/dev/null || true; \
             command -v pip3 >/dev/null 2>&1 && pip3 cache purge 2>/dev/null || true; \
             rm -rf \"$HOME/.gradle/caches\" \"$HOME/.cargo/registry/cache\" 2>/dev/null || true",
        ));

        let tmp_sz = find_files_size_bytes(
            "find /tmp -mindepth 1 -type f -mtime +7 -user \"$USER\" -printf '%s\\n' 2>/dev/null | awk '{s+=$1} END {print s+0}'",
        );
        items.push(CleanupItem::new(
            "tmp_old",
            tr(
                "/tmp Old Temporary Files (7d+)",
                "/tmp 오래된 임시 파일 (7일 이상)",
            ),
            tr(
                "Delete unused temporary files owned by you (7d+)",
                "현재 사용자 소유의 7일 이상 미사용 임시 파일 삭제",
            ),
            RiskLevel::Safe,
            tmp_sz,
            None,
            false,
            "find /tmp -mindepth 1 -mtime +7 -user \"$USER\" -delete 2>/dev/null || true",
        ));

        if command_exists("docker") && run_cmd_ok("docker", &["info"]).is_some() {
            items.push(CleanupItem::new(
                "docker_prune",
                tr(
                    "Docker Unused Images & Build Cache (system prune -af)",
                    "Docker 미사용 이미지/빌드 캐시 (system prune -af)",
                ),
                tr(
                    "Clean stopped containers, unused networks/images/build cache",
                    "중지된 컨테이너, 미사용 네트워크/이미지/빌드 캐시 정리",
                ),
                RiskLevel::Confirm,
                0,
                Some(tr("Docker active", "Docker 활성").to_string()),
                false,
                "docker system prune -af 2>/dev/null || true",
            ));
        }

        if let Some(build_item) = scan_old_build_artifacts(home_path) {
            items.push(build_item);
        }
    }

    items
}

/// 경로 자신의 mtime (실패 시 None)
fn mtime_of(path: &Path) -> Option<SystemTime> {
    std::fs::symlink_metadata(path).ok()?.modified().ok()
}

/// 빌드 산출물(artifact)과 그 프로젝트(project)의 "최근 활동 시각"을 추정.
/// 디렉터리 mtime은 하위 항목 추가/삭제 시에만 갱신되므로, 아래 항목들의 mtime 중 최댓값을 사용한다.
/// - 프로젝트 루트의 직속 항목 (Cargo.toml, package.json, lock 파일, src/ 등)
/// - 산출물 디렉터리 및 그 하위 2단계까지의 항목 (target/debug/deps 등, 단계별 최대 200개)
fn newest_activity(project: &Path, artifact: &Path) -> Option<SystemTime> {
    const MAX_PER_DIR: usize = 200;
    let mut newest = mtime_of(artifact);
    let mut bump = |t: Option<SystemTime>| {
        if let Some(t) = t {
            if newest.is_none_or(|n| t > n) {
                newest = Some(t);
            }
        }
    };

    if let Ok(entries) = std::fs::read_dir(project) {
        for e in entries.flatten().take(MAX_PER_DIR) {
            if e.path() != artifact {
                bump(mtime_of(&e.path()));
            }
        }
    }

    let mut level: Vec<PathBuf> = vec![artifact.to_path_buf()];
    for _ in 0..2 {
        let mut next = Vec::new();
        for dir in &level {
            let Ok(entries) = std::fs::read_dir(dir) else {
                continue;
            };
            for e in entries.flatten().take(MAX_PER_DIR) {
                let p = e.path();
                bump(mtime_of(&p));
                if e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                    next.push(p);
                }
            }
        }
        level = next;
    }
    newest
}

/// 프로젝트/산출물 활동 시각 기준으로 days일 이상 사용되지 않았는지 판정
fn artifact_unused_for_days(project: &Path, artifact: &Path, days: u64) -> bool {
    let Some(t) = newest_activity(project, artifact) else {
        return false;
    };
    SystemTime::now()
        .duration_since(t)
        .map(|d| d >= Duration::from_secs(days * 86400))
        .unwrap_or(false)
}

fn is_older_than_days(path: &Path, days: u64) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    let Ok(modified) = meta.modified() else {
        return false;
    };
    SystemTime::now()
        .duration_since(modified)
        .map(|d| d >= Duration::from_secs(days * 86400))
        .unwrap_or(false)
}

/// 번들 ID 형식(`com.vendor.app` 또는 `.savedState` 접미사) 여부 판별
pub fn is_bundle_id_dir_name(name: &str) -> bool {
    let base = name.strip_suffix(".savedState").unwrap_or(name);
    if base.starts_with("com.apple.") || base.starts_with("group.") {
        return false;
    }
    let dots = base.chars().filter(|&c| c == '.').count();
    dots >= 2 && !base.contains(' ')
}

/// 1) 삭제된 앱 잔여물 (~/Library/Application Support, Containers, Saved Application State)
fn scan_app_leftovers(home_path: &Path) -> Option<CleanupItem> {
    let mut installed_ids: HashSet<String> = HashSet::new();
    let app_roots = [
        PathBuf::from("/Applications"),
        home_path.join("Applications"),
        PathBuf::from("/System/Applications"),
        PathBuf::from("/System/Applications/Utilities"),
    ];

    for root in &app_roots {
        let Ok(entries) = std::fs::read_dir(root) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.extension().and_then(|e| e.to_str()) == Some("app") {
                if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                    installed_ids.insert(stem.to_lowercase());
                }
                let plist = p.join("Contents/Info.plist");
                if plist.is_file() {
                    if let Some(bid) = run_cmd(
                        "plutil",
                        &[
                            "-extract",
                            "CFBundleIdentifier",
                            "raw",
                            "-o",
                            "-",
                            &plist.to_string_lossy(),
                        ],
                    ) {
                        let bid = bid.trim().to_lowercase();
                        if !bid.is_empty() {
                            installed_ids.insert(bid);
                        }
                    }
                }
            }
        }
    }

    let search_roots = [
        home_path.join("Library/Application Support"),
        home_path.join("Library/Containers"),
        home_path.join("Library/Saved Application State"),
    ];

    let mut targets: Vec<PathBuf> = Vec::new();
    let mut sample_names: Vec<String> = Vec::new();
    let mut preview_rows: Vec<(u64, String)> = Vec::new();
    let mut total_bytes = 0u64;

    for root in &search_roots {
        let Ok(entries) = std::fs::read_dir(root) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if !p.is_dir() {
                continue;
            }
            let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if !is_bundle_id_dir_name(name) {
                continue;
            }
            let clean_id = name
                .strip_suffix(".savedState")
                .unwrap_or(name)
                .to_lowercase();
            if installed_ids.contains(&clean_id) {
                continue;
            }
            if !is_older_than_days(&p, 30) {
                continue;
            }
            let sz = dir_size_bytes(&p);
            if sz > 0 {
                total_bytes = total_bytes.saturating_add(sz);
                if sample_names.len() < 3 {
                    sample_names.push(name.to_string());
                }
                preview_rows.push((sz, p.to_string_lossy().to_string()));
                targets.push(p);
            }
        }
    }

    if targets.is_empty() {
        return None;
    }

    preview_rows.sort_by_key(|a| std::cmp::Reverse(a.0));
    let preview_lines = preview_rows
        .into_iter()
        .map(|(sz, path)| format!("{:>10}  {}", format_bytes(sz), path))
        .collect();

    let cmd = targets
        .iter()
        .map(|p| {
            format!(
                "rm -rf {} 2>/dev/null || true",
                shell_quote(&p.to_string_lossy())
            )
        })
        .collect::<Vec<_>>()
        .join("; ");

    Some(
        CleanupItem::new(
            "app_leftovers",
            if is_ko() {
                format!("삭제된 앱 잔여 폴더 ({}개, 30일+)", targets.len())
            } else {
                format!("Uninstalled App Leftovers ({}, 30d+)", targets.len())
            },
            if is_ko() {
                format!(
                    "미설치 번들 잔여물: {}{}",
                    sample_names.join(", "),
                    if targets.len() > 3 { " 등" } else { "" }
                )
            } else {
                format!(
                    "Uninstalled bundles: {}{}",
                    sample_names.join(", "),
                    if targets.len() > 3 { ", ..." } else { "" }
                )
            },
            RiskLevel::Confirm,
            total_bytes,
            None,
            false,
            cmd,
        )
        .with_preview(preview_lines),
    )
}

/// 2) 오래된 프로젝트 빌드 산출물 (30일+ 미수정 target/, node_modules/, .venv/)
fn scan_old_build_artifacts(home_path: &Path) -> Option<CleanupItem> {
    let scan_roots = [
        "work",
        "projects",
        "dev",
        "workspace",
        "src",
        "Documents",
        "Desktop",
    ];
    let mut found: Vec<PathBuf> = Vec::new();
    for dir_name in scan_roots {
        let root = home_path.join(dir_name);
        if root.is_dir() {
            collect_build_dirs(&root, 0, 4, &mut found);
        }
    }

    if found.is_empty() {
        return None;
    }

    let mut total_bytes = 0u64;
    let mut sample_names: Vec<String> = Vec::new();
    let mut preview_rows: Vec<(u64, String)> = Vec::new();
    for p in &found {
        let sz = dir_size_bytes(p);
        total_bytes = total_bytes.saturating_add(sz);
        preview_rows.push((sz, p.to_string_lossy().to_string()));
        if sample_names.len() < 3 {
            if let Ok(rel) = p.strip_prefix(home_path) {
                sample_names.push(format!("~/{}", rel.display()));
            }
        }
    }
    preview_rows.sort_by_key(|a| std::cmp::Reverse(a.0));
    let preview_lines = preview_rows
        .into_iter()
        .map(|(sz, path)| format!("{:>10}  {}", format_bytes(sz), path))
        .collect();

    let cmd = found
        .iter()
        .map(|p| {
            format!(
                "rm -rf {} 2>/dev/null || true",
                shell_quote(&p.to_string_lossy())
            )
        })
        .collect::<Vec<_>>()
        .join("; ");

    Some(
        CleanupItem::new(
            "old_build_artifacts",
            if is_ko() {
                format!("오래된 빌드 산출물 ({}개, 30일+)", found.len())
            } else {
                format!("Old Build Artifacts ({}, 30d+)", found.len())
            },
            format!(
                "target/node_modules/.venv: {}{}",
                sample_names.join(", "),
                if found.len() > 3 {
                    tr(" 등", ", ...")
                } else {
                    ""
                }
            ),
            RiskLevel::Confirm,
            total_bytes,
            None,
            false,
            cmd,
        )
        .with_preview(preview_lines),
    )
}

fn collect_build_dirs(dir: &Path, depth: usize, max_depth: usize, out: &mut Vec<PathBuf>) {
    if depth >= max_depth {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if !p.is_dir() {
            continue;
        }
        let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let is_target_kind = match name {
            "target" => dir.join("Cargo.toml").is_file(),
            "node_modules" => dir.join("package.json").is_file(),
            ".venv" => p.join("pyvenv.cfg").is_file(),
            _ => false,
        };
        if is_target_kind {
            if artifact_unused_for_days(dir, &p, 30) {
                out.push(p);
            }
            continue;
        }
        if name.starts_with('.') || name == "Library" {
            continue;
        }
        collect_build_dirs(&p, depth + 1, max_depth, out);
    }
}

/// 3) 주요 브라우저 캐시 & Service Worker CacheStorage 스캔
fn scan_browser_caches(home_path: &Path) -> Option<CleanupItem> {
    let candidates = [
        home_path.join("Library/Caches/Google/Chrome"),
        home_path
            .join("Library/Application Support/Google/Chrome/Default/Service Worker/CacheStorage"),
        home_path.join("Library/Caches/com.apple.Safari"),
        home_path.join("Library/Caches/company.thebrowser.Browser"),
        home_path.join("Library/Caches/Microsoft Edge"),
        home_path.join("Library/Caches/BraveSoftware"),
        home_path.join("Library/Caches/Firefox"),
    ];

    let mut targets: Vec<PathBuf> = Vec::new();
    let mut preview_lines: Vec<String> = Vec::new();
    let mut total_bytes = 0u64;
    for p in candidates {
        if p.exists() {
            let sz = dir_size_bytes(&p);
            if sz > 0 {
                total_bytes = total_bytes.saturating_add(sz);
                preview_lines.push(format!("{:>10}  {}", format_bytes(sz), p.display()));
                targets.push(p);
            }
        }
    }

    if targets.is_empty() {
        return None;
    }

    let cmd = targets
        .iter()
        .map(|p| {
            format!(
                "rm -rf {}/* 2>/dev/null || true",
                shell_quote(&p.to_string_lossy())
            )
        })
        .collect::<Vec<_>>()
        .join("; ");

    Some(
        CleanupItem::new(
            "browser_caches",
            tr(
                "Browser Caches & Service Workers",
                "브라우저 캐시 & Service Worker 정리",
            ),
            tr(
                "Chrome/Safari/Arc/Edge/Brave/Firefox caches (rebuilt on launch)",
                "Chrome/Safari/Arc/Edge/Brave/Firefox 캐시 (재시작 시 재생성됨)",
            )
            .to_string(),
            RiskLevel::Confirm,
            total_bytes,
            None,
            false,
            cmd,
        )
        .with_preview(preview_lines),
    )
}

/// `find ... stat -f '%z|%Sm|%N'` 결과를 파싱해 총 바이트 + 크기 내림차순 미리보기 목록 반환
fn scan_find_preview(find_cmd: &str, max_rows: usize) -> (u64, Vec<String>) {
    let Some(out) = run_shell(find_cmd) else {
        return (0, Vec::new());
    };
    let mut rows: Vec<(u64, String, String)> = Vec::new();
    let mut total = 0u64;
    for line in out.lines() {
        let cols: Vec<&str> = line.splitn(3, '|').collect();
        if cols.len() == 3 {
            if let Ok(sz) = cols[0].trim().parse::<u64>() {
                total = total.saturating_add(sz);
                rows.push((sz, cols[1].trim().to_string(), cols[2].trim().to_string()));
            }
        }
    }
    rows.sort_by_key(|a| std::cmp::Reverse(a.0));
    let preview = rows
        .into_iter()
        .take(max_rows)
        .map(|(sz, dt, path)| format!("{:>10}  {}  {}", format_bytes(sz), dt, path))
        .collect();
    (total, preview)
}

/// `~/Library/Caches` 내 14일+ 미접근 파일을 앱/하위 폴더별로 합산해 내림차순 미리보기 생성
fn scan_old_caches_by_app(home_path: &Path) -> (u64, Vec<String>) {
    let caches_root = home_path.join("Library/Caches");
    let prefix = format!("{}/", caches_root.to_string_lossy());
    let Some(out) = run_shell(
        "find \"$HOME/Library/Caches\" -type f -mtime +14 -exec stat -f '%z|%N' {} + 2>/dev/null",
    ) else {
        return (0, Vec::new());
    };
    let mut by_app: std::collections::HashMap<String, (u64, usize)> =
        std::collections::HashMap::new();
    let mut total = 0u64;
    for line in out.lines() {
        let Some((sz_s, path)) = line.split_once('|') else {
            continue;
        };
        let Ok(sz) = sz_s.trim().parse::<u64>() else {
            continue;
        };
        total = total.saturating_add(sz);
        let rel = path.strip_prefix(&prefix).unwrap_or(path);
        let app_dir = rel.split('/').next().unwrap_or("(root)").to_string();
        let entry = by_app.entry(app_dir).or_insert((0, 0));
        entry.0 = entry.0.saturating_add(sz);
        entry.1 += 1;
    }
    let mut sorted: Vec<(String, u64, usize)> = by_app
        .into_iter()
        .map(|(k, (sz, cnt))| (k, sz, cnt))
        .collect();
    sorted.sort_by_key(|a| std::cmp::Reverse(a.1));
    let preview = sorted
        .into_iter()
        .take(60)
        .map(|(app, sz, cnt)| {
            if is_ko() {
                format!(
                    "{:>10}  ({:>5}개 파일)  ~/Library/Caches/{}",
                    format_bytes(sz),
                    cnt,
                    app
                )
            } else {
                format!(
                    "{:>10}  ({:>5} files)  ~/Library/Caches/{}",
                    format_bytes(sz),
                    cnt,
                    app
                )
            }
        })
        .collect();
    (total, preview)
}

/// 선택된 항목 정리 실행 및 전/후 디스크 여유 공간 비교 리포트 생성
pub fn execute_cleanup(items: &[CleanupItem], sudo: &mut SudoManager) -> CleanupReport {
    let before = root_free_bytes();
    let mut executed = 0usize;
    let mut failed = 0usize;
    let mut estimated_bytes = 0u64;
    let mut logs = Vec::new();

    for item in items.iter().filter(|i| i.selected) {
        estimated_bytes = estimated_bytes.saturating_add(item.size_bytes);
        let ok = if item.needs_sudo {
            match sudo.run_privileged_sh(&item.command) {
                Ok(out) => out.status.success(),
                Err(e) => {
                    logs.push(format!(
                        "✖ {} — {}: {}",
                        item.title,
                        tr("Permission error", "권한 오류"),
                        e
                    ));
                    failed += 1;
                    continue;
                }
            }
        } else {
            run_shell(&item.command).is_some()
        };

        if ok {
            executed += 1;
            let sz_txt = item
                .extra_badge
                .clone()
                .unwrap_or_else(|| format_bytes(item.size_bytes));
            logs.push(format!("✔ {} ({})", item.title, sz_txt));
        } else {
            failed += 1;
            logs.push(format!(
                "✖ {} — {}",
                item.title,
                tr("Execution failed", "실행 실패")
            ));
        }
    }

    let after = root_free_bytes();
    CleanupReport {
        executed,
        failed,
        estimated_bytes,
        before_free_bytes: before,
        after_free_bytes: after,
        logs,
    }
}

/// 정리 리포트를 사람 읽기 쉬운 텍스트로 포맷팅
pub fn format_report_text(report: &CleanupReport) -> String {
    let freed = report
        .after_free_bytes
        .saturating_sub(report.before_free_bytes);
    let mut s = String::new();
    if is_ko() {
        s.push_str("━━ 디스크 용량 확보 정리 결과 ━━\n\n");
        s.push_str(&format!(
            "• 실행 항목 : 성공 {}건 / 실패 {}건\n",
            report.executed, report.failed
        ));
        s.push_str(&format!(
            "• 예상 확보 : {}\n",
            format_bytes(report.estimated_bytes)
        ));
        s.push_str(&format!(
            "• 여유 공간 : {} → {} (실제 확보: +{})\n\n",
            format_bytes(report.before_free_bytes),
            format_bytes(report.after_free_bytes),
            format_bytes(freed)
        ));
        s.push_str("[세부 내역]\n");
    } else {
        s.push_str("━━ Disk Cleanup Result ━━\n\n");
        s.push_str(&format!(
            "• Items      : {} succeeded / {} failed\n",
            report.executed, report.failed
        ));
        s.push_str(&format!(
            "• Est. Saved : {}\n",
            format_bytes(report.estimated_bytes)
        ));
        s.push_str(&format!(
            "• Free Space : {} → {} (Freed: +{})\n\n",
            format_bytes(report.before_free_bytes),
            format_bytes(report.after_free_bytes),
            format_bytes(freed)
        ));
        s.push_str("[Details]\n");
    }
    for line in &report.logs {
        s.push_str(&format!("  {}\n", line));
    }
    s
}

/// CLI `lsm-rs clean [--dry-run] [--verbose]` 실행기
pub fn run_clean_cli(dry_run: bool, verbose: bool) {
    println!(
        "{}",
        tr(
            "━━ Scanning reclaimable disk space... ━━",
            "━━ 디스크 용량 확보 가능 항목 스캔 중... ━━"
        )
    );
    let mut items = scan_cleanup_items();
    let mut safe_total = 0u64;
    let mut all_total = 0u64;

    println!(
        "\n{:<4} {:<8} {:<44} {:>12}",
        tr("Sel", "선택"),
        tr("Risk", "등급"),
        tr("Cleanup Item", "정리 항목"),
        tr("Est. Size", "예상 용량")
    );
    println!("{}", "─".repeat(74));

    for item in &items {
        all_total = all_total.saturating_add(item.size_bytes);
        if item.selected {
            safe_total = safe_total.saturating_add(item.size_bytes);
        }
        let mark = if item.selected { "[x]" } else { "[ ]" };
        let sz_str = if item.size_bytes > 0 {
            format_bytes(item.size_bytes)
        } else {
            item.extra_badge
                .clone()
                .unwrap_or_else(|| "0 B".to_string())
        };
        println!(
            "{:<4} {:<8} {:<44} {:>12}",
            mark,
            item.risk.badge(),
            fit_width(&item.title, 44),
            sz_str
        );
        if verbose && !item.preview_lines.is_empty() {
            for pv in item.preview_lines.iter().take(15) {
                println!("       {}", pv);
            }
            if item.preview_lines.len() > 15 {
                if is_ko() {
                    println!("       ... 외 {}개 항목", item.preview_lines.len() - 15);
                } else {
                    println!(
                        "       ... and {} more items",
                        item.preview_lines.len() - 15
                    );
                }
            }
        }
    }

    println!("{}", "─".repeat(74));
    println!(
        "{}",
        if is_ko() {
            format!(
                "기본 선택([안전]) 예상 확보: {}  │  전체 측정 합계: {}  │  현재 여유: {}",
                format_bytes(safe_total),
                format_bytes(all_total),
                format_bytes(root_free_bytes())
            )
        } else {
            format!(
                "Default ([Safe]) Reclaimable: {}  │  Total Scanned: {}  │  Current Free: {}",
                format_bytes(safe_total),
                format_bytes(all_total),
                format_bytes(root_free_bytes())
            )
        }
    );

    if dry_run {
        println!(
            "\n{}",
            tr(
                "(--dry-run mode: nothing deleted. Pass `-v` for target lists, or press [w]→[d] in `lsm-rs --tab 8`.)",
                "(--dry-run 모드: 실제 삭제는 수행하지 않았습니다. 세부 목록은 `-v`, 대화형 정리는 `lsm-rs --tab 8` 후 [w]→[d] 키를 사용하세요.)"
            )
        );
        return;
    }

    let selected_cnt = items.iter().filter(|i| i.selected).count();
    if selected_cnt == 0 {
        println!(
            "\n{}",
            tr(
                "No reclaimable space found in default [Safe] cleanup items.",
                "기본 선택된 [안전] 정리 항목에 확보 가능한 용량이 없습니다."
            )
        );
        return;
    }

    if is_ko() {
        print!(
            "\n기본 선택된 [안전] 항목 {}건(약 {})을 지금 정리하시겠습니까? [y/N]: ",
            selected_cnt,
            format_bytes(safe_total)
        );
    } else {
        print!(
            "\nClean {} default [Safe] items (~{}) now? [y/N]: ",
            selected_cnt,
            format_bytes(safe_total)
        );
    }
    let _ = io::stdout().flush();
    let mut answer = String::new();
    if io::stdin().read_line(&mut answer).is_err() {
        return;
    }
    let ans = answer.trim().to_lowercase();
    if ans != "y" && ans != "yes" {
        println!("{}", tr("Cancelled.", "취소되었습니다."));
        return;
    }

    let mut sudo = SudoManager::new();
    let need_sudo = items.iter().any(|i| i.selected && i.needs_sudo);
    if need_sudo && !sudo.has_access() {
        println!(
            "{}",
            tr(
                "Items requiring sudo privileges will be skipped without terminal sudo auth.",
                "관리자(sudo) 권한이 필요한 항목은 건너뛰거나 터미널 sudo 인증이 필요합니다."
            )
        );
    }
    // CLI 비대화형 안전장치: sudo 미인증 상태면 needs_sudo 항목 제외
    if need_sudo && !sudo.has_access() {
        for item in &mut items {
            if item.needs_sudo {
                item.selected = false;
            }
        }
    }

    let report = execute_cleanup(&items, &mut sudo);
    println!("\n{}", format_report_text(&report));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set_age_days(path: &Path, days: u64) {
        let t = SystemTime::now() - Duration::from_secs(days * 86400);
        let f = std::fs::File::open(path).unwrap();
        f.set_modified(t).unwrap();
    }

    fn make_old_cargo_project(root: &Path) -> PathBuf {
        let proj = root.join("proj");
        let deps = proj.join("target/debug/deps");
        std::fs::create_dir_all(&deps).unwrap();
        std::fs::write(proj.join("Cargo.toml"), "[package]").unwrap();
        std::fs::write(deps.join("libx.rlib"), "x").unwrap();
        for p in [
            deps.join("libx.rlib"),
            deps.clone(),
            proj.join("target/debug"),
            proj.join("target"),
            proj.join("Cargo.toml"),
            proj.clone(),
        ] {
            set_age_days(&p, 60);
        }
        proj
    }

    #[test]
    fn build_artifact_old_project_is_detected() {
        let tmp = std::env::temp_dir().join(format!("lsm-art-old-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let proj = make_old_cargo_project(&tmp);
        assert!(artifact_unused_for_days(&proj, &proj.join("target"), 30));
        let mut found = Vec::new();
        collect_build_dirs(&tmp, 0, 4, &mut found);
        assert_eq!(found, vec![proj.join("target")]);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn build_artifact_recent_inner_activity_is_kept() {
        let tmp = std::env::temp_dir().join(format!("lsm-art-new-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let proj = make_old_cargo_project(&tmp);
        // target/ 자체는 오래됐지만 target/debug/deps 가 최근 갱신됨 (활성 프로젝트)
        set_age_days(&proj.join("target/debug/deps"), 1);
        assert!(!artifact_unused_for_days(&proj, &proj.join("target"), 30));
        // 소스 매니페스트가 최근 수정된 경우도 유지
        set_age_days(&proj.join("target/debug/deps"), 60);
        set_age_days(&proj.join("Cargo.toml"), 2);
        assert!(!artifact_unused_for_days(&proj, &proj.join("target"), 30));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_parse_du_sk_kb_and_tmutil() {
        assert_eq!(
            parse_du_sk_kb("2048\t/Users/test/Library/Caches\n"),
            2048 * 1024
        );
        assert_eq!(parse_du_sk_kb(""), 0);

        let snaps = "\
Snapshots for disk /:
com.apple.TimeMachine.2026-12-01-120000.local
com.apple.TimeMachine.2026-12-02-120000.local
";
        assert_eq!(parse_tmutil_snapshot_count(snaps), 2);
        assert_eq!(parse_tmutil_snapshot_count("Snapshots for disk /:\n"), 0);
    }

    #[test]
    fn test_cleanup_item_default_selection_and_report() {
        let safe_nonempty =
            CleanupItem::new("a", "Safe", "", RiskLevel::Safe, 1024, None, false, "true");
        let safe_empty =
            CleanupItem::new("b", "Safe0", "", RiskLevel::Safe, 0, None, false, "true");
        let confirm_item = CleanupItem::new(
            "c",
            "Confirm",
            "",
            RiskLevel::Confirm,
            4096,
            None,
            false,
            "true",
        );
        assert!(safe_nonempty.selected);
        assert!(!safe_empty.selected);
        assert!(!confirm_item.selected);

        let report = CleanupReport {
            executed: 2,
            failed: 0,
            estimated_bytes: 1024 * 1024 * 100,
            before_free_bytes: 10 * 1024 * 1024 * 1024,
            after_free_bytes: 11 * 1024 * 1024 * 1024,
            logs: vec!["✔ 테스트 (100.0 MB)".to_string()],
        };
        let prev = crate::i18n::current_lang();
        crate::i18n::set_current_lang(crate::i18n::Lang::Ko);
        let txt_ko = format_report_text(&report);
        assert!(txt_ko.contains("성공 2건 / 실패 0건"));
        assert!(txt_ko.contains("실제 확보: +1.0 GB"));
        crate::i18n::set_current_lang(crate::i18n::Lang::En);
        let txt_en = format_report_text(&report);
        assert!(txt_en.contains("2 succeeded / 0 failed"));
        assert!(txt_en.contains("Freed: +1.0 GB"));
        crate::i18n::set_current_lang(prev);
    }

    #[test]
    fn test_is_bundle_id_dir_name() {
        assert!(is_bundle_id_dir_name("com.spotify.client"));
        assert!(is_bundle_id_dir_name(
            "com.tinyspeck.slackmacgap.savedState"
        ));
        assert!(!is_bundle_id_dir_name("com.apple.Safari"));
        assert!(!is_bundle_id_dir_name("group.com.vendor.app"));
        assert!(!is_bundle_id_dir_name("Google"));
        assert!(!is_bundle_id_dir_name("My App"));
    }
}
