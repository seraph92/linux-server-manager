// CLI 옵션 및 서브커맨드 정의 모듈 (clap 기반)
use clap::{Parser, Subcommand};

/// Linux & macOS Server Manager (LSM/MSM) Rust TUI & CLI
#[derive(Parser, Debug)]
#[command(
    name = "lsm-rs",
    version,
    about = "Linux & macOS Server Manager (Rust TUI & CLI)"
)]
pub struct Cli {
    /// Starting tab number (1:Overview, 2:Services, 3:Logs, 4:Network, 5:Docker, 6:Packages, 7:Security, 8:Storage, 9:Scheduler, 0:HDD/USB)
    #[arg(short = 't', long = "tab", default_value_t = 1, value_parser = clap::value_parser!(u8).range(0..=9))]
    pub tab: u8,

    /// Render the selected tab once to stdout and exit instead of launching interactive TUI
    #[arg(short = 's', long = "snapshot")]
    pub snapshot: bool,

    /// Override UI language for this run (en or ko)
    #[arg(long = "lang", value_parser = ["en", "ko"])]
    pub lang: Option<String>,

    /// Quick CLI summary subcommands
    #[command(subcommand)]
    pub command: Option<SubCmd>,
}

/// Subcommands compatible with legacy bin/lsm-* scripts and macOS cleanup tools
#[derive(Subcommand, Debug, Clone, PartialEq, Eq)]
pub enum SubCmd {
    /// Print system resource and GPU summary (Tab 1 snapshot)
    Status,
    /// Print listening ports and firewall status (Tab 4 snapshot)
    Ports,
    /// Print upgradable packages summary (Tab 6 snapshot)
    Pkg,
    /// Print system security audit score and findings (Tab 7 snapshot)
    Audit,
    /// Print disk partitions and storage usage (Tab 8 snapshot)
    Storage,
    /// Print crontab and timer/launchd schedules (Tab 9 snapshot)
    Cron,
    /// Print physical disks (HDD/SSD/NVMe) and USB devices (Tab 0 snapshot)
    Hw,
    /// Print CPU architecture, virtualization (VT-x/KVM/Hypervisor), flags & mitigations
    Cpu,
    /// Print motherboard, BIOS, RAM slots/speed & PCIe hardware report
    Sysinfo,
    /// Scan and clean reclaimable disk space (--dry-run: preview only, -v: list targets)
    Clean {
        /// Preview reclaimable space without deleting anything
        #[arg(long)]
        dry_run: bool,
        /// Show target file/folder lists under each category
        #[arg(short = 'v', long)]
        verbose: bool,
    },
    /// Inspect installed macOS apps (.app) and related ~/Library files
    Apps,
    /// Scan ~/Downloads, ~/Documents, ~/Desktop for 1MB+ duplicate files (SHA-256)
    Duplicates,
    /// View or update persistent configuration (e.g. `lsm-rs config --lang ko`)
    Config {
        /// Persist default UI language (en or ko)
        #[arg(long = "lang", value_parser = ["en", "ko"])]
        lang: Option<String>,
    },
    /// Check for and install a release of lsm-rs from GitHub (latest or specific version)
    Update {
        /// Specific version tag to install or roll back to (e.g. v0.2.1 or 0.2.1)
        #[arg(value_name = "VERSION")]
        version: Option<String>,
        /// Only check if a newer release is available without installing
        #[arg(long)]
        check: bool,
        /// Reinstall even if already on the target/latest version
        #[arg(long)]
        force: bool,
        /// List available release versions on GitHub
        #[arg(short = 'l', long)]
        list: bool,
    },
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
