// CLI 옵션 및 서브커맨드 정의 모듈 (clap 기반)
use clap::{Parser, Subcommand};

/// Linux & macOS Server Manager (LSM/MSM) Rust TUI & CLI
#[derive(Parser, Debug)]
#[command(name = "lsm-rs", version, about = "Linux & macOS Server Manager (Rust TUI & CLI)")]
pub struct Cli {
    /// 시작할 탭 번호 지정 (1:요약, 2:서비스, 3:로그, 4:방화벽, 5:도커, 6:패키지, 7:보안, 8:스토리지, 9:스케줄러, 0:HDD/USB)
    #[arg(short = 't', long = "tab", default_value_t = 1, value_parser = clap::value_parser!(u8).range(0..=9))]
    pub tab: u8,

    /// 대화형 모드 대신 지정한 탭의 현재 상태를 표준 출력으로 1회 렌더링 후 종료
    #[arg(short = 's', long = "snapshot")]
    pub snapshot: bool,

    /// 빠른 CLI 요약 출력 서브커맨드
    #[command(subcommand)]
    pub command: Option<SubCmd>,
}

/// 기존 bin/lsm-* 스크립트와 호환되는 서브커맨드 목록
#[derive(Subcommand, Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubCmd {
    /// 서버 리소스 및 GPU 즉시 요약 출력 (Tab 1 스냅샷)
    Status,
    /// 열린 포트 및 방화벽 상태 즉시 출력 (Tab 4 스냅샷)
    Ports,
    /// 업그레이드 가능 패키지 현황 즉시 출력 (Tab 6 스냅샷)
    Pkg,
    /// 시스템 보안 감사 결과 즉시 출력 (Tab 7 스냅샷)
    Audit,
    /// 디스크 I/O, 파티션/Inode 및 스토리지 점유 현황 즉시 출력 (Tab 8 스냅샷)
    Storage,
    /// Crontab 및 타이머 스케줄 현황 즉시 출력 (Tab 9 스냅샷)
    Cron,
    /// 물리 디스크(HDD/SSD/ODD) 및 USB 외부 연결 디바이스 상세 현황 즉시 출력 (Tab 0 스냅샷)
    Hw,
    /// CPU 아키텍처, 가상화(VT-x/KVM/Hypervisor), 플래그 및 취약점 상세 리포트
    Cpu,
    /// 메인보드, BIOS, RAM 슬롯/속도 및 PCIe 하드웨어 상세 리포트
    Sysinfo,
    /// 디스크 용량 확보 가능 항목 스캔 및 안전 정리 (--dry-run: 미리보기만 출력)
    Clean {
        /// 실제 삭제 없이 확보 가능한 용량만 미리보기 출력
        #[arg(long)]
        dry_run: bool,
        /// 각 항목별 실제 삭제 대상 파일/폴더 목록도 함께 출력
        #[arg(short = 'v', long)]
        verbose: bool,
    },
    /// macOS 설치된 앱(.app) 및 연관 Library 잔여물 용량 조회 (완전 삭제기 안내)
    Apps,
    /// ~/Downloads, ~/Documents, ~/Desktop 내 1MB+ 중복 파일(SHA-256) 탐지
    Duplicates,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_tab_and_snapshot() {
        let cli = Cli::parse_from(["lsm-rs", "--tab", "0", "--snapshot"]);
        assert_eq!(cli.tab, 0);
        assert!(cli.snapshot);
        assert!(cli.command.is_none());
    }

    #[test]
    fn parse_subcommands() {
        let cli = Cli::parse_from(["lsm-rs", "status"]);
        assert_eq!(cli.command, Some(SubCmd::Status));
        let cli_hw = Cli::parse_from(["lsm-rs", "hw"]);
        assert_eq!(cli_hw.command, Some(SubCmd::Hw));
        let cli_cpu = Cli::parse_from(["lsm-rs", "cpu"]);
        assert_eq!(cli_cpu.command, Some(SubCmd::Cpu));
        let cli_clean = Cli::parse_from(["lsm-rs", "clean", "--dry-run", "-v"]);
        assert_eq!(
            cli_clean.command,
            Some(SubCmd::Clean {
                dry_run: true,
                verbose: true
            })
        );
        let cli_apps = Cli::parse_from(["lsm-rs", "apps"]);
        assert_eq!(cli_apps.command, Some(SubCmd::Apps));
        let cli_dup = Cli::parse_from(["lsm-rs", "duplicates"]);
        assert_eq!(cli_dup.command, Some(SubCmd::Duplicates));
    }
}
