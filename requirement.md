
build a agent fork cli utility for claude. Between a thread sometimes it feels you want to fork the thread from a point to create a new thread. currently no  ide provide this capability - copilot, zed 


Requirments:
Concept
Native Support: Claude Code actually introduced native session forking via /fork (and claude --resume --fork-session), though it forks from the end of a session rather than letting you slice mid-thread from the terminal.

1. Git worktree integration so each forked conversation automatically spins up an isolated git branch/worktree (preventing file edits in the fork from colliding with your main thread)?
2. A TUI selector for fuzzy-searching message contents across older sessions?


Architecture of the Rust TUI (The Concept)
To build a snappy, single-binary Rust version, three crates handle everything cleanly:

ratatui + crossterm: Renders a 3-pane layout—Left: Session list, Middle: Turn timeline (USER / ASSISTANT / [Tool]), Right: Scrollable full message preview—plus a bottom status bar showing keybindings (Tab switch pane, / fuzzy filter, w toggle git worktree, Enter fork & launch).

nucleo-matcher (from Helix editor): Provides fast, zero-allocation fuzzy filtering across session titles and message contents directly inside the event loop without shelling out to fzf.

std::os::unix::process::CommandExt::exec: Replaces the TUI process directly with claude --resume <new-uuid> (cleanly restoring terminal raw mode first) so Claude Code inherits your TTY with zero wrapper overhead.

1. Project Setup & Cargo.toml
Create a new Cargo project (cargo new claude-fork) and replace Cargo.toml with:

```toml
[package]
name = "claude-fork"
version = "0.1.0"
edition = "2021"

[dependencies]
anyhow = "1.0"
chrono = "0.4"
clap = { version = "4.5", features = ["derive"] }
crossterm = "0.28"
nucleo-matcher = "0.3"
ratatui = "0.29"
serde_json = "1.0"
uuid = { version = "1.11", features = ["v4"] }
```

