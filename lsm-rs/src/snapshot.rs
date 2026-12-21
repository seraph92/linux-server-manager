// 비대화형 --snapshot 모드 및 CLI 서브커맨드 표준 출력 렌더링 모듈
use crate::cli::SubCmd;
use crate::sudo::SudoManager;
use crate::tabs::docker::DockerTab;
use crate::tabs::hardware::{build_system_hw_report, HardwareTab};
use crate::tabs::logs::LogsTab;
use crate::tabs::network::NetworkTab;
use crate::tabs::overview::{build_cpu_detail_report, OverviewTab};
use crate::tabs::packages::PackagesTab;
use crate::tabs::scheduler::SchedulerTab;
use crate::tabs::security::SecurityTab;
use crate::tabs::services::ServicesTab;
use crate::tabs::storage::StorageTab;
use crate::tabs::Tab;

/// 지정한 탭의 스냅샷을 표준 출력으로 1회 출력
pub fn run_tab_snapshot(tab: Tab) {
    let mut sudo = SudoManager::new();
    let lines = match tab {
        Tab::Overview => OverviewTab::new().snapshot_lines(),
        Tab::Services => ServicesTab::new().snapshot_lines(),
        Tab::Logs => LogsTab::new().snapshot_lines(&mut sudo),
        Tab::Network => NetworkTab::new().snapshot_lines(&mut sudo),
        Tab::Docker => DockerTab::new().snapshot_lines(&mut sudo),
        Tab::Packages => PackagesTab::new().snapshot_lines(),
        Tab::Security => SecurityTab::new().snapshot_lines(),
        Tab::Storage => StorageTab::new().snapshot_lines(&mut sudo),
        Tab::Scheduler => SchedulerTab::new().snapshot_lines(),
        Tab::Hardware => HardwareTab::new().snapshot_lines(),
    };
    for line in lines {
        println!("{}", line);
    }
}

/// CLI 서브커맨드 실행
pub fn run_subcommand(cmd: SubCmd) {
    match cmd {
        SubCmd::Status => run_tab_snapshot(Tab::Overview),
        SubCmd::Ports => run_tab_snapshot(Tab::Network),
        SubCmd::Pkg => run_tab_snapshot(Tab::Packages),
        SubCmd::Audit => run_tab_snapshot(Tab::Security),
        SubCmd::Storage => run_tab_snapshot(Tab::Storage),
        SubCmd::Cron => run_tab_snapshot(Tab::Scheduler),
        SubCmd::Hw => run_tab_snapshot(Tab::Hardware),
        SubCmd::Cpu => println!("{}", build_cpu_detail_report()),
        SubCmd::Sysinfo => {
            let mut sudo = SudoManager::new();
            println!("{}", build_system_hw_report(&mut sudo));
        }
        SubCmd::Clean { dry_run, verbose } => crate::cleanup::run_clean_cli(dry_run, verbose),
        SubCmd::Apps => crate::uninstaller::run_apps_cli(),
        SubCmd::Duplicates => crate::duplicates::run_duplicates_cli(),
        SubCmd::Update {
            check,
            force,
            version,
            list,
        } => crate::updater::run_update_cli(check, force, version, list),
        SubCmd::Config { lang } => {
            if let Some(code) = lang {
                if let Some(l) = crate::i18n::Lang::from_str_code(&code) {
                    crate::i18n::set_current_lang(l);
                    match crate::i18n::save_lang_to_config(l) {
                        Ok(_) => println!("Saved default language: {}", l.display_name()),
                        Err(e) => eprintln!("Failed to save config: {}", e),
                    }
                }
            } else {
                let cur = crate::i18n::current_lang();
                println!("Current language : {}", cur.display_name());
                if let Some(p) = crate::i18n::config_file_path() {
                    println!("Config file      : {}", p.display());
                }
            }
        }
    }
}
