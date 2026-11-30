//! Session model — the parsed, display-ready representation of a Claude Code
//! session file.

pub mod discover;
pub mod entry;
pub mod load;

use std::{path::PathBuf, time::SystemTime};
use uuid::Uuid;

// ---------------------------------------------------------------------------
// Public re-exports
// ---------------------------------------------------------------------------

pub use discover::{discover_sessions, discover_sessions_async, encode_project_path};
pub use load::load_session;

// ---------------------------------------------------------------------------
// Types
// ---------------------------------------------------------------------------

/// A Claude Code session, ready for display and forking.
#[derive(Debug, Clone)]
pub struct Session {
    /// UUID string from the filename.
    pub id: String,
    /// Absolute path to the `.jsonl` file.
    pub path: PathBuf,
    /// Encoded directory name (the last path component of the project dir).
    pub project_label: String,
    /// AI-generated title if present.
    pub ai_title: Option<String>,
    /// Human-readable last-modified timestamp.
    pub modified: String,
    /// Raw mtime for sorting.
    pub mtime: SystemTime,
    /// Ordered (root-first) active-chain turns for display.
    pub turns: Vec<Turn>,
    /// Ordered (root-first) active-chain UUIDs for the fork writer.
    pub chain_uuids: Vec<Uuid>,
    /// Raw lines from the JSONL file, for the fork writer.
    pub raw_lines: Vec<String>,
    /// The project directory this session belongs to (from the `cwd` field of
    /// its entries).  Used to target the correct git repo when forking with
    /// `--all` from an unrelated directory.
    pub project_cwd: Option<PathBuf>,
}

impl Session {
    /// The label shown in the session list pane.
    pub fn display_title(&self) -> &str {
        if let Some(title) = &self.ai_title {
            title
        } else if let Some(first) = self.turns.first() {
            &first.short
        } else {
            &self.id
        }
    }
}

/// A single displayable turn on the active branch.
#[derive(Debug, Clone)]
pub struct Turn {
    /// UUID of the underlying entry.
    pub uuid: Uuid,
    /// Line index in the raw file (for display debugging).
    pub line_idx: usize,
    /// What kind of turn this is.
    pub kind: TurnKind,
    /// Short one-liner for the turn list.
    pub short: String,
    /// Full text for the preview pane.
    pub full: String,
    /// Whether this turn can be used as a fork cutoff point.
    pub is_selectable: bool,
    /// ISO-8601 timestamp from the entry, used for git state restore.
    pub timestamp: Option<String>,
}

#[derive(Debug, Clone)]
pub enum TurnKind {
    User,
    Assistant {
        /// Tool-result user-entry UUIDs that belong to this assistant turn.
        attached_tool_results: Vec<Uuid>,
    },
    /// Visual separator for a compaction boundary — not selectable.
    CompactionBoundary,
}

impl TurnKind {
    pub fn label(&self) -> &'static str {
        match self {
            TurnKind::User => "USER",
            TurnKind::Assistant { .. } => "ASST",
            TurnKind::CompactionBoundary => "────",
        }
    }

    pub fn is_assistant(&self) -> bool {
        matches!(self, TurnKind::Assistant { .. })
    }
}
