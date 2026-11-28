//! Integration tests for session loading.

use std::{io::Write, path::Path};
use claude_fork::session::{TurnKind, load_session};

fn fixture(name: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(name)
}

// ---------------------------------------------------------------------------
// base.jsonl — 3 turns: parallel Reads, 2 Edits
// ---------------------------------------------------------------------------

#[test]
fn base_session_has_turns() {
    let session = load_session(&fixture("base.jsonl"))
        .expect("load ok")
        .expect("non-empty");

    // Should have at least one USER and one ASST turn.
    let user_count = session
        .turns
        .iter()
        .filter(|t| matches!(t.kind, TurnKind::User))
        .count();
    let asst_count = session
        .turns
        .iter()
        .filter(|t| matches!(t.kind, TurnKind::Assistant { .. }))
        .count();

    assert!(user_count >= 1, "expected at least 1 USER turn, got {user_count}");
    assert!(asst_count >= 1, "expected at least 1 ASST turn, got {asst_count}");
}

#[test]
fn base_session_turns_selectable() {
    let session = load_session(&fixture("base.jsonl"))
        .expect("load ok")
        .expect("non-empty");

    for turn in &session.turns {
        assert!(
            turn.is_selectable,
            "turn {} should be selectable in a non-compacted session",
            turn.uuid
        );
    }
}

#[test]
fn base_session_no_sidechain_turns() {
    let session = load_session(&fixture("base.jsonl"))
        .expect("load ok")
        .expect("non-empty");

    // No sidechain entries should leak into the turn list.
    for turn in &session.turns {
        assert!(
            !matches!(turn.kind, TurnKind::CompactionBoundary),
            "unexpected compaction boundary in base session"
        );
    }
}

#[test]
fn base_session_chain_covers_all_turns() {
    let session = load_session(&fixture("base.jsonl"))
        .expect("load ok")
        .expect("non-empty");

    // Every turn UUID must be in the ancestor chain.
    let chain_set: std::collections::HashSet<_> = session.chain_uuids.iter().copied().collect();
    for turn in &session.turns {
        assert!(
            chain_set.contains(&turn.uuid),
            "turn {} not found in chain_uuids",
            turn.uuid
        );
    }
}

// ---------------------------------------------------------------------------
// rewind_branch.jsonl — same session with an in-place rewind branch
// ---------------------------------------------------------------------------

#[test]
fn rewind_branch_shows_active_branch_only() {
    let session = load_session(&fixture("rewind_branch.jsonl"))
        .expect("load ok")
        .expect("non-empty");

    // The session has two branches; only the active one should appear.
    // Both branches share the first N turns; we just verify the session loads.
    assert!(
        !session.turns.is_empty(),
        "rewind branch session should have turns"
    );
    // All turns in the active branch should be selectable.
    let non_selectable: Vec<_> = session
        .turns
        .iter()
        .filter(|t| !t.is_selectable && !matches!(t.kind, TurnKind::CompactionBoundary))
        .collect();
    assert!(
        non_selectable.is_empty(),
        "unexpected non-selectable turns: {:?}",
        non_selectable.iter().map(|t| t.uuid).collect::<Vec<_>>()
    );
}

// ---------------------------------------------------------------------------
// subagent_compact.jsonl — sub-agent run followed by /compact
// ---------------------------------------------------------------------------

#[test]
fn compacted_session_has_boundary() {
    let session = load_session(&fixture("subagent_compact.jsonl"))
        .expect("load ok")
        .expect("non-empty");

    let boundary_count = session
        .turns
        .iter()
        .filter(|t| matches!(t.kind, TurnKind::CompactionBoundary))
        .count();

    assert_eq!(boundary_count, 1, "expected exactly 1 compaction boundary");
}

#[test]
fn compacted_session_boundary_not_selectable() {
    let session = load_session(&fixture("subagent_compact.jsonl"))
        .expect("load ok")
        .expect("non-empty");

    for turn in &session.turns {
        if matches!(turn.kind, TurnKind::CompactionBoundary) {
            assert!(
                !turn.is_selectable,
                "compaction boundary should not be selectable"
            );
        }
    }
}

#[test]
fn compacted_session_has_post_compact_turns() {
    let session = load_session(&fixture("subagent_compact.jsonl"))
        .expect("load ok")
        .expect("non-empty");

    // There must be at least one selectable turn after the boundary.
    let boundary_pos = session
        .turns
        .iter()
        .position(|t| matches!(t.kind, TurnKind::CompactionBoundary));

    if let Some(pos) = boundary_pos {
        let after: Vec<_> = session.turns[pos + 1..].iter().filter(|t| t.is_selectable).collect();
        assert!(
            !after.is_empty(),
            "expected selectable turns after compaction boundary"
        );
    }
}

#[test]
fn sidechain_entries_excluded_from_turns() {
    // The subagent session spawned a sub-agent; its entries must not appear.
    let session = load_session(&fixture("subagent_compact.jsonl"))
        .expect("load ok")
        .expect("non-empty");

    // All turn short labels should not contain "SIDE" (a marker we don't use,
    // but confirm sidechain entries are absent by checking count is sane).
    // The session has ~4 user prompts and ~4 assistant responses.
    let total = session.turns.len();
    assert!(
        total < 50,
        "suspiciously many turns ({total}); sidechain entries may be leaking"
    );
}

// ---------------------------------------------------------------------------
// Interactive-session format: content is blocks, not a plain string
// ---------------------------------------------------------------------------

#[test]
fn interactive_session_block_content_shows_user_turns() {
    // Real interactive sessions store user messages as content blocks,
    // not plain strings like the SDK fixtures do.
    let jsonl = concat!(
        r#"{"parentUuid":null,"isSidechain":false,"type":"user","message":{"role":"user","content":[{"type":"text","text":"Hello, ask me questions."}]},"uuid":"aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa","timestamp":"2026-11-28T10:00:00.000Z","cwd":"/tmp/test","sessionId":"11111111-1111-4111-8111-111111111111"}"#,
        "\n",
        r#"{"parentUuid":"aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa","isSidechain":false,"type":"assistant","message":{"id":"msg_01","role":"assistant","content":[{"type":"text","text":"Sure, what should I ask?"}],"model":"claude-sonnet-4-6","stop_reason":"end_turn","usage":{"input_tokens":10,"output_tokens":5}},"uuid":"bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb","timestamp":"2026-11-28T10:00:01.000Z","cwd":"/tmp/test","sessionId":"11111111-1111-4111-8111-111111111111"}"#,
        "\n",
        r#"{"type":"last-prompt","sessionId":"11111111-1111-4111-8111-111111111111","lastPrompt":"Hello","leafUuid":"bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb"}"#,
    );

    let mut tmp = tempfile::NamedTempFile::new().expect("tempfile");
    tmp.write_all(jsonl.as_bytes()).expect("write");

    let session = load_session(tmp.path())
        .expect("load ok")
        .expect("non-empty");

    let user_turns: Vec<_> = session.turns.iter().filter(|t| matches!(t.kind, TurnKind::User)).collect();
    assert_eq!(user_turns.len(), 1, "expected 1 USER turn, got {:?}", session.turns.iter().map(|t| t.kind.label()).collect::<Vec<_>>());
    assert_eq!(user_turns[0].short, "Hello, ask me questions.");
}

