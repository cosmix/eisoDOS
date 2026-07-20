//! "Ember Phosphor" — the visual identity of the eisodos TUI.
//!
//! A warm amber-CRT phosphor palette (deep browned blacks with ember →
//! amber → gold gradients) set against a single cold electric-teal
//! counterpoint, echoing the amber monochrome monitors of the DOS era.
//! All colors are 24-bit truecolor; the helpers here build per-character
//! gradient spans so text and rules can glow across a line.

use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};

/// An RGB triple used for gradient math before conversion to [`Color`].
pub(super) type Rgb = (u8, u8, u8);

// ── Surfaces ────────────────────────────────────────────────────────────
/// Void — the deepest background.
pub(super) const BG0: Rgb = (13, 11, 8);
/// Raised surface — alternating row tint.
pub(super) const BG1: Rgb = (24, 20, 13);
/// Chip / badge background.
pub(super) const BG2: Rgb = (42, 33, 19);
/// Selection glow background (low end of the pulse).
pub(super) const SELECT_LO: Rgb = (52, 32, 13);
/// Selection glow background (high end of the pulse).
pub(super) const SELECT_HI: Rgb = (74, 46, 18);

// ── Phosphor gradient ───────────────────────────────────────────────────
pub(super) const EMBER: Rgb = (255, 94, 26);
pub(super) const AMBER: Rgb = (255, 176, 32);
pub(super) const GOLD: Rgb = (255, 224, 102);
/// Near-white highlight used by the animated sheen sweep.
pub(super) const SHEEN: Rgb = (255, 249, 225);

// ── Counterpoints ───────────────────────────────────────────────────────
/// Electric teal — the single cold accent (cached, pickers, details).
pub(super) const TEAL: Rgb = (46, 230, 214);
pub(super) const TEAL_DIM: Rgb = (30, 132, 122);
/// Coral — reserved for the Win9x platform pill.
pub(super) const CORAL: Rgb = (255, 122, 82);
/// Signal red — errors and unavailable sources.
pub(super) const RED: Rgb = (255, 99, 92);

// ── Text ────────────────────────────────────────────────────────────────
/// Parchment — primary text.
pub(super) const INK: Rgb = (242, 230, 207);
/// Dusty amber — secondary text.
pub(super) const DIM: Rgb = (158, 136, 99);
/// Embers gone cold — tertiary text, idle borders.
pub(super) const FAINT: Rgb = (99, 84, 62);

/// The signature phosphor ramp used by the logo and headings.
pub(super) const PHOSPHOR: &[Rgb] = &[EMBER, AMBER, GOLD];
/// Warm-to-cold ramp used by horizontal rules.
pub(super) const SPECTRUM: &[Rgb] = &[EMBER, AMBER, GOLD, TEAL];

pub(super) fn c(rgb: Rgb) -> Color {
    Color::Rgb(rgb.0, rgb.1, rgb.2)
}

pub(super) fn fg(rgb: Rgb) -> Style {
    Style::new().fg(c(rgb))
}

pub(super) fn bold(rgb: Rgb) -> Style {
    fg(rgb).add_modifier(Modifier::BOLD)
}

/// Linear interpolation between two colors, `t` clamped to `[0, 1]`.
pub(super) fn lerp(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    (
        (a.0 as f32 + (b.0 as f32 - a.0 as f32) * t) as u8,
        (a.1 as f32 + (b.1 as f32 - a.1 as f32) * t) as u8,
        (a.2 as f32 + (b.2 as f32 - a.2 as f32) * t) as u8,
    )
}

/// Sample a multi-stop gradient at `t` in `[0, 1]`.
pub(super) fn gradient(stops: &[Rgb], t: f32) -> Rgb {
    match stops.len() {
        0 => INK,
        1 => stops[0],
        n => {
            let scaled = t.clamp(0.0, 1.0) * (n - 1) as f32;
            let i = (scaled.floor() as usize).min(n - 2);
            lerp(stops[i], stops[i + 1], scaled - i as f32)
        }
    }
}

/// Darken a color by multiplying its components by `factor`.
pub(super) fn scale(rgb: Rgb, factor: f32) -> Rgb {
    let f = factor.clamp(0.0, 1.0);
    (
        (rgb.0 as f32 * f) as u8,
        (rgb.1 as f32 * f) as u8,
        (rgb.2 as f32 * f) as u8,
    )
}

/// Per-character gradient spans across `text`.
pub(super) fn gradient_spans(text: &str, stops: &[Rgb], emphasized: bool) -> Vec<Span<'static>> {
    let chars: Vec<char> = text.chars().collect();
    let denom = chars.len().saturating_sub(1).max(1) as f32;
    chars
        .iter()
        .enumerate()
        .map(|(i, ch)| {
            let mut style = fg(gradient(stops, i as f32 / denom));
            if emphasized {
                style = style.add_modifier(Modifier::BOLD);
            }
            Span::styled(ch.to_string(), style)
        })
        .collect()
}

/// A whole [`Line`] rendered as a per-character gradient.
pub(super) fn gradient_line(text: &str, stops: &[Rgb], emphasized: bool) -> Line<'static> {
    Line::from(gradient_spans(text, stops, emphasized))
}

/// Triangle wave in `[0, 1]` over `period` ticks — drives pulsing accents.
pub(super) fn pulse(tick: u64, period: u64) -> f32 {
    let period = period.max(2);
    let p = (tick % period) as f32 / period as f32;
    if p < 0.5 {
        p * 2.0
    } else {
        2.0 - p * 2.0
    }
}

/// Unicode-safe truncation with a trailing ellipsis when text overflows.
pub(super) fn truncate(text: &str, max: usize) -> String {
    if max == 0 {
        return String::new();
    }
    if text.chars().count() <= max {
        text.to_string()
    } else {
        let mut out: String = text.chars().take(max.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gradient_endpoints_match_stops() {
        assert_eq!(gradient(PHOSPHOR, 0.0), EMBER);
        assert_eq!(gradient(PHOSPHOR, 1.0), GOLD);
    }

    #[test]
    fn gradient_handles_degenerate_stop_lists() {
        assert_eq!(gradient(&[], 0.5), INK);
        assert_eq!(gradient(&[TEAL], 0.5), TEAL);
    }

    #[test]
    fn pulse_stays_in_unit_range() {
        for tick in 0..64 {
            let v = pulse(tick, 16);
            assert!((0.0..=1.0).contains(&v));
        }
    }

    #[test]
    fn truncate_is_unicode_safe() {
        assert_eq!(truncate("héllo wörld", 6), "héllo…");
        assert_eq!(truncate("short", 10), "short");
        assert_eq!(truncate("anything", 0), "");
    }
}
