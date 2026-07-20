use ratatui::{
    prelude::*,
    widgets::{Block, BorderType, Borders, Paragraph},
};

use super::app::{App, Screen};
use super::theme;
use super::widgets;

pub(super) fn format_size(bytes: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = 1024 * KB;
    const GB: u64 = 1024 * MB;

    if bytes >= GB {
        format!("{:.1} GB", bytes as f64 / GB as f64)
    } else if bytes >= MB {
        format!("{:.1} MB", bytes as f64 / MB as f64)
    } else if bytes >= KB {
        format!("{:.1} KB", bytes as f64 / KB as f64)
    } else {
        format!("{} B", bytes)
    }
}

pub fn draw(f: &mut Frame, app: &mut App) {
    match app.screen {
        Screen::Main => draw_main(f, app),
        Screen::Settings => super::settings::draw_settings(f, app),
        Screen::ConfigEditor => super::config_editor::draw_config_editor(f, app),
    }
}

fn draw_main(f: &mut Frame, app: &mut App) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(widgets::HEADER_HEIGHT),
            Constraint::Length(3),
            Constraint::Min(0),
            Constraint::Length(2),
        ])
        .split(f.area());

    let tagline = format!("{} games in catalog", app.index.games().len());
    widgets::render_header(f, chunks[0], app.anim_tick, &tagline);
    render_search_bar(f, app, chunks[1]);
    render_main_area(f, app, chunks[2]);
    render_status_bar(f, app, chunks[3]);
}

fn render_search_bar(f: &mut Frame, app: &App, area: Rect) {
    let (title_spans, border) = if app.search_query.is_empty() {
        (
            vec![Span::styled(" ⌕ SEARCH ", theme::bold(theme::DIM))],
            theme::FAINT,
        )
    } else if app.filtered.is_empty() {
        (
            vec![
                Span::styled(" ⌕ SEARCH ", theme::bold(theme::RED)),
                Span::styled("· no match ", theme::fg(theme::RED)),
            ],
            theme::scale(theme::RED, 0.7),
        )
    } else {
        (
            {
                let mut spans = theme::gradient_spans(" ⌕ SEARCH ", theme::PHOSPHOR, true);
                spans.push(Span::styled(
                    format!("· {} matches ", app.filtered.len()),
                    theme::fg(theme::DIM),
                ));
                spans
            },
            theme::scale(theme::AMBER, 0.6),
        )
    };

    // Blinking block cursor, driven by the idle animation tick.
    let cursor = if app.anim_tick % 8 < 4 { "▌" } else { " " };
    let content = Line::from(vec![
        Span::styled("❯ ", theme::bold(theme::GOLD)),
        Span::styled(app.search_query.clone(), theme::bold(theme::INK)),
        Span::styled(cursor, theme::fg(theme::AMBER)),
    ]);

    let paragraph = Paragraph::new(content).block(
        Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(theme::fg(border))
            .title(Line::from(title_spans)),
    );
    f.render_widget(paragraph, area);
}

fn render_main_area(f: &mut Frame, app: &mut App, area: Rect) {
    let main_chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(40), Constraint::Percentage(60)])
        .split(area);

    render_game_list(f, app, main_chunks[0]);
    super::details::render_detail_panel(f, app, main_chunks[1]);
}

fn list_title(app: &App) -> Line<'static> {
    let label = if app.show_cached_only {
        " ◈ CACHE "
    } else {
        " ◈ GAMES "
    };
    let mut spans = theme::gradient_spans(label, theme::PHOSPHOR, true);
    spans.push(Span::styled(
        format!("{} ", app.filtered.len()),
        theme::bold(theme::INK),
    ));
    if app.show_cached_only {
        spans.push(Span::styled(
            format!("· {} ", format_size(app.cache_total_size)),
            theme::fg(theme::TEAL),
        ));
    }
    let platform_label = match app.platform_filter {
        None => "ALL",
        Some(eisodos_core::Platform::Dos) => "DOS",
        Some(eisodos_core::Platform::Win3x) => "WIN3X",
        Some(eisodos_core::Platform::Win9x) => "WIN9X",
    };
    spans.push(Span::styled(
        format!("· {} · {} ", platform_label, app.sort_order),
        theme::fg(theme::DIM),
    ));
    Line::from(spans)
}

