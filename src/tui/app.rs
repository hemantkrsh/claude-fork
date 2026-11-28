//! TUI application state and event handling.

use std::collections::HashSet;

use ratatui::widgets::ListState;
use uuid::Uuid;

use crate::{
    fork::Cutoff,
    search::Searcher,
    session::Session,
};

// ---------------------------------------------------------------------------
// Pane
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pane {
    Sessions,
    Turns,
}

// ---------------------------------------------------------------------------
// App
// ---------------------------------------------------------------------------

pub struct App {
    // --- data ---
    pub sessions: Vec<Session>,
    /// Indices into `sessions` after filtering, sorted by score.
    pub filtered: Vec<usize>,
    /// Turns in the selected session that match the search query.
    pub matching_turns: HashSet<usize>,

    // --- list state ---
    pub session_state: ListState,
    pub turn_state: ListState,

    // --- navigation ---
    pub active_pane: Pane,
    pub preview_scroll: u16,

    // --- search ---
    pub search_mode: bool,
    pub search_query: String,
    pub searcher: Searcher,

    // --- fork options ---
    pub use_worktree: bool,
    pub worktree_name: Option<String>,
    pub cutoff: Cutoff,
    /// Restore code to the git commit nearest the selected turn's timestamp.
    /// Only meaningful when `use_worktree` is also true.
    pub restore_git_state: bool,

    // --- status messages ---
    /// Set when the worktree flag is on but the cwd is not a git repo.
    pub worktree_error: Option<String>,
    /// Set when the working tree is dirty.
    pub dirty_warning: bool,
}

impl App {
    pub fn new(sessions: Vec<Session>, use_worktree: bool, worktree_name: Option<String>) -> Self {
        let filtered: Vec<usize> = (0..sessions.len()).collect();
        let mut session_state = ListState::default();
        if !filtered.is_empty() {
            session_state.select(Some(0));
        }
        let mut turn_state = ListState::default();
        if sessions
            .first()
            .map(|s| !s.turns.is_empty())
            .unwrap_or(false)
        {
            turn_state.select(Some(0));
        }

        Self {
            sessions,
            filtered,
            matching_turns: HashSet::new(),
            session_state,
            turn_state,
            active_pane: Pane::Sessions,
            preview_scroll: 0,
            search_mode: false,
            search_query: String::new(),
            searcher: Searcher::new(),
            use_worktree,
            worktree_name,
            cutoff: Cutoff::Inclusive,
            restore_git_state: false,
            worktree_error: None,
            dirty_warning: false,
        }
    }

    // -----------------------------------------------------------------------
    // Accessors
    // -----------------------------------------------------------------------

    pub fn selected_session(&self) -> Option<&Session> {
        let list_idx = self.session_state.selected()?;
        let real_idx = *self.filtered.get(list_idx)?;
        self.sessions.get(real_idx)
    }

    pub fn selected_turn_uuid(&self) -> Option<Uuid> {
        let session = self.selected_session()?;
        let t_idx = self.turn_state.selected()?;
        let turn = session.turns.get(t_idx)?;
        if turn.is_selectable {
            Some(turn.uuid)
        } else {
            None
        }
    }

    pub fn selected_turn_full_text(&self) -> Option<&str> {
        let session = self.selected_session()?;
        let t_idx = self.turn_state.selected()?;
        Some(&session.turns.get(t_idx)?.full)
    }

    pub fn selected_turn_role(&self) -> Option<&str> {
        let session = self.selected_session()?;
        let t_idx = self.turn_state.selected()?;
        Some(session.turns.get(t_idx)?.kind.label())
    }

    // -----------------------------------------------------------------------
    // Filtering
    // -----------------------------------------------------------------------

    pub fn apply_filter(&mut self) {
        self.filtered = self.searcher.filter(&self.sessions, &self.search_query);

        if self.filtered.is_empty() {
            self.session_state.select(None);
        } else {
            self.session_state.select(Some(0));
            self.turn_state.select(Some(0));
            self.preview_scroll = 0;
        }

        self.update_matching_turns();
    }

    fn update_matching_turns(&mut self) {
        self.matching_turns.clear();
        // Avoid holding a &Session reference while calling &mut self.searcher.
        let session_idx = self
            .session_state
            .selected()
            .and_then(|i| self.filtered.get(i))
            .copied();
        if let Some(real_idx) = session_idx {
            let query = self.search_query.clone();
            let hits = self.searcher.matching_turns(&self.sessions[real_idx], &query);
            for (idx, _) in hits {
                self.matching_turns.insert(idx);
            }
        }
    }

    // -----------------------------------------------------------------------
    // Navigation
    // -----------------------------------------------------------------------

    pub fn move_session(&mut self, delta: i32) {
        if self.filtered.is_empty() {
            return;
        }
        let len = self.filtered.len();
        let cur = self.session_state.selected().unwrap_or(0) as i32;
        let next = ((cur + delta).rem_euclid(len as i32)) as usize;
        self.session_state.select(Some(next));
        self.turn_state.select(Some(0));
        self.preview_scroll = 0;
        self.update_matching_turns();
    }

    pub fn move_turn(&mut self, delta: i32) {
        let Some(session) = self.selected_session() else { return };
        let len = session.turns.len();
        if len == 0 {
            return;
        }
        let cur = self.turn_state.selected().unwrap_or(0) as i32;
        let next = ((cur + delta).rem_euclid(len as i32)) as usize;
        self.turn_state.select(Some(next));
        self.preview_scroll = 0;
    }

    pub fn scroll_preview(&mut self, delta: i16) {
        if delta > 0 {
            self.preview_scroll = self.preview_scroll.saturating_add(delta as u16);
        } else {
            self.preview_scroll = self.preview_scroll.saturating_sub((-delta) as u16);
        }
    }

    // -----------------------------------------------------------------------
    // Push a streamed session (background loading)
    // -----------------------------------------------------------------------

    pub fn push_session(&mut self, session: Session) {
        self.sessions.push(session);
        // Re-apply filter with the new session added.
        self.apply_filter();
        // Restore the selection to 0 if nothing was selected.
        if self.session_state.selected().is_none() && !self.filtered.is_empty() {
            self.session_state.select(Some(0));
        }
    }
}
