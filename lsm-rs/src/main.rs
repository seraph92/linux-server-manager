// lsm-rs 진입점: CLI 파싱, 스냅샷/서브커맨드 실행 및 풀스크린 TUI 이벤트 루프
mod app;
mod cleanup;
mod cli;
mod duplicates;
mod i18n;
mod snapshot;
mod sudo;
mod sys;
mod tabs;
mod ui;
mod uninstaller;
mod updater;

use std::io::{self, Write};
use std::time::Duration;

use clap::Parser;
use crossterm::event::{self, DisableMouseCapture, Event};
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

    let cfg_lang = i18n::load_lang_from_config();
    let active_lang = cli
        .lang
        .as_deref()
        .and_then(i18n::Lang::from_str_code)
        .unwrap_or(cfg_lang);
    i18n::set_current_lang(active_lang);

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

fn enable_sgr_mouse() -> io::Result<()> {
    // 1000h(클릭+휠) + 1006h(SGR)만 활성화 (1003h 이동 폭주 및 1015h 충돌 방지)
    let mut out = io::stdout();
    out.write_all(b"\x1b[?1000h\x1b[?1006h")?;
    out.flush()
}

fn disable_sgr_mouse() {
    let mut out = io::stdout();
    let _ = out.write_all(b"\x1b[?1000l\x1b[?1006l");
    let _ = out.flush();
}

fn restore_terminal() {
    disable_sgr_mouse();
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
    execute!(stdout, EnterAlternateScreen)?;
    enable_sgr_mouse()?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let mut app = App::new(start_tab);

    while app.running {
        app.periodic_tick();
        terminal.draw(|f| ui::draw_ui(f, &mut app))?;

        if event::poll(Duration::from_millis(200))? {
            loop {
                match event::read()? {
                    Event::Key(key) => {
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
                if !app.running || !event::poll(Duration::ZERO)? {
                    break;
                }
            }
        }
    }

    app.sudo.clear();
    restore_terminal();
    terminal.show_cursor()?;
    Ok(())
}
