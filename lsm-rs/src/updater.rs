// GitHub Releases 기반 lsm-rs 자체 업데이트 확인 및 바이너리 교체 모듈
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::Command;

use crate::i18n::{is_ko, tr};
use crate::sys::{command_exists, run_cmd_ok, shell_quote};

pub const REPO: &str = "seraph92/linux-server-manager";
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

/// `"v0.2.1"` 또는 `"0.2.1"` 형태의 문자열을 `(major, minor, patch)`로 파싱
pub fn parse_semver_tuple(v: &str) -> Option<(u64, u64, u64)> {
    let clean = v.trim().strip_prefix('v').unwrap_or(v.trim());
    let base = clean.split('-').next().unwrap_or(clean);
    let mut parts = base.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next()?.parse::<u64>().ok()?;
    let patch = parts.next()?.parse::<u64>().ok()?;
    Some((major, minor, patch))
}

/// `latest`가 `current`보다 최신 버전인지 비교
pub fn is_newer_version(current: &str, latest: &str) -> bool {
    match (parse_semver_tuple(current), parse_semver_tuple(latest)) {
        (Some(c), Some(l)) => l > c,
        _ => false,
    }
}

/// OS / 아키텍처에 맞는 GitHub Release 아카이브 파일명 반환
pub fn release_asset_for_platform(os: &str, arch: &str) -> Option<&'static str> {
    match (os, arch) {
        ("linux", "x86_64") => Some("lsm-rs-linux-x86_64.tar.gz"),
        ("linux", "aarch64") => Some("lsm-rs-linux-aarch64.tar.gz"),
        ("macos", "aarch64") => Some("lsm-rs-macos-arm64.tar.gz"),
        ("macos", "x86_64") => Some("lsm-rs-macos-x86_64.tar.gz"),
        _ => None,
    }
}

fn extract_tag_name_from_json(json: &str) -> Option<String> {
    let key = "\"tag_name\"";
    let pos = json.find(key)?;
    let rest = &json[pos + key.len()..];
    let colon = rest.find(':')?;
    let after_colon = rest[colon + 1..].trim_start();
    let stripped = after_colon.strip_prefix('"')?;
    let end = stripped.find('"')?;
    Some(stripped[..end].to_string())
}

fn fetch_latest_tag_with_timeout(
    connect_timeout_secs: u64,
    max_time_secs: u64,
) -> Result<String, String> {
    if !command_exists("curl") {
        return Err(tr(
            "curl is required to check for updates.",
            "업데이트 확인을 위해 curl이 필요합니다.",
        )
        .to_string());
    }
    let url = format!("https://api.github.com/repos/{}/releases/latest", REPO);
    let ct = connect_timeout_secs.to_string();
    let mt = max_time_secs.to_string();
    let json = run_cmd_ok(
        "curl",
        &["-fsSL", "--connect-timeout", &ct, "--max-time", &mt, &url],
    )
    .ok_or_else(|| {
        tr(
            "Failed to query GitHub latest release.",
            "GitHub 최신 릴리즈 정보를 조회하지 못했습니다.",
        )
        .to_string()
    })?;
    extract_tag_name_from_json(&json).ok_or_else(|| {
        tr(
            "Could not parse tag_name from GitHub release response.",
            "GitHub 릴리즈 응답에서 버전 태그를 찾지 못했습니다.",
        )
        .to_string()
    })
}

fn fetch_latest_tag() -> Result<String, String> {
    fetch_latest_tag_with_timeout(5, 15)
}

/// 백그라운드 시작 시 최신 버전 유무만 빠르게 확인 (오프라인/타임아웃 시 조용히 None 반환)
pub fn check_available_update() -> Option<String> {
    let tag = fetch_latest_tag_with_timeout(2, 4).ok()?;
    if is_newer_version(CURRENT_VERSION, &tag) {
        Some(tag)
    } else {
        None
    }
}

/// `"0.2.1"` -> `"v0.2.1"`, `"v0.2.1"` -> `"v0.2.1"`
pub fn normalize_tag(v: &str) -> String {
    let trimmed = v.trim();
    if trimmed.starts_with('v') {
        trimmed.to_string()
    } else {
        format!("v{}", trimmed)
    }
}

