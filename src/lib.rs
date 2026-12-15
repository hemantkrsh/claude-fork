//! `claude-fork` library.
//!
//! The domain logic lives here (session parsing, fork writing, worktree
//! creation, search).  Only `main.rs` and `tui/` use `anyhow`.

pub mod clean;
pub mod error;
pub mod fork;
pub mod search;
pub mod session;
pub mod tui;
pub mod worktree;
