// 내장 sudo 인증 세션 관리(메모리 전용) 및 외부 대화형 터미널 실행 헬퍼 모듈
use crate::i18n::tr;
use std::io::{self, Read, Write};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use zeroize::Zeroizing;

use crossterm::event::DisableMouseCapture;
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use ratatui::backend::Backend;
use ratatui::Terminal;

/// 현재 TUI 세션 내에서만 sudo 비밀번호를 메모리에 보관하고 권한 명령을 실행하는 관리자
pub struct SudoManager {
    password: Option<Zeroizing<String>>,
    is_root: bool,
    cached_access: bool,
    last_check: Option<Instant>,
}

impl Default for SudoManager {
    fn default() -> Self {
        Self::new()
    }
}

impl SudoManager {
    /// 새 SudoManager 인스턴스 생성 (루트 여부 초기 감지)
    pub fn new() -> Self {
        let is_root = Command::new("id")
            .arg("-u")
            .output()
            .ok()
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .map(|s| s.trim() == "0")
            .unwrap_or(false);

        Self {
            password: None,
            is_root,
            cached_access: is_root,
            last_check: if is_root { Some(Instant::now()) } else { None },
        }
    }

    /// 최근 15초 캐시를 활용해 현재 관리자(sudo) 권한 보유 여부 확인
    pub fn has_access(&mut self) -> bool {
        if self.is_root {
            return true;
        }
        if let Some(ts) = self.last_check {
            if ts.elapsed() < Duration::from_secs(15) {
                return self.cached_access;
            }
        }
        let ok = self.probe_sudo_now();
        self.cached_access = ok;
        self.last_check = Some(Instant::now());
        ok
    }

    /// UI 표시용 캐시 상태 조회 (포크 없이 즉시 반환)
    pub fn cached_has_access(&self) -> bool {
        self.is_root || self.cached_access
    }

    fn probe_sudo_now(&self) -> bool {
        if let Ok(st) = Command::new("sudo")
            .args(["-n", "true"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
        {
            if st.success() {
                return true;
            }
        }
        if let Some(ref pw) = self.password {
            return Self::validate_password_with_sudo(pw);
        }
        false
    }

    fn validate_password_with_sudo(pw: &str) -> bool {
        let mut child = match Command::new("sudo")
            .args(["-S", "-p", "", "-v"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(c) => c,
            Err(_) => return false,
        };

        if let Some(mut stdin) = child.stdin.take() {
            write_password(&mut stdin, pw);
        }
        child.wait().map(|s| s.success()).unwrap_or(false)
    }

    /// 입력받은 비밀번호를 `sudo -S -p '' -v`로 검증하고 성공 시 메모리에 저장
    pub fn verify_and_store(&mut self, pw: &str) -> bool {
        if pw.is_empty() {
            return false;
        }
        if Self::validate_password_with_sudo(pw) {
            self.password = Some(Zeroizing::new(pw.to_string()));
            self.cached_access = true;
            self.last_check = Some(Instant::now());
            true
        } else {
            false
        }
    }

    /// 관리자 권한으로 단일 명령 실행 (stdout/stderr 캡처)
    pub fn run_privileged(&mut self, prog: &str, args: &[&str]) -> Result<Output, String> {
        if self.is_root {
            return Command::new(prog)
                .args(args)
                .output()
                .map_err(|e| format!("{}: {}", tr("Execution error", "실행 오류"), e));
        }

        if let Ok(st) = Command::new("sudo")
            .args(["-n", "true"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
        {
            if st.success() {
                return Command::new("sudo")
                    .arg(prog)
                    .args(args)
                    .output()
                    .map_err(|e| format!("{}: {}", tr("Execution error", "실행 오류"), e));
            }
        }

        let pw = self.password.as_ref().ok_or_else(|| {
            tr(
                "Administrator (sudo) password authentication required.",
                "관리자(sudo) 비밀번호 인증이 필요합니다.",
            )
            .to_string()
        })?;

        let mut child = Command::new("sudo")
            .args(["-S", "-p", ""])
            .arg(prog)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("{}: {}", tr("sudo exec error", "sudo 실행 오류"), e))?;

        if let Some(mut stdin) = child.stdin.take() {
            write_password(&mut stdin, pw);
        }
        child
            .wait_with_output()
            .map_err(|e| format!("{}: {}", tr("sudo wait error", "sudo 대기 오류"), e))
    }

    /// 관리자 권한으로 bash -c 스크립트 실행 (stdout/stderr 캡처)
    pub fn run_privileged_sh(&mut self, script: &str) -> Result<Output, String> {
        self.run_privileged("bash", &["-c", script])
    }

    /// TUI를 일시 중단하고 일반 터미널 화면에서 대화형/출력용 명령 실행 후 복귀
    pub fn run_in_normal_terminal<B: Backend>(
        &mut self,
        terminal: &mut Terminal<B>,
        script: &str,
        privileged: bool,
    ) -> Result<(), String> {
        let _ = disable_raw_mode();
        let _ = io::stdout().write_all(b"\x1b[?1000l\x1b[?1006l");
        let _ = io::stdout().flush();
        let _ = execute!(io::stdout(), DisableMouseCapture, LeaveAlternateScreen);
        print!("\x1b[2J\x1b[H");
        let _ = io::stdout().flush();

        if privileged && !self.is_root {
            let need_stdin_pw = !Command::new("sudo")
                .args(["-n", "true"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .map(|s| s.success())
                .unwrap_or(false);

            if need_stdin_pw {
                if let Some(ref pw) = self.password {
                    if let Ok(mut auth) = Command::new("sudo")
                        .args(["-S", "-p", "", "-v"])
                        .stdin(Stdio::piped())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .spawn()
                    {
                        if let Some(mut stdin) = auth.stdin.take() {
                            write_password(&mut stdin, pw);
                        }
                        let _ = auth.wait();
                    }
                }
            }
            let _ = Command::new("sudo").args(["bash", "-c", script]).status();
        } else {
            let _ = Command::new("bash").args(["-c", script]).status();
        }

        println!(
            "\n\x1b[1;36m[{}]\x1b[0m",
            tr(
                "Press any key to return to the dashboard...",
                "아무 키나 누르면 대시보드로 돌아갑니다..."
            )
        );
        let _ = io::stdout().flush();
        let _ = enable_raw_mode();
        let mut buf = [0u8; 1];
        let _ = io::stdin().read(&mut buf);
        let _ = disable_raw_mode();

        let _ = enable_raw_mode();
        let _ = execute!(io::stdout(), EnterAlternateScreen);
        let _ = io::stdout().write_all(b"\x1b[?1000h\x1b[?1006h");
        let _ = io::stdout().flush();
        let _ = terminal.clear();
        Ok(())
    }

    /// 메모리에 보관된 비밀번호 안전 초기화
    pub fn clear(&mut self) {
        // Zeroizing<String>은 drop 시 버퍼를 0으로 덮어씀
        self.password = None;
        self.cached_access = self.is_root;
        self.last_check = None;
    }
}

/// 비밀번호를 중간 문자열 할당 없이 sudo -S 의 stdin에 바로 기록
fn write_password<W: Write>(w: &mut W, pw: &str) {
    let _ = w.write_all(pw.as_bytes());
    let _ = w.write_all(b"\n");
}

impl Drop for SudoManager {
    fn drop(&mut self) {
        self.clear();
    }
}
