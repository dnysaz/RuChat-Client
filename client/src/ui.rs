//! Render TUI.

use ratatui::{
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, List, ListItem, ListState, Paragraph},
    Frame,
};

use crate::app::{dm_key, room_key, App, Entry, Focus, Kind, Target};

pub fn draw(f: &mut Frame, app: &App) {
    let chunks = Layout::vertical([
        Constraint::Length(3),
        Constraint::Min(6),
        Constraint::Length(3),
        Constraint::Length(1),
    ])
    .split(f.area());

    draw_header(f, app, chunks[0]);

    let body = Layout::horizontal([
        Constraint::Percentage(22),
        Constraint::Percentage(54),
        Constraint::Percentage(24),
    ])
    .split(chunks[1]);

    draw_rooms(f, app, body[0]);
    draw_messages(f, app, body[1]);
    draw_users(f, app, body[2]);
    draw_input(f, app, chunks[2]);
    draw_footer(f, app, chunks[3]);
}

fn draw_header(f: &mut Frame, app: &App, area: Rect) {
    let conn = if app.connected {
        Span::styled("● online", Style::default().fg(Color::Green))
    } else {
        Span::styled("○ offline", Style::default().fg(Color::Red))
    };
    let line1 = Line::from(vec![
        Span::styled(
            " RuChat",
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw("  "),
        Span::styled(
            app.username.clone(),
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(" @ ", Style::default().fg(Color::DarkGray)),
        Span::styled(app.server.clone(), Style::default().fg(Color::White)),
        Span::raw("   "),
        conn,
    ]);

    let target_style = match app.target {
        Target::Room { .. } => Style::default().fg(Color::Green),
        Target::Dm { .. } => Style::default().fg(Color::Magenta),
        Target::None => Style::default().fg(Color::DarkGray),
    };
    let line2 = Line::from(vec![
        Span::styled(" Target: ", Style::default().fg(Color::DarkGray)),
        Span::styled(app.target_label(), target_style),
        Span::styled(
            format!("   {} room · {} user online", app.rooms.len(), app.users.len()),
            Style::default().fg(Color::DarkGray),
        ),
    ]);

    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::DarkGray));
    f.render_widget(Paragraph::new(vec![line1, line2]).block(block), area);
}

fn panel_block(title: &str, focused: bool) -> Block<'static> {
    let style = if focused {
        Style::default().fg(Color::Yellow)
    } else {
        Style::default().fg(Color::DarkGray)
    };
    Block::default()
        .borders(Borders::ALL)
        .border_style(style)
        .title(title.to_string())
}

fn draw_rooms(f: &mut Frame, app: &App, area: Rect) {
    let active_id = match &app.target {
        Target::Room { id, .. } => Some(id.as_str()),
        _ => None,
    };

    let items: Vec<ListItem> = app
        .rooms
        .iter()
        .map(|room| {
            let is_active = Some(room.id.as_str()) == active_id;
            let unread = app.unread.get(&room_key(&room.id)).copied().unwrap_or(0);
            let mut spans = vec![
                Span::styled(
                    if is_active { "▸ " } else { "  " },
                    Style::default().fg(Color::Cyan),
                ),
                Span::styled(
                    room.name.clone(),
                    Style::default().fg(if is_active { Color::Cyan } else { Color::White }),
                ),
                Span::styled(
                    format!(" ({})", room.member_count),
                    Style::default().fg(Color::DarkGray),
                ),
            ];
            if unread > 0 {
                spans.push(Span::styled(
                    format!(" ●{unread}"),
                    Style::default().fg(Color::Yellow),
                ));
            }
            ListItem::new(Line::from(spans))
        })
        .collect();

    let focused = app.focus == Focus::Rooms;
    let title = if focused { " Rooms ◂ " } else { " Rooms " };
    let list = List::new(items)
        .block(panel_block(title, focused))
        .highlight_style(Style::default().bg(Color::Rgb(45, 45, 65)))
        .highlight_symbol("›");

    let mut state = ListState::default();
    if !app.rooms.is_empty() {
        state.select(Some(app.room_sel.min(app.rooms.len() - 1)));
    }
    f.render_stateful_widget(list, area, &mut state);

    if app.rooms.is_empty() {
        let hint = Paragraph::new(vec![
            Line::from(Span::styled(
                "no rooms yet",
                Style::default().fg(Color::DarkGray),
            )),
            Line::from(Span::styled(
                "/create <name>",
                Style::default().fg(Color::DarkGray),
            )),
        ]);
        f.render_widget(hint, area.inner(ratatui::layout::Margin::new(2, 1)));
    }
}

