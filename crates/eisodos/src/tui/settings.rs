use anyhow::Result;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{
    prelude::*,
    widgets::{Block, BorderType, Borders, Clear, List, ListItem, Paragraph},
};

use super::app::{App, SettingsForm, SETTINGS_FIELD_COUNT};
use super::theme;
use super::widgets;

// --- Input handling ---

pub fn handle_settings_key(app: &mut App, key: KeyEvent) -> Result<bool> {
    // Quit shortcuts work everywhere
    match key.code {
        KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
            app.should_quit = true;
            return Ok(true);
        }
        KeyCode::Char('q') if key.modifiers.contains(KeyModifiers::CONTROL) => {
            app.should_quit = true;
            return Ok(true);
        }
        _ => {}
    }

    let form = match app.settings_form.as_mut() {
        Some(f) => f,
        None => return Ok(false),
    };

    // If DOSBox picker is active, handle picker-specific keys
    if form.dosbox_picking {
        return handle_dosbox_picker(app, key);
    }

    match key.code {
        KeyCode::Esc => {
            app.close_settings();
            Ok(false)
        }

        KeyCode::Char('s') if key.modifiers.contains(KeyModifiers::CONTROL) => {
            app.save_settings()?;
            Ok(false)
        }

        KeyCode::Up => {
            let form = app.settings_form.as_mut().unwrap();
            if form.focused > 0 {
                form.focused -= 1;
            } else {
                form.focused = SETTINGS_FIELD_COUNT - 1;
            }
            form.cursor_pos = form.fields[form.focused].chars().count();
            Ok(false)
        }

        KeyCode::Down | KeyCode::Tab => {
            let form = app.settings_form.as_mut().unwrap();
            form.focused = (form.focused + 1) % SETTINGS_FIELD_COUNT;
            form.cursor_pos = form.fields[form.focused].chars().count();
            Ok(false)
        }

        KeyCode::BackTab => {
            let form = app.settings_form.as_mut().unwrap();
            if form.focused > 0 {
                form.focused -= 1;
            } else {
                form.focused = SETTINGS_FIELD_COUNT - 1;
            }
            form.cursor_pos = form.fields[form.focused].chars().count();
            Ok(false)
        }

        KeyCode::Enter => {
            let form = app.settings_form.as_mut().unwrap();
            // On the DOSBox field, open the picker if there are detected variants
            if form.focused == 3 && !form.detected_dosbox.is_empty() {
                form.dosbox_picking = true;
                form.dosbox_pick_index = 0;
            }
            Ok(false)
        }

        KeyCode::Left => {
            let form = app.settings_form.as_mut().unwrap();
            if form.cursor_pos > 0 {
                form.cursor_pos -= 1;
            }
            Ok(false)
        }

        KeyCode::Right => {
            let form = app.settings_form.as_mut().unwrap();
            let len = form.fields[form.focused].chars().count();
            if form.cursor_pos < len {
                form.cursor_pos += 1;
            }
            Ok(false)
        }

        KeyCode::Home => {
            let form = app.settings_form.as_mut().unwrap();
            form.cursor_pos = 0;
            Ok(false)
        }

        KeyCode::End => {
            let form = app.settings_form.as_mut().unwrap();
            form.cursor_pos = form.fields[form.focused].chars().count();
            Ok(false)
        }

        KeyCode::Backspace => {
            let form = app.settings_form.as_mut().unwrap();
            if form.focused == 3 {
                return Ok(false);
            }
            if form.cursor_pos > 0 {
                let idx = form.focused;
                let byte_pos = char_byte_index(&form.fields[idx], form.cursor_pos - 1);
                let end_pos = char_byte_index(&form.fields[idx], form.cursor_pos);
                form.fields[idx].replace_range(byte_pos..end_pos, "");
                form.cursor_pos -= 1;
            }
            Ok(false)
        }

        KeyCode::Delete => {
            let form = app.settings_form.as_mut().unwrap();
            if form.focused == 3 {
                return Ok(false);
            }
            let idx = form.focused;
            let len = form.fields[idx].chars().count();
            if form.cursor_pos < len {
                let byte_pos = char_byte_index(&form.fields[idx], form.cursor_pos);
                let end_pos = char_byte_index(&form.fields[idx], form.cursor_pos + 1);
                form.fields[idx].replace_range(byte_pos..end_pos, "");
            }
            Ok(false)
        }

        KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
            let form = app.settings_form.as_mut().unwrap();
            // DOSBox preference field is picker-only — auto-open picker on any char key
            if form.focused == 3 {
                if !form.detected_dosbox.is_empty() {
                    form.dosbox_picking = true;
                    form.dosbox_pick_index = 0;
                }
                return Ok(false);
            }
            let idx = form.focused;
            let byte_pos = char_byte_index(&form.fields[idx], form.cursor_pos);
            form.fields[idx].insert(byte_pos, c);
            form.cursor_pos += 1;
            Ok(false)
        }

        _ => Ok(false),
    }
}

