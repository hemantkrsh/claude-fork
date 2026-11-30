//! Git worktree creation for forked sessions.
//!
//! Creates `<repo-root>/.claude/worktrees/<name>` on a new branch
//! `fork/<name>` from HEAD.  Handles name collisions by auto-suffixing.

use std::{
    path::{Path, PathBuf},
    process::Command,
};

use uuid::Uuid;

use crate::error::WorktreeError;

const MAX_SUFFIX_RETRIES: u32 = 100;

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

/// Result of a successful worktree creation.
pub struct WorktreeResult {
    /// Absolute path to the new worktree.
    pub path: PathBuf,
    /// The branch name used (`fork/<name>`).
    pub branch: String,
    /// Whether the source tree had uncommitted changes.
    pub was_dirty: bool,
}

/// Create a git worktree for a fork.
///
/// `cwd` is the current working directory (must be inside a git repo).
/// `requested_name` is the user-supplied name, or `None` for auto-naming.
/// `sha` pins the worktree to a specific commit; `None` uses HEAD.
pub fn create_worktree(
    cwd: &Path,
    requested_name: Option<&str>,
    sha: Option<&str>,
) -> Result<WorktreeResult, WorktreeError> {
    let repo_root = git_toplevel(cwd)?;
    let was_dirty = is_dirty(cwd);

    let base_name = match requested_name {
        Some(n) => n.to_string(),
        None => format!("fork-{}", &Uuid::new_v4().to_string()[..6]),
    };

    let (name, branch) = resolve_unique_name(&repo_root, &base_name)?;
    let wt_dir = repo_root
        .join(".claude")
        .join("worktrees")
        .join(&name);

    std::fs::create_dir_all(wt_dir.parent().unwrap())?;

    let commit = sha.unwrap_or("HEAD");
    let output = Command::new("git")
        .args([
            "worktree",
            "add",
            "-b",
            &branch,
            wt_dir.to_str().unwrap(),
            commit,
        ])
        .current_dir(&repo_root)
        .output()?;

    if !output.status.success() {
        return Err(WorktreeError::GitFailed(
            String::from_utf8_lossy(&output.stderr).into_owned(),
        ));
    }

    Ok(WorktreeResult {
        path: wt_dir,
        branch,
        was_dirty,
    })
}

/// Return the SHA of the most recent commit that existed at `iso_timestamp`.
///
/// Returns `None` if there is no git history or the timestamp predates all
/// commits (caller should fall back to the initial commit or HEAD).
pub fn git_sha_before(cwd: &Path, iso_timestamp: &str) -> Option<String> {
    // Git's approxidate parser rejects sub-second precision (.000, .123, …),
    // silently treating the date as "match everything" and returning HEAD.
    // Strip the fractional-seconds part before passing to git.
    let stripped;
    let ts = if let Some(dot) = iso_timestamp.find('.') {
        let after_frac = iso_timestamp[dot + 1..]
            .find(|c: char| !c.is_ascii_digit())
            .map(|i| dot + 1 + i)
            .unwrap_or(iso_timestamp.len());
        stripped = format!("{}{}", &iso_timestamp[..dot], &iso_timestamp[after_frac..]);
        stripped.as_str()
    } else {
        iso_timestamp
    };

    let out = Command::new("git")
        .args([
            "log",
            "--before",
            ts,
            "--max-count=1",
            "--format=%H",
        ])
        .current_dir(cwd)
        .output()
        .ok()?;

    if !out.status.success() {
        return None;
    }

    let sha = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if sha.is_empty() {
        // Timestamp predates all commits — fall back to the initial commit.
        let init = Command::new("git")
            .args(["rev-list", "--max-parents=0", "HEAD"])
            .current_dir(cwd)
            .output()
            .ok()?;
        let init_sha = String::from_utf8_lossy(&init.stdout).trim().to_string();
        if init_sha.is_empty() { None } else { Some(init_sha) }
    } else {
        Some(sha)
    }
}

/// Return true if the working tree has uncommitted changes.
pub fn is_dirty(cwd: &Path) -> bool {
    Command::new("git")
        .args(["status", "--porcelain"])
        .current_dir(cwd)
        .output()
        .map(|o| !o.stdout.is_empty())
        .unwrap_or(false)
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn git_toplevel(cwd: &Path) -> Result<PathBuf, WorktreeError> {
    let out = Command::new("git")
        .args(["rev-parse", "--show-toplevel"])
        .current_dir(cwd)
        .output()
        .map_err(WorktreeError::Io)?;

    if !out.status.success() {
        return Err(WorktreeError::NotAGitRepo);
    }

    let root = String::from_utf8_lossy(&out.stdout).trim().to_string();
    Ok(PathBuf::from(root))
}

/// Find a unique branch/directory name, auto-suffixing with `-2`, `-3`, …
fn resolve_unique_name(
    repo_root: &Path,
    base: &str,
) -> Result<(String, String), WorktreeError> {
    for attempt in 0..MAX_SUFFIX_RETRIES {
        let candidate = if attempt == 0 {
            base.to_string()
        } else {
            format!("{}-{}", base, attempt + 1)
        };
        let branch = format!("fork/{}", candidate);
        let wt_path = repo_root.join(".claude").join("worktrees").join(&candidate);

        let branch_exists = Command::new("git")
            .args(["rev-parse", "--verify", &branch])
            .current_dir(repo_root)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);

        if !branch_exists && !wt_path.exists() {
            return Ok((candidate, branch));
        }
    }

    Err(WorktreeError::NameExhausted(base.to_string(), MAX_SUFFIX_RETRIES))
}
