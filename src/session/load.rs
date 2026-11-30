//! Parse a single Claude Code session JSONL file into a [`Session`].
//!
//! Walk the `parentUuid` chain from the active leaf (given by the most recent
//! `last-prompt` entry's `leafUuid`) back to the root, then re-attach each
//! `tool_result` user entry to its matching `tool_use` on the chain.
//!
//! Pre-compaction entries are excluded: the chain walk stops at any
//! `compact_boundary` system entry, and those turns are marked as
//! unselectable in the TUI.

use std::{
    collections::HashMap,
    fs::File,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    time::SystemTime,
};

use chrono::{DateTime, Local};
use uuid::Uuid;

use super::{
    entry::{ContentBlock, Entry, MessageContent},
    Session, Turn, TurnKind,
};
use crate::error::SessionError;

/// Parse a session file.  Returns `None` for empty / unreadable files.
pub fn load_session(path: &Path) -> Result<Option<Session>, SessionError> {
    let file = File::open(path).map_err(|e| SessionError::Io(path.to_path_buf(), e))?;
    let reader = BufReader::new(file);

    // --- pass 1: collect all raw entries keyed by line number ---
    let mut raw_lines: Vec<String> = Vec::new();
    let mut entries: HashMap<Uuid, (usize, Entry)> = HashMap::new(); // uuid → (line_idx, entry)
    let mut all_entries: Vec<(usize, Entry)> = Vec::new();
    let mut last_leaf_uuid: Option<Uuid> = None;
    let mut ai_title: Option<String> = None;
    let mut project_cwd: Option<PathBuf> = None;

    for (line_idx, line_res) in reader.lines().enumerate() {
        let line = line_res.map_err(|e| SessionError::Io(path.to_path_buf(), e))?;
        if line.trim().is_empty() {
            raw_lines.push(line);
            continue;
        }

        // Try to deserialise; skip malformed lines gracefully.
        let entry: Entry = match serde_json::from_str(&line) {
            Ok(e) => e,
            Err(_) => {
                raw_lines.push(line);
                continue;
            }
        };

        // Track ai-title and leaf uuid before moving entry.
        match &entry {
            Entry::AiTitle(t) => {
                ai_title = Some(t.ai_title.clone());
            }
            Entry::LastPrompt(lp) => {
                last_leaf_uuid = Some(lp.leaf_uuid);
            }
            _ => {}
        }

        raw_lines.push(line);

        if project_cwd.is_none() {
            if let Entry::User(m) | Entry::Assistant(m) = &entry {
                if !m.cwd.is_empty() {
                    project_cwd = Some(PathBuf::from(&m.cwd));
                }
            }
        }

        if let Some(uuid) = entry.uuid() {
            entries.insert(uuid, (line_idx, entry.clone()));
        }
        all_entries.push((line_idx, entry));
    }

    if entries.is_empty() {
        return Ok(None);
    }

    // --- pass 2: walk ancestor chain leaf → root ---
    // Determine starting leaf: last-prompt's leafUuid, else the entry with
    // the highest mtime-ordered uuid (heuristic: last entry with a uuid).
    let leaf_uuid = match last_leaf_uuid {
        Some(u) => u,
        None => {
            // Fallback: last chain-able entry in file order.
            match all_entries
                .iter()
                .rev()
                .find(|(_, e)| e.is_chainable())
                .and_then(|(_, e)| e.uuid())
            {
                Some(u) => u,
                None => return Ok(None),
            }
        }
    };

    // Walk from leaf to root via parentUuid.
    let mut chain: Vec<Uuid> = Vec::new();
    let mut has_compaction = false;
    let mut current = Some(leaf_uuid);

    while let Some(uid) = current {
        if let Some((_, entry)) = entries.get(&uid) {
            if entry.is_compact_boundary() {
                has_compaction = true;
                chain.push(uid);
                break; // stop: pre-compaction history is hidden
            }
            chain.push(uid);
            current = entry.parent_uuid();
        } else {
            break;
        }
    }

    chain.reverse(); // now root-first

    // --- pass 3: collect tool_result entries that belong to chain ---
    // These are user entries whose sourceToolAssistantUUID points at an
    // assistant entry on the chain.
    let chain_set: std::collections::HashSet<Uuid> = chain.iter().copied().collect();

    let tool_results: HashMap<Uuid, Vec<Uuid>> = {
        // assistant_uuid → vec of tool_result user uuids
        let mut map: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
        for (_, entry) in &all_entries {
            if let Entry::User(msg) = entry
                && let Some(src_uuid) = msg.source_tool_assistant_uuid
                && chain_set.contains(&src_uuid)
            {
                map.entry(src_uuid).or_default().push(msg.uuid);
            }
        }
        map
    };

    // --- pass 4: build Turn list ---
    let mut turns: Vec<Turn> = Vec::new();

    // We skip the compact_boundary itself in turns but mark it.
    for &uuid in &chain {
        let (line_idx, entry) = match entries.get(&uuid) {
            Some(x) => x,
            None => continue,
        };

        match entry {
            Entry::System(s) if s.subtype.as_deref() == Some("compact_boundary") => {
                turns.push(Turn {
                    uuid,
                    line_idx: *line_idx,
                    kind: TurnKind::CompactionBoundary,
                    short: "── compacted ──".into(),
                    full: String::new(),
                    is_selectable: false,
                    timestamp: None,
                });
            }
            Entry::User(msg) => {
                if msg.is_sidechain {
                    continue;
                }
                if msg.source_tool_assistant_uuid.is_some() {
                    continue;
                }
                let is_meta = msg
                    .extra
                    .get("isMeta")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                let is_compact_summary = msg
                    .extra
                    .get("isCompactSummary")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                if is_meta || is_compact_summary {
                    continue;
                }

                let full = extract_text_from_message(&msg.message.content);
                if full.is_empty() {
                    continue;
                }
                let timestamp = msg
                    .extra
                    .get("timestamp")
                    .and_then(|v| v.as_str())
                    .map(str::to_owned);
                let short = shorten(&full, 65);
                turns.push(Turn {
                    uuid,
                    line_idx: *line_idx,
                    kind: TurnKind::User,
                    short,
                    full,
                    is_selectable: !has_compaction || chain_set.contains(&uuid),
                    timestamp,
                });
            }
            Entry::Assistant(msg) => {
                if msg.is_sidechain {
                    continue;
                }
                let full = extract_text_from_message(&msg.message.content);
                let tool_names = extract_tool_names(&msg.message.content);

                let display = if !full.is_empty() && !tool_names.is_empty() {
                    format!("{}\n{}", full, tool_names.join("\n"))
                } else if !full.is_empty() {
                    full.clone()
                } else {
                    tool_names.join("\n")
                };

                if display.is_empty() {
                    continue;
                }

                let timestamp = msg
                    .extra
                    .get("timestamp")
                    .and_then(|v| v.as_str())
                    .map(str::to_owned);
                let short = shorten(&display, 65);
                let attached_tool_results = tool_results
                    .get(&uuid)
                    .cloned()
                    .unwrap_or_default();

                turns.push(Turn {
                    uuid,
                    line_idx: *line_idx,
                    kind: TurnKind::Assistant { attached_tool_results },
                    short,
                    full: display,
                    is_selectable: true,
                    timestamp,
                });
            }
            _ => {}
        }
    }

    if turns.is_empty() {
        return Ok(None);
    }

    let meta = std::fs::metadata(path)
        .map_err(|e| SessionError::Io(path.to_path_buf(), e))?;
    let mtime = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
    let dt: DateTime<Local> = mtime.into();

    let id = path
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or_else(|| SessionError::InvalidPath(path.to_path_buf()))?
        .to_string();

    let project_label = path
        .parent()
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();

    Ok(Some(Session {
        id,
        path: path.to_path_buf(),
        project_label,
        ai_title,
        modified: dt.format("%m-%d %H:%M").to_string(),
        mtime,
        turns,
        chain_uuids: chain,
        raw_lines,
        project_cwd,
    }))
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn extract_text_from_message(content: &MessageContent) -> String {
    match content {
        MessageContent::Text(s) => s.clone(),
        MessageContent::Blocks(blocks) => {
            let parts: Vec<String> = blocks
                .iter()
                .filter_map(|b| {
                    if let ContentBlock::Text { text } = b {
                        Some(text.clone())
                    } else {
                        None
                    }
                })
                .collect();
            parts.join("\n")
        }
    }
}

fn extract_tool_names(content: &MessageContent) -> Vec<String> {
    match content {
        MessageContent::Blocks(blocks) => blocks
            .iter()
            .filter_map(|b| {
                if let ContentBlock::ToolUse { name, .. } = b {
                    Some(format!("[Tool: {}]", name))
                } else {
                    None
                }
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn shorten(s: &str, max_chars: usize) -> String {
    let single: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if single.chars().count() > max_chars {
        format!("{}…", single.chars().take(max_chars).collect::<String>())
    } else {
        single
    }
}