/// 현재 플랫폼의 최신 또는 지정한 버전 릴리즈 바이너리를 다운로드·검증 후 현재 실행 파일 교체
pub fn install_release(target_tag: Option<&str>) -> Result<String, String> {
    let resolved_tag = match target_tag {
        Some(t) => normalize_tag(t),
        None => fetch_latest_tag()?,
    };
    let Some(asset) = release_asset_for_platform(std::env::consts::OS, std::env::consts::ARCH)
    else {
        return Err(if is_ko() {
            format!(
                "지원되지 않는 플랫폼({}/{})입니다. `cargo install --git https://github.com/{}.git lsm-rs`를 사용하세요.",
                std::env::consts::OS,
                std::env::consts::ARCH,
                REPO
            )
        } else {
            format!(
                "Unsupported platform ({}/{}). Use `cargo install --git https://github.com/{}.git lsm-rs`.",
                std::env::consts::OS,
                std::env::consts::ARCH,
                REPO
            )
        });
    };

    let exe_path = std::env::current_exe()
        .map_err(|e| format!("Cannot determine current executable path: {}", e))?;

    let download_url = if target_tag.is_some() {
        format!(
            "https://github.com/{}/releases/download/{}/{}",
            REPO, resolved_tag, asset
        )
    } else {
        format!(
            "https://github.com/{}/releases/latest/download/{}",
            REPO, asset
        )
    };

    let script = build_self_update_script(asset, &download_url, &exe_path);
    let status = Command::new("bash").arg("-c").arg(&script).status();
    match status {
        Ok(s) if s.success() => Ok(resolved_tag),
        _ => Err(tr(
            "Update failed. Check version tag, permissions, or network connection.",
            "업데이트에 실패했습니다. 버전 태그, 권한 또는 네트워크 상태를 확인하세요.",
        )
        .to_string()),
    }
}

pub fn install_latest_release() -> Result<String, String> {
    install_release(None)
}

/// 업데이트된 현재 바이너리로 프로세스를 즉시 재시작 (exec)
pub fn restart_self() -> String {
    let exe = match std::env::current_exe() {
        Ok(p) => p,
        Err(e) => return format!("Failed to locate executable: {}", e),
    };
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    let err = Command::new(&exe).args(&args).exec();
    format!("Failed to restart {}: {}", exe.display(), err)
}

fn extract_all_tag_names(json: &str) -> Vec<String> {
    let mut tags = Vec::new();
    let mut rest = json;
    let key = "\"tag_name\"";
    while let Some(pos) = rest.find(key) {
        let after_key = &rest[pos + key.len()..];
        if let Some(colon) = after_key.find(':') {
            let after_colon = after_key[colon + 1..].trim_start();
            if let Some(stripped) = after_colon.strip_prefix('"') {
                if let Some(end) = stripped.find('"') {
                    tags.push(stripped[..end].to_string());
                    rest = &stripped[end + 1..];
                    continue;
                }
            }
        }
        rest = after_key;
    }
    tags
}

/// `lsm-rs update` CLI 서브커맨드 실행
pub fn run_update_cli(check_only: bool, force: bool, version: Option<String>, list: bool) {
    println!(
        "{}: v{}",
        tr("Current version", "현재 버전"),
        CURRENT_VERSION
    );

    if list {
        let url = format!("https://api.github.com/repos/{}/releases?per_page=15", REPO);
        let Some(json) = run_cmd_ok("curl", &["-fsSL", "--connect-timeout", "5", &url]) else {
            eprintln!(
                "{} {}",
                tr("Error:", "오류:"),
                tr(
                    "Failed to fetch release list from GitHub.",
                    "GitHub에서 릴리즈 목록을 가져오지 못했습니다."
                )
            );
            std::process::exit(1);
        };
        let tags = extract_all_tag_names(&json);
        println!("{}:", tr("Available releases", "사용 가능한 릴리즈 목록"));
        for t in tags {
            let cur_mark = if t.trim_start_matches('v') == CURRENT_VERSION {
                " (current)"
            } else {
                ""
            };
            println!("  • {}{}", t, cur_mark);
        }
        return;
    }

    if let Some(ref target_ver) = version {
        let norm = normalize_tag(target_ver);
        println!("{}: {}", tr("Target release", "대상 릴리즈"), norm);
        if norm.trim_start_matches('v') == CURRENT_VERSION && !force {
            println!(
                "{}",
                tr(
                    "Already on this version. Pass `--force` to reinstall anyway.",
                    "이미 해당 버전입니다. 강제 재설치하려면 `--force`를 사용하세요.",
                )
            );
            return;
        }
        match install_release(Some(&norm)) {
            Ok(tag) => {
                println!(
                    "{} {}",
                    tr("Switched successfully to", "버전 교체 완료:"),
                    tag
                );
            }
            Err(e) => {
                eprintln!("{}", e);
                std::process::exit(1);
            }
        }
        return;
    }

    let latest_tag = match fetch_latest_tag() {
        Ok(t) => t,
        Err(e) => {
            eprintln!("{} {}", tr("Error:", "오류:"), e);
            std::process::exit(1);
        }
    };
    println!("{}: {}", tr("Latest release", "최신 릴리즈"), latest_tag);

    let has_update = is_newer_version(CURRENT_VERSION, &latest_tag);
    if check_only {
        if has_update {
            println!(
                "{}",
                tr(
                    "Update available! Run `lsm-rs update` to install.",
                    "새 버전이 있습니다! `lsm-rs update`로 업데이트하세요.",
                )
            );
        } else {
            println!(
                "{}",
                tr("You are on the latest version.", "이미 최신 버전입니다.")
            );
        }
        return;
    }

    if !has_update && !force {
        println!(
            "{}",
            tr(
                "Already up to date. Pass `--force` to reinstall anyway.",
                "이미 최신 버전입니다. 강제 재설치하려면 `--force`를 사용하세요.",
            )
        );
        return;
    }

    match install_latest_release() {
        Ok(tag) => {
            println!(
                "{} {}",
                tr("Updated successfully to", "업데이트 완료:"),
                tag
            );
        }
        Err(e) => {
            eprintln!("{}", e);
            std::process::exit(1);
        }
    }
}

