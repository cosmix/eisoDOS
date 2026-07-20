//! Reusable themed widgets: the sheen-animated header, platform pills,
//! key-hint chips, gradient rules and the gradient scrollbar.

use ratatui::prelude::*;
use ratatui::widgets::Paragraph;

use super::theme::{self, Rgb};

const LOGO: [&str; 5] = [
    "      _           ____   ___  ____  ",
    "  ___(_)___  ___ |  _ \\ / _ \\/ ___| ",
    " / _ \\ / __|/ _ \\| | | | | | \\___ \\ ",
    "|  __/ \\__ \\ (_) | |_| | |_| |___) |",
    " \\___|_|___/\\___/|____/ \\___/|____/ ",
];

/// Width of a platform pill rendered by [`platform_pill`].
pub(super) const PILL_WIDTH: usize = 5;

/// Height consumed by [`render_header`]: logo rows plus the tagline row.
pub(super) const HEADER_HEIGHT: u16 = LOGO.len() as u16 + 1;

/// The animated masthead: a diagonal phosphor-gradient logo with a bright
/// sheen band sweeping across it, plus a tagline row with the version.
pub(super) fn render_header(f: &mut Frame, area: Rect, tick: u64, tagline: &str) {
    let logo_h = (LOGO.len() as u16).min(area.height);
    if logo_h == 0 {
        return;
    }
    let width = LOGO
        .iter()
        .map(|row| row.chars().count())
        .max()
        .unwrap_or(0);

    let lines: Vec<Line> = LOGO
        .iter()
        .enumerate()
        .map(|(y, row)| logo_line(row, y, width, tick))
        .collect();
    let logo_area = Rect {
        height: logo_h,
        ..area
    };
    f.render_widget(
        Paragraph::new(lines).alignment(Alignment::Center),
        logo_area,
    );

    if area.height > LOGO.len() as u16 {
        let line_area = Rect {
            y: area.y + LOGO.len() as u16,
            height: 1,
            ..area
        };
        let version = env!("EISODOS_VERSION");
        let ver_w = version.chars().count() as u16 + 2;
        // Reserve an equal-width spacer on the left so the centred tagline shares
        // the same centre axis as the (full-width, centred) logo above it.
        let [_, tag_area, ver_area] = Layout::horizontal([
            Constraint::Length(ver_w),
            Constraint::Min(0),
            Constraint::Length(ver_w),
        ])
        .areas(line_area);

        let tag = Line::from(vec![
            Span::styled("── ", theme::fg(theme::FAINT)),
            Span::styled(tagline.to_string(), theme::fg(theme::DIM)),
            Span::styled(" ──", theme::fg(theme::FAINT)),
        ]);
        f.render_widget(Paragraph::new(tag).alignment(Alignment::Center), tag_area);

        let ver = Line::from(Span::styled(format!("{version} "), theme::fg(theme::FAINT)));
        f.render_widget(Paragraph::new(ver).alignment(Alignment::Right), ver_area);
    }
}

/// One logo row: diagonal ember → amber → gold gradient, with a moving
/// near-white sheen band whose position advances with the animation tick.
fn logo_line(row: &str, y: usize, width: usize, tick: u64) -> Line<'static> {
    // Sweep travels across the logo, then rests off-screen before looping.
    let cycle = (width + 34) as i64;
    let sweep = ((tick as i64 * 2) % cycle) - 10;
    let denom = (width + LOGO.len() * 3).max(1) as f32;

    let spans: Vec<Span<'static>> = row
        .chars()
        .enumerate()
        .map(|(x, ch)| {
            if ch == ' ' {
                return Span::raw(" ");
            }
            let t = (x + y * 3) as f32 / denom;
            let mut color = theme::gradient(theme::PHOSPHOR, t);
            // Diagonal sheen: band center shifts one column per row.
            let d = (x as i64 - (sweep - y as i64)).unsigned_abs() as f32;
            if d < 6.0 {
                let w = (1.0 - d / 6.0).powi(2);
                color = theme::lerp(color, theme::SHEEN, w * 0.9);
            }
            Span::styled(ch.to_string(), theme::bold(color))
        })
        .collect();
    Line::from(spans)
}

