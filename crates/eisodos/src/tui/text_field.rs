//! Shared text-field editing primitives and picker-overlay rendering used by
//! the settings form (`settings.rs`) and the config editor (`config_editor.rs`).
//!
//! Callers own their field storage (a `String` plus a shared `usize` cursor
//! position); this module operates on borrowed references rather than owning
//! a duplicate copy of the field state, so it slots into the existing
//! `SettingsForm`/`ConfigEditorState` layouts without changing them.

use ratatui::{
    prelude::*,
    widgets::{Block, BorderType, Borders, Clear, List, ListItem},
};

use super::theme;

/// Converts a char index into a byte index for `String::insert`/
/// `replace_range`. Character-aware — never assumes 1 byte per char.
pub(super) fn char_byte_index(s: &str, char_idx: usize) -> usize {
    s.char_indices()
        .nth(char_idx)
        .map(|(i, _)| i)
        .unwrap_or(s.len())
}

/// A borrowed view over a field's text content and its cursor position,
/// providing character-aware editing operations. Callers decide which key
/// events reach these methods (e.g. only `Text`-typed fields, or fields that
/// aren't picker-only) — this type performs the requested edit
/// unconditionally once called.
pub(super) struct TextFieldRef<'a> {
    value: &'a mut String,
    cursor: &'a mut usize,
}

impl<'a> TextFieldRef<'a> {
    pub(super) fn new(value: &'a mut String, cursor: &'a mut usize) -> Self {
        Self { value, cursor }
    }

    fn char_count(&self) -> usize {
        self.value.chars().count()
    }

    /// Inserts `c` at the cursor and advances the cursor by one character.
    pub(super) fn insert_char(&mut self, c: char) {
        let byte_pos = char_byte_index(self.value, *self.cursor);
        self.value.insert(byte_pos, c);
        *self.cursor += 1;
    }

    /// Removes the character before the cursor, if any.
    pub(super) fn backspace(&mut self) {
        if *self.cursor == 0 {
            return;
        }
        let start = char_byte_index(self.value, *self.cursor - 1);
        let end = char_byte_index(self.value, *self.cursor);
        self.value.replace_range(start..end, "");
        *self.cursor -= 1;
    }

    /// Removes the character at the cursor, if any (forward delete).
    pub(super) fn delete_forward(&mut self) {
        let len = self.char_count();
        if *self.cursor >= len {
            return;
        }
        let start = char_byte_index(self.value, *self.cursor);
        let end = char_byte_index(self.value, *self.cursor + 1);
        self.value.replace_range(start..end, "");
    }

    pub(super) fn move_left(&mut self) {
        if *self.cursor > 0 {
            *self.cursor -= 1;
        }
    }

    pub(super) fn move_right(&mut self) {
        let len = self.char_count();
        if *self.cursor < len {
            *self.cursor += 1;
        }
    }

    pub(super) fn move_home(&mut self) {
        *self.cursor = 0;
    }

    pub(super) fn move_end(&mut self) {
        *self.cursor = self.char_count();
    }
}

/// Wraps focus to the previous field, cycling to the last field on underflow.
pub(super) fn focus_prev(focused: usize, count: usize) -> usize {
    if focused > 0 {
        focused - 1
    } else {
        count - 1
    }
}

/// Wraps focus to the next field, cycling to the first field on overflow.
pub(super) fn focus_next(focused: usize, count: usize) -> usize {
    (focused + 1) % count
}

/// Computes the visible substring of `value` for a field of `inner_width`
/// columns, given the cursor position and whether the field is focused, so
/// the cursor always stays on screen while the field has focus. Unfocused
/// fields never scroll (offset 0). Returns `(visible_text, char_offset)`.
pub(super) fn viewport_slice(
    value: &str,
    cursor: usize,
    is_focused: bool,
    inner_width: usize,
) -> (String, usize) {
    let char_count = value.chars().count();
    let cursor = cursor.min(char_count);
    let offset = if is_focused && cursor >= inner_width {
        cursor - inner_width + 1
    } else {
        0
    };
    let visible: String = value.chars().skip(offset).take(inner_width).collect();
    (visible, offset)
}

