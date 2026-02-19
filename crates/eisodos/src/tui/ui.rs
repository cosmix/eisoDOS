use ratatui::{
    prelude::*,
    widgets::{
        Block, BorderType, Borders, List, ListItem, Paragraph, Scrollbar, ScrollbarOrientation,
    },
};

use super::app::{App, Screen};

pub(super) const LOGO: &str = concat!(
    "      _           ____   ___  ____  \n",
    "  ___(_)___  ___ |  _ \\ / _ \\/ ___| \n",
    " / _ \\ / __|/ _ \\| | | | | | \\___ \\ \n",
    "|  __/ \\__ \\ (_) | |_| | |_| |___) |\n",
    " \\___|_|___/\\___/|____/ \\___/|____/ ",
);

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
            Constraint::Length(6),
            Constraint::Length(3),
            Constraint::Min(0),
            Constraint::Length(2),
        ])
        .split(f.area());

    render_logo(f, chunks[0]);
    render_search_bar(f, app, chunks[1]);
    render_main_area(f, app, chunks[2]);
    render_status_bar(f, app, chunks[3]);
}

pub(super) fn render_logo(f: &mut Frame, area: Rect) {
    let logo_lines = LOGO.lines().count() as u16;
    let logo_area = Rect {
        height: logo_lines,
        ..area
    };
    let logo = Paragraph::new(LOGO)
        .style(Style::default().fg(Color::Cyan))
        .alignment(Alignment::Center);
    f.render_widget(logo, logo_area);

    // Version on the line below the logo, right-aligned
    if area.height > logo_lines {
        let ver_area = Rect {
            y: area.y + logo_lines,
            height: 1,
            ..area
        };
        let ver = Paragraph::new(Span::styled(
            env!("EISODOS_VERSION"),
            Style::default().fg(Color::DarkGray),
        ))
        .alignment(Alignment::Right);
        f.render_widget(ver, ver_area);
    }
}

fn render_search_bar(f: &mut Frame, app: &App, area: Rect) {
    let search_text = format!("{}│", app.search_query);

    let (title, border_color) = if app.search_query.is_empty() {
        (
            Line::from(" Search ").fg(Color::Cyan).bold(),
            Color::DarkGray,
        )
    } else if app.filtered.is_empty() {
        (
            Line::from(" Search │ No results ")
                .fg(Color::LightRed)
                .bold(),
            Color::LightRed,
        )
    } else {
        (
            Line::from(format!(" Search │ {} matches ", app.filtered.len()))
                .fg(Color::Cyan)
                .bold(),
            Color::DarkGray,
        )
    };

    let paragraph = Paragraph::new(search_text).block(
        Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(Style::default().fg(border_color))
            .title(title),
    );
    f.render_widget(paragraph, area);
}

fn render_main_area(f: &mut Frame, app: &mut App, area: Rect) {
    let main_chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(40), Constraint::Percentage(60)])
        .split(area);

    render_game_list(f, app, main_chunks[0]);
    render_detail_panel(f, app, main_chunks[1]);
}

