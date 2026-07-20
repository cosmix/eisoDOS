//! The details panel: a hero header (gradient title, byline, spectrum
//! rule) above a typographic field grid for the selected game.

use ratatui::{
    prelude::*,
    widgets::{Block, BorderType, Borders, Paragraph},
};

use super::app::App;
use super::theme;
use super::widgets;

pub(super) fn render_detail_panel(f: &mut Frame, app: &App, area: Rect) {
    let inner_w = area.width.saturating_sub(2) as usize;
    let content = if let Some(game) = app.selected_game() {
        game_details(game, app.cached_set.contains(&game.id), inner_w)
    } else {
        vec![
            Line::from(""),
            Line::from(Span::styled("no game selected", theme::fg(theme::FAINT))),
        ]
    };

    let paragraph = Paragraph::new(content)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(theme::fg(theme::FAINT))
                .title(Line::from(Span::styled(
                    " ◈ DETAILS ",
                    theme::bold(theme::TEAL_DIM),
                ))),
        )
        .wrap(ratatui::widgets::Wrap { trim: false });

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

fn detail_field(label: &str, value: Vec<Span<'static>>) -> Line<'static> {
    let mut spans = vec![Span::styled(
        format!(" {:<10}", label),
        theme::fg(theme::FAINT),
    )];
    spans.extend(value);
    Line::from(spans)
}

fn game_details(
    game: &eisodos_core::catalog::Game,
    is_cached: bool,
    inner_w: usize,
) -> Vec<Line<'static>> {
    let mut lines: Vec<Line<'static>> = Vec::new();

    // Hero: gradient title, dim byline, spectrum rule.
    lines.push(Line::from(theme::gradient_spans(
        &format!(" {}", game.title),
        theme::PHOSPHOR,
        true,
    )));

    let mut byline: Vec<String> = Vec::new();
    if let Some(year) = game.year() {
        byline.push(year.to_string());
    }
    if let Some(dev) = game.developer.as_deref() {
        byline.push(dev.to_string());
    }
    if !byline.is_empty() {
        lines.push(Line::from(Span::styled(
            format!(" {}", byline.join(" · ")),
            theme::fg(theme::DIM),
        )));
    }
    let mut rule = widgets::rule_line(inner_w.saturating_sub(2).min(44), theme::SPECTRUM);
    rule.spans.insert(0, Span::raw(" "));
    lines.push(rule);
    lines.push(Line::from(""));

    if let Some(genre) = &game.genre {
        lines.push(detail_field(
            "GENRE",
            vec![Span::styled(genre.clone(), theme::fg(theme::INK))],
        ));
    }
    if let Some(publisher) = &game.publisher {
        lines.push(detail_field(
            "PUBLISHER",
            vec![Span::styled(publisher.clone(), theme::fg(theme::INK))],
        ));
    }
    if let Some(date) = &game.release_date {
        lines.push(detail_field(
            "RELEASED",
            vec![Span::styled(date.clone(), theme::fg(theme::INK))],
        ));
    }
    if let Some(players) = game.max_players {
        lines.push(detail_field(
            "PLAYERS",
            vec![Span::styled(
                format!("1–{}", players),
                theme::fg(theme::INK),
            )],
        ));
    }
    if let Some(rating) = game.rating {
        lines.push(detail_field(
            "RATING",
            vec![
                Span::styled(rating_to_stars(rating), theme::fg(theme::GOLD)),
                Span::styled(format!("  {:.1} / 5.0", rating), theme::fg(theme::FAINT)),
            ],
        ));
    }
    lines.push(detail_field(
        "PLATFORM",
        vec![widgets::platform_pill(game.platform)],
    ));

    let mut status: Vec<Span<'static>> = Vec::new();
    if is_cached {
        status.push(Span::styled("● cached", theme::fg(theme::TEAL)));
    } else {
        status.push(Span::styled("○ not cached", theme::fg(theme::FAINT)));
    }
    if game.completed {
        status.push(Span::styled("   ✔ completed", theme::fg(theme::TEAL)));
    }
    lines.push(detail_field("STATUS", status));

    if let Some(notes) = &game.notes {
        if !notes.is_empty() {
            lines.push(Line::from(""));
            lines.push(Line::from(Span::styled(" NOTES", theme::fg(theme::FAINT))));
            lines.push(Line::from(Span::styled(
                format!(" {}", notes),
                theme::fg(theme::DIM),
            )));
        }
    }

    lines
}
