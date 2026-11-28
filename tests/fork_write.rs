//! Integration tests for fork writing (chain building + JSONL output).

use std::path::Path;

use claude_fork::{
    fork::{Cutoff, chain::build_fork_lines},
    session::{TurnKind, load_session},
};

fn fixture(name: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(name)
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn new_session_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

// ---------------------------------------------------------------------------
// build_fork_lines — basic correctness
// ---------------------------------------------------------------------------

#[test]
fn fork_inclusive_has_lines() {
    let session = load_session(&fixture("base.jsonl"))
        .expect("load ok")
        .expect("non-empty");

    // Pick the first selectable turn.
    let first_selectable = session
        .turns
        .iter()
        .find(|t| t.is_selectable)
        .expect("at least one selectable turn");

    let lines = build_fork_lines(
        &session,
        first_selectable.uuid,
        Cutoff::Inclusive,
        &new_session_id(),
        "/tmp/fork-test",
    )
    .expect("build_fork_lines ok");

    assert!(!lines.is_empty(), "inclusive fork should produce at least one line");
}

#[test]
fn fork_exclusive_first_turn_is_empty() {
    let session = load_session(&fixture("base.jsonl"))
        .expect("load ok")
        .expect("non-empty");

    let first = session.turns.iter().find(|t| t.is_selectable).expect("turn");

    let lines = build_fork_lines(
        &session,
        first.uuid,
        Cutoff::Exclusive,
        &new_session_id(),
        "/tmp/fork-test",
    )
    .expect("build_fork_lines ok");

    // Exclusive on the very first entry produces an empty fork.
    assert!(
        lines.is_empty(),
        "exclusive fork of first turn should be empty, got {} lines",
        lines.len()
    );
}

#[test]
fn fork_lines_have_new_session_id() {
    let session = load_session(&fixture("base.jsonl"))
        .expect("load ok")
        .expect("non-empty");

    let last = session
        .turns
        .iter()
        .rev()
        .find(|t| t.is_selectable)
        .expect("turn");

    let new_id = new_session_id();
    let lines = build_fork_lines(
        &session,
        last.uuid,
        Cutoff::Inclusive,
        &new_id,
        "/tmp/fork-cwd",
    )
    .expect("build_fork_lines ok");

    for line in &lines {
        let v: serde_json::Value = serde_json::from_str(line).expect("valid JSON");
        if let Some(sid) = v.get("sessionId").and_then(|s| s.as_str()) {
            assert_eq!(sid, new_id, "sessionId must be rewritten to new_id");
        }
    }
}

#[test]
fn fork_lines_have_new_cwd() {
    let session = load_session(&fixture("base.jsonl"))
        .expect("load ok")
        .expect("non-empty");

    let last = session
        .turns
        .iter()
        .rev()
        .find(|t| t.is_selectable)
        .expect("turn");

    let target_cwd = "/tmp/fork-cwd-target";
    let lines = build_fork_lines(
        &session,
        last.uuid,
        Cutoff::Inclusive,
        &new_session_id(),
        target_cwd,
    )
    .expect("build_fork_lines ok");

    for line in &lines {
        let v: serde_json::Value = serde_json::from_str(line).expect("valid JSON");
        if let Some(cwd) = v.get("cwd").and_then(|s| s.as_str()) {
            assert_eq!(cwd, target_cwd, "cwd must be rewritten to target_cwd");
        }
    }
}

#[test]
fn fork_lines_no_ephemeral_entries() {
    let session = load_session(&fixture("base.jsonl"))
        .expect("load ok")
        .expect("non-empty");

    let last = session
        .turns
        .iter()
        .rev()
        .find(|t| t.is_selectable)
        .expect("turn");

    let lines = build_fork_lines(
        &session,
        last.uuid,
        Cutoff::Inclusive,
        &new_session_id(),
        "/tmp/fork-test",
    )
    .expect("build_fork_lines ok");

    let banned = ["ai-title", "last-prompt", "queue-operation", "cost-state", "atis-latch"];

    for line in &lines {
        let v: serde_json::Value = serde_json::from_str(line).expect("valid JSON");
        if let Some(t) = v.get("type").and_then(|s| s.as_str()) {
            assert!(
                !banned.contains(&t),
                "ephemeral entry type {t} must not appear in fork output"
            );
        }
    }
}

#[test]
fn fork_inclusive_vs_exclusive_line_count() {
    let session = load_session(&fixture("base.jsonl"))
        .expect("load ok")
        .expect("non-empty");

    // Pick a turn that's not the first.
    let second = session
        .turns
        .iter()
        .filter(|t| t.is_selectable)
        .nth(1)
        .expect("at least 2 selectable turns");

    let new_id = new_session_id();

    let incl = build_fork_lines(&session, second.uuid, Cutoff::Inclusive, &new_id, "/tmp")
        .expect("inclusive ok");
    let excl = build_fork_lines(&session, second.uuid, Cutoff::Exclusive, &new_id, "/tmp")
        .expect("exclusive ok");

    // Inclusive must include at least as many lines as exclusive.
    assert!(
        incl.len() >= excl.len(),
        "inclusive ({}) should have >= lines than exclusive ({})",
        incl.len(),
        excl.len()
    );
}

// ---------------------------------------------------------------------------
// source session untouched
// ---------------------------------------------------------------------------

#[test]
fn source_session_unmodified_after_fork() {
    let session = load_session(&fixture("base.jsonl"))
        .expect("load ok")
        .expect("non-empty");

    let turn_count_before = session.turns.len();
    let chain_len_before = session.chain_uuids.len();

    let last = session
        .turns
        .iter()
        .rev()
        .find(|t| t.is_selectable)
        .expect("turn");

    let _lines = build_fork_lines(
        &session,
        last.uuid,
        Cutoff::Inclusive,
        &new_session_id(),
        "/tmp",
    )
    .expect("ok");

    // Session struct must not change.
    assert_eq!(session.turns.len(), turn_count_before);
    assert_eq!(session.chain_uuids.len(), chain_len_before);
}

// ---------------------------------------------------------------------------
// compacted session — fork from post-compact turn
// ---------------------------------------------------------------------------

#[test]
fn fork_compacted_post_boundary() {
    let session = load_session(&fixture("subagent_compact.jsonl"))
        .expect("load ok")
        .expect("non-empty");

    // Find the first selectable turn after the boundary.
    let boundary_pos = session
        .turns
        .iter()
        .position(|t| matches!(t.kind, TurnKind::CompactionBoundary));

    let post_boundary_turn = match boundary_pos {
        Some(bp) => session.turns[bp + 1..].iter().find(|t| t.is_selectable),
        None => session.turns.iter().find(|t| t.is_selectable),
    };

    let Some(turn) = post_boundary_turn else {
        return; // nothing to test if no post-boundary turns
    };

    let lines = build_fork_lines(
        &session,
        turn.uuid,
        Cutoff::Inclusive,
        &new_session_id(),
        "/tmp",
    )
    .expect("fork post-boundary ok");

    assert!(
        !lines.is_empty(),
        "fork of post-compact turn should produce lines"
    );
}

// ---------------------------------------------------------------------------
// UUIDs preserved
// ---------------------------------------------------------------------------

#[test]
fn fork_lines_preserve_uuids() {
    let session = load_session(&fixture("base.jsonl"))
        .expect("load ok")
        .expect("non-empty");

    let last = session
        .turns
        .iter()
        .rev()
        .find(|t| t.is_selectable)
        .expect("turn");

    let lines = build_fork_lines(
        &session,
        last.uuid,
        Cutoff::Inclusive,
        &new_session_id(),
        "/tmp",
    )
    .expect("ok");

    // Collect the UUIDs from forked lines.
    let forked_uuids: std::collections::HashSet<String> = lines
        .iter()
        .filter_map(|l| {
            let v: serde_json::Value = serde_json::from_str(l).ok()?;
            v.get("uuid").and_then(|u| u.as_str()).map(str::to_owned)
        })
        .collect();

    // Every chain UUID up to and including the cutoff should be present.
    let cutoff_pos = session
        .chain_uuids
        .iter()
        .position(|&u| u == last.uuid)
        .expect("cutoff pos");

    for uuid in &session.chain_uuids[..=cutoff_pos] {
        assert!(
            forked_uuids.contains(&uuid.to_string()),
            "UUID {uuid} should be in forked output"
        );
    }
}
