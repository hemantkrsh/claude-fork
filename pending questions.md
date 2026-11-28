# Pending Questions & Future Ideas

## Decided / Implemented

All original implementation questions have been answered and the core tool is built.

---

## Future Feature: Git State Restore on Fork

**Problem**: Claude Code sessions don't store git SHAs per turn. If you want to go back to the code state at a specific conversation turn, there's no built-in link between turn timestamps and git commits.

**Key insight**: every turn has a `timestamp` field; git has `git log --before=<timestamp>`.

### Options

**Option A — Display only (least invasive)**
- Show nearest git commit SHA next to each turn in the preview pane.
- Example: `Nearest commit: abc1234 (Nov 27 14:32)`
- User copies SHA and does the checkout themselves.
- Zero risk, zero code change to fork logic.

**Option B — Checkout on fork (the useful one) ✓ Recommended**
- When forking with `--worktree`, instead of `git worktree add ... HEAD`, look up the nearest commit at the selected turn's timestamp and create the worktree at that SHA.
- Command: `git log --before=<turn.timestamp> --max-count=1 --format=%H`
- Forks both the conversation AND the code to that moment.
- Add a TUI toggle key (e.g. `t`): "Restore git state: ON/OFF"
- Edge cases:
  - Turn timestamp predates any commit → fall back to initial commit (oldest available code state)
  - Turn has no timestamp field → can't do temporal lookup; fall back to HEAD (no anchor)
  - Dirty working tree → warn before checkout

**Option C — Annotate sessions with commit range**
- In the sessions pane, show the commit range the session spans: `abc123..def456`
- Helps the user pick which session's code era to restore before even opening turns.
- Purely informational; complements B.

---

## Other Deferred Items

- **CI workflow**: GitHub Actions (`cargo test` + `cargo clippy -- -D warnings`) — deferred, worth adding before first public push.
- **`native_fork.jsonl` dedicated test**: a test specifically asserting fork-of-a-fork behavior (implicit coverage exists via other tests).
- **Pre-compaction turns as scroll history**: show greyed-out pre-compaction turns in the turns pane so users can see full conversation history (currently hidden after compact boundary).
