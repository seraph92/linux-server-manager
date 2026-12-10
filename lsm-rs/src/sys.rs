// 크로스 플랫폼 OS 유틸리티, 명령 실행, 문자열 폭 계산 및 단위 포맷팅 모듈
use std::process::Command;
use unicode_width::UnicodeWidthChar;

/// 현재 OS가 macOS인지 반환
pub const fn is_macos() -> bool {
    cfg!(target_os = "macos")
}

/// 외부 명령을 실행하고 성공 여부와 무관하게 stdout을 UTF-8 문자열로 반환 (실패/미존재 시 None)
pub fn run_cmd(prog: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(prog).args(args).output().ok()?;
    Some(String::from_utf8_lossy(&out.stdout).to_string())
}

/// 외부 명령을 실행하고 종료 코드 0일 때만 stdout 반환
pub fn run_cmd_ok(prog: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(prog).args(args).output().ok()?;
    if out.status.success() {
        Some(String::from_utf8_lossy(&out.stdout).to_string())
    } else {
        None
    }
}

/// bash -c 로 셸 파이프라인/명령 문자열을 실행하고 stdout 반환
pub fn run_shell(script: &str) -> Option<String> {
    let out = Command::new("bash").arg("-c").arg(script).output().ok()?;
    Some(String::from_utf8_lossy(&out.stdout).to_string())
}

/// 프로세스에 시그널 전송 (셸을 거치지 않음). sig 예: "TERM", "KILL"
pub fn send_signal(pid: &str, sig: &str) -> Result<(), String> {
    let pid = pid.trim();
    if pid.is_empty() || !pid.chars().all(|c| c.is_ascii_digit()) {
        return Err(format!("invalid PID: {}", pid));
    }
    let out = Command::new("kill")
        .arg(format!("-{}", sig))
        .arg(pid)
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// 지정한 커맨드가 PATH에 존재하는지 확인
pub fn command_exists(cmd: &str) -> bool {
    let path_var = std::env::var_os("PATH").unwrap_or_default();
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(cmd);
        if candidate.is_file() {
            return true;
        }
    }
    false
}

/// 대소문자 구분 없이 부분 문자열 포함 여부 검사
pub fn contains_ci(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    haystack.to_lowercase().contains(&needle.to_lowercase())
}

/// 바이트 크기를 사람이 읽기 쉬운 단위로 포맷팅
pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    const TB: f64 = GB * 1024.0;
    let b = bytes as f64;
    if b >= TB {
        format!("{:.1} TB", b / TB)
    } else if b >= GB {
        format!("{:.1} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{} B", bytes)
    }
}

/// 초당 바이트 전송량을 읽기 쉬운 속도 단위로 포맷팅
pub fn format_bps(bps: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bps as f64;
    if b >= GB {
        format!("{:.2} GB/s", b / GB)
    } else if b >= MB {
        format!("{:.2} MB/s", b / MB)
    } else if b >= KB {
        format!("{:.1} KB/s", b / KB)
    } else {
        format!("{} B/s", bps)
    }
}

/// 한글 등 전각 문자의 터미널 표시 폭을 고려해 문자열을 max_width 칼럼에 맞게 자르거나 공백으로 패딩
pub fn fit_width(s: &str, max_width: usize) -> String {
    if max_width == 0 {
        return String::new();
    }
    let clean: String = s.chars().filter(|&c| c != '\r' && c != '\n').collect();
    let total_w: usize = clean.chars().map(|c| c.width().unwrap_or(0)).sum();

    if total_w <= max_width {
        let mut out = clean;
        for _ in 0..(max_width - total_w) {
            out.push(' ');
        }
        return out;
    }

    let target = if max_width > 2 {
        max_width - 2
    } else {
        max_width
    };
    let mut out = String::new();
    let mut cur_w = 0usize;
    for ch in clean.chars() {
        let cw = ch.width().unwrap_or(0);
        if cur_w + cw > target {
            break;
        }
        out.push(ch);
        cur_w += cw;
    }
    if max_width > 2 {
        out.push_str("..");
        cur_w += 2;
    }
    while cur_w < max_width {
        out.push(' ');
        cur_w += 1;
    }
    out
}

/// 현재 사용자명 반환
pub fn current_user() -> String {
    std::env::var("USER")
        .or_else(|_| std::env::var("LOGNAME"))
        .unwrap_or_else(|_| "user".to_string())
}

/// 호스트명 반환
pub fn hostname() -> String {
    sysinfo::System::host_name().unwrap_or_else(|| "localhost".to_string())
}

/// 현재 시각 HH:MM:SS 포맷 반환
pub fn now_hms() -> String {
    chrono::Local::now().format("%H:%M:%S").to_string()
}

/// 셸 명령어 인자 삽입 시 작은따옴표 기반 안전한 이스케이프 처리
pub fn shell_quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('\'');
    for ch in s.chars() {
        if ch == '\'' {
            out.push_str("'\\''");
        } else {
            out.push(ch);
        }
    }
    out.push('\'');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_send_signal_rejects_invalid_pid() {
        assert!(send_signal("", "TERM").is_err());
        assert!(send_signal("1; rm -rf /", "TERM").is_err());
        assert!(send_signal("-1", "TERM").is_err());
    }

    #[test]
    fn test_format_bytes_and_bps() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(2048), "2.0 KB");
        assert_eq!(format_bytes(5 * 1024 * 1024), "5.0 MB");
        assert_eq!(format_bytes(3 * 1024 * 1024 * 1024), "3.0 GB");

        assert_eq!(format_bps(500), "500 B/s");
        assert_eq!(format_bps(1536), "1.5 KB/s");
        assert_eq!(format_bps(2 * 1024 * 1024), "2.00 MB/s");
    }

    #[test]
    fn test_fit_width_korean_and_ascii() {
        let padded = fit_width("abc", 6);
        assert_eq!(padded, "abc   ");
        let trunc = fit_width("abcdefgh", 6);
        assert_eq!(trunc, "abcd..");
        // 한글 2글자(폭 4) + 패딩 2칸 = 폭 6
        let ko = fit_width("한글", 6);
        assert_eq!(ko, "한글  ");
        // 한글 4글자(폭 8) -> 폭 6으로 자르면 "한글.."
        let ko_trunc = fit_width("한글테스트", 6);
        assert_eq!(ko_trunc, "한글..");
    }

    #[test]
    fn test_contains_ci() {
        assert!(contains_ci("Hello World", "world"));
        assert!(!contains_ci("Hello World", "rust"));
        assert!(contains_ci("anything", ""));
    }
}
