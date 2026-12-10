// 크기+SHA-256 2단계 고속 중복 파일 탐지기 모듈
use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::cleanup::root_free_bytes;
use crate::i18n::{is_ko, tr};
use crate::sys::format_bytes;

/// 동일 해시를 공유하는 중복 파일 그룹
#[derive(Debug, Clone)]
pub struct DuplicateGroup {
    #[allow(dead_code)]
    pub hash_hex: String,
    pub file_size: u64,
    /// index 0은 보존할 원본, index 1..은 삭제 가능한 중복 사본
    pub paths: Vec<PathBuf>,
    pub selected: bool,
}

impl DuplicateGroup {
    pub fn wasted_bytes(&self) -> u64 {
        self.file_size
            .saturating_mul(self.paths.len().saturating_sub(1) as u64)
    }

    pub fn preview_lines(&self) -> Vec<String> {
        let mut out = vec![
            if is_ko() {
                format!(
                    "파일 크기: {}  │  중복 개수: {}개  │  절약 가능: {}",
                    format_bytes(self.file_size),
                    self.paths.len(),
                    format_bytes(self.wasted_bytes())
                )
            } else {
                format!(
                    "File Size: {}  │  Copies: {}  │  Reclaimable: {}",
                    format_bytes(self.file_size),
                    self.paths.len(),
                    format_bytes(self.wasted_bytes())
                )
            },
            String::new(),
        ];
        for (idx, p) in self.paths.iter().enumerate() {
            let tag = if idx == 0 {
                tr("[Keep/Original]", "[보존/원본]")
            } else {
                tr("[Delete Copy]", "[삭제 대상]")
            };
            out.push(format!("  {} {}", tag, p.display()));
        }
        out
    }
}

/// 지정 경로들(기본: Downloads, Documents, Desktop)에서 1MB 이상 중복 파일 탐지
pub fn scan_duplicates(min_size_bytes: u64) -> Vec<DuplicateGroup> {
    let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".to_string());
    let home_path = Path::new(&home);
    let roots: Vec<PathBuf> = ["Downloads", "Documents", "Desktop"]
        .iter()
        .map(|d| home_path.join(d))
        .filter(|p| p.is_dir())
        .collect();
    scan_duplicates_in_roots(&roots, min_size_bytes)
}

/// 주어진 루트 디렉터리 목록에서 중복 파일 그룹 탐지 (테스트 공용)
pub fn scan_duplicates_in_roots(roots: &[PathBuf], min_size_bytes: u64) -> Vec<DuplicateGroup> {
    let mut by_size: HashMap<u64, Vec<PathBuf>> = HashMap::new();
    for root in roots {
        collect_files_by_size(root, 0, 6, min_size_bytes, &mut by_size);
    }

    // 1단계: 크기가 2개 이상 겹치는 파일만 선별
    let mut groups: Vec<DuplicateGroup> = Vec::new();
    for (sz, paths) in by_size {
        if paths.len() < 2 {
            continue;
        }

        // 2단계: 앞 4KB 프리픽스 비교 후 일치하는 그룹만 전체 SHA-256 해시 계산
        let mut by_prefix: HashMap<[u8; 32], Vec<PathBuf>> = HashMap::new();
        for p in paths {
            if let Some(ph) = hash_prefix_4k(&p) {
                by_prefix.entry(ph).or_default().push(p);
            }
        }

        for (_, p_group) in by_prefix {
            if p_group.len() < 2 {
                continue;
            }
            let mut by_full: HashMap<String, Vec<PathBuf>> = HashMap::new();
            for p in p_group {
                if let Some(fh) = hash_full_sha256(&p) {
                    by_full.entry(fh).or_default().push(p);
                }
            }
            for (hash_hex, mut dup_paths) in by_full {
                if dup_paths.len() >= 2 {
                    // 경로 길이가 짧고 사전순 앞선 파일을 원본(index 0)으로 보존
                    dup_paths.sort_by(|a, b| {
                        a.as_os_str()
                            .len()
                            .cmp(&b.as_os_str().len())
                            .then_with(|| a.cmp(b))
                    });
                    groups.push(DuplicateGroup {
                        hash_hex,
                        file_size: sz,
                        paths: dup_paths,
                        selected: false,
                    });
                }
            }
        }
    }

    groups.sort_by_key(|g| std::cmp::Reverse(g.wasted_bytes()));
    groups
}

fn collect_files_by_size(
    dir: &Path,
    depth: usize,
    max_depth: usize,
    min_size: u64,
    out: &mut HashMap<u64, Vec<PathBuf>>,
) {
    if depth > max_depth {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.starts_with('.') {
            continue;
        }
        // 심볼릭 링크는 건너뛰어 중복 오탐 방지
        let Ok(meta) = std::fs::symlink_metadata(&p) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            if name == "node_modules" || name == "target" || name.ends_with(".app") {
                continue;
            }
            collect_files_by_size(&p, depth + 1, max_depth, min_size, out);
        } else if meta.is_file() && meta.len() >= min_size {
            out.entry(meta.len()).or_default().push(p);
        }
    }
}

