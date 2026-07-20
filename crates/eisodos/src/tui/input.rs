use anyhow::Result;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::app::{App, Screen};

pub fn handle_key(app: &mut App, key: KeyEvent) -> Result<bool> {
    // Ctrl+C/Ctrl+Q quit immediately from any screen or overlay.
    if is_quit_shortcut(key) {
        app.should_quit = true;
        return Ok(true);
    }

    match app.screen {
        Screen::Main => handle_main_key(app, key),
        Screen::Settings => super::settings::handle_settings_key(app, key),
        Screen::ConfigEditor => super::config_editor::handle_config_editor_key(app, key),
    }
}

fn is_quit_shortcut(key: KeyEvent) -> bool {
    matches!(key.code, KeyCode::Char('c') | KeyCode::Char('q'))
        && key.modifiers.contains(KeyModifiers::CONTROL)
}

fn handle_main_key(app: &mut App, key: KeyEvent) -> Result<bool> {
    match key.code {
        KeyCode::Esc => {
            if !app.search_query.is_empty() {
                app.search_query.clear();
                app.filter_games();
            }
            app.message = None;
            Ok(false)
        }

        KeyCode::Backspace => {
            if !app.search_query.is_empty() {
                app.search_query.pop();
                app.filter_games();
            }
            Ok(false)
        }

        KeyCode::Enter => {
            app.launch_selected()?;
            Ok(false)
        }

        KeyCode::Up => {
            if app.selected > 0 {
                app.select(app.selected - 1);
            }
            Ok(false)
        }

        KeyCode::Down => {
            if !app.filtered.is_empty() && app.selected < app.filtered.len() - 1 {
                app.select(app.selected + 1);
            }
            Ok(false)
        }

        KeyCode::PageUp => {
            app.select(app.selected.saturating_sub(20));
            Ok(false)
        }

        KeyCode::PageDown => {
            if !app.filtered.is_empty() {
                app.select((app.selected + 20).min(app.filtered.len() - 1));
            }
            Ok(false)
        }

        KeyCode::Home => {
            app.select(0);
            Ok(false)
        }

        KeyCode::End => {
            if !app.filtered.is_empty() {
                app.select(app.filtered.len() - 1);
            }
            Ok(false)
        }

        KeyCode::Tab => {
            app.cycle_sort();
            Ok(false)
        }

        KeyCode::Delete => {
            app.delete_cached()?;
            Ok(false)
        }

        KeyCode::F(2) => {
            app.open_settings();
            Ok(false)
        }

        KeyCode::F(3) => {
            app.open_config_editor()?;
            Ok(false)
        }

        KeyCode::Char('f') if key.modifiers.contains(KeyModifiers::CONTROL) => {
            app.toggle_cached_filter();
            Ok(false)
        }

        KeyCode::Char('d') if key.modifiers.contains(KeyModifiers::CONTROL) => {
            app.delete_cached()?;
            Ok(false)
        }

        KeyCode::Char('p') if key.modifiers.contains(KeyModifiers::CONTROL) => {
            app.cycle_platform_filter();
            Ok(false)
        }

        KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
            app.search_query.push(c);
            app.filter_games();
            Ok(false)
        }

        _ => Ok(false),
    }
}
