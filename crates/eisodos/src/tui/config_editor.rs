use anyhow::Result;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{
    prelude::*,
    widgets::{Block, BorderType, Borders, Clear, List, ListItem, Paragraph},
};

use super::app::{App, ConfigEditorState, ConfigField, ConfigFieldType};
use super::theme;
use super::widgets;

pub fn handle_config_editor_key(app: &mut App, key: KeyEvent) -> Result<bool> {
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

    let editor = match app.config_editor.as_mut() {
        Some(e) => e,
        None => return Ok(false),
    };

    if editor.picker_active {
        return handle_picker(app, key);
    }

    match key.code {
        KeyCode::Esc => {
            app.close_config_editor();
            Ok(false)
        }

        KeyCode::Char('s') if key.modifiers.contains(KeyModifiers::CONTROL) => {
            app.save_config_editor()?;
            Ok(false)
        }

        KeyCode::F(4) => {
            app.edit_config_external()?;
            Ok(false)
        }

        KeyCode::Up => {
            let editor = app.config_editor.as_mut().unwrap();
            if editor.focused > 0 {
                editor.focused -= 1;
            } else {
                editor.focused = editor.fields.len() - 1;
            }
            let field_len = editor.fields[editor.focused].value.chars().count();
            editor.cursor_pos = field_len;
            adjust_scroll(editor);
            Ok(false)
        }

        KeyCode::BackTab => {
            let editor = app.config_editor.as_mut().unwrap();
            if editor.focused > 0 {
                editor.focused -= 1;
            } else {
                editor.focused = editor.fields.len() - 1;
            }
            let field_len = editor.fields[editor.focused].value.chars().count();
            editor.cursor_pos = field_len;
            adjust_scroll(editor);
            Ok(false)
        }

        KeyCode::Down | KeyCode::Tab => {
            let editor = app.config_editor.as_mut().unwrap();
            editor.focused = (editor.focused + 1) % editor.fields.len();
            let field_len = editor.fields[editor.focused].value.chars().count();
            editor.cursor_pos = field_len;
            adjust_scroll(editor);
            Ok(false)
        }

        KeyCode::Enter => {
            let editor = app.config_editor.as_mut().unwrap();
            if matches!(
                editor.fields[editor.focused].field_type,
                ConfigFieldType::Picker(_)
            ) {
                editor.picker_active = true;
                editor.picker_index = 0;
            }
            Ok(false)
        }

        KeyCode::Left => {
            let editor = app.config_editor.as_mut().unwrap();
            if matches!(
                editor.fields[editor.focused].field_type,
                ConfigFieldType::Text
            ) && editor.cursor_pos > 0
            {
                editor.cursor_pos -= 1;
            }
            Ok(false)
        }

        KeyCode::Right => {
            let editor = app.config_editor.as_mut().unwrap();
            if matches!(
                editor.fields[editor.focused].field_type,
                ConfigFieldType::Text
            ) {
                let field_len = editor.fields[editor.focused].value.chars().count();
                if editor.cursor_pos < field_len {
                    editor.cursor_pos += 1;
                }
            }
            Ok(false)
        }

        KeyCode::Home => {
            let editor = app.config_editor.as_mut().unwrap();
            if matches!(
                editor.fields[editor.focused].field_type,
                ConfigFieldType::Text
            ) {
                editor.cursor_pos = 0;
            }
            Ok(false)
        }

        KeyCode::End => {
            let editor = app.config_editor.as_mut().unwrap();
            if matches!(
                editor.fields[editor.focused].field_type,
                ConfigFieldType::Text
            ) {
                editor.cursor_pos = editor.fields[editor.focused].value.chars().count();
            }
            Ok(false)
        }

        KeyCode::Backspace => {
            let editor = app.config_editor.as_mut().unwrap();
            if matches!(
                editor.fields[editor.focused].field_type,
                ConfigFieldType::Text
            ) && editor.cursor_pos > 0
            {
                let idx = editor.focused;
                let byte_pos = char_byte_index(&editor.fields[idx].value, editor.cursor_pos - 1);
                let end_pos = char_byte_index(&editor.fields[idx].value, editor.cursor_pos);
                editor.fields[idx]
                    .value
                    .replace_range(byte_pos..end_pos, "");
                editor.cursor_pos -= 1;
            }
            Ok(false)
        }

        KeyCode::Delete => {
            let editor = app.config_editor.as_mut().unwrap();
            let idx = editor.focused;
            editor.fields[idx].value.clear();
            editor.cursor_pos = 0;
            Ok(false)
        }

        KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
            let editor = app.config_editor.as_mut().unwrap();
            if matches!(
                editor.fields[editor.focused].field_type,
                ConfigFieldType::Text
            ) {
                let idx = editor.focused;
                let byte_pos = char_byte_index(&editor.fields[idx].value, editor.cursor_pos);
                editor.fields[idx].value.insert(byte_pos, c);
                editor.cursor_pos += 1;
            }
            Ok(false)
        }

        _ => Ok(false),
    }
}