fn hash_prefix_4k(path: &Path) -> Option<[u8; 32]> {
    let mut f = File::open(path).ok()?;
    let mut buf = [0u8; 4096];
    let n = f.read(&mut buf).ok()?;
    let mut hasher = Sha256::new();
    hasher.update(&buf[..n]);
    let res = hasher.finalize();
    let mut out = [0u8; 32];
    out.copy_from_slice(&res);
    Some(out)
}

fn hash_full_sha256(path: &Path) -> Option<String> {
    let f = File::open(path).ok()?;
    let mut reader = BufReader::with_capacity(64 * 1024, f);
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = reader.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Some(format!("{:x}", hasher.finalize()))
}

/// 선택된 중복 그룹에서 원본(index 0)을 제외한 사본만 안전 삭제
pub fn delete_selected_duplicates(groups: &[DuplicateGroup]) -> String {
    let before = root_free_bytes();
    let mut deleted = 0usize;
    let mut failed = 0usize;
    let mut est = 0u64;
    let mut logs = Vec::new();

    for g in groups.iter().filter(|g| g.selected) {
        for copy_path in g.paths.iter().skip(1) {
            match std::fs::remove_file(copy_path) {
                Ok(_) => {
                    deleted += 1;
                    est = est.saturating_add(g.file_size);
                    logs.push(format!(
                        "✔ {}: {} ({})",
                        tr("Deleted", "삭제"),
                        copy_path.display(),
                        format_bytes(g.file_size)
                    ));
                }
                Err(e) => {
                    failed += 1;
                    logs.push(format!(
                        "✖ {}: {} ({})",
                        tr("Failed", "실패"),
                        copy_path.display(),
                        e
                    ));
                }
            }
        }
    }

    let after = root_free_bytes();
    let freed = after.saturating_sub(before);
    let mut report = if is_ko() {
        format!(
            "━━ 중복 파일 정리 결과 ━━\n\n\
             • 삭제 파일 : 성공 {}개 / 실패 {}개 (원본 보존됨)\n\
             • 예상 확보 : {}\n\
             • 여유 공간 : {} → {} (실제 확보: +{})\n\n[세부 내역]\n",
            deleted,
            failed,
            format_bytes(est),
            format_bytes(before),
            format_bytes(after),
            format_bytes(freed)
        )
    } else {
        format!(
            "━━ Duplicate Cleanup Result ━━\n\n\
             • Deleted    : {} succeeded / {} failed (originals kept)\n\
             • Est. Saved : {}\n\
             • Free Space : {} → {} (Freed: +{})\n\n[Details]\n",
            deleted,
            failed,
            format_bytes(est),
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

/// CLI `lsm-rs duplicates` 출력
pub fn run_duplicates_cli() {
    println!(
        "{}",
        tr(
            "━━ Scanning ~/Downloads, ~/Documents, ~/Desktop for duplicate files (1MB+)... ━━",
            "━━ ~/Downloads, ~/Documents, ~/Desktop 중복 파일(1MB+) 스캔 중... ━━"
        )
    );
    let groups = scan_duplicates(1024 * 1024);
    if groups.is_empty() {
        println!(
            "\n{}",
            tr(
                "No duplicate files >= 1MB found.",
                "1MB 이상 중복 파일이 발견되지 않았습니다."
            )
        );
        return;
    }
    let total_wasted: u64 = groups.iter().map(|g| g.wasted_bytes()).sum();
    println!(
        "\n{}\n",
        if is_ko() {
            format!(
                "총 {}개 중복 그룹 발견 (절약 가능 합계: {})",
                groups.len(),
                format_bytes(total_wasted)
            )
        } else {
            format!(
                "Found {} duplicate groups (Reclaimable: {})",
                groups.len(),
                format_bytes(total_wasted)
            )
        }
    );
    for (idx, g) in groups.iter().take(20).enumerate() {
        if is_ko() {
            println!(
                "{}. [절약 {}] ({} × {}개)",
                idx + 1,
                format_bytes(g.wasted_bytes()),
                format_bytes(g.file_size),
                g.paths.len()
            );
        } else {
            println!(
                "{}. [Save {}] ({} × {} copies)",
                idx + 1,
                format_bytes(g.wasted_bytes()),
                format_bytes(g.file_size),
                g.paths.len()
            );
        }
        for (pi, p) in g.paths.iter().enumerate() {
            let tag = if pi == 0 {
                tr("Original", "원본")
            } else {
                tr("Copy", "사본")
            };
            println!("     [{}] {}", tag, p.display());
        }
    }
    println!(
        "\n{}",
        tr(
            "(For interactive cleanup, run `lsm-rs --tab 8` and press [D].)",
            "(TUI 대화형 정리는 `lsm-rs --tab 8` 후 [D] 키를 누르세요.)"
        )
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_scan_duplicates_and_keep_original() {
        let tmp = std::env::temp_dir().join(format!("lsm_dup_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let f1 = tmp.join("a.bin");
        let f2 = tmp.join("b_copy.bin");
        let f3 = tmp.join("unique.bin");
        std::fs::write(&f1, vec![42u8; 2048]).unwrap();
        std::fs::write(&f2, vec![42u8; 2048]).unwrap();
        std::fs::write(&f3, vec![99u8; 2048]).unwrap();

        let groups = scan_duplicates_in_roots(std::slice::from_ref(&tmp), 1024);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].paths.len(), 2);
        assert_eq!(groups[0].wasted_bytes(), 2048);

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
