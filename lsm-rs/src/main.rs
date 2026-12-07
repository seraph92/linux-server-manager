// lsm-rs 진입점: CLI 파싱, 스냅샷/서브커맨드 실행 및 풀스크린 TUI 이벤트 루프
mod app;
mod cleanup;
mod cli;
mod duplicates;
mod snapshot;
mod sudo;
mod sys;
mod tabs;
mod ui;
mod uninstaller;

use std::io;
use std::time::Duration;

use clap::Parser;
use crossterm::event::{self, DisableMouseCapture, EnableMouseCapture, Event};
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use ratatui::backend::CrosstermBackend;
use ratatui::Terminal;

use crate::app::App;
use crate::cli::Cli;
use crate::tabs::Tab;

fn main() -> io::Result<()> {
    let cli = Cli::parse();

    if let Some(sub) = cli.command {
        snapshot::run_subcommand(sub);
        return Ok(());
    }

    let start_tab = Tab::from_digit(cli.tab).unwrap_or(Tab::Overview);
    if cli.snapshot {
        snapshot::run_tab_snapshot(start_tab);
        return Ok(());
    }

    run_tui(start_tab)
}

fn restore_terminal() {
    let _ = disable_raw_mode();
    let _ = execute!(io::stdout(), DisableMouseCapture, LeaveAlternateScreen);
}

fn run_tui(start_tab: Tab) -> io::Result<()> {
    // 패닉 발생 시에도 터미널 상태 및 마우스 캡처를 안전하게 복원
    let orig_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        restore_terminal();
        orig_hook(info);
    }));

    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen, EnableMouseCapture)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let mut app = App::new(start_tab);

    while app.running {
        app.periodic_tick();
        terminal.draw(|f| ui::draw_ui(f, &mut app))?;

        if event::poll(Duration::from_millis(200))? {
            match event::read()? {
                Event::Key(key) => {
                    // Windows 호환성 및 중복 Press 방지를 위해 Press 이벤트만 처리
                    if key.kind == crossterm::event::KeyEventKind::Press {
                        app.handle_key(key, &mut terminal);
                    }
                }
                Event::Mouse(mouse) => {
                    app.handle_mouse(mouse, &mut terminal);
                }
                Event::Resize(_, _) => {}
                _ => {}
            }
        }
    }

    app.sudo.clear();
    restore_terminal();
    terminal.show_cursor()?;
    Ok(())
}
