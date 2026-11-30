//! TUI entry point, terminal guard, and event loop.

pub mod app;
pub mod render;

use std::io;

use crossterm::{
    event::{self, Event, KeyCode, KeyEventKind},
    execute,
    terminal::{
        EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
    },
};
use ratatui::{Terminal, backend::CrosstermBackend};
use uuid::Uuid;

use crate::{
    fork::Cutoff,
    tui::app::{App, Pane},
};

// ---------------------------------------------------------------------------
// Terminal guard — restores the terminal on drop and on panic.
// ---------------------------------------------------------------------------

pub struct TerminalGuard;

impl TerminalGuard {
    pub fn new() -> io::Result<(Self, Terminal<CrosstermBackend<io::Stdout>>)> {
        enable_raw_mode()?;
        let mut stdout = io::stdout();
        execute!(stdout, EnterAlternateScreen)?;
        let backend = CrosstermBackend::new(io::stdout());
        let terminal = Terminal::new(backend)?;

        // Install a panic hook that restores the terminal before printing.
        let prev = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let _ = disable_raw_mode();
            let _ = execute!(io::stdout(), LeaveAlternateScreen);
            let _ = io::Write::flush(&mut io::stdout());
            prev(info);
        }));

        Ok((Self, terminal))
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(io::stdout(), LeaveAlternateScreen);
        let _ = io::Write::flush(&mut io::stdout());
    }
}

// ---------------------------------------------------------------------------
// Result returned from the TUI
// ---------------------------------------------------------------------------

pub struct ForkTarget {
    pub session_path: std::path::PathBuf,
    pub session_id: String,
    pub turn_uuid: Uuid,
    pub cutoff: Cutoff,
    pub use_worktree: bool,
    pub restore_git_state: bool,
}

// ---------------------------------------------------------------------------
// Main event loop
// ---------------------------------------------------------------------------

pub fn run(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    app: &mut App,
    session_rx: Option<std::sync::mpsc::Receiver<crate::session::Session>>,
) -> anyhow::Result<Option<ForkTarget>> {
    loop {
        // --- drain background session stream ---
        if let Some(rx) = &session_rx {
            while let Ok(session) = rx.try_recv() {
                app.push_session(session);
            }
        }

        // --- render ---
        terminal.draw(|f| render::draw(f, app))?;

        // --- events (10 ms timeout so we can poll the channel) ---
        if !event::poll(std::time::Duration::from_millis(10))? {
            continue;
        }

        if let Event::Key(key) = event::read()? {
            if key.kind != KeyEventKind::Press {
                continue;
            }

            // --- search mode ---
            if app.search_mode {
                match key.code {
                    KeyCode::Esc | KeyCode::Enter => {
                        app.search_mode = false;
                    }
                    KeyCode::Backspace => {
                        app.search_query.pop();
                        app.apply_filter();
                    }
                    KeyCode::Char(c) => {
                        app.search_query.push(c);
                        app.apply_filter();
                    }
                    _ => {}
                }
                continue;
            }

            // --- normal mode ---
            match key.code {
                // Quit
                KeyCode::Char('q') | KeyCode::Esc => return Ok(None),

                // Enter search
                KeyCode::Char('/') => {
                    app.search_mode = true;
                }

                // Toggle worktree
                KeyCode::Char('w') => {
                    app.use_worktree = !app.use_worktree;
                    app.worktree_error = None;
                    // restore_git_state requires worktree; disable if worktree turned off.
                    if !app.use_worktree {
                        app.restore_git_state = false;
                    }
                }

                // Toggle git state restore (only valid with worktree)
                KeyCode::Char('t') => {
                    if app.use_worktree {
                        app.restore_git_state = !app.restore_git_state;
                    }
                }

                // Toggle inclusive / exclusive cutoff
                KeyCode::Char('b') => {
                    app.cutoff = match app.cutoff {
                        Cutoff::Inclusive => Cutoff::Exclusive,
                        Cutoff::Exclusive => Cutoff::Inclusive,
                    };
                }

                // Switch pane
                KeyCode::Tab | KeyCode::Right => {
                    app.active_pane = match app.active_pane {
                        Pane::Sessions => Pane::Turns,
                        Pane::Turns => Pane::Sessions,
                    };
                }
                KeyCode::Left => {
                    app.active_pane = match app.active_pane {
                        Pane::Turns => Pane::Sessions,
                        Pane::Sessions => Pane::Turns,
                    };
                }

                // Scroll preview
                KeyCode::PageDown => app.scroll_preview(5),
                KeyCode::PageUp => app.scroll_preview(-5),

                // Move down
                KeyCode::Down | KeyCode::Char('j') => match app.active_pane {
                    Pane::Sessions => app.move_session(1),
                    Pane::Turns => app.move_turn(1),
                },

                // Move up
                KeyCode::Up | KeyCode::Char('k') => match app.active_pane {
                    Pane::Sessions => app.move_session(-1),
                    Pane::Turns => app.move_turn(-1),
                },

                // Confirm / navigate
                KeyCode::Enter => {
                    if app.active_pane == Pane::Sessions {
                        app.active_pane = Pane::Turns;
                    } else {
                        // Worktree mode: validate git repo before accepting.
                        // Use the session's own project path (supports --all).
                        if app.use_worktree {
                            let check_dir = app
                                .selected_session()
                                .and_then(|s| s.project_cwd.clone())
                                .unwrap_or_else(|| {
                                    std::env::current_dir().unwrap_or_default()
                                });
                            if crate::worktree::is_dirty(&check_dir) {
                                app.dirty_warning = true;
                            }
                            let git_ok = std::process::Command::new("git")
                                .args(["rev-parse", "--show-toplevel"])
                                .current_dir(&check_dir)
                                .output()
                                .map(|o| o.status.success())
                                .unwrap_or(false);
                            if !git_ok {
                                app.worktree_error =
                                    Some("not a git repo — toggle w to disable".into());
                                continue;
                            }
                        }

                        if let Some(uuid) = app.selected_turn_uuid()
                            && let Some(session) = app.selected_session()
                        {
                            return Ok(Some(ForkTarget {
                                session_path: session.path.clone(),
                                session_id: session.id.clone(),
                                turn_uuid: uuid,
                                cutoff: app.cutoff,
                                use_worktree: app.use_worktree,
                                restore_git_state: app.restore_git_state,
                            }));
                        }
                        // Not selectable (compaction boundary) — do nothing.
                    }
                }

                _ => {}
            }
        }
    }
}