fn render_game_list(f: &mut Frame, app: &mut App, area: Rect) {
    // Content width: area minus borders (2) and highlight symbol (2)
    let content_width = (area.width as usize).saturating_sub(4);

    let items: Vec<ListItem> = app
        .filtered
        .iter()
        .map(|(game_idx, _)| {
            let game = &app.games[*game_idx];
            let is_cached = app.cached_set.contains(&game.id);

            let (icon, icon_style) = if is_cached {
                ("● ", Style::default().fg(Color::Green))
            } else if !app.games_root_available {
                ("○ ", Style::default().fg(Color::DarkGray))
            } else {
                ("  ", Style::default())
            };

            let title_style = if !app.games_root_available && !is_cached {
                Style::default().fg(Color::DarkGray)
            } else {
                Style::default().fg(Color::White)
            };

            let year = game.year().unwrap_or("Unknown");
            let developer = game.developer.as_deref().unwrap_or("Unknown");
            let genre = game.genre.as_deref().unwrap_or("");

            let platform_badge = match game.platform {
                eisodos_core::Platform::Dos => {
                    Span::styled(" [DOS]", Style::default().fg(Color::Green))
                }
                eisodos_core::Platform::Win3x => {
                    Span::styled(" [W3x]", Style::default().fg(Color::Magenta))
                }
            };

            let line1 = if app.show_cached_only {
                if let Some(&size_bytes) = app.cache_sizes.get(&game.id) {
                    let size_str = format_size(size_bytes);
                    let icon_w = 2;
                    let badge_w = 6; // " [DOS]" or " [W3x]"
                    let size_w = size_str.chars().count();
                    // Reserve space for icon + badge + at least 1 gap char + size
                    let title_max = content_width.saturating_sub(icon_w + badge_w + size_w + 1);
                    let title_truncated: String = game.title.chars().take(title_max).collect();
                    let title_w = title_truncated.chars().count();
                    let pad = content_width.saturating_sub(icon_w + title_w + badge_w + size_w);

                    Line::from(vec![
                        Span::styled(icon, icon_style),
                        Span::styled(title_truncated, title_style),
                        platform_badge,
                        Span::raw(" ".repeat(pad)),
                        Span::styled(size_str, Style::default().fg(Color::Yellow)),
                    ])
                } else {
                    Line::from(vec![
                        Span::styled(icon, icon_style),
                        Span::styled(game.title.clone(), title_style),
                        platform_badge,
                    ])
                }
            } else {
                Line::from(vec![
                    Span::styled(icon, icon_style),
                    Span::styled(game.title.clone(), title_style),
                    platform_badge,
                ])
            };

            let meta = if genre.is_empty() {
                format!("  {} · {}", year, developer)
            } else {
                format!("  {} · {} · {}", year, developer, genre)
            };
            let line2 = Line::from(Span::styled(meta, Style::default().fg(Color::DarkGray)));

            ListItem::new(vec![line1, line2, Line::from("")])
        })
        .collect();

    let platform_label = match app.platform_filter {
        None => "All",
        Some(eisodos_core::Platform::Dos) => "DOS",
        Some(eisodos_core::Platform::Win3x) => "Win3x",
    };

    let title_text = if app.show_cached_only {
        format!(
            " Cached ({}) — {} — {} — Sort: {} ",
            app.filtered.len(),
            format_size(app.cache_total_size),
            platform_label,
            app.sort_order
        )
    } else {
        format!(
            " Games ({}) — {} — Sort: {} ",
            app.filtered.len(),
            platform_label,
            app.sort_order
        )
    };

    let list = List::new(items)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(Style::default().fg(Color::DarkGray))
                .title(Line::from(title_text).fg(Color::Cyan).bold()),
        )
        .highlight_style(
            Style::default()
                .fg(Color::White)
                .bg(Color::DarkGray)
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("▶ ");

    f.render_stateful_widget(list, area, &mut app.list_state);

    // Render scrollbar
    let scrollbar = Scrollbar::new(ScrollbarOrientation::VerticalRight)
        .begin_symbol(Some("↑"))
        .end_symbol(Some("↓"));
    let mut scroll_area = area;
    // Inset by 1 on top/bottom to stay inside the block border
    scroll_area.y += 1;
    scroll_area.height = scroll_area.height.saturating_sub(2);
    f.render_stateful_widget(scrollbar, scroll_area, &mut app.scroll_state);
}

fn render_detail_panel(f: &mut Frame, app: &App, area: Rect) {
    let content = if let Some(game) = app.selected_game() {
        format_game_details_styled(game)
    } else {
        vec![Line::from(Span::styled(
            "No game selected",
            Style::default().fg(Color::DarkGray),
        ))]
    };

    let paragraph = Paragraph::new(content)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(Style::default().fg(Color::DarkGray))
                .title(Line::from(" Details ").fg(Color::Cyan).bold()),
        )
        .wrap(ratatui::widgets::Wrap { trim: true });

    f.render_widget(paragraph, area);
}

fn rating_to_stars(rating: f32) -> String {
    let clamped = rating.clamp(0.0, 5.0);
    let full = clamped as usize;
    let has_half = (clamped - full as f32) >= 0.5;
    let empty = 5 - full - if has_half { 1 } else { 0 };
    let mut s = String::with_capacity(5);
    for _ in 0..full {
        s.push('★');
    }
    if has_half {
        s.push('☆');
    }
    for _ in 0..empty {
        s.push('·');
    }
    s
}

