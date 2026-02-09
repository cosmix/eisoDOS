use ratatui::{
    prelude::*,
    widgets::{Block, Borders, List, ListItem, Paragraph},
};

use super::app::{App, Screen};

pub(super) const LOGO: &str = concat!(
    "      _           ____   ___  ____  \n",
    "  ___(_)___  ___ |  _ \\ / _ \\/ ___| \n",
    " / _ \\ / __|/ _ \\| | | | | | \\___ \\ \n",
    "|  __/ \\__ \\ (_) | |_| | |_| |___) |\n",
    " \\___|_|___/\\___/|____/ \\___/|____/ ",
);

pub fn draw(f: &mut Frame, app: &mut App) {
    match app.screen {
        Screen::Main => draw_main(f, app),
        Screen::Settings => super::settings::draw_settings(f, app),
    }
}

fn draw_main(f: &mut Frame, app: &mut App) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(6),
            Constraint::Length(3),
            Constraint::Min(0),
            Constraint::Length(1),
        ])
        .split(f.area());

    render_logo(f, chunks[0]);
    render_search_bar(f, app, chunks[1]);
    render_main_area(f, app, chunks[2]);
    render_status_bar(f, app, chunks[3]);
}

pub(super) fn render_logo(f: &mut Frame, area: Rect) {
    let logo = Paragraph::new(LOGO)
        .style(Style::default().fg(Color::Cyan))
        .alignment(Alignment::Center);
    f.render_widget(logo, area);
}

fn render_search_bar(f: &mut Frame, app: &App, area: Rect) {
    let search_text = format!("{}|", app.search_query);
    let paragraph =
        Paragraph::new(search_text).block(Block::default().borders(Borders::ALL).title("Search"));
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
    let items: Vec<ListItem> = app
        .filtered
        .iter()
        .map(|(game_idx, _)| {
            let game = &app.games[*game_idx];
            let is_cached = app.cached_set.contains(&game.id);
            let cached_marker = if is_cached { "[C] " } else { "    " };
            let year = game.year().unwrap_or("Unknown");
            let text = format!("{}{} ({})", cached_marker, game.title, year);
            if !app.games_root_available && !is_cached {
                ListItem::new(text).style(Style::default().fg(Color::DarkGray))
            } else {
                ListItem::new(text)
            }
        })
        .collect();

    let list = List::new(items)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(if app.show_cached_only {
                    format!(
                        "Games ({}) — Cached — Sort: {}",
                        app.filtered.len(),
                        app.sort_order
                    )
                } else {
                    format!("Games ({}) — Sort: {}", app.filtered.len(), app.sort_order)
                }),
        )
        .highlight_style(
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("> ");

    f.render_stateful_widget(list, area, &mut app.list_state);
}

fn render_detail_panel(f: &mut Frame, app: &App, area: Rect) {
    let content = if let Some(game) = app.selected_game() {
        format_game_details(game)
    } else {
        "No game selected".to_string()
    };

    let paragraph = Paragraph::new(content)
        .block(Block::default().borders(Borders::ALL).title("Details"))
        .wrap(ratatui::widgets::Wrap { trim: true });

    f.render_widget(paragraph, area);
}

fn format_game_details(game: &eisodos_core::catalog::Game) -> String {
    let mut details = Vec::new();

    details.push(format!("Title: {}", game.title));

    if let Some(dev) = &game.developer {
        details.push(format!("Developer: {}", dev));
    }

    if let Some(pub_) = &game.publisher {
        details.push(format!("Publisher: {}", pub_));
    }

    if let Some(genre) = &game.genre {
        details.push(format!("Genre: {}", genre));
    }

    if let Some(date) = &game.release_date {
        details.push(format!("Release Date: {}", date));
    }

    if let Some(rating) = game.rating {
        details.push(format!("Rating: {:.1}/5.0", rating));
    }

    details.push(format!("Platform: {}", game.platform));

    if game.completed {
        details.push("Status: Completed".to_string());
    }

    if let Some(notes) = &game.notes {
        if !notes.is_empty() {
            details.push(String::new());
            details.push("Notes:".to_string());
            details.push(notes.clone());
        }
    }

    details.join("\n")
}

fn render_status_bar(f: &mut Frame, app: &App, area: Rect) {
    let left_span = if !app.games_root_available {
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
        Span::styled(
            "No DOSBox found".to_string(),
            Style::default().fg(Color::Cyan),
        )
    };

    let keybindings =
        "Enter: Launch | Tab: Sort | Ctrl+F: Cached | Del: Delete | F2: Settings | Ctrl+Q: Quit";

    let right_span = Span::styled(keybindings, Style::default().fg(Color::DarkGray));

    let status_text = if let Some(ref msg) = app.message {
        vec![Line::from(vec![
            left_span,
            Span::raw(" | "),
            Span::styled(msg.clone(), Style::default().fg(Color::Yellow)),
            Span::raw(" | "),
            right_span,
        ])]
    } else {
        vec![Line::from(vec![left_span, Span::raw(" | "), right_span])]
    };

    let paragraph = Paragraph::new(status_text);
    f.render_widget(paragraph, area);
}
