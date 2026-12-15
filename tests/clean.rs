use std::{fs, path::Path, process::Command};

use claude_fork::clean::{find_forks_in, parse_selection, parse_worktree_path, remove_fork};
use claude_fork::session::discover::encode_project_path;

fn git(dir: &Path, args: &[&str]) {
    let s = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(args)
        .current_dir(dir)
        .status()
        .unwrap();
    assert!(s.success(), "git {args:?}");
}

fn write_session(projects: &Path, cwd: &Path, id: &str, forked: bool) -> std::path::PathBuf {
    let dir = projects.join(encode_project_path(cwd));
    fs::create_dir_all(&dir).unwrap();
    let marker = if forked { r#","forkedFrom":{"sessionId":"src"}"# } else { "" };
    let c = cwd.to_string_lossy();
    let body = format!(
        concat!(
            r#"{{"type":"user","uuid":"00000000-0000-0000-0000-000000000001","parentUuid":null,"sessionId":"{id}","cwd":"{c}","timestamp":"2025-01-01T00:00:00.000Z","message":{{"role":"user","content":"hi"}}{m}}}"#,
            "\n"
        ),
        id = id, c = c, m = marker
    );
    let p = dir.join(format!("{id}.jsonl"));
    fs::write(&p, body).unwrap();
    p
}

#[test]
fn parses_selection() {
    assert_eq!(parse_selection("1,3-4", 5), Some(vec![0, 2, 3]));
    assert_eq!(parse_selection("all", 2), Some(vec![0, 1]));
    assert_eq!(parse_selection("0", 2), None);
    assert_eq!(parse_selection("3", 2), None);
    assert_eq!(parse_selection("x", 2), None);
}

#[test]
fn parses_worktree_path() {
    let (repo, name) = parse_worktree_path(Path::new("/a/b/.claude/worktrees/foo/sub")).unwrap();
    assert_eq!(repo, Path::new("/a/b"));
    assert_eq!(name, "foo");
    assert!(parse_worktree_path(Path::new("/a/b")).is_none());
}

#[test]
fn finds_and_removes_worktree_fork_and_scopes_by_project() {
    let tmp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(tmp.path()).unwrap();
    let projects = root.join("projects");
    let repo = root.join("repo");
    fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q"]);
    git(&repo, &["commit", "-q", "--allow-empty", "-m", "init"]);
    let wt = repo.join(".claude/worktrees/fork-abc");
    git(&repo, &["worktree", "add", "-q", "-b", "fork/fork-abc", wt.to_str().unwrap()]);

    let other = root.join("other");
    fs::create_dir_all(&other).unwrap();

    let wt_session = write_session(&projects, &wt, "aaaa", false);
    let plain_fork = write_session(&projects, &other, "bbbb", true);
    let normal = write_session(&projects, &repo, "cccc", false);

    // Scoped to the worktree project: only that fork.
    let forks = find_forks_in(&projects, &wt, false).unwrap();
    assert_eq!(forks.len(), 1);
    assert_eq!(forks[0].branch.as_deref(), Some("fork/fork-abc"));
    assert!(!forks[0].stale);

    // Scoped to the repo root: finds its worktree fork, not other projects'.
    let from_root = find_forks_in(&projects, &repo, false).unwrap();
    assert_eq!(from_root.len(), 1);
    assert_eq!(from_root[0].session_path, wt_session);

    // --all: both forks, never the normal session.
    let all = find_forks_in(&projects, &repo, true).unwrap();
    assert_eq!(all.len(), 2);
    assert!(all.iter().all(|f| f.session_path != normal));

    // Remove the worktree fork.
    let f = forks.into_iter().next().unwrap();
    let warnings = remove_fork(&f).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert!(!wt_session.exists());
    assert!(!wt.exists());
    let br = Command::new("git").args(["branch", "--list", "fork/fork-abc"]).current_dir(&repo).output().unwrap();
    assert!(br.stdout.is_empty());

    // Marker-only fork (no worktree) just loses its session file.
    let f = find_forks_in(&projects, &other, false).unwrap().remove(0);
    assert!(f.worktree.is_none());
    remove_fork(&f).unwrap();
    assert!(!plain_fork.exists());
    assert!(normal.exists());
}

#[test]
fn stale_worktree_is_cleaned() {
    let tmp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(tmp.path()).unwrap();
    let projects = root.join("projects");
    let repo = root.join("repo");
    fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q"]);
    git(&repo, &["commit", "-q", "--allow-empty", "-m", "init"]);
    let wt = repo.join(".claude/worktrees/gone");
    git(&repo, &["worktree", "add", "-q", "-b", "fork/gone", wt.to_str().unwrap()]);
    let s = write_session(&projects, &wt, "dddd", false);
    fs::remove_dir_all(&wt).unwrap();

    let f = find_forks_in(&projects, &repo, true).unwrap().remove(0);
    assert!(f.stale);
    remove_fork(&f).unwrap();
    assert!(!s.exists());
    let br = Command::new("git").args(["branch", "--list", "fork/gone"]).current_dir(&repo).output().unwrap();
    assert!(br.stdout.is_empty());
}
