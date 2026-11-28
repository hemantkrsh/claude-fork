//! Integration tests for session discovery.
//!
//! These tests use `tempfile` to create a fake `~/.claude/projects/` layout
//! and verify that `discover_sessions` finds the right sessions.

use std::{
    fs,
    path::{Path, PathBuf},
};

use tempfile::TempDir;

use claude_fork::session::{discover_sessions, encode_project_path};
use temp_env;

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(name)
}

/// Build a fake HOME directory containing `.claude/projects/<encoded>/<uuid>.jsonl`.
/// Returns (temp_dir, projects_dir, encoded_project_name).
fn fake_home(cwd: &Path, session_name: &str, fixture_file: &str) -> TempDir {
    let tmp = TempDir::new().expect("tempdir");
    let encoded = encode_project_path(cwd);
    let project_dir = tmp.path().join(".claude").join("projects").join(&encoded);
    fs::create_dir_all(&project_dir).expect("create project dir");
    fs::copy(fixture(fixture_file), project_dir.join(session_name)).expect("copy fixture");
    tmp
}

// ---------------------------------------------------------------------------
// encode_project_path
// ---------------------------------------------------------------------------

#[test]
fn encode_replaces_slashes_and_dots() {
    let path = Path::new("/home/user/my.project");
    let enc = encode_project_path(path);
    assert_eq!(enc, "-home-user-my-project");
}

#[test]
fn encode_alphanumeric_unchanged() {
    let path = Path::new("/foo123/bar456");
    let enc = encode_project_path(path);
    assert_eq!(enc, "-foo123-bar456");
}

// ---------------------------------------------------------------------------
// discover_sessions — exact match
// ---------------------------------------------------------------------------

#[test]
fn discovers_exact_project() {
    let cwd = Path::new("/my/project/alpha");

    // Write session file into the exact-match project directory.
    let tmp = fake_home(cwd, "session-a.jsonl", "base.jsonl");

    // Temporarily redirect HOME.
    temp_env::with_var("HOME", Some(tmp.path().to_str().unwrap()), || {
        let sessions = discover_sessions(cwd, false).expect("discover ok");
        assert_eq!(
            sessions.len(),
            1,
            "should find exactly 1 session for the exact project"
        );
    });
}

#[test]
fn does_not_match_sibling_directory() {
    // /my/project/alpha and /my/project/alpha-extra share a prefix.
    // Only the exact-match dir should be returned.
    let cwd = Path::new("/my/project/alpha");
    let sibling = Path::new("/my/project/alpha-extra");

    let tmp = TempDir::new().expect("tempdir");
    let home = tmp.path();

    for (p, name) in [(cwd, "session-a.jsonl"), (sibling, "session-b.jsonl")] {
        let encoded = encode_project_path(p);
        let dir = home.join(".claude").join("projects").join(encoded);
        fs::create_dir_all(&dir).expect("create dir");
        fs::copy(fixture("base.jsonl"), dir.join(name)).expect("copy");
    }

    temp_env::with_var("HOME", Some(home.to_str().unwrap()), || {
        let sessions = discover_sessions(cwd, false).expect("discover ok");
        assert_eq!(
            sessions.len(),
            1,
            "should NOT match sibling directory; got {} sessions",
            sessions.len()
        );
    });
}

// ---------------------------------------------------------------------------
// discover_sessions — --all flag
// ---------------------------------------------------------------------------

#[test]
fn all_flag_returns_multiple_projects() {
    let project_a = Path::new("/my/project/alpha");
    let project_b = Path::new("/my/project/beta");

    let tmp = TempDir::new().expect("tempdir");
    let home = tmp.path();

    for (p, name) in [(project_a, "session-a.jsonl"), (project_b, "session-b.jsonl")] {
        let encoded = encode_project_path(p);
        let dir = home.join(".claude").join("projects").join(encoded);
        fs::create_dir_all(&dir).expect("create dir");
        fs::copy(fixture("base.jsonl"), dir.join(name)).expect("copy");
    }

    temp_env::with_var("HOME", Some(home.to_str().unwrap()), || {
        let sessions = discover_sessions(project_a, true).expect("discover ok");
        assert_eq!(
            sessions.len(),
            2,
            "--all should find sessions from both projects"
        );
    });
}

// ---------------------------------------------------------------------------
// superseded / orphaned filtering
// ---------------------------------------------------------------------------

#[test]
fn superseded_files_are_skipped() {
    let cwd = Path::new("/my/project/alpha");
    let tmp = TempDir::new().expect("tempdir");
    let encoded = encode_project_path(cwd);
    let dir = tmp.path().join(".claude").join("projects").join(&encoded);
    fs::create_dir_all(&dir).expect("create dir");

    // Normal session.
    fs::copy(fixture("base.jsonl"), dir.join("normal.jsonl")).expect("copy");
    // Superseded session — must be skipped.
    fs::copy(
        fixture("base.jsonl"),
        dir.join("old.superseded-1234.jsonl"),
    )
    .expect("copy");

    temp_env::with_var("HOME", Some(tmp.path().to_str().unwrap()), || {
        let sessions = discover_sessions(cwd, false).expect("discover ok");
        assert_eq!(
            sessions.len(),
            1,
            "superseded files must be excluded; got {}",
            sessions.len()
        );
    });
}

#[test]
fn orphaned_files_are_skipped() {
    let cwd = Path::new("/my/project/alpha");
    let tmp = TempDir::new().expect("tempdir");
    let encoded = encode_project_path(cwd);
    let dir = tmp.path().join(".claude").join("projects").join(&encoded);
    fs::create_dir_all(&dir).expect("create dir");

    fs::copy(fixture("base.jsonl"), dir.join("normal.jsonl")).expect("copy");
    fs::copy(
        fixture("base.jsonl"),
        dir.join("old.orphaned-5678.jsonl"),
    )
    .expect("copy");

    temp_env::with_var("HOME", Some(tmp.path().to_str().unwrap()), || {
        let sessions = discover_sessions(cwd, false).expect("discover ok");
        assert_eq!(
            sessions.len(),
            1,
            "orphaned files must be excluded; got {}",
            sessions.len()
        );
    });
}

// ---------------------------------------------------------------------------
// empty projects dir
// ---------------------------------------------------------------------------

#[test]
fn empty_projects_dir_returns_empty() {
    let tmp = TempDir::new().expect("tempdir");
    fs::create_dir_all(tmp.path().join(".claude").join("projects")).expect("create");

    temp_env::with_var("HOME", Some(tmp.path().to_str().unwrap()), || {
        let sessions =
            discover_sessions(Path::new("/nonexistent/cwd"), false).expect("discover ok");
        assert!(sessions.is_empty(), "empty projects dir should yield no sessions");
    });
}
