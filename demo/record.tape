# VHS tape — record demo GIF for claude-fork blog post.
# Install: brew install vhs
# Record:  vhs demo/record.tape
# Output:  demo/demo.gif

Output demo/demo.gif

Require claude-fork

Set FontSize 15
Set Width 220
Set Height 52
Set Theme "Dracula"
Set TypingSpeed 80ms

Hide
# Make sure we're in the demo repo (setup.sh must have run first).
Type "cd ~/demo-todo"
Enter
Show

# Type the command visibly
Type "claude-fork --worktree --dry-run"
Enter

# Give the TUI time to load and render
Sleep 2s

# Move from Sessions pane into Turns pane
Enter
Sleep 600ms

# Navigate down to [02] USR — "Add done/completed status..." (2 steps from top)
Type "j"
Sleep 350ms
Type "j"
Sleep 350ms

# Enable worktree: badge shows [Worktree: ON]
Type "w"
Sleep 800ms

# Enable git restore: badge shows [Git: restore]
Type "t"
Sleep 800ms

# Fork — confirm selection
Enter

# Show fork output: "Created git worktree: ...", "Restored to commit: ...", "Forked session: ..."
Sleep 2s
