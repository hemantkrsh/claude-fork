//! Ratatui rendering — pure functions that take `&App` and a `Frame`.

use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, List, ListItem, Paragraph, Wrap},
};

use crate::{
    fork::Cutoff,
    session::TurnKind,
    tui::app::{App, Pane},
};

// ---------------------------------------------------------------------------
// Colour constants
// ---------------------------------------------------------------------------

const C_ACTIVE_BORDER: Color = Color::Green;
const C_INACTIVE_BORDER: Color = Color::DarkGray;
const C_USER: Color = Color::Yellow;
const C_ASST: Color = Color::Magenta;
const C_DIM: Color = Color::DarkGray;
const C_MATCH: Color = Color::LightGreen;
const C_COMPACTION: Color = Color::Blue;
const C_DIRTY: Color = Color::Yellow;
const C_ERROR: Color = Color::Red;
const C_WT_ON_FG: Color = Color::Black;
const C_WT_ON_BG: Color = Color::Green;

// ---------------------------------------------------------------------------
// Top-level draw
// ---------------------------------------------------------------------------

pub fn draw(frame: &mut Frame, app: &App) {
    let root = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(3), Constraint::Length(3)])
        .split(frame.area());

    let panes = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage(30),
            Constraint::Percentage(32),
            Constraint::Percentage(38),
        ])
        .split(root[0]);

    draw_sessions(frame, app, panes[0]);
    draw_turns(frame, app, panes[1]);
    draw_preview(frame, app, panes[2]);
    draw_footer(frame, app, root[1]);
}

// ---------------------------------------------------------------------------
// Sessions pane
// ---------------------------------------------------------------------------

fn draw_sessions(frame: &mut Frame, app: &App, area: ratatui::layout::Rect) {
    let items: Vec<ListItem> = app
        .filtered
        .iter()
        .map(|&idx| {
            let s = &app.sessions[idx];
            ListItem::new(Line::from(vec![
                Span::styled(
                    format!("{} ", s.modified),
                    Style::default().fg(C_DIM),
                ),
                Span::styled(
                    format!("({}) ", s.turns.len()),
                    Style::default().fg(Color::Cyan),
                ),
                Span::raw(s.display_title()),
            ]))
        })
        .collect();

    let border_color = if app.active_pane == Pane::Sessions {
        C_ACTIVE_BORDER
    } else {
        C_INACTIVE_BORDER
    };

    let list = List::new(items)
        .block(
            Block::default()
                .title(format!(" Sessions ({}) ", app.filtered.len()))
                .borders(Borders::ALL)
                .border_style(Style::default().fg(border_color)),
        )
        .highlight_style(
            Style::default()
                .bg(Color::DarkGray)
                .add_modifier(Modifier::BOLD),
        );

    frame.render_stateful_widget(list, area, &mut app.session_state.clone());
}

// ---------------------------------------------------------------------------
// Turns pane
// ---------------------------------------------------------------------------

fn draw_turns(frame: &mut Frame, app: &App, area: ratatui::layout::Rect) {
    let items: Vec<ListItem> = app
        .selected_session()
        .map(|s| {
            s.turns
                .iter()
                .enumerate()
                .map(|(i, t)| {
                    let role_color = match &t.kind {
                        TurnKind::User => C_USER,
                        TurnKind::Assistant { .. } => C_ASST,
                        TurnKind::CompactionBoundary => C_COMPACTION,
                    };

                    let match_indicator = if app.matching_turns.contains(&i) {
                        Span::styled("● ", Style::default().fg(C_MATCH))
                    } else {
                        Span::raw("  ")
                    };

                    let dim_style = if !t.is_selectable {
                        Style::default().fg(C_DIM)
                    } else {
                        Style::default()
                    };

                    ListItem::new(Line::from(vec![
                        match_indicator,
                        Span::styled(
                            format!("[{:02}] ", i),
                            Style::default().fg(C_DIM),
                        ),
                        Span::styled(
                            format!("{:<4} ", t.kind.label()),
                            Style::default().fg(role_color),
                        ),
                        Span::styled(&t.short, dim_style),
                    ]))
                })
                .collect()
        })
        .unwrap_or_default();

    let border_color = if app.active_pane == Pane::Turns {
        C_ACTIVE_BORDER
    } else {
        C_INACTIVE_BORDER
    };

    let cutoff_label = match app.cutoff {
        Cutoff::Inclusive => " Fork Cutoff (after) ",
        Cutoff::Exclusive => " Fork Cutoff (before) [b] ",
    };

    let list = List::new(items)
        .block(
            Block::default()
                .title(cutoff_label)
                .borders(Borders::ALL)
                .border_style(Style::default().fg(border_color)),
        )
        .highlight_style(
            Style::default()
                .bg(Color::DarkGray)
                .add_modifier(Modifier::BOLD),
        );

    frame.render_stateful_widget(list, area, &mut app.turn_state.clone());
}

// ---------------------------------------------------------------------------
// Preview pane
// ---------------------------------------------------------------------------

fn draw_preview(frame: &mut Frame, app: &App, area: ratatui::layout::Rect) {
    let role = app.selected_turn_role().unwrap_or("─");
    let text = app
        .selected_turn_full_text()
        .map(|t| format!("[{}]\n\n{}", role, t))
        .unwrap_or_else(|| "No turn selected".into());

    let preview = Paragraph::new(text)
        .block(
            Block::default()
                .title(" Preview (PgUp/PgDn) ")
                .borders(Borders::ALL),
        )
        .wrap(Wrap { trim: false })
        .scroll((app.preview_scroll, 0));

    frame.render_widget(preview, area);
}

// ---------------------------------------------------------------------------
// Footer bar
// ---------------------------------------------------------------------------

fn draw_footer(frame: &mut Frame, app: &App, area: ratatui::layout::Rect) {
    let content = if app.search_mode {
        Line::from(vec![
            Span::styled(
                " / ",
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw(app.search_query.as_str()),
            Span::styled("█", Style::default().fg(Color::Yellow)),
        ])
    } else {
        let mut spans: Vec<Span> = Vec::new();

        // Worktree badge.
        if app.use_worktree {
            spans.push(Span::styled(
                " [Worktree: ON] ",
                Style::default().fg(C_WT_ON_FG).bg(C_WT_ON_BG),
            ));
        } else {
            spans.push(Span::styled(
                " [Worktree: OFF] ",
                Style::default().fg(C_DIM),
            ));
        }

        // Git restore badge (only shown when worktree is on).
        if app.use_worktree {
            if app.restore_git_state {
                spans.push(Span::styled(
                    " [Git: restore] ",
                    Style::default().fg(C_WT_ON_FG).bg(Color::Blue),
                ));
            } else {
                spans.push(Span::styled(
                    " [Git: HEAD] ",
                    Style::default().fg(C_DIM),
                ));
            }
        }

        // Dirty warning.
        if app.dirty_warning {
            spans.push(Span::styled(
                " ⚠ dirty ",
                Style::default().fg(C_DIRTY),
            ));
        }

        // Worktree error (not a git repo).
        if let Some(err) = &app.worktree_error {
            spans.push(Span::styled(
                format!(" ✗ {} ", err),
                Style::default().fg(C_ERROR),
            ));
        }

        spans.push(Span::raw(
            "  Tab/←→: Pane  ↑↓/jk: Move  b: Before/After  /: Search  w: Worktree  t: Git restore  Enter: Fork  q: Quit",
        ));

        Line::from(spans)
    };

    let footer = Paragraph::new(content)
        .block(Block::default().borders(Borders::ALL));
    frame.render_widget(footer, area);
}