fn render_game_list(f: &mut Frame, app: &mut App, area: Rect) {
    let inner_w = area.width.saturating_sub(2) as usize;
    let rows = area.height.saturating_sub(2) as usize;
    let visible = (rows / 2).max(1);
    let total = app.filtered.len();

    // Window bookkeeping: keep the selection inside the visible window.
    if app.selected < app.list_offset {
        app.list_offset = app.selected;
    }
    if app.selected + 1 > app.list_offset + visible {
        app.list_offset = app.selected + 1 - visible;
    }
    let max_off = total.saturating_sub(visible);
    if app.list_offset > max_off {
        app.list_offset = max_off;
    }

    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(theme::fg(theme::scale(theme::AMBER, 0.6)))
        .title(list_title(app));

    if total == 0 {
        f.render_widget(empty_list_paragraph(app, rows).block(block), area);
        return;
    }

    let app = &*app;
    let mut lines: Vec<Line<'static>> = Vec::with_capacity(visible * 2);
    let end = (app.list_offset + visible).min(total);
    for list_idx in app.list_offset..end {
        let (line1, line2) = game_row(app, list_idx, inner_w);
        lines.push(line1);
        lines.push(line2);
    }

    f.render_widget(Paragraph::new(lines).block(block), area);

    // Gradient scrollbar over the right border column, inside the corners.
    let bar_area = Rect {
        x: area.x + area.width.saturating_sub(1),
        y: area.y + 1,
        width: 1,
        height: area.height.saturating_sub(2),
    };
    widgets::render_scrollbar(f, bar_area, total, app.list_offset, visible);
}

fn empty_list_paragraph(app: &App, rows: usize) -> Paragraph<'static> {
    let mut lines: Vec<Line<'static>> = Vec::new();
    for _ in 0..(rows / 2).saturating_sub(1) {
        lines.push(Line::from(""));
    }
    if app.search_query.is_empty() {
        lines.push(theme::gradient_line(
            "no games indexed",
            &[theme::DIM, theme::FAINT],
            false,
        ));
        lines.push(Line::from(Span::styled(
            "press F2 to configure your sources",
            theme::fg(theme::FAINT),
        )));
    } else {
        lines.push(theme::gradient_line(
            "⌕ nothing matches",
            &[theme::AMBER, theme::DIM],
            false,
        ));
        lines.push(Line::from(Span::styled(
            "Esc clears the search",
            theme::fg(theme::FAINT),
        )));
    }
    Paragraph::new(lines).alignment(Alignment::Center)
}

/// Build the two display lines for one game row: an alternating-tint row
/// with cached glyph, title, platform pill and a dim metadata line — or a
/// pulsing ember glow when selected.
fn game_row(app: &App, list_idx: usize, inner_w: usize) -> (Line<'static>, Line<'static>) {
    let game = &app.index.games()[app.filtered[list_idx].0];
    let is_cached = app.cached_set.contains(&game.id);
    let is_selected = list_idx == app.selected;
    let unavailable = !app.root_available_for(game.platform) && !is_cached;

    let pulse = theme::pulse(app.anim_tick, 14);
    let row_bg = if is_selected {
        theme::lerp(theme::SELECT_LO, theme::SELECT_HI, pulse)
    } else if list_idx.is_multiple_of(2) {
        theme::BG0
    } else {
        theme::BG1
    };
    let bg = theme::c(row_bg);
    let on_bg = |rgb: theme::Rgb| theme::fg(rgb).bg(bg);

    let prefix = if is_selected {
        Span::styled(
            "▍ ",
            theme::bold(theme::lerp(theme::AMBER, theme::GOLD, pulse)).bg(bg),
        )
    } else {
        Span::styled("  ", Style::new().bg(bg))
    };

    let icon = if is_cached {
        Span::styled("● ", on_bg(theme::TEAL))
    } else if unavailable {
        Span::styled("○ ", on_bg(theme::FAINT))
    } else {
        Span::styled("  ", Style::new().bg(bg))
    };

    // Right side: optional cache size, then the platform pill + margin.
    let size_str = if app.show_cached_only {
        app.cache_sizes.get(&game.id).map(|&b| format_size(b))
    } else {
        None
    };
    let size_w = size_str
        .as_ref()
        .map(|s| s.chars().count() + 1)
        .unwrap_or(0);
    let right_w = size_w + widgets::PILL_WIDTH + 1;

    let title_max = inner_w.saturating_sub(4 + right_w + 1);
    let title = theme::truncate(&game.title, title_max);
    let title_w = title.chars().count();
    let title_style = if is_selected {
        theme::bold(theme::GOLD).bg(bg)
    } else if unavailable {
        on_bg(theme::FAINT)
    } else {
        on_bg(theme::INK)
    };

    let pad = inner_w.saturating_sub(4 + title_w + right_w);
    let mut line1 = vec![
        prefix,
        icon,
        Span::styled(title, title_style),
        Span::styled(" ".repeat(pad), Style::new().bg(bg)),
    ];
    if let Some(size) = size_str {
        line1.push(Span::styled(format!("{size} "), on_bg(theme::GOLD)));
    }
    line1.push(widgets::platform_pill(game.platform));
    line1.push(Span::styled(" ", Style::new().bg(bg)));

    // Metadata line: year · developer · genre, dimmed beneath the title.
    let mut meta_parts: Vec<String> = Vec::new();
    if let Some(year) = game.year() {
        meta_parts.push(year.to_string());
    }
    if let Some(dev) = game.developer.as_deref() {
        meta_parts.push(dev.to_string());
    }
    if let Some(genre) = game.genre.as_deref() {
        if !genre.is_empty() {
            meta_parts.push(genre.to_string());
        }
    }
    let meta = theme::truncate(&meta_parts.join(" · "), inner_w.saturating_sub(5));
    let meta_w = meta.chars().count();
    let meta_style = if is_selected {
        on_bg(theme::DIM)
    } else {
        on_bg(theme::FAINT)
    };
    let line2 = vec![
        Span::styled("    ", Style::new().bg(bg)),
        Span::styled(meta, meta_style),
        Span::styled(
            " ".repeat(inner_w.saturating_sub(4 + meta_w)),
            Style::new().bg(bg),
        ),
    ];

    (Line::from(line1), Line::from(line2))
}