2. src/main.rs
```rust
use anyhow::{Context, Result};
use chrono::{DateTime, Local};
use clap::Parser;
use crossterm::{
    event::{self, Event, KeyCode, KeyEventKind},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use nucleo_matcher::{
    pattern::{CaseMatching, Normalization, Pattern},
    Config, Matcher, Utf32Str,
};
use ratatui::{
    backend::CrosstermBackend,
    layout::{Constraint, Direction, Layout},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, List, ListItem, ListState, Paragraph, Wrap},
    Terminal,
};
use serde_json::Value;
use std::{
    env,
    fs::{self, File},
    io::{self, BufRead, BufReader, BufWriter, Write},
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    time::SystemTime,
};
use uuid::Uuid;

#[derive(Parser, Debug)]
#[command(name = "claude-fork", about = "Interactive TUI to fork Claude Code sessions mid-thread")]
struct Cli {
    /// Create an isolated git worktree for the forked session
    #[arg(short, long)]
    worktree: bool,

    /// Optional custom name for the git worktree branch
    #[arg(short = 'n', long)]
    name: Option<String>,

    /// Search sessions across all projects on this machine
    #[arg(short, long)]
    all: bool,
}

#[derive(Clone)]
struct Turn {
    line_idx: usize,
    role: String,
    short: String,
    full: String,
}

#[derive(Clone)]
struct Session {
    id: String,
    path: PathBuf,
    project_label: String,
    modified: String,
    mtime: SystemTime,
    turns: Vec<Turn>,
}

#[derive(PartialEq, Clone, Copy)]
enum Pane {
    Sessions,
    Turns,
}

struct App {
    all_sessions: Vec<Session>,
    filtered_indices: Vec<usize>,
    session_state: ListState,
    turn_state: ListState,
    active_pane: Pane,
    search_mode: bool,
    search_query: String,
    use_worktree: bool,
    custom_wt_name: Option<String>,
    preview_scroll: u16,
    matcher: Matcher,
}

impl App {
    fn new(sessions: Vec<Session>, use_worktree: bool, custom_wt_name: Option<String>) -> Self {
        let filtered_indices: Vec<usize> = (0..sessions.len()).collect();
        let mut session_state = ListState::default();
        if !filtered_indices.is_empty() {
            session_state.select(Some(0));
        }
        let mut turn_state = ListState::default();
        turn_state.select(Some(0));

        Self {
            all_sessions: sessions,
            filtered_indices,
            session_state,
            turn_state,
            active_pane: Pane::Sessions,
            search_mode: false,
            search_query: String::new(),
            use_worktree,
            custom_wt_name,
            preview_scroll: 0,
            matcher: Matcher::new(Config::DEFAULT),
        }
    }

    fn apply_filter(&mut self) {
        if self.search_query.is_empty() {
            self.filtered_indices = (0..self.all_sessions.len()).collect();
        } else {
            let pattern = Pattern::parse(
                &self.search_query,
                CaseMatching::Ignore,
                Normalization::Smart,
            );
            let mut scored: Vec<(u32, usize)> = self
                .all_sessions
                .iter()
                .enumerate()
                .filter_map(|(idx, s)| {
                    let haystack_str = format!(
                        "{} {} {}",
                        s.id,
                        s.project_label,
                        s.turns.iter().map(|t| t.short.as_str()).collect::<Vec<_>>().join(" ")
                    );
                    let mut buf = Vec::new();
                    let haystack = Utf32Str::new(&haystack_str, &mut buf);
                    pattern.score(haystack, &mut self.matcher).map(|score| (score, idx))
                })
                .collect();

            scored.sort_by(|a, b| b.0.cmp(&a.0));
            self.filtered_indices = scored.into_iter().map(|(_, idx)| idx).collect();
        }

        if self.filtered_indices.is_empty() {
            self.session_state.select(None);
        } else {
            self.session_state.select(Some(0));
            self.turn_state.select(Some(0));
            self.preview_scroll = 0;
        }
    }

    fn selected_session(&self) -> Option<&Session> {
        let list_idx = self.session_state.selected()?;
        let real_idx = *self.filtered_indices.get(list_idx)?;
        self.all_sessions.get(real_idx)
    }

    fn selected_turn(&self) -> Option<&Turn> {
        let session = self.selected_session()?;
        let t_idx = self.turn_state.selected()?;
        session.turns.get(t_idx)
    }
}

fn encode_project_path(path: &Path) -> String {
    path.to_string_lossy()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

fn extract_text(entry: &Value) -> String {
    let content = &entry["message"]["content"];
    if let Some(s) = content.as_str() {
        return s.to_string();
    }
    if let Some(arr) = content.as_array() {
        let mut parts = Vec::new();
        for block in arr {
            match block["type"].as_str() {
                Some("text") => {
                    if let Some(t) = block["text"].as_str() {
                        parts.push(t.to_string());
                    }
                }
                Some("tool_use") => {
                    let name = block["name"].as_str().unwrap_or("unknown");
                    parts.push(format!("[Tool: {}]", name));
                }
                Some("tool_result") => parts.push("[Tool Result]".to_string()),
                _ => {}
            }
        }
        return parts.join("\n");
    }
    String::new()
}

fn load_session(path: &Path) -> Option<Session> {
    let file = File::open(path).ok()?;
    let reader = BufReader::new(file);
    let mut turns = Vec::new();

    for (idx, line) in reader.lines().enumerate() {
        let Ok(line) = line else { continue };
        if line.trim().is_empty() {
            continue;
        }
        let Ok(entry) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let entry_type = entry["type"].as_str().unwrap_or("");
        if entry_type == "user" || entry_type == "assistant" {
            let full = extract_text(&entry).trim().to_string();
            if full.is_empty() {
                continue;
            }
            let single_line: String = full.split_whitespace().collect::<Vec<_>>().join(" ");
            let short = if single_line.chars().count() > 65 {
                format!("{}...", single_line.chars().take(65).collect::<String>())
            } else {
                single_line
            };
            turns.push(Turn {
                line_idx: idx,
                role: entry_type.to_uppercase(),
                short,
                full,
            });
        }
    }

    if turns.is_empty() {
        return None;
    }

    let meta = fs::metadata(path).ok()?;
    let mtime = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
    let dt: DateTime<Local> = mtime.into();
    let id = path.file_stem()?.to_string_lossy().to_string();
    let project_label = path
        .parent()
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();

    Some(Session {
        id,
        path: path.to_path_buf(),
        project_label,
        modified: dt.format("%m-%d %H:%M").to_string(),
        mtime,
        turns,
    })
}

fn discover_sessions(cwd: &Path, search_all: bool) -> Result<Vec<Session>> {
    let home = env::var("HOME").context("HOME not set")?;
    let projects_dir = PathBuf::from(home).join(".claude").join("projects");
    if !projects_dir.exists() {
        return Ok(Vec::new());
    }

    let encoded_cwd = encode_project_path(&fs::canonicalize(cwd).unwrap_or_else(|_| cwd.to_path_buf()));
    let mut sessions = Vec::new();

    for entry in fs::read_dir(&projects_dir)? {
        let Ok(dir_entry) = entry else { continue };
        let dir_path = dir_entry.path();
        if !dir_path.is_dir() {
            continue;
        }
        let dir_name = dir_entry.file_name().to_string_lossy().to_string();
        if !search_all && !dir_name.starts_with(&encoded_cwd) {
            continue;
        }

        for file_entry in fs::read_dir(&dir_path)? {
            let Ok(f) = file_entry else { continue };
            let f_path = f.path();
            let fname = f.file_name().to_string_lossy().to_string();
            if fname.ends_with(".jsonl")
                && !fname.contains(".superseded-")
                && !fname.contains(".orphaned-")
            {
                if let Some(session) = load_session(&f_path) {
                    sessions.push(session);
                }
            }
        }
    }

    sessions.sort_by(|a, b| b.mtime.cmp(&a.mtime));
    Ok(sessions)
}

fn create_git_worktree(cwd: &Path, custom_name: Option<&str>) -> Result<PathBuf> {
    let out = Command::new("git")
        .args(["rev-parse", "--show-toplevel"])
        .current_dir(cwd)
        .output()
        .context("Failed to execute git")?;

    if !out.status.success() {
        anyhow::bail!("--worktree requires running inside a git repository");
    }

    let repo_root = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
    let wt_name = match custom_name {
        Some(n) => n.to_string(),
        None => format!("fork-{}", &Uuid::new_v4().to_string()[..6]),
    };

    let wt_dir = repo_root.join(".claude").join("worktrees").join(&wt_name);
    let branch = format!("fork/{}", wt_name);
    fs::create_dir_all(wt_dir.parent().unwrap())?;

    let add = Command::new("git")
        .args([
            "worktree",
            "add",
            "-b",
            &branch,
            wt_dir.to_str().unwrap(),
            "HEAD",
        ])
        .current_dir(&repo_root)
        .output()?;

    if !add.status.success() {
        anyhow::bail!("git worktree add failed: {}", String::from_utf8_lossy(&add.stderr));
    }

    Ok(wt_dir)
}

fn write_forked_session(source_path: &Path, cutoff_line: usize, target_cwd: &Path) -> Result<String> {
    let home = env::var("HOME")?;
    let canonical_target = fs::canonicalize(target_cwd).unwrap_or_else(|_| target_cwd.to_path_buf());
    let encoded_target = encode_project_path(&canonical_target);
    let target_dir = PathBuf::from(home).join(".claude").join("projects").join(encoded_target);
    fs::create_dir_all(&target_dir)?;

    let new_id = Uuid::new_v4().to_string();
    let target_file = target_dir.join(format!("{}.jsonl", new_id));
    let target_cwd_str = canonical_target.to_string_lossy().to_string();

    let src = BufReader::new(File::open(source_path)?);
    let mut dst = BufWriter::new(File::create(&target_file)?);

    for (idx, line) in src.lines().enumerate() {
        if idx > cutoff_line {
            break;
        }
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        if let Ok(mut json) = serde_json::from_str::<Value>(&line) {
            if json.get("sessionId").is_some() {
                json["sessionId"] = Value::String(new_id.clone());
            }
            if json.get("cwd").is_some() {
                json["cwd"] = Value::String(target_cwd_str.clone());
            }
            writeln!(dst, "{}", serde_json::to_string(&json)?)?;
        } else {
            writeln!(dst, "{}", line)?;
        }
    }

    dst.flush()?;
    Ok(new_id)
}

fn run_tui(terminal: &mut Terminal<CrosstermBackend<io::Stdout>>, app: &mut App) -> Result<Option<(PathBuf, usize)>> {
    loop {
        terminal.draw(|f| {
            let root = Layout::default()
                .direction(Direction::Vertical)
                .constraints([Constraint::Min(3), Constraint::Length(3)])
                .split(f.area());

            let panes = Layout::default()
                .direction(Direction::Horizontal)
                .constraints([
                    Constraint::Percentage(30),
                    Constraint::Percentage(32),
                    Constraint::Percentage(38),
                ])
                .split(root[0]);

            // Pane 1: Sessions
            let session_items: Vec<ListItem> = app
                .filtered_indices
                .iter()
                .map(|&idx| {
                    let s = &app.all_sessions[idx];
                    let first = s.turns.first().map(|t| t.short.as_str()).unwrap_or("");
                    ListItem::new(Line::from(vec![
                        Span::styled(format!("{} ", s.modified), Style::default().fg(Color::DarkGray)),
                        Span::styled(format!("({}) ", s.turns.len()), Style::default().fg(Color::Cyan)),
                        Span::raw(first),
                    ]))
                })
                .collect();

            let s_border = if app.active_pane == Pane::Sessions { Color::Green } else { Color::DarkGray };
            let s_list = List::new(session_items)
                .block(
                    Block::default()
                        .title(format!(" Sessions ({}) ", app.filtered_indices.len()))
                        .borders(Borders::ALL)
                        .border_style(Style::default().fg(s_border)),
                )
                .highlight_style(Style::default().bg(Color::DarkGray).add_modifier(Modifier::BOLD));
            f.render_stateful_widget(s_list, panes[0], &mut app.session_state);

            // Pane 2: Turns
            let turn_items: Vec<ListItem> = app
                .selected_session()
                .map(|s| {
                    s.turns
                        .iter()
                        .enumerate()
                        .map(|(i, t)| {
                            let role_color = if t.role == "USER" { Color::Yellow } else { Color::Magenta };
                            ListItem::new(Line::from(vec![
                                Span::styled(format!("[{:02}] ", i), Style::default().fg(Color::DarkGray)),
                                Span::styled(format!("{:<4} ", &t.role[..4]), Style::default().fg(role_color)),
                                Span::raw(&t.short),
                            ]))
                        })
                        .collect()
                })
                .unwrap_or_default();

            let t_border = if app.active_pane == Pane::Turns { Color::Green } else { Color::DarkGray };
            let t_list = List::new(turn_items)
                .block(
                    Block::default()
                        .title(" Fork Cutoff Turn ")
                        .borders(Borders::ALL)
                        .border_style(Style::default().fg(t_border)),
                )
                .highlight_style(Style::default().bg(Color::DarkGray).add_modifier(Modifier::BOLD));
            f.render_stateful_widget(t_list, panes[1], &mut app.turn_state);

            // Pane 3: Full Turn Preview
            let preview_text = app
                .selected_turn()
                .map(|t| format!("[{}]\n\n{}", t.role, t.full))
                .unwrap_or_else(|| "No turn selected".to_string());

            let preview = Paragraph::new(preview_text)
                .block(Block::default().title(" Turn Preview (PgUp/PgDn) ").borders(Borders::ALL))
                .wrap(Wrap { trim: false })
                .scroll((app.preview_scroll, 0));
            f.render_widget(preview, panes[2]);

            // Footer Bar
            let wt_badge = if app.use_worktree {
                Span::styled(" [Worktree: ON] ", Style::default().fg(Color::Black).bg(Color::Green))
            } else {
                Span::styled(" [Worktree: OFF] ", Style::default().fg(Color::DarkGray))
            };

            let footer_line = if app.search_mode {
                Line::from(vec![
                    Span::styled(" / ", Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD)),
                    Span::raw(&app.search_query),
                    Span::styled("█", Style::default().fg(Color::Yellow)),
                ])
            } else {
                Line::from(vec![
                    wt_badge,
                    Span::raw("  Tab/←→: Pane | ↑↓: Move | /: Search | w: Toggle Worktree | Enter: Fork & Launch | q: Quit"),
                ])
            };

            let footer = Paragraph::new(footer_line).block(Block::default().borders(Borders::ALL));
            f.render_widget(footer, root[1]);
        })?;

        if let Event::Key(key) = event::read()? {
            if key.kind != KeyEventKind::Press {
                continue;
            }

            if app.search_mode {
                match key.code {
                    KeyCode::Esc | KeyCode::Enter => app.search_mode = false,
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

            match key.code {
                KeyCode::Char('q') | KeyCode::Esc => return Ok(None),
                KeyCode::Char('/') => app.search_mode = true,
                KeyCode::Char('w') => app.use_worktree = !app.use_worktree,
                KeyCode::Tab | KeyCode::Right | KeyCode::Left => {
                    app.active_pane = match app.active_pane {
                        Pane::Sessions => Pane::Turns,
                        Pane::Turns => Pane::Sessions,
                    };
                }
                KeyCode::PageDown => app.preview_scroll = app.preview_scroll.saturating_add(5),
                KeyCode::PageUp => app.preview_scroll = app.preview_scroll.saturating_sub(5),
                KeyCode::Down | KeyCode::Char('j') => match app.active_pane {
                    Pane::Sessions => {
                        if !app.filtered_indices.is_empty() {
                            let next = (app.session_state.selected().unwrap_or(0) + 1) % app.filtered_indices.len();
                            app.session_state.select(Some(next));
                            app.turn_state.select(Some(0));
                            app.preview_scroll = 0;
                        }
                    }
                    Pane::Turns => {
                        if let Some(s) = app.selected_session() {
                            let next = (app.turn_state.selected().unwrap_or(0) + 1) % s.turns.len();
                            app.turn_state.select(Some(next));
                            app.preview_scroll = 0;
                        }
                    }
                },
                KeyCode::Up | KeyCode::Char('k') => match app.active_pane {
                    Pane::Sessions => {
                        if !app.filtered_indices.is_empty() {
                            let len = app.filtered_indices.len();
                            let prev = (app.session_state.selected().unwrap_or(0) + len - 1) % len;
                            app.session_state.select(Some(prev));
                            app.turn_state.select(Some(0));
                            app.preview_scroll = 0;
                        }
                    }
                    Pane::Turns => {
                        if let Some(s) = app.selected_session() {
                            let len = s.turns.len();
                            let prev = (app.turn_state.selected().unwrap_or(0) + len - 1) % len;
                            app.turn_state.select(Some(prev));
                            app.preview_scroll = 0;
                        }
                    }
                },
                KeyCode::Enter => {
                    if app.active_pane == Pane::Sessions {
                        app.active_pane = Pane::Turns;
                    } else if let (Some(session), Some(turn)) = (app.selected_session(), app.selected_turn()) {
                        return Ok(Some((session.path.clone(), turn.line_idx)));
                    }
                }
                _ => {}
            }
        }
    }
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let cwd = env::current_dir()?;
    let sessions = discover_sessions(&cwd, cli.all)?;

    if sessions.is_empty() {
        eprintln!("No Claude Code sessions found.");
        std::process::exit(1);
    }

    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let mut app = App::new(sessions, cli.worktree, cli.name);
    let selection = run_tui(&mut terminal, &mut app);

    // Always restore terminal state before printing or exec-ing claude
    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;

    let Some((session_path, cutoff_line)) = selection? else {
        return Ok(());
    };

    let target_cwd = if app.use_worktree {
        let wt = create_git_worktree(&cwd, app.custom_wt_name.as_deref())?;
        println!("Created git worktree: {}", wt.display());
        wt
    } else {
        cwd
    };

    let new_id = write_forked_session(&session_path, cutoff_line, &target_cwd)?;
    println!("Forked session -> {}", new_id);

    env::set_current_dir(&target_cwd)?;
    let err = Command::new("claude").args(["--resume", &new_id]).exec();
    Err(err.into())
}
```

3. Build & Install

```bash
cargo build --release
cp target/release/claude-fork ~/.local/bin/
```

Controls inside the TUI:

/: Fuzzy-search across all session messages in real time (nucleo-matcher).

Tab / ← → / Enter: Jump between the Sessions pane and Fork Cutoff Turn pane.

w: Toggle isolated git worktree creation on/off live in the status bar before pressing Enter to launch.

PgUp / PgDn: Scroll long assistant responses or tool outputs in the right preview pane.
