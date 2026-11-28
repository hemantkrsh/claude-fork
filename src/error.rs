//! Domain error types.  Only `thiserror` — no `anyhow` in this module.

use std::path::PathBuf;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum SessionError {
    #[error("cannot read {0}: {1}")]
    Io(PathBuf, #[source] std::io::Error),

    #[error("invalid session path: {0}")]
    InvalidPath(PathBuf),

    #[error("HOME environment variable not set")]
    HomeNotSet,
}

#[derive(Debug, Error)]
pub enum ForkError {
    #[error("session has no selectable turns")]
    NoSelectableTurns,

    #[error("turn UUID {0} not found in session")]
    TurnNotFound(uuid::Uuid),

    #[error("cannot write fork: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON error while rewriting entry: {0}")]
    Json(#[from] serde_json::Error),

    #[error("HOME environment variable not set")]
    HomeNotSet,
}

#[derive(Debug, Error)]
pub enum WorktreeError {
    #[error("not inside a git repository")]
    NotAGitRepo,

    #[error("git command failed: {0}")]
    GitFailed(String),

    #[error("cannot create worktree directory: {0}")]
    Io(#[from] std::io::Error),

    #[error("branch fork/{0} already exists after {1} retries")]
    NameExhausted(String, u32),
}