fn handle_dosbox_picker(app: &mut App, key: KeyEvent) -> Result<bool> {
    let form = app.settings_form.as_mut().unwrap();

    match key.code {
        KeyCode::Esc => {
            form.dosbox_picking = false;
            Ok(false)
        }

        KeyCode::Up => {
            if form.dosbox_pick_index > 0 {
                form.dosbox_pick_index -= 1;
            }
            Ok(false)
        }

        KeyCode::Down => {
            if form.dosbox_pick_index + 1 < form.detected_dosbox.len() {
                form.dosbox_pick_index += 1;
            }
            Ok(false)
        }

        KeyCode::Enter => {
            if let Some((_, config_val)) = form.detected_dosbox.get(form.dosbox_pick_index) {
                form.fields[3] = config_val.clone();
                form.cursor_pos = form.fields[3].chars().count();
            }
            form.dosbox_picking = false;
            Ok(false)
        }

        _ => Ok(false),
    }
}

// --- Rendering ---

pub fn draw_settings(f: &mut Frame, app: &mut App) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(widgets::HEADER_HEIGHT), // logo
            Constraint::Length(3),                      // title
            Constraint::Min(0),                         // form area
            Constraint::Length(1),                      // help bar
        ])
        .split(f.area());

    widgets::render_header(f, chunks[0], app.anim_tick, "configure your gateway");
    render_title(f, chunks[1]);

    let form = match &app.settings_form {
        Some(f) => f,
        None => return,
    };

    render_form(f, form, chunks[2]);
    render_help_bar(f, chunks[3]);
}

fn render_title(f: &mut Frame, area: Rect) {
    let title = Paragraph::new(Line::from(Span::styled(
        "  Configure eisodos settings. Press Ctrl+S to save, Esc to cancel.",
        theme::fg(theme::DIM),
    )))
    .block(
        Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(theme::fg(theme::FAINT))
            .title(theme::gradient_line(" ◈ SETTINGS ", theme::PHOSPHOR, true)),
    );
    f.render_widget(title, area);
}

