//! Discover Claude Code session files on disk.
//!
//! Claude Code stores sessions in `~/.claude/projects/<encoded-cwd>/<uuid>.jsonl`.
//! The directory name is the absolute cwd with every non-alphanumeric character
//! replaced by `-`, matching Claude Code's own encoding.
//!
//! **Default**: only the directory for the exact cwd is scanned.
//! **`--all`**: every directory under `~/.claude/projects/` is scanned.

use std::{
    path::{Path, PathBuf},
    sync::mpsc,
    thread,
};

use crate::{
    error::SessionError,
    session::{load::load_session, Session},
};

/// Encode a filesystem path the same way Claude Code does.
pub fn encode_project_path(path: &Path) -> String {
    path.to_string_lossy()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

/// Synchronously discover and load sessions.
///
/// Sessions are returned sorted newest-first by mtime.
pub fn discover_sessions(cwd: &Path, all: bool) -> Result<Vec<Session>, SessionError> {
    let projects_dir = projects_dir()?;
    if !projects_dir.exists() {
        return Ok(Vec::new());
    }

    let encoded_cwd = encode_project_path(
        &std::fs::canonicalize(cwd).unwrap_or_else(|_| cwd.to_path_buf()),
    );

    let mut sessions = Vec::new();

    for dir_entry in std::fs::read_dir(&projects_dir)
        .map_err(|e| SessionError::Io(projects_dir.clone(), e))?
    {
        let dir_entry = match dir_entry {
            Ok(d) => d,
            Err(_) => continue,
        };
        let dir_path = dir_entry.path();
        if !dir_path.is_dir() {
            continue;
        }

        if !all {
            let dir_name = dir_entry.file_name().to_string_lossy().into_owned();
            if dir_name != encoded_cwd {
                continue;
            }
        }

        for file_entry in std::fs::read_dir(&dir_path)
            .map_err(|e| SessionError::Io(dir_path.clone(), e))?
        {
            let file_entry = match file_entry {
                Ok(f) => f,
                Err(_) => continue,
            };
            let f_path = file_entry.path();
            let fname = file_entry.file_name().to_string_lossy().into_owned();

            if !fname.ends_with(".jsonl")
                || fname.contains(".superseded-")
                || fname.contains(".orphaned-")
            {
                continue;
            }

            match load_session(&f_path) {
                Ok(Some(s)) => sessions.push(s),
                Ok(None) => {}
                Err(_) => {} // skip unreadable files
            }
        }
    }

    sessions.sort_by(|a, b| b.mtime.cmp(&a.mtime));
    Ok(sessions)
}

/// Background streaming variant.
///
/// Spawns a thread that sends `Session` values over an `mpsc` channel as
/// they are loaded.  The caller receives them and can display them
/// incrementally in the TUI.
///
/// Returns the receiver end of the channel.
pub fn discover_sessions_async(
    cwd: PathBuf,
    all: bool,
) -> mpsc::Receiver<Session> {
    let (tx, rx) = mpsc::channel();

    thread::spawn(move || {
        let projects_dir = match projects_dir() {
            Ok(p) => p,
            Err(_) => return,
        };
        if !projects_dir.exists() {
            return;
        }

        let encoded_cwd = encode_project_path(
            &std::fs::canonicalize(&cwd).unwrap_or_else(|_| cwd.clone()),
        );

        let dir_iter = match std::fs::read_dir(&projects_dir) {
            Ok(it) => it,
            Err(_) => return,
        };

        // Collect project dirs so we can sort by mtime before yielding.
        let mut project_dirs: Vec<PathBuf> = Vec::new();
        for entry in dir_iter.flatten() {
            let p = entry.path();
            if !p.is_dir() {
                continue;
            }
            if !all {
                let name = entry.file_name().to_string_lossy().into_owned();
                if name != encoded_cwd {
                    continue;
                }
            }
            project_dirs.push(p);
        }

        // Gather and sort session files newest-first.
        let mut files: Vec<(std::time::SystemTime, PathBuf)> = Vec::new();
        for dir in &project_dirs {
            if let Ok(entries) = std::fs::read_dir(dir) {
                for entry in entries.flatten() {
                    let fname = entry.file_name().to_string_lossy().into_owned();
                    if !fname.ends_with(".jsonl")
                        || fname.contains(".superseded-")
                        || fname.contains(".orphaned-")
                    {
                        continue;
                    }
                    let mtime = entry
                        .metadata()
                        .ok()
                        .and_then(|m| m.modified().ok())
                        .unwrap_or(std::time::SystemTime::UNIX_EPOCH);
                    files.push((mtime, entry.path()));
                }
            }
        }
        files.sort_by(|a, b| b.0.cmp(&a.0));

        for (_, path) in files {
            if let Ok(Some(session)) = load_session(&path)
                && tx.send(session).is_err()
            {
                break; // receiver dropped
            }
        }
    });

    rx
}

fn projects_dir() -> Result<PathBuf, SessionError> {
    let home = std::env::var("HOME").map_err(|_| SessionError::HomeNotSet)?;
    Ok(PathBuf::from(home).join(".claude").join("projects"))
}