/// Root-unavailable banner text for the status bar, or `None` if the
/// relevant collection root is fine. Uses the selected game's platform when
/// there is one (each platform depends on its own configured source root —
/// see finding 3.5); falls back to the DOS root when nothing is selected.
fn root_unavailable_message(app: &App) -> Option<String> {
    let platform = app
        .selected_game()
        .map(|g| g.platform)
        .unwrap_or(eisodos_core::Platform::Dos);

    if app.root_available_for(platform) {
        return None;
    }

    let configured: Option<&std::path::Path> = match platform {
        eisodos_core::Platform::Dos => Some(app.config.source_path.as_path()),
        eisodos_core::Platform::Win3x => app.config.win3x_source_path.as_deref(),
        eisodos_core::Platform::Win9x => app.config.win9x_source_path.as_deref(),
    };

    Some(match configured {
        Some(p) if !p.as_os_str().is_empty() => {
            format!("games directory unavailable: {}", p.display())
        }
        _ => "games directory not configured".to_string(),
    })
}

fn render_status_bar(f: &mut Frame, app: &App, area: Rect) {
    let status_chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Length(1)])
        .split(area);

    // Top line: a warm-to-cold gradient rule.
    f.render_widget(
        Paragraph::new(widgets::rule_line(area.width as usize, theme::SPECTRUM)),
        status_chunks[0],
    );

    const BINDINGS: &[(&str, &str)] = &[
        ("↵", "Launch"),
        ("⇥", "Sort"),
        ("^P", "Platform"),
        ("^F", "Cached"),
        ("Del", "Delete"),
        ("F2", "Settings"),
        ("F3", "Config"),
        ("^Q", "Quit"),
    ];
    let chips_w = (widgets::chips_width(BINDINGS) as u16 + 1).min(status_chunks[1].width);
    let [left_area, right_area] =
        Layout::horizontal([Constraint::Min(0), Constraint::Length(chips_w)])
            .areas(status_chunks[1]);

    let left_spans: Vec<Span<'static>> = if let Some(ref msg) = app.message {
        vec![
            Span::styled(" ◆ ", theme::bold(theme::AMBER)),
            Span::styled(msg.clone(), theme::fg(theme::AMBER)),
        ]
    } else if app.show_cached_only {
        vec![
            Span::styled(" ● ", theme::fg(theme::TEAL)),
            Span::styled(
                app.config.cache_dir.join("games").display().to_string(),
                theme::fg(theme::DIM),
            ),
        ]
    } else if let Some(msg) = root_unavailable_message(app) {
        vec![
            Span::styled(" ○ ", theme::fg(theme::RED)),
            Span::styled(msg, theme::fg(theme::RED)),
        ]
    } else if let Some(ref dosbox) = app.dosbox {
        let dot = theme::lerp(
            theme::TEAL_DIM,
            theme::TEAL,
            theme::pulse(app.anim_tick, 20),
        );
        vec![
            Span::styled(" ● ", theme::fg(dot)),
            Span::styled(format!("{} ", dosbox.variant), theme::bold(theme::TEAL_DIM)),
            Span::styled(
                format!("· {} · {}", dosbox.source, dosbox.path.display()),
                theme::fg(theme::FAINT),
            ),
        ]
    } else {
        vec![
            Span::styled(" ○ ", theme::fg(theme::RED)),
            Span::styled("no DOSBox found", theme::fg(theme::RED)),
        ]
    };
    f.render_widget(Paragraph::new(Line::from(left_spans)), left_area);

    f.render_widget(
        Paragraph::new(Line::from(widgets::chip_spans(BINDINGS))).alignment(Alignment::Right),
        right_area,
    );
}
