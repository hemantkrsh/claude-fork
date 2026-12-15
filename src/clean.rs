//! `claude-fork clean`: find forked sessions and remove them together with
//! their git worktree and `fork/<name>` branch.

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use crate::{
    error::SessionError,
    fork::chain::FORKED_FROM_KEY,
    session::{discover::encode_project_path, load_session},
};

/// A forked session plus the git artifacts attached to it.
#[derive(Debug, Clone)]
pub struct ForkInfo {
    pub session_path: PathBuf,
    pub session_id: String,
    pub title: String,
    pub modified: String,
    /// Working directory recorded in the session.
    pub cwd: Option<PathBuf>,
    /// Worktree path, when the fork lives in `<repo>/.claude/worktrees/<name>`.
    pub worktree: Option<PathBuf>,
    /// `fork/<name>` branch for a worktree fork.
    pub branch: Option<String>,
    /// The worktree directory no longer exists.
    pub stale: bool,
}

/// Split `<repo>/.claude/worktrees/<name>[/...]` into `(repo, name)`.
pub fn parse_worktree_path(cwd: &Path) -> Option<(PathBuf, String)> {
    let comps: Vec<_> = cwd.components().collect();
    let idx = (1..comps.len().saturating_sub(2)).find(|&i| {
        comps[i].as_os_str() == ".claude" && comps[i + 1].as_os_str() == "worktrees"
    })?;
    let name = comps.get(idx + 2)?.as_os_str().to_string_lossy().into_owned();
    let repo: PathBuf = comps[..idx].iter().collect();
    Some((repo, name))
}

/// Find forks under `projects_dir` (normally `~/.claude/projects`).
///
/// Without `all`, only the project directory for `cwd` is scanned.  Sessions
/// are returned newest-first.
pub fn find_forks_in(
    projects_dir: &Path,
    cwd: &Path,
    all: bool,
) -> Result<Vec<ForkInfo>, SessionError> {
    if !projects_dir.exists() {
        return Ok(Vec::new());
    }
    let canon_cwd = fs::canonicalize(cwd).unwrap_or_else(|_| cwd.to_path_buf());
    let encoded_cwd = encode_project_path(&canon_cwd);
    // Worktree forks are stored under their own project dir, which starts
    // with the repo's encoded path followed by `/.claude/worktrees/`.
    let wt_prefix = encode_project_path(&canon_cwd.join(".claude").join("worktrees")) + "-";
    let marker = format!("\"{}\"", FORKED_FROM_KEY);

    let mut out: Vec<(std::time::SystemTime, ForkInfo)> = Vec::new();
    let dirs = fs::read_dir(projects_dir)
        .map_err(|e| SessionError::Io(projects_dir.to_path_buf(), e))?;
    for dir in dirs.flatten() {
        let dir_path = dir.path();
        if !dir_path.is_dir() {
            continue;
        }
        let dir_name = dir.file_name().to_string_lossy().into_owned();
        let is_wt_dir = !all && dir_name.starts_with(&wt_prefix);
        if !all && dir_name != encoded_cwd && !is_wt_dir {
            continue;
        }
        let Ok(files) = fs::read_dir(&dir_path) else { continue };
        for file in files.flatten() {
            let path = file.path();
            let name = file.file_name().to_string_lossy().into_owned();
            if !name.ends_with(".jsonl")
                || name.contains(".superseded-")
                || name.contains(".orphaned-")
            {
                continue;
            }
            let Ok(Some(session)) = load_session(&path) else { continue };
            let wt = session.project_cwd.as_deref().and_then(parse_worktree_path);
            if is_wt_dir && !matches!(&wt, Some((repo, _)) if *repo == canon_cwd) {
                continue;
            }
            let marked = session.raw_lines.iter().any(|l| l.contains(&marker));
            if !marked && wt.is_none() {
                continue;
            }
            let (worktree, branch, stale) = match &wt {
                Some((repo, n)) => {
                    let p = repo.join(".claude").join("worktrees").join(n);
                    let stale = !p.exists();
                    (Some(p), Some(format!("fork/{n}")), stale)
                }
                None => (None, None, false),
            };
            out.push((
                session.mtime,
                ForkInfo {
                    session_path: path,
                    session_id: session.id.clone(),
                    title: session.display_title().to_string(),
                    modified: session.modified.clone(),
                    cwd: session.project_cwd.clone(),
                    worktree,
                    branch,
                    stale,
                },
            ));
        }
    }
    out.sort_by(|a, b| b.0.cmp(&a.0));
    Ok(out.into_iter().map(|(_, f)| f).collect())
}

/// Find forks using `$HOME/.claude/projects`.
pub fn find_forks(cwd: &Path, all: bool) -> Result<Vec<ForkInfo>, SessionError> {
    let home = std::env::var("HOME").map_err(|_| SessionError::HomeNotSet)?;
    find_forks_in(&PathBuf::from(home).join(".claude").join("projects"), cwd, all)
}

/// Remove a fork: session file, worktree and branch.  Returns warnings for
/// the non-fatal steps that failed.
pub fn remove_fork(fork: &ForkInfo) -> Result<Vec<String>, std::io::Error> {
    let mut warnings = Vec::new();

    if let (Some(wt), Some(branch)) = (&fork.worktree, &fork.branch) {
        // repo = wt/../../..
        let repo = wt.ancestors().nth(3).map(Path::to_path_buf);
        if let Some(repo) = repo.filter(|r| r.exists()) {
            if !fork.stale {
                let o = git(&repo, &["worktree", "remove", "--force", &wt.to_string_lossy()])?;
                if !o.0 {
                    warnings.push(format!("git worktree remove failed: {}", o.1.trim()));
                }
            }
            let _ = git(&repo, &["worktree", "prune"]);
            let exists = git(&repo, &["rev-parse", "--verify", "--quiet", branch])?.0;
            if exists {
                let o = git(&repo, &["branch", "-D", branch])?;
                if !o.0 {
                    warnings.push(format!("git branch -D {branch} failed: {}", o.1.trim()));
                }
            }
        } else {
            warnings.push(format!("repository for {} not found", wt.display()));
        }
    }

    match fs::remove_file(&fork.session_path) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    Ok(warnings)
}

fn git(repo: &Path, args: &[&str]) -> std::io::Result<(bool, String)> {
    let o = Command::new("git").args(args).current_dir(repo).output()?;
    Ok((o.status.success(), String::from_utf8_lossy(&o.stderr).into_owned()))
}

/// Parse a selection like `1,3-4`, `all` or `a` into zero-based indices.
pub fn parse_selection(input: &str, len: usize) -> Option<Vec<usize>> {
    let input = input.trim().to_lowercase();
    if input == "all" || input == "a" {
        return Some((0..len).collect());
    }
    let mut picked = Vec::new();
    for part in input.split(|c: char| c == ',' || c.is_whitespace()).filter(|p| !p.is_empty()) {
        let (lo, hi) = match part.split_once('-') {
            Some((a, b)) => (a.parse::<usize>().ok()?, b.parse::<usize>().ok()?),
            None => {
                let n = part.parse::<usize>().ok()?;
                (n, n)
            }
        };
        if lo == 0 || hi < lo || hi > len {
            return None;
        }
        picked.extend((lo - 1)..hi);
    }
    picked.sort_unstable();
    picked.dedup();
    Some(picked)
}