fn render_form(f: &mut Frame, form: &SettingsForm, area: Rect) {
    // Each field gets 3 rows (1 border top + 1 content + 1 border bottom)
    let field_height = 3u16;
    let total_needed = field_height * SETTINGS_FIELD_COUNT as u16;

    // Center the form vertically if there's extra space
    let form_area = if area.height > total_needed + 2 {
        let offset = (area.height - total_needed) / 2;
        Rect::new(area.x, area.y + offset, area.width, total_needed)
    } else {
        Rect::new(area.x, area.y, area.width, area.height.min(total_needed))
    };

    let constraints: Vec<Constraint> = (0..SETTINGS_FIELD_COUNT)
        .map(|_| Constraint::Length(field_height))
        .collect();

    let field_areas = Layout::default()
        .direction(Direction::Vertical)
        .constraints(constraints)
        .split(form_area);

    for i in 0..SETTINGS_FIELD_COUNT {
        if i >= field_areas.len() {
            break;
        }

        let is_focused = form.focused == i;
        let label = SettingsForm::field_label(i);
        let placeholder = SettingsForm::field_placeholder(i);
        let field_text = &form.fields[i];

        let border_style = if is_focused {
            theme::fg(theme::AMBER)
        } else {
            theme::fg(theme::FAINT)
        };

        // Available width inside the bordered block (minus 2 for borders)
        let inner_width = field_areas[i].width.saturating_sub(2) as usize;

        let (display_text, display_style, text_offset) = if field_text.is_empty() && !is_focused {
            (
                placeholder.to_string(),
                theme::fg(theme::FAINT).add_modifier(Modifier::ITALIC),
                0usize,
            )
        } else if field_text.is_empty() && is_focused {
            (String::new(), theme::fg(theme::INK), 0usize)
        } else {
            // Viewport: ensure cursor is visible
            let char_count = field_text.chars().count();
            let cursor = form.cursor_pos.min(char_count);

            let offset = if is_focused && cursor >= inner_width {
                cursor - inner_width + 1
            } else {
                0
            };

            let visible: String = field_text.chars().skip(offset).take(inner_width).collect();

            (visible, theme::fg(theme::INK), offset)
        };

        let block = Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .title(Line::from(Span::styled(
                format!(" {} ", label),
                if is_focused {
                    theme::bold(theme::GOLD)
                } else {
                    theme::fg(theme::DIM)
                },
            )))
            .border_style(border_style);

        let paragraph = Paragraph::new(Span::styled(display_text, display_style)).block(block);
        f.render_widget(paragraph, field_areas[i]);

        // Place cursor for the focused field
        if is_focused {
            let cursor_x =
                field_areas[i].x + 1 + (form.cursor_pos - text_offset).min(inner_width) as u16;
            let cursor_y = field_areas[i].y + 1;
            f.set_cursor_position(Position::new(cursor_x, cursor_y));
        }
    }

    // DOSBox picker overlay
    if form.dosbox_picking && form.focused == 3 && !form.detected_dosbox.is_empty() {
        if let Some(dosbox_field_area) = field_areas.get(3) {
            render_dosbox_picker(f, form, *dosbox_field_area);
        }
    }
}

fn render_dosbox_picker(f: &mut Frame, form: &SettingsForm, field_area: Rect) {
    let picker_height = (form.detected_dosbox.len() as u16 + 2).min(8);
    let picker_area = Rect::new(
        field_area.x + 2,
        field_area.y + 3, // just below the field
        field_area.width.saturating_sub(4),
        picker_height,
    );

    // Ensure picker doesn't go off-screen
    if picker_area.y + picker_area.height > f.area().height {
        return;
    }

    f.render_widget(Clear, picker_area);

    let items: Vec<ListItem> = form
        .detected_dosbox
        .iter()
        .enumerate()
        .map(|(i, (label, _))| {
            let line = if i == form.dosbox_pick_index {
                Line::from(vec![
                    Span::styled("▶ ", theme::bold(theme::GOLD)),
                    Span::styled(label.clone(), theme::bold(theme::GOLD)),
                ])
            } else {
                Line::from(vec![
                    Span::raw("  "),
                    Span::styled(label.clone(), theme::fg(theme::DIM)),
                ])
            };
            ListItem::new(line)
        })
        .collect();

    let list = List::new(items).block(
        Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(theme::fg(theme::TEAL_DIM))
            .title(Line::from(Span::styled(
                " ◈ SELECT DOSBOX ",
                theme::bold(theme::TEAL),
            ))),
    );

    f.render_widget(list, picker_area);
}

fn render_help_bar(f: &mut Frame, area: Rect) {
    const BINDINGS: &[(&str, &str)] = &[
        ("⇥", "Navigate"),
        ("↵", "Select DOSBox"),
        ("^S", "Save"),
        ("Esc", "Cancel"),
    ];
    let paragraph = Paragraph::new(Line::from(widgets::chip_spans(BINDINGS)));
    f.render_widget(paragraph, area);
}

// --- Helpers ---

fn char_byte_index(s: &str, char_idx: usize) -> usize {
    s.char_indices()
        .nth(char_idx)
        .map(|(i, _)| i)
        .unwrap_or(s.len())
}
