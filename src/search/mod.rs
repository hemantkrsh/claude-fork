//! Fuzzy search over sessions and their turn contents.
//!
//! Uses `nucleo-matcher` (the same engine as the Helix editor) for fast,
//! zero-allocation matching.  Search covers the full text of every turn,
//! the ai-title, and the project label.

use nucleo_matcher::{
    pattern::{CaseMatching, Normalization, Pattern},
    Config, Matcher, Utf32Str,
};

use crate::session::Session;

pub struct Searcher {
    matcher: Matcher,
}

impl Searcher {
    pub fn new() -> Self {
        Self {
            matcher: Matcher::new(Config::DEFAULT),
        }
    }

    /// Return the indices into `sessions` that match `query`, sorted by score
    /// (highest first).  Returns all indices if `query` is empty.
    pub fn filter(&mut self, sessions: &[Session], query: &str) -> Vec<usize> {
        if query.is_empty() {
            return (0..sessions.len()).collect();
        }

        let pattern = Pattern::parse(query, CaseMatching::Ignore, Normalization::Smart);

        let mut scored: Vec<(u32, usize)> = sessions
            .iter()
            .enumerate()
            .filter_map(|(idx, s)| {
                let haystack_str = build_haystack(s);
                let mut buf = Vec::new();
                let haystack = Utf32Str::new(&haystack_str, &mut buf);
                pattern
                    .score(haystack, &mut self.matcher)
                    .map(|score| (score, idx))
            })
            .collect();

        scored.sort_by(|a, b| b.0.cmp(&a.0));
        scored.into_iter().map(|(_, idx)| idx).collect()
    }

    /// Return (turn index, score) pairs for turns in a session that match
    /// the query.  Used to highlight matching turns in the turn pane.
    pub fn matching_turns(&mut self, session: &Session, query: &str) -> Vec<(usize, u32)> {
        if query.is_empty() {
            return Vec::new();
        }

        let pattern = Pattern::parse(query, CaseMatching::Ignore, Normalization::Smart);

        session
            .turns
            .iter()
            .enumerate()
            .filter_map(|(idx, t)| {
                let mut buf = Vec::new();
                let haystack = Utf32Str::new(&t.full, &mut buf);
                pattern
                    .score(haystack, &mut self.matcher)
                    .map(|score| (idx, score))
            })
            .collect()
    }
}

impl Default for Searcher {
    fn default() -> Self {
        Self::new()
    }
}

fn build_haystack(s: &Session) -> String {
    let mut parts = Vec::new();
    if let Some(title) = &s.ai_title {
        parts.push(title.clone());
    }
    parts.push(s.project_label.clone());
    for t in &s.turns {
        parts.push(t.full.clone());
    }
    parts.join(" ")
}