fn handle_picker(app: &mut App, key: KeyEvent) -> Result<bool> {
    let editor = app.config_editor.as_mut().unwrap();

    match key.code {
        KeyCode::Esc => {
            editor.picker_active = false;
            Ok(false)
        }

        KeyCode::Up => {
            if editor.picker_index > 0 {
                editor.picker_index -= 1;
            }
            Ok(false)
        }

        KeyCode::Down => {
            let max_index = if let ConfigFieldType::Picker(ref options) =
                editor.fields[editor.focused].field_type
            {
                options.len().saturating_sub(1)
            } else {
                0
            };

            if editor.picker_index < max_index {
                editor.picker_index += 1;
            }
            Ok(false)
        }

        KeyCode::Enter => {
            if let ConfigFieldType::Picker(ref options) = editor.fields[editor.focused].field_type {
                if let Some(option) = options.get(editor.picker_index) {
                    let idx = editor.focused;
                    editor.fields[idx].value = option.to_string();
                    editor.cursor_pos = editor.fields[idx].value.chars().count();
                }
            }
            editor.picker_active = false;
            Ok(false)
        }

        _ => Ok(false),
    }
}

fn adjust_scroll(editor: &mut ConfigEditorState) {
    // Upward correction: focused scrolled above the visible window.
    if editor.focused < editor.scroll_offset {
        editor.scroll_offset = editor.focused;
    }
    // Downward correction: focused scrolled below the visible window.
    if editor.focused >= editor.scroll_offset + editor.max_visible {
        editor.scroll_offset = editor.focused - editor.max_visible + 1;
    }
}

pub fn draw_config_editor(f: &mut Frame, app: &mut App) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(widgets::HEADER_HEIGHT),
            Constraint::Length(3),
            Constraint::Min(0),
            Constraint::Length(1),
        ])
        .split(f.area());

    widgets::render_header(f, chunks[0], app.anim_tick, "dosbox.conf overrides");

    let editor = match &app.config_editor {
        Some(e) => e,
        None => return,
    };

    render_title(f, editor, chunks[1]);
    render_form(f, app, chunks[2]);
    render_help_bar(f, chunks[3]);
}

fn render_title(f: &mut Frame, editor: &ConfigEditorState, area: Rect) {
    let title_line = Line::from(vec![
        Span::styled("  Editing: ", theme::fg(theme::DIM)),
        Span::styled(editor.game_title.clone(), theme::bold(theme::INK)),
    ]);
    let variant_text = format!(" {} ", editor.dosbox_variant);

    let title = Paragraph::new(title_line).block(
        Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(theme::fg(theme::FAINT))
            .title(theme::gradient_line(
                " ◈ CONFIG EDITOR ",
                theme::PHOSPHOR,
                true,
            ))
            .title_bottom(
                Line::from(Span::styled(variant_text, theme::fg(theme::TEAL_DIM)))
                    .alignment(Alignment::Right),
            ),
    );
    f.render_widget(title, area);
}

