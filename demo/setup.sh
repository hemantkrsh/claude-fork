#!/usr/bin/env bash
# demo/setup.sh — creates a fake Rust todo-app repo + matching Claude Code
# session so you can record a GIF of claude-fork in action.
#
# Usage: bash demo/setup.sh
# Then:  cd ~/demo-todo && claude-fork --worktree --dry-run

set -euo pipefail

DEMO_DIR="$HOME/demo-todo"
SESSION_ID="cafe0001-0000-4000-8000-000000000001"
SESSION_DIR="$HOME/.claude/projects/-Users-$(whoami)-demo-todo"

echo "==> Creating demo repo at $DEMO_DIR"

if [[ -d "$DEMO_DIR" ]]; then
  echo "    Already exists — removing and re-creating."
  rm -rf "$DEMO_DIR"
fi

mkdir -p "$DEMO_DIR/src"

cat > "$DEMO_DIR/Cargo.toml" << 'TOML'
[package]
name = "todo"
version = "0.1.0"
edition = "2021"
TOML

cd "$DEMO_DIR"
git init -q
git config user.email "demo@example.com"
git config user.name "Demo User"

# ----- commit 1: 2026-11-25 — basic add + list -----
cat > src/main.rs << 'RUST'
struct TodoList {
    tasks: Vec<String>,
}

impl TodoList {
    fn new() -> Self {
        TodoList { tasks: Vec::new() }
    }

    fn add(&mut self, task: &str) {
        self.tasks.push(task.to_string());
    }

    fn list(&self) {
        for (i, task) in self.tasks.iter().enumerate() {
            println!("{}. {}", i + 1, task);
        }
    }
}

fn main() {
    let mut list = TodoList::new();
    list.add("Buy groceries");
    list.add("Write tests");
    list.list();
}
RUST

git add Cargo.toml src/main.rs
GIT_AUTHOR_DATE="2026-11-25T10:00:00+00:00" \
GIT_COMMITTER_DATE="2026-11-25T10:00:00+00:00" \
  git commit -q -m "Initial todo app: add and list tasks"

# ----- commit 2: 2026-11-26 — done/toggle tracking -----
cat > src/main.rs << 'RUST'
struct TodoList {
    tasks: Vec<String>,
    done: Vec<bool>,
}

impl TodoList {
    fn new() -> Self {
        TodoList { tasks: Vec::new(), done: Vec::new() }
    }

    fn add(&mut self, task: &str) {
        self.tasks.push(task.to_string());
        self.done.push(false);
    }

    fn toggle(&mut self, idx: usize) {
        if let Some(d) = self.done.get_mut(idx) {
            *d = !*d;
        }
    }

    fn list(&self) {
        for (i, task) in self.tasks.iter().enumerate() {
            let mark = if self.done[i] { "x" } else { " " };
            println!("[{}] {}. {}", mark, i + 1, task);
        }
    }
}

fn main() {
    let mut list = TodoList::new();
    list.add("Buy groceries");
    list.toggle(0);
    list.add("Write tests");
    list.list();
}
RUST

git add src/main.rs
GIT_AUTHOR_DATE="2026-11-26T14:00:00+00:00" \
GIT_COMMITTER_DATE="2026-11-26T14:00:00+00:00" \
  git commit -q -m "Add done/completed tracking with Vec<bool>"

# ----- commit 3: 2026-11-27 — file persistence -----
cat > src/main.rs << 'RUST'
use std::{fs, io::{self, BufRead}};

struct TodoList {
    tasks: Vec<String>,
    done: Vec<bool>,
}

impl TodoList {
    fn new() -> Self {
        TodoList { tasks: Vec::new(), done: Vec::new() }
    }

    fn add(&mut self, task: &str) {
        self.tasks.push(task.to_string());
        self.done.push(false);
    }

    fn toggle(&mut self, idx: usize) {
        if let Some(d) = self.done.get_mut(idx) {
            *d = !*d;
        }
    }

    fn list(&self) {
        for (i, task) in self.tasks.iter().enumerate() {
            let mark = if self.done[i] { "x" } else { " " };
            println!("[{}] {}. {}", mark, i + 1, task);
        }
    }

    fn save(&self, path: &str) -> io::Result<()> {
        let lines: Vec<String> = self.tasks.iter().zip(&self.done)
            .map(|(t, d)| format!("{} {}", if *d { "[x]" } else { "[ ]" }, t))
            .collect();
        fs::write(path, lines.join("\n"))
    }

    fn load(path: &str) -> io::Result<Self> {
        let mut list = TodoList::new();
        if let Ok(file) = fs::File::open(path) {
            for line in io::BufReader::new(file).lines().flatten() {
                if line.len() < 4 { continue; }
                let done = line.starts_with("[x]");
                list.tasks.push(line[4..].to_string());
                list.done.push(done);
            }
        }
        Ok(list)
    }
}

fn main() {
    let mut list = TodoList::load("todo.txt").unwrap_or_else(|_| TodoList::new());
    list.add("Buy groceries");
    list.toggle(0);
    list.list();
    list.save("todo.txt").unwrap();
}
RUST

git add src/main.rs
GIT_AUTHOR_DATE="2026-11-27T16:00:00+00:00" \
GIT_COMMITTER_DATE="2026-11-27T16:00:00+00:00" \
  git commit -q -m "Add file persistence: save/load todo.txt"

echo "    Commits:"
git log --oneline

# ----- Claude Code session -----
echo "==> Writing session to $SESSION_DIR"
mkdir -p "$SESSION_DIR"

python3 - "$SESSION_DIR/$SESSION_ID.jsonl" "$DEMO_DIR" "$SESSION_ID" << 'PYEOF'
import json, sys