fn format_game_details_styled(game: &eisodos_core::catalog::Game) -> Vec<Line<'static>> {
    let mut lines: Vec<Line<'static>> = Vec::new();

    // Title as header
    lines.push(Line::from(Span::styled(
        game.title.clone(),
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD),
    )));
    lines.push(Line::from(""));

    let label_style = Style::default()
        .fg(Color::Yellow)
        .add_modifier(Modifier::BOLD);
    let value_style = Style::default().fg(Color::White);

    if let Some(dev) = &game.developer {
        lines.push(Line::from(vec![
            Span::styled("Developer: ", label_style),
            Span::styled(dev.clone(), value_style),
        ]));
    }

    if let Some(pub_) = &game.publisher {
        lines.push(Line::from(vec![
            Span::styled("Publisher: ", label_style),
            Span::styled(pub_.clone(), value_style),
        ]));
    }

    if let Some(genre) = &game.genre {
        lines.push(Line::from(vec![
            Span::styled("Genre: ", label_style),
            Span::styled(genre.clone(), value_style),
        ]));
    }

    if let Some(date) = &game.release_date {
        lines.push(Line::from(vec![
            Span::styled("Release Date: ", label_style),
            Span::styled(date.clone(), value_style),
        ]));
    }

    if let Some(rating) = game.rating {
        let stars = rating_to_stars(rating);
        lines.push(Line::from(vec![
            Span::styled("Rating: ", label_style),
            Span::styled(stars, Style::default().fg(Color::Yellow)),
            Span::styled(
                format!(" ({:.1}/5.0)", rating),
                Style::default().fg(Color::DarkGray),
            ),
        ]));
    }

    lines.push(Line::from(vec![
        Span::styled("Platform: ", label_style),
        Span::styled(game.platform.to_string(), value_style),
    ]));

    if game.completed {
        lines.push(Line::from(vec![
            Span::styled("Status: ", label_style),
            Span::styled("Completed", Style::default().fg(Color::Green)),
        ]));
    }

    if let Some(notes) = &game.notes {
        if !notes.is_empty() {
            lines.push(Line::from(""));
            lines.push(Line::from(Span::styled("Notes:", label_style)));
            lines.push(Line::from(Span::styled(notes.clone(), value_style)));
        }
    }

    lines
}

fn render_status_bar(f: &mut Frame, app: &App, area: Rect) {
    let status_chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Length(1)])
        .split(area);

    // Top line: separator
    let separator = Block::default()
        .borders(Borders::TOP)
        .border_style(Style::default().fg(Color::Indexed(238)));
    f.render_widget(separator, status_chunks[0]);

    // Bottom line: left info + right keybindings
    let bottom_chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
        .split(status_chunks[1]);

    let left_span = if let Some(ref msg) = app.message {
        Span::styled(msg.clone(), Style::default().fg(Color::Yellow))
    } else if app.show_cached_only {
        Span::styled(
            format!("Cache: {}", app.config.cache_dir.join("games").display()),
            Style::default().fg(Color::Cyan),
        )
    } else if !app.games_root_available {
        let path = app
            .config
            .games_root
            .as_ref()
            .map(|p| p.display().to_string())
            .or_else(|| {
                let sp = &app.config.source_path;
                if !sp.as_os_str().is_empty() {
                    Some(sp.display().to_string())
                } else {
                    None
                }
            });
        let msg = match path {
            Some(p) => format!("Games directory unavailable: {}", p),
            None => "Games directory not configured".to_string(),
        };
        Span::styled(msg, Style::default().fg(Color::LightRed))
    } else if let Some(ref dosbox) = app.dosbox {
        Span::styled(
            format!(
                "{} ({}, {})",
                dosbox.variant,
                dosbox.source,
                dosbox.path.display()
            ),
            Style::default().fg(Color::Cyan),
        )
    } else {
        Span::styled("No DOSBox found", Style::default().fg(Color::Cyan))
    };

    let left = Paragraph::new(Line::from(vec![Span::raw(" "), left_span]));
    f.render_widget(left, bottom_chunks[0]);

    let keybindings = "Enter: Launch │ Tab: Sort │ P: Platform │ ^F: Cached │ Del: Delete │ F2: Settings │ F3: Config │ ^Q: Quit";
    let right = Paragraph::new(Line::from(Span::styled(
        keybindings,
        Style::default().fg(Color::DarkGray),
    )))
    .alignment(Alignment::Right);
    f.render_widget(right, bottom_chunks[1]);
}