/// Renders a floating option-picker overlay anchored just below `field_area`.
/// `items` are the display labels in order; `selected` is the highlighted
/// index; `title` is the fully-formatted overlay title (e.g.
/// `" ◈ SELECT VALUE "`); `max_height` caps the overlay's row count.
pub(super) fn render_option_picker(
    f: &mut Frame,
    field_area: Rect,
    items: &[&str],
    selected: usize,
    title: &str,
    max_height: u16,
) {
    let picker_height = (items.len() as u16 + 2).min(max_height);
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

    let list_items: Vec<ListItem> = items
        .iter()
        .enumerate()
        .map(|(i, label)| {
            let line = if i == selected {
                Line::from(vec![
                    Span::styled("▶ ", theme::bold(theme::GOLD)),
                    Span::styled(label.to_string(), theme::bold(theme::GOLD)),
                ])
            } else {
                Line::from(vec![
                    Span::raw("  "),
                    Span::styled(label.to_string(), theme::fg(theme::DIM)),
                ])
            };
            ListItem::new(line)
        })
        .collect();

    let list = List::new(list_items).block(
        Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(theme::fg(theme::TEAL_DIM))
            .title(Line::from(Span::styled(
                title.to_string(),
                theme::bold(theme::TEAL),
            ))),
    );

    f.render_widget(list, picker_area);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(value: &str, cursor: usize) -> (String, usize) {
        (value.to_string(), cursor)
    }

    #[test]
    fn char_byte_index_handles_multibyte_chars() {
        let s = "héllo";
        // 'h'=0, 'é'=1 (2 bytes), 'l'=3, 'l'=4, 'o'=5
        assert_eq!(char_byte_index(s, 0), 0);
        assert_eq!(char_byte_index(s, 1), 1);
        assert_eq!(char_byte_index(s, 2), 3);
        assert_eq!(char_byte_index(s, 5), 6);
        assert_eq!(char_byte_index(s, 99), s.len());
    }

    #[test]
    fn insert_char_advances_cursor_at_char_boundary() {
        let (mut value, mut cursor) = field("hllo", 1);
        TextFieldRef::new(&mut value, &mut cursor).insert_char('é');
        assert_eq!(value, "héllo");
        assert_eq!(cursor, 2);
    }

    #[test]
    fn insert_char_in_middle_of_multibyte_string() {
        let (mut value, mut cursor) = field("héllo", 5);
        TextFieldRef::new(&mut value, &mut cursor).insert_char('!');
        assert_eq!(value, "héllo!");
        assert_eq!(cursor, 6);
    }

    #[test]
    fn backspace_removes_char_before_cursor() {
        let (mut value, mut cursor) = field("héllo", 2);
        TextFieldRef::new(&mut value, &mut cursor).backspace();
        assert_eq!(value, "hllo");
        assert_eq!(cursor, 1);
    }

    #[test]
    fn backspace_at_start_is_a_no_op() {
        let (mut value, mut cursor) = field("héllo", 0);
        TextFieldRef::new(&mut value, &mut cursor).backspace();
        assert_eq!(value, "héllo");
        assert_eq!(cursor, 0);
    }

    #[test]
    fn delete_forward_removes_char_at_cursor() {
        let (mut value, mut cursor) = field("héllo", 1);
        TextFieldRef::new(&mut value, &mut cursor).delete_forward();
        assert_eq!(value, "hllo");
        assert_eq!(cursor, 1);
    }

    #[test]
    fn delete_forward_at_end_is_a_no_op() {
        let (mut value, mut cursor) = field("héllo", 5);
        TextFieldRef::new(&mut value, &mut cursor).delete_forward();
        assert_eq!(value, "héllo");
        assert_eq!(cursor, 5);
    }

    #[test]
    fn cursor_movement_clamps_at_bounds() {
        let (mut value, mut cursor) = field("hi", 0);
        let mut tf = TextFieldRef::new(&mut value, &mut cursor);
        tf.move_left();
        assert_eq!(*tf.cursor, 0);
        tf.move_end();
        assert_eq!(*tf.cursor, 2);
        tf.move_right();
        assert_eq!(*tf.cursor, 2);
        tf.move_home();
        assert_eq!(*tf.cursor, 0);
    }

    #[test]
    fn focus_prev_wraps_to_last() {
        assert_eq!(focus_prev(0, 6), 5);
        assert_eq!(focus_prev(3, 6), 2);
    }

    #[test]
    fn focus_next_wraps_to_first() {
        assert_eq!(focus_next(5, 6), 0);
        assert_eq!(focus_next(2, 6), 3);
    }

    #[test]
    fn viewport_slice_unfocused_never_scrolls() {
        let (visible, offset) = viewport_slice("abcdefghij", 9, false, 4);
        assert_eq!(visible, "abcd");
        assert_eq!(offset, 0);
    }

    #[test]
    fn viewport_slice_focused_scrolls_to_keep_cursor_visible() {
        let (visible, offset) = viewport_slice("abcdefghij", 9, true, 4);
        assert_eq!(offset, 6);
        assert_eq!(visible, "ghij");
    }

    #[test]
    fn viewport_slice_focused_within_width_does_not_scroll() {
        let (visible, offset) = viewport_slice("abc", 2, true, 10);
        assert_eq!(offset, 0);
        assert_eq!(visible, "abc");
    }
}