fn build_self_update_script(asset: &str, raw_url: &str, exe_path: &Path) -> String {
    let exe_q = shell_quote(&exe_path.to_string_lossy());
    let dir_q = shell_quote(
        &exe_path
            .parent()
            .unwrap_or_else(|| Path::new("/usr/local/bin"))
            .to_string_lossy(),
    );
    let url_q = shell_quote(raw_url);

    format!(
        r#"set -euo pipefail
TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT
echo "Downloading {asset}..."
curl -fL {url} -o "$TMP_DIR/{asset}"
if curl -fsSL "{raw_url}.sha256" -o "$TMP_DIR/{asset}.sha256" 2>/dev/null; then
  if command -v sha256sum >/dev/null 2>&1; then
    (cd "$TMP_DIR" && sha256sum -c "{asset}.sha256")
  elif command -v shasum >/dev/null 2>&1; then
    (cd "$TMP_DIR" && shasum -a 256 -c "{asset}.sha256")
  fi
fi
tar -xzf "$TMP_DIR/{asset}" -C "$TMP_DIR"
if [ ! -f "$TMP_DIR/lsm-rs" ]; then
  echo "Error: lsm-rs binary missing from archive" >&2
  exit 1
fi
if [ -w {dir} ]; then
  install -m 755 "$TMP_DIR/lsm-rs" {exe}
else
  sudo install -m 755 "$TMP_DIR/lsm-rs" {exe}
fi"#,
        asset = asset,
        url = url_q,
        raw_url = raw_url,
        dir = dir_q,
        exe = exe_q,
    )
}

#[cfg(test)]
mod tests {
    use super::{
        extract_all_tag_names, extract_tag_name_from_json, is_newer_version, normalize_tag,
        parse_semver_tuple, release_asset_for_platform,
    };

    #[test]
    fn test_semver_comparison() {
        assert_eq!(parse_semver_tuple("v0.2.1"), Some((0, 2, 1)));
        assert_eq!(parse_semver_tuple("0.2.0"), Some((0, 2, 0)));
        assert_eq!(normalize_tag("0.2.1"), "v0.2.1");
        assert_eq!(normalize_tag("v0.2.1"), "v0.2.1");
        assert!(is_newer_version("0.2.0", "v0.2.1"));
        assert!(!is_newer_version("0.2.1", "v0.2.1"));
        assert!(!is_newer_version("0.3.0", "v0.2.9"));
    }

    #[test]
    fn test_extract_tag_name_and_asset() {
        let json = r#"{"url":"https://...","tag_name": "v0.2.1","draft":false}"#;
        assert_eq!(extract_tag_name_from_json(json), Some("v0.2.1".to_string()));
        let list_json = r#"[{"tag_name":"v0.2.4"},{"tag_name":"v0.2.3"}]"#;
        assert_eq!(
            extract_all_tag_names(list_json),
            vec!["v0.2.4".to_string(), "v0.2.3".to_string()]
        );
        assert_eq!(
            release_asset_for_platform("linux", "x86_64"),
            Some("lsm-rs-linux-x86_64.tar.gz")
        );
        assert_eq!(
            release_asset_for_platform("macos", "aarch64"),
            Some("lsm-rs-macos-arm64.tar.gz")
        );
    }
}