fn render_form(f: &mut Frame, app: &mut App, area: Rect) {
    let field_height = 3u16;
    let max_visible = (area.height / 4) as usize;

    // Store max_visible on the editor so that adjust_scroll (called from the
    // input handler, without access to render geometry) can enforce both the
    // upward and downward scroll boundaries.
    if let Some(editor) = app.config_editor.as_mut() {
        editor.max_visible = max_visible;
    }

    let editor = match app.config_editor.as_ref() {
        Some(e) => e,
        None => return,
    };

    let visible_start = editor.scroll_offset;
    let visible_end = (visible_start + max_visible).min(editor.fields.len());

    let mut constraints = Vec::new();
    let mut current_group = "";

    for i in visible_start..visible_end {
        let field = &editor.fields[i];
        if field.group != current_group {
            constraints.push(Constraint::Length(1));
            current_group = field.group;
        }
        constraints.push(Constraint::Length(field_height));
    }

    let field_areas = Layout::default()
        .direction(Direction::Vertical)
        .constraints(constraints)
        .split(area);

    let mut area_idx = 0;
    let mut current_group = "";

    for i in visible_start..visible_end {
        let field = &editor.fields[i];

        if field.group != current_group && area_idx < field_areas.len() {
            let mut spans = vec![Span::styled("── ", theme::fg(theme::FAINT))];
            spans.extend(theme::gradient_spans(
                field.group,
                &[theme::AMBER, theme::GOLD],
                true,
            ));
            let paragraph = Paragraph::new(Line::from(spans));
            f.render_widget(paragraph, field_areas[area_idx]);
            area_idx += 1;
            current_group = field.group;
        }

        if area_idx >= field_areas.len() {
            break;
        }

        let is_focused = editor.focused == i;
        render_field(f, editor, field, i, is_focused, field_areas[area_idx]);
        area_idx += 1;
    }

    if editor.picker_active && editor.focused >= visible_start && editor.focused < visible_end {
        let field_offset = compute_field_offset(editor, editor.focused, visible_start);
        if let Some(field_area) = field_areas.get(field_offset) {
            render_picker(f, editor, *field_area);
        }
    }
}

fn compute_field_offset(
    editor: &ConfigEditorState,
    field_index: usize,
    visible_start: usize,
) -> usize {
    let mut offset = 0;
    let mut current_group = "";

    for i in visible_start..=field_index.min(editor.fields.len().saturating_sub(1)) {
        let field = &editor.fields[i];
        if field.group != current_group {
            offset += 1;
            current_group = field.group;
        }
        if i == field_index {
            return offset;
        }
        offset += 1;
    }
    offset
}

fn render_field(
    f: &mut Frame,
    editor: &ConfigEditorState,
    field: &ConfigField,
    _field_index: usize,
    is_focused: bool,
    area: Rect,
) {
    let border_style = if is_focused {
        theme::fg(theme::AMBER)
    } else {
        theme::fg(theme::FAINT)
    };

    let inner_width = area.width.saturating_sub(2) as usize;

    let (display_text, display_style, text_offset) = if field.value.is_empty() {
        let placeholder = if field.base_value.is_empty() {
            field.key
        } else {
            &field.base_value
        };
        (
            placeholder.to_string(),
            theme::fg(theme::FAINT).add_modifier(Modifier::ITALIC),
            0usize,
        )
    } else {
        let char_count = field.value.chars().count();
        let cursor = if is_focused {
            editor.cursor_pos.min(char_count)
        } else {
            0
        };

        let offset = if is_focused && cursor >= inner_width {
            cursor - inner_width + 1
        } else {
            0
        };

        let visible: String = field.value.chars().skip(offset).take(inner_width).collect();

        (visible, theme::fg(theme::INK), offset)
    };

    // Overridden fields carry a teal dot in their title so live overrides
    // stand out from base values at a glance.
    let mut title_spans = vec![Span::styled(
        format!(" {} ", field.label),
        if is_focused {
            theme::bold(theme::GOLD)
        } else {
            theme::fg(theme::DIM)
        },
    )];
    if !field.value.trim().is_empty() {
        title_spans.push(Span::styled("● ", theme::fg(theme::TEAL)));
    }

    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .title(Line::from(title_spans))
        .border_style(border_style);

    let paragraph = Paragraph::new(Span::styled(display_text, display_style)).block(block);
    f.render_widget(paragraph, area);

    if is_focused && !field.value.is_empty() && matches!(field.field_type, ConfigFieldType::Text) {
        let cursor_x = area.x + 1 + (editor.cursor_pos - text_offset).min(inner_width) as u16;
        let cursor_y = area.y + 1;
        f.set_cursor_position(Position::new(cursor_x, cursor_y));
    }
}