/// A colored platform badge: dark glyphs on a solid pill of platform color.
pub(super) fn platform_pill(platform: eisodos_core::Platform) -> Span<'static> {
    let (label, bg) = match platform {
        eisodos_core::Platform::Dos => (" DOS ", theme::AMBER),
        eisodos_core::Platform::Win3x => (" W3x ", theme::TEAL),
        eisodos_core::Platform::Win9x => (" W9x ", theme::CORAL),
    };
    Span::styled(
        label,
        Style::new()
            .fg(theme::c(theme::BG0))
            .bg(theme::c(bg))
            .add_modifier(Modifier::BOLD),
    )
}

/// Keybinding hints as styled chips: a gold key cap on a raised surface,
/// followed by a dim label.
pub(super) fn chip_spans(bindings: &[(&str, &str)]) -> Vec<Span<'static>> {
    let mut spans = Vec::with_capacity(bindings.len() * 3);
    for (i, (key, label)) in bindings.iter().enumerate() {
        if i > 0 {
            spans.push(Span::raw("  "));
        }
        spans.push(Span::styled(
            format!(" {key} "),
            Style::new()
                .fg(theme::c(theme::GOLD))
                .bg(theme::c(theme::BG2))
                .add_modifier(Modifier::BOLD),
        ));
        spans.push(Span::styled(format!(" {label}"), theme::fg(theme::DIM)));
    }
    spans
}

/// Display width of a chip row built by [`chip_spans`].
pub(super) fn chips_width(bindings: &[(&str, &str)]) -> usize {
    bindings
        .iter()
        .enumerate()
        .map(|(i, (key, label))| {
            let gap = if i > 0 { 2 } else { 0 };
            gap + key.chars().count() + 2 + label.chars().count() + 1
        })
        .sum()
}

/// A muted horizontal rule fading across the given gradient stops.
pub(super) fn rule_line(width: usize, stops: &[Rgb]) -> Line<'static> {
    let denom = width.saturating_sub(1).max(1) as f32;
    let spans: Vec<Span<'static>> = (0..width)
        .map(|x| {
            let color = theme::scale(theme::gradient(stops, x as f32 / denom), 0.55);
            Span::styled("─", theme::fg(color))
        })
        .collect();
    Line::from(spans)
}

/// A one-column scrollbar with an ember → gold gradient thumb, drawn over
/// the right border column of a block (insets handled by the caller).
pub(super) fn render_scrollbar(
    f: &mut Frame,
    area: Rect,
    total: usize,
    offset: usize,
    visible: usize,
) {
    let track = area.height as usize;
    if track == 0 || area.width == 0 || total <= visible || visible == 0 {
        return;
    }
    let thumb = (visible * track).div_ceil(total).clamp(1, track);
    let max_off = total - visible;
    let span = track - thumb;
    let top = (offset.min(max_off) * span + max_off / 2)
        .checked_div(max_off)
        .unwrap_or(0);

    let lines: Vec<Line> = (0..track)
        .map(|i| {
            if i >= top && i < top + thumb {
                let t = if thumb <= 1 {
                    0.5
                } else {
                    (i - top) as f32 / (thumb - 1) as f32
                };
                Line::from(Span::styled(
                    "┃",
                    theme::fg(theme::gradient(&[theme::EMBER, theme::GOLD], t)),
                ))
            } else {
                Line::from(Span::styled("│", theme::fg(theme::FAINT)))
            }
        })
        .collect();
    f.render_widget(Paragraph::new(lines), area);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chips_width_matches_span_content() {
        let bindings = [("↵", "Launch"), ("Tab", "Sort")];
        let spans = chip_spans(&bindings);
        let rendered: usize = spans.iter().map(|s| s.content.chars().count()).sum();
        assert_eq!(chips_width(&bindings), rendered);
    }

    #[test]
    fn logo_rows_share_width() {
        let width = LOGO[0].chars().count();
        for row in LOGO {
            assert_eq!(row.chars().count(), width);
        }
    }
}
