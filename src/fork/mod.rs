//! Fork a session: build the ancestor chain, write the new `.jsonl` file,
//! and return the new session UUID.

pub mod chain;

use std::{
    fs::{self, File},
    io::{BufWriter, Write},
    path::Path,
};

use uuid::Uuid;

use crate::{
    error::ForkError,
    session::{discover::encode_project_path, Session},
};

pub use chain::Cutoff;

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

/// Write a forked session file and return the new session UUID.
///
/// - `session`       — the source session.
/// - `selected_uuid` — the turn the user selected as the cutoff.
/// - `cutoff`        — inclusive (fork after the turn) or exclusive (re-ask it).
/// - `target_cwd` — the working directory for the new session (may differ
///   from the source when a git worktree is created).
pub fn fork_session(
    session: &Session,
    selected_uuid: Uuid,
    cutoff: Cutoff,
    target_cwd: &Path,
) -> Result<Uuid, ForkError> {
    let home = std::env::var("HOME").map_err(|_| ForkError::HomeNotSet)?;
    let canonical_target =
        fs::canonicalize(target_cwd).unwrap_or_else(|_| target_cwd.to_path_buf());
    let encoded_target = encode_project_path(&canonical_target);
    let target_dir = std::path::PathBuf::from(home)
        .join(".claude")
        .join("projects")
        .join(encoded_target);

    fs::create_dir_all(&target_dir)?;

    let new_id = Uuid::new_v4();
    let target_file = target_dir.join(format!("{}.jsonl", new_id));
    let target_cwd_str = canonical_target.to_string_lossy().into_owned();

    let lines = chain::build_fork_lines(
        session,
        selected_uuid,
        cutoff,
        &new_id.to_string(),
        &target_cwd_str,
    )?;

    if lines.is_empty() {
        // Nothing to write (exclusive cutoff on first turn).
        return Err(ForkError::NoSelectableTurns);
    }

    let mut writer = BufWriter::new(File::create(&target_file)?);
    for line in &lines {
        writer.write_all(line.as_bytes())?;
        writer.write_all(b"\n")?;
    }
    writer.flush()?;

    Ok(new_id)
}