out_path, cwd, session_id = sys.argv[1], sys.argv[2], sys.argv[3]

uuids = [
    "cafe0002-0000-4000-8000-000000000002",  # 0  user: initial ask
    "cafe0003-0000-4000-8000-000000000003",  # 1  asst: basic todo
    "cafe0004-0000-4000-8000-000000000004",  # 2  user: add done status  <-- fork here
    "cafe0005-0000-4000-8000-000000000005",  # 3  asst: Vec<bool> impl
    "cafe0006-0000-4000-8000-000000000006",  # 4  user: add persistence
    "cafe0007-0000-4000-8000-000000000007",  # 5  asst: save/load impl
]

def u(msg_entry):
    text = msg_entry.pop("_text")
    return {"type": "user", "sessionId": session_id, "cwd": cwd,
            "isSidechain": False, **msg_entry,
            "message": {"role": "user", "content": [{"type": "text", "text": text}]}}

def a(msg_entry):
    text = msg_entry.pop("_text")
    return {"type": "assistant", "sessionId": session_id, "cwd": cwd,
            "isSidechain": False, **msg_entry,
            "message": {"role": "assistant", "content": [{"type": "text", "text": text}]}}

asst_1 = """\
Here's a minimal todo app to start:

```rust
struct TodoList {
    tasks: Vec<String>,
}

impl TodoList {
    fn new() -> Self { TodoList { tasks: Vec::new() } }

    fn add(&mut self, task: &str) {
        self.tasks.push(task.to_string());
    }

    fn list(&self) {
        for (i, task) in self.tasks.iter().enumerate() {
            println!("{}. {}", i + 1, task);
        }
    }
}

fn main() {
    let mut list = TodoList::new();
    list.add("Buy groceries");
    list.add("Write tests");
    list.list();
}
```

I've written this to `src/main.rs`."""

asst_3 = """\
Added `done: Vec<bool>` with a toggle:

```rust
struct TodoList {
    tasks: Vec<String>,
    done: Vec<bool>,  // parallel to tasks
}

impl TodoList {
    fn add(&mut self, task: &str) {
        self.tasks.push(task.to_string());
        self.done.push(false);
    }

    fn toggle(&mut self, idx: usize) {
        if let Some(d) = self.done.get_mut(idx) {
            *d = !*d;
        }
    }

    fn list(&self) {
        for (i, task) in self.tasks.iter().enumerate() {
            let mark = if self.done[i] { "x" } else { " " };
            println!("[{}] {}. {}", mark, i + 1, task);
        }
    }
}
```

Each `add` pushes `false` to `done`; `toggle` flips by index."""

asst_5 = """\
Added `save` and `load` methods:

```rust
fn save(&self, path: &str) -> io::Result<()> {
    let lines: Vec<String> = self.tasks.iter().zip(&self.done)
        .map(|(t, d)| format!("{} {}", if *d { "[x]" } else { "[ ]" }, t))
        .collect();
    fs::write(path, lines.join("\\n"))
}

fn load(path: &str) -> io::Result<Self> {
    let mut list = TodoList::new();
    if let Ok(file) = fs::File::open(path) {
        for line in io::BufReader::new(file).lines().flatten() {
            if line.len() < 4 { continue; }
            let done = line.starts_with("[x]");
            list.tasks.push(line[4..].to_string());
            list.done.push(done);
        }
    }
    Ok(list)
}
```

Format: `[ ] Buy groceries` / `[x] Buy groceries`."""

entries = [
    {"type": "ai-title", "sessionId": session_id, "aiTitle": "Building a Rust todo app"},
    u({"uuid": uuids[0], "parentUuid": None,
       "timestamp": "2026-11-25T09:50:00.000Z",
       "_text": "Create a simple Rust todo app. I want a Vec<String> for tasks with add and list functions."}),
    a({"uuid": uuids[1], "parentUuid": uuids[0],
       "timestamp": "2026-11-25T10:08:00.000Z",
       "_text": asst_1}),
    u({"uuid": uuids[2], "parentUuid": uuids[1],
       "timestamp": "2026-11-26T13:50:00.000Z",
       "_text": "Add done/completed status per task. Use a Vec<bool> in parallel with tasks, plus a toggle function."}),
    a({"uuid": uuids[3], "parentUuid": uuids[2],
       "timestamp": "2026-11-26T14:18:00.000Z",
       "_text": asst_3}),
    u({"uuid": uuids[4], "parentUuid": uuids[3],
       "timestamp": "2026-11-27T15:35:00.000Z",
       "_text": "Add file persistence — save to todo.txt on exit, load on start. One task per line prefixed with [x] or [ ]."}),
    a({"uuid": uuids[5], "parentUuid": uuids[4],
       "timestamp": "2026-11-27T16:28:00.000Z",
       "_text": asst_5}),
    {"type": "last-prompt", "sessionId": session_id,
     "lastPrompt": "Add file persistence", "leafUuid": uuids[5]},
]

with open(out_path, "w") as f:
    for e in entries:
        f.write(json.dumps(e) + "\n")

print(f"    Wrote {len(entries)} entries to {out_path}")
PYEOF

echo ""
echo "Done! To test:"
echo "  cd ~/demo-todo && claude-fork --worktree --dry-run"
echo ""
echo "Demo flow:"
echo "  1. TUI opens — the session 'Building a Rust todo app' should appear"
echo "  2. Press Enter → go to Turns pane"
echo "  3. Press j twice → land on [02] USR  Add done/completed status..."
echo "  4. Press w → [Worktree: ON]"
echo "  5. Press t → [Git: restore]"
echo "  6. Press Enter → fork!"
echo "  Expected: 'Restored to commit: <sha of commit 1>'"
echo ""
echo "To record with VHS: brew install vhs && vhs demo/record.tape"
