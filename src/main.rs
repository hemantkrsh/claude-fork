//! `claude-fork` binary entry point.
//!
//! Parses CLI arguments, runs the TUI, executes the fork, and replaces the
//! process with `claude --resume <new-id>`.

use std::{env, path::PathBuf, process::Command};

use anyhow::{Context, Result, bail};
use clap::Parser;

use claude_fork::{
    fork::fork_session,
    session::discover_sessions_async,
    tui::{TerminalGuard, app::App, run},
    worktree::{create_worktree, git_sha_before},
};

// ---------------------------------------------------------------------------
// CLI
// ---------------------------------------------------------------------------

#[derive(Parser, Debug)]
#[command(
    name = "claude-fork",
    about = "Interactive TUI to fork Claude Code sessions mid-thread"
)]
struct Cli {
    /// Create an isolated git worktree for the forked session.
    #[arg(short, long)]
    worktree: bool,

    /// Custom name for the git worktree branch (implies --worktree).
    #[arg(short = 'n', long, value_name = "NAME")]
    name: Option<String>,

    /// Search sessions across all projects on this machine.
    #[arg(short, long)]
    all: bool,

    /// Path to the claude binary.
    #[arg(long, env = "CLAUDE_BIN", default_value = "claude")]
    claude_bin: String,

    /// Print the resume command without launching claude.
    #[arg(long)]
    dry_run: bool,

    /// Extra arguments passed through to `claude --resume <id> [ARGS...]`.
    #[arg(last = true, value_name = "ARGS")]
    claude_args: Vec<String>,
}

// ---------------------------------------------------------------------------
// main
// ---------------------------------------------------------------------------

fn main() -> Result<()> {
    let cli = Cli::parse();
    let cwd = env::current_dir().context("cannot determine current directory")?;

    // Worktree flag implied by --name.
    let use_worktree = cli.worktree || cli.name.is_some();

    // --- start background session loading ---
    let session_rx = discover_sessions_async(cwd.clone(), cli.all);

    // --- run TUI ---
    let (_guard, mut terminal) =
        TerminalGuard::new().context("failed to initialise terminal")?;

    let mut app = App::new(Vec::new(), use_worktree, cli.name.clone());

    // Wait for at least one session before opening the TUI.
    // This prevents a flash of "no sessions" on fast machines.
    if let Ok(first) = session_rx.recv() {
        app.push_session(first);
    } else {
        drop(_guard);
        eprintln!("No Claude Code sessions found for this directory.");
        eprintln!("Run with --all to search all projects.");
        std::process::exit(1);
    }

    let selection = run(&mut terminal, &mut app, Some(session_rx))?;

    // TerminalGuard restores the terminal on drop — do it now before printing.
    drop(_guard);

    let Some(target) = selection else {
        return Ok(());
    };

    // Use the TUI's final worktree toggle state (user may have pressed w to
    // enable/disable it, overriding the CLI default).
    let use_worktree = target.use_worktree;

    // --- reload session to get turn timestamp for git restore ---
    let session = claude_fork::session::load_session(&target.session_path)
        .context("failed to reload session")?
        .context("session became empty")?;

    // When using --all the shell cwd may differ from the session's project.
    // Use the project path recorded in the session for all git operations.
    let project_cwd = session
        .project_cwd
        .as_deref()
        .unwrap_or(&cwd);

    // Resolve git SHA if the user asked for git state restore.
    let git_sha: Option<String> = if use_worktree && target.restore_git_state {
        let ts = session
            .turns
            .iter()
            .find(|t| t.uuid == target.turn_uuid)
            .and_then(|t| t.timestamp.as_deref());
        match ts {
            Some(timestamp) => {
                let sha = git_sha_before(project_cwd, timestamp);
                if sha.is_none() {
                    eprintln!("Warning: could not find a git commit before the selected turn's timestamp — using HEAD.");
                }
                sha
            }
            None => {
                eprintln!("Warning: selected turn has no timestamp — using HEAD for git state.");
                None
            }
        }
    } else {
        None
    };

    // --- determine target cwd ---
    let target_cwd: PathBuf = if use_worktree {
        let result = create_worktree(project_cwd, cli.name.as_deref(), git_sha.as_deref())
            .context("failed to create git worktree")?;

        if result.was_dirty {
            eprintln!(
                "Warning: working tree has uncommitted changes — they were not copied to the worktree."
            );
        }
        println!("Created git worktree: {}", result.path.display());
        println!("Branch: {}", result.branch);
        if let Some(sha) = &git_sha {
            println!("Restored to commit: {}", &sha[..sha.len().min(12)]);
        }
        result.path
    } else {
        project_cwd.to_path_buf()
    };

    let new_id = fork_session(&session, target.turn_uuid, target.cutoff, &target_cwd)
        .context("failed to write forked session")?;

    println!("Forked session: {}", new_id);

    // --- launch claude ---
    let mut args = vec!["--resume".to_string(), new_id.to_string()];
    args.extend(cli.claude_args);

    if cli.dry_run {
        println!("Dry run — would exec: {} {}", cli.claude_bin, args.join(" "));
        return Ok(());
    }

    env::set_current_dir(&target_cwd)
        .context("failed to change into target directory")?;

    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let err = Command::new(&cli.claude_bin).args(&args).exec();
        // exec() only returns on error.
        bail!("failed to exec {}: {}", cli.claude_bin, err);
    }

    #[cfg(not(unix))]
    {
        let status = Command::new(&cli.claude_bin)
            .args(&args)
            .status()
            .with_context(|| format!("failed to run {}", cli.claude_bin))?;
        std::process::exit(status.code().unwrap_or(1));
    }
}