fn draw_users(f: &mut Frame, app: &App, area: Rect) {
    let dm_active = match &app.target {
        Target::Dm { user } => Some(dm_key(user)),
        _ => None,
    };

    let items: Vec<ListItem> = app
        .users
        .iter()
        .map(|user| {
            let is_me = user.username.eq_ignore_ascii_case(&app.username);
            let is_active = dm_active.as_deref() == Some(dm_key(&user.username).as_str());
            let unread = app
                .unread
                .get(&dm_key(&user.username))
                .copied()
                .unwrap_or(0);
            let mut spans = vec![
                Span::styled(
                    if is_active { "▸ " } else { "  " },
                    Style::default().fg(Color::Magenta),
                ),
                Span::styled(
                    user.username.clone(),
                    Style::default().fg(if is_me { Color::Yellow } else { Color::White }),
                ),
            ];
            if is_me {
                spans.push(Span::styled(
                    " (you)",
                    Style::default().fg(Color::DarkGray),
                ));
            }
            if let Some(room) = &user.room {
                spans.push(Span::styled(
                    format!(" #{room}"),
                    Style::default().fg(Color::DarkGray),
                ));
            }
            if unread > 0 {
                spans.push(Span::styled(
                    format!(" ●{unread}"),
                    Style::default().fg(Color::Yellow),
                ));
            }
            ListItem::new(Line::from(spans))
        })
        .collect();

    let focused = app.focus == Focus::Users;
    let title = if focused { " Users ◂ " } else { " Users " };
    let list = List::new(items)
        .block(panel_block(title, focused))
        .highlight_style(Style::default().bg(Color::Rgb(45, 45, 65)))
        .highlight_symbol("›");

    let mut state = ListState::default();
    if !app.users.is_empty() {
        state.select(Some(app.user_sel.min(app.users.len() - 1)));
    }
    f.render_stateful_widget(list, area, &mut state);
}

fn draw_messages(f: &mut Frame, app: &App, area: Rect) {
    let width = area.width.saturating_sub(2) as usize;
    let entries = app.active_entries();
    let mut lines: Vec<Line<'static>> = Vec::new();

    if entries.is_empty() {
        if app.target == Target::None {
            for text in [
                "No conversation yet.",
                "",
                "  Tab     → switch panel Rooms / Users",
                "  ↑ ↓     → select an item, then Enter",
                "  /join <name>   enter a room",
                "  /create <name> create a new room",
                "  /who           list online users",
                "  /help          list commands",
            ] {
                lines.push(Line::from(Span::styled(
                    text,
                    Style::default().fg(Color::DarkGray),
                )));
            }
        } else {
            lines.push(Line::from(Span::styled(
                "No messages yet. Type something and press Enter.",
                Style::default().fg(Color::DarkGray),
            )));
        }
    } else {
        for entry in entries {
            lines.extend(entry_lines(entry, width));
        }
    }

    let view = area.height.saturating_sub(2) as usize;
    let total = lines.len();
    let max_offset = total.saturating_sub(view);
    let offset = max_offset.saturating_sub(app.scroll.min(max_offset));

    let paragraph = Paragraph::new(lines)
        .block(panel_block(" Chat ", false))
        .scroll((offset as u16, 0));
    f.render_widget(paragraph, area);
}

