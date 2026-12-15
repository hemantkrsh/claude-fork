# claude-fork

Browse your Claude Code sessions in a terminal UI, pick any turn, and fork the conversation from that point — creating a new session file and optionally an isolated git worktree.

Claude Code can only continue from the end of a session. This tool fills the gap.

![demo](demo/demo.gif)

---

## Install

**Pre-built binary** (no Rust needed):

Download the latest binary from the [Releases page](https://github.com/hemantkrsh/claude-fork/releases) (Apple Silicon only for now), untar, and move it to a directory on your PATH:

```sh
tar -xzf claude-fork-aarch64-apple-darwin.tar.gz
mv claude-fork /usr/local/bin/
```

Intel Mac users: build from source (see below).

**From source** (requires Rust 1.80+):

```sh
cargo install --path .
```

This installs to `~/.cargo/bin/claude-fork`, which `rustup` adds to your PATH automatically.

---

## Usage

Run from anywhere to browse all your sessions:

```sh
claude-fork --all
```

Or run from a project directory to see only that project's sessions:

```sh
claude-fork
```

Pick a session, pick a turn, press Enter. Claude Code opens the fork.

```sh
claude-fork --all               # all sessions, from any directory
claude-fork --worktree          # fork into an isolated git worktree
claude-fork --worktree -n name  # name the worktree branch
claude-fork --dry-run           # print the resume command without launching
```

You can also toggle worktree mode interactively with `w` inside the TUI — no CLI flag needed. The worktree is always created inside the selected session's own project directory.

Anything after `--` is passed through to `claude` when it launches. Use this to select a model for the forked session:

```sh
claude-fork -- --model opus        # latest Opus
claude-fork -- --model sonnet      # latest Sonnet
claude-fork -- --model claude-opus-5-5  # pin a specific version
```

---

## Keybindings

| Key | Action |
|-----|--------|
| `j` / `k` or `↑` / `↓` | Move up/down |
| `Tab` / `←` / `→` | Switch pane (Sessions ↔ Turns) |
| `Enter` | Confirm selection / navigate into Turns |
| `/` | Search (fuzzy, full-text across all turns) |
| `Esc` or `Enter` | Exit search |
| `b` | Toggle fork cutoff: include or exclude the selected turn |
| `w` | Toggle git worktree creation |
| `t` | Toggle git state restore (pins worktree to the commit nearest the turn's timestamp; requires `w`) |
| `PgUp` / `PgDn` | Scroll preview |
| `q` / `Esc` | Quit |

---

## How it works

Claude Code sessions are `.jsonl` files in `~/.claude/projects/<encoded-cwd>/`. Each entry has a `uuid` and `parentUuid`; the active branch is determined by walking backward from the most recent leaf.

`claude-fork` reads those files, lets you pick a cutoff point, and writes a new `.jsonl` with:
- a fresh session UUID
- the ancestor chain up to (or just before) the selected turn
- `sessionId` and `cwd` rewritten on every entry
- ephemeral entries (`ai-title`, `last-prompt`, etc.) dropped

Then it runs `claude --resume <new-id>` in the target directory.

---

## Git worktree + git state restore

With `--worktree`, the fork runs in `<repo>/.claude/worktrees/<name>` on a new branch `fork/<name>`.

With `t` toggled on, the worktree is created at the git commit that was most recent *at the time of the selected turn* (looked up via `git log --before=<turn-timestamp>`). This lets you restore both the conversation and the code to the same point in time.

---

## Cleaning up forks

```sh
claude-fork clean          # forks for the current project
claude-fork clean --all    # forks across all projects
```

Lists forked sessions with their branch and worktree path. Pick by number, range (`1,3-4`) or `all`, confirm, and each selected fork is removed: the session `.jsonl`, the git worktree and the `fork/<name>` branch. Stale forks (worktree directory already deleted) are pruned too.

Forks are found through their session file, via a `forkedFrom` marker written on every forked entry or a `cwd` under `.claude/worktrees/`. Worktrees or branches with no session file are not listed. Run `clean` from the same directory you launched the fork from; worktree forks are matched on their own project directory, so use `--all` to find them from elsewhere.

---

## Options

```
      --worktree        Create a git worktree for the fork
  -n, --name <NAME>     Name the worktree branch (implies --worktree)
      --all             Search sessions from all projects, not just the current directory
      --claude-bin      Path to the claude binary [env: CLAUDE_BIN] [default: claude]
      --dry-run         Print the resume command without launching claude

Subcommands:
  clean [--all]         Interactively remove forks (session, worktree, branch)
```
