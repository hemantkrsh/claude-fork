//! Ancestor-chain analysis and fork file writing.
//!
//! Given a [`Session`] and a selected turn UUID, this module:
//!
//! 1. Collects the entries that belong in the fork (ancestor chain up to and
//!    including the cutoff, plus attached tool results).
//! 2. Optionally snaps forward past a dangling `tool_use` to include its
//!    matching `tool_result`.
//! 3. Writes the new `.jsonl` file, rewriting `sessionId` and `cwd` on each
//!    entry and dropping ephemeral session-level entries.

use std::collections::HashSet;

use serde_json::Value;
use uuid::Uuid;

use crate::{
    error::ForkError,
    session::{entry::Entry, Session, TurnKind},
};

/// JSONL key written on every forked entry so forks can be found later.
pub const FORKED_FROM_KEY: &str = "forkedFrom";

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

/// Which side of the selected turn to cut on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cutoff {
    /// Include the selected turn (fork resumes after it).
    Inclusive,
    /// Exclude the selected turn (fork re-asks from it).
    Exclusive,
}

/// Build the ordered list of raw JSONL lines to write into the fork file.
///
/// `selected_uuid` is the turn the user picked in the TUI.
/// Returns the lines to write (each already has a trailing newline stripped;
/// the caller is responsible for appending `\n`).
pub fn build_fork_lines(
    session: &Session,
    selected_uuid: Uuid,
    cutoff: Cutoff,
    new_session_id: &str,
    target_cwd: &str,
) -> Result<Vec<String>, ForkError> {
    // --- find the selected turn's index in the chain ---
    let selected_pos = session
        .chain_uuids
        .iter()
        .position(|&u| u == selected_uuid)
        .ok_or(ForkError::TurnNotFound(selected_uuid))?;

    // --- determine the last UUID to include ---
    let cutoff_uuid = match cutoff {
        Cutoff::Inclusive => {
            // Snap forward if the selected turn is a dangling tool_use.
            snap_past_dangling_tool_use(session, selected_uuid, selected_pos)
        }
        Cutoff::Exclusive => {
            // Go one step back (use parent of selected).
            if selected_pos == 0 {
                // No turns before this one — empty fork.
                return Ok(Vec::new());
            }
            session.chain_uuids[selected_pos - 1]
        }
    };

    let cutoff_pos = session
        .chain_uuids
        .iter()
        .position(|&u| u == cutoff_uuid)
        .unwrap_or(selected_pos);

    // The uuids that belong in the fork.
    let included_chain: HashSet<Uuid> = session.chain_uuids[..=cutoff_pos]
        .iter()
        .copied()
        .collect();

    // Also include tool_result entries attached to assistant turns in the range.
    let mut included_tool_results: HashSet<Uuid> = HashSet::new();
    for turn in &session.turns {
        if !included_chain.contains(&turn.uuid) {
            continue;
        }
        if let TurnKind::Assistant { attached_tool_results } = &turn.kind {
            for &tr_uuid in attached_tool_results {
                included_tool_results.insert(tr_uuid);
            }
        }
    }

    // Build uuid → raw line index for quick lookup.
    // We re-parse each raw line so we can rewrite sessionId/cwd cleanly.
    let mut output_lines: Vec<String> = Vec::new();

    for (line_idx, raw_line) in session.raw_lines.iter().enumerate() {
        if raw_line.trim().is_empty() {
            continue;
        }

        let entry: Entry = match serde_json::from_str(raw_line) {
            Ok(e) => e,
            Err(_) => continue,
        };

        // Skip ephemeral session-level entries — Claude Code writes fresh ones.
        if entry.is_session_level_ephemeral() {
            continue;
        }

        // Decide whether to include this line.
        let include = match entry.uuid() {
            Some(uuid) => {
                included_chain.contains(&uuid) || included_tool_results.contains(&uuid)
            }
            None => {
                // No uuid — entries like `mode` are dropped as well.
                false
            }
        };

        if !include {
            continue;
        }

        // Rewrite sessionId and cwd.
        let rewritten = rewrite_entry(raw_line, new_session_id, target_cwd, &session.id)?;
        output_lines.push(rewritten);
        let _ = line_idx; // suppress unused warning
    }

    Ok(output_lines)
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// If the selected turn is a dangling `tool_use` (assistant with no attached
/// tool results), snap one step forward on the chain to include the
/// subsequent `tool_result` user entry.
///
/// `uuid` is the selected turn's UUID; `chain_pos` is its index in
/// `session.chain_uuids`.  `session.turns` and `chain_uuids` have different
/// lengths (turns excludes system/attachment entries), so we look up by UUID.
fn snap_past_dangling_tool_use(session: &Session, uuid: Uuid, chain_pos: usize) -> Uuid {
    let Some(turn) = session.turns.iter().find(|t| t.uuid == uuid) else {
        return uuid;
    };
    let TurnKind::Assistant { attached_tool_results } = &turn.kind else {
        return uuid;
    };
    if attached_tool_results.is_empty() && chain_pos + 1 < session.chain_uuids.len() {
        return session.chain_uuids[chain_pos + 1];
    }
    uuid
}

/// Rewrite `sessionId` and `cwd` in a raw JSONL line without otherwise
/// touching the structure.
fn rewrite_entry(
    raw: &str,
    new_session_id: &str,
    target_cwd: &str,
    source_session_id: &str,
) -> Result<String, ForkError> {
    let mut val: Value = serde_json::from_str(raw)?;

    if let Some(obj) = val.as_object_mut() {
        if obj.contains_key("sessionId") {
            obj.insert(
                "sessionId".to_string(),
                Value::String(new_session_id.to_string()),
            );
        }
        // Marker used by `claude-fork clean` to recognise forks we created.
        obj.insert(
            FORKED_FROM_KEY.to_string(),
            serde_json::json!({ "sessionId": source_session_id }),
        );
        if obj.contains_key("cwd") {
            obj.insert("cwd".to_string(), Value::String(target_cwd.to_string()));
        }
    }

    Ok(serde_json::to_string(&val)?)
}