fn render_picker(f: &mut Frame, editor: &ConfigEditorState, field_area: Rect) {
    let options = match &editor.fields[editor.focused].field_type {
        ConfigFieldType::Picker(opts) => opts,
        _ => return,
    };

    let picker_height = (options.len() as u16 + 2).min(10);
    let picker_area = Rect::new(
        field_area.x + 2,
        field_area.y + 3,
        field_area.width.saturating_sub(4),
        picker_height,
    );

    if picker_area.y + picker_area.height > f.area().height {
        return;
    }

    f.render_widget(Clear, picker_area);

    let items: Vec<ListItem> = options
        .iter()
        .enumerate()
        .map(|(i, option)| {
            let line = if i == editor.picker_index {
                Line::from(vec![
                    Span::styled("▶ ", theme::bold(theme::GOLD)),
                    Span::styled((*option).to_string(), theme::bold(theme::GOLD)),
                ])
            } else {
                Line::from(vec![
                    Span::raw("  "),
                    Span::styled((*option).to_string(), theme::fg(theme::DIM)),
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
                " ◈ SELECT VALUE ",
                theme::bold(theme::TEAL),
            ))),
    );

    f.render_widget(list, picker_area);
}

fn render_help_bar(f: &mut Frame, area: Rect) {
    const BINDINGS: &[(&str, &str)] = &[
        ("⇥", "Navigate"),
        ("↵", "Picker"),
        ("Del", "Clear"),
        ("F4", "Editor"),
        ("^S", "Save"),
        ("Esc", "Cancel"),
    ];
    let paragraph = Paragraph::new(Line::from(widgets::chip_spans(BINDINGS)));
    f.render_widget(paragraph, area);
}

fn char_byte_index(s: &str, char_idx: usize) -> usize {
    s.char_indices()
        .nth(char_idx)
        .map(|(i, _)| i)
        .unwrap_or(s.len())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::super::app::ConfigEditorState;
    use super::adjust_scroll;

    fn make_editor(focused: usize, scroll_offset: usize, max_visible: usize) -> ConfigEditorState {
        ConfigEditorState {
            game_title: String::new(),
            game_id: String::new(),
            dosbox_variant: String::new(),
            cached_dir: PathBuf::new(),
            fields: Vec::new(),
            focused,
            cursor_pos: 0,
            scroll_offset,
            picker_active: false,
            picker_index: 0,
            max_visible,
        }
    }

    #[test]
    fn test_adjust_scroll_downward() {
        // focused (7) is below the visible window [0, 3), so scroll_offset
        // must advance to 7 - 3 + 1 = 5.
        let mut editor = make_editor(7, 0, 3);
        adjust_scroll(&mut editor);
        assert_eq!(editor.scroll_offset, 5);
    }

    #[test]
    fn test_adjust_scroll_upward() {
        // focused (1) is above the visible window [4, 7), so scroll_offset
        // must retreat to match focused: 1.
        let mut editor = make_editor(1, 4, 3);
        adjust_scroll(&mut editor);
        assert_eq!(editor.scroll_offset, 1);
    }

    #[test]
    fn test_adjust_scroll_within_window() {
        // focused (3) is inside the visible window [2, 7), so scroll_offset
        // must remain unchanged at 2.
        let mut editor = make_editor(3, 2, 5);
        adjust_scroll(&mut editor);
        assert_eq!(editor.scroll_offset, 2);
    }
}