fn entry_lines(entry: &Entry, width: usize) -> Vec<Line<'static>> {
    match entry.kind {
        Kind::System => {
            let text = format!("· {}", entry.content);
            chunk_str(&text, width.max(16))
                .into_iter()
                .map(|chunk| {
                    Line::from(Span::styled(
                        chunk,
                        Style::default().fg(Color::DarkGray),
                    ))
                })
                .collect()
        }
        _ => {
            let (prefix_style, body_style) = match entry.kind {
                Kind::Chat => (Style::default().fg(Color::Cyan), Style::default().fg(Color::White)),
                Kind::Own => (
                    Style::default().fg(Color::Yellow),
                    Style::default().fg(Color::White),
                ),
                Kind::Dm => (
                    Style::default().fg(Color::Magenta),
                    Style::default().fg(Color::White),
                ),
                Kind::DmOwn => (
                    Style::default().fg(Color::Yellow),
                    Style::default().fg(Color::White),
                ),
                Kind::System => unreachable!(),
            };
            let prefix = format!("[{}] {}: ", entry.time, entry.sender);
            let prefix_len = prefix.chars().count();
            let body_width = width.saturating_sub(prefix_len).max(8);
            let chunks = chunk_str(&entry.content, body_width);

            let mut lines = Vec::with_capacity(chunks.len());
            for (index, chunk) in chunks.into_iter().enumerate() {
                if index == 0 {
                    lines.push(Line::from(vec![
                        Span::styled(prefix.clone(), prefix_style),
                        Span::styled(chunk, body_style),
                    ]));
                } else {
                    lines.push(Line::from(vec![
                        Span::raw(" ".repeat(prefix_len)),
                        Span::styled(chunk, body_style),
                    ]));
                }
            }
            lines
        }
    }
}

fn chunk_str(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    if text.is_empty() {
        return vec![String::new()];
    }
    let mut chunks = Vec::new();
    let mut current = String::new();
    let mut count = 0usize;
    for ch in text.chars() {
        if count >= width {
            chunks.push(std::mem::take(&mut current));
            count = 0;
        }
        current.push(ch);
        count += 1;
    }
    if !current.is_empty() {
        chunks.push(current);
    }
    chunks
}

fn draw_input(f: &mut Frame, app: &App, area: Rect) {
    let focused = app.focus == Focus::Input;
    let content = if app.input.is_empty() {
        Line::from(vec![
            Span::styled("> ", Style::default().fg(Color::DarkGray)),
            Span::styled(
                "type a message, or /help for commands",
                Style::default().fg(Color::DarkGray),
            ),
        ])
    } else {
        Line::from(vec![
            Span::styled("> ", Style::default().fg(Color::Yellow)),
            Span::styled(app.input.clone(), Style::default().fg(Color::White)),
        ])
    };

    let paragraph = Paragraph::new(content).block(panel_block(" Input ", focused));
    f.render_widget(paragraph, area);

    if focused {
        let cursor_x = area
            .x
            .saturating_add(2)
            .saturating_add(app.input.chars().count() as u16);
        let max_x = area.x + area.width.saturating_sub(2);
        f.set_cursor_position((cursor_x.min(max_x), area.y.saturating_add(1)));
    }
}

fn draw_footer(f: &mut Frame, app: &App, area: Rect) {
    let status_style = if app.status.starts_with('!') {
        Style::default().fg(Color::Red)
    } else {
        Style::default().fg(Color::Gray)
    };
    let line = Line::from(vec![
        Span::styled(app.status.clone(), status_style),
        Span::styled("   ·   ", Style::default().fg(Color::DarkGray)),
        Span::styled(
            "[Tab] panels  [↑↓] select  [Enter] open/send  [PgUp/PgDn] scroll  [Ctrl+C] quit",
            Style::default().fg(Color::DarkGray),
        ),
    ]);
    f.render_widget(Paragraph::new(line), area);
}
