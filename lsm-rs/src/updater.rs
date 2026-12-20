// GitHub Releases 기반 lsm-rs 자체 업데이트 확인 및 바이너리 교체 모듈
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

fn fetch_latest_tag() -> Result<String, String> {
    if !command_exists("curl") {
        return Err(tr(
            "curl is required to check for updates.",
            "업데이트 확인을 위해 curl이 필요합니다.",
        )
        .to_string());
    }
    let url = format!("https://api.github.com/repos/{}/releases/latest", REPO);
    let json = run_cmd_ok("curl", &["-fsSL", &url]).ok_or_else(|| {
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

/// `lsm-rs update` CLI 서브커맨드 실행
pub fn run_update_cli(check_only: bool, force: bool) {
    println!(
        "{}: v{}",
        tr("Current version", "현재 버전"),
        CURRENT_VERSION
    );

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

    let Some(asset) = release_asset_for_platform(std::env::consts::OS, std::env::consts::ARCH)
    else {
        eprintln!(
            "{}",
            if is_ko() {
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
            }
        );
        std::process::exit(1);
    };

    let exe_path = match std::env::current_exe() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("Cannot determine current executable path: {}", e);
            std::process::exit(1);
        }
    };

    let script = build_self_update_script(asset, &exe_path);
    let status = Command::new("bash").arg("-c").arg(&script).status();
    match status {
        Ok(s) if s.success() => {
            println!(
                "{} {}",
                tr("Updated successfully to", "업데이트 완료:"),
                latest_tag
            );
        }
        _ => {
            eprintln!(
                "{}",
                tr(
                    "Update failed. Check permissions or network connection.",
                    "업데이트에 실패했습니다. 권한 또는 네트워크 상태를 확인하세요.",
                )
            );
            std::process::exit(1);
        }
    }
}

fn build_self_update_script(asset: &str, exe_path: &Path) -> String {
    let exe_q = shell_quote(&exe_path.to_string_lossy());
    let dir_q = shell_quote(
        &exe_path
            .parent()
            .unwrap_or_else(|| Path::new("/usr/local/bin"))
            .to_string_lossy(),
    );
    let url_q = shell_quote(&format!(
        "https://github.com/{}/releases/latest/download/{}",
        REPO, asset
    ));
    let raw_url = format!(
        "https://github.com/{}/releases/latest/download/{}",
        REPO, asset
    );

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
        extract_tag_name_from_json, is_newer_version, parse_semver_tuple,
        release_asset_for_platform,
    };

    #[test]
    fn test_semver_comparison() {
        assert_eq!(parse_semver_tuple("v0.2.1"), Some((0, 2, 1)));
        assert_eq!(parse_semver_tuple("0.2.0"), Some((0, 2, 0)));
        assert!(is_newer_version("0.2.0", "v0.2.1"));
        assert!(!is_newer_version("0.2.1", "v0.2.1"));
        assert!(!is_newer_version("0.3.0", "v0.2.9"));
    }

    #[test]
    fn test_extract_tag_name_and_asset() {
        let json = r#"{"url":"https://...","tag_name": "v0.2.1","draft":false}"#;
        assert_eq!(extract_tag_name_from_json(json), Some("v0.2.1".to_string()));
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
