use anyhow::Result;
use crossterm::event::{self, Event, KeyEventKind};
use eisodos_core::catalog::{self, Game, GameIndex};
use eisodos_core::resolver::{resolve, ResolvedDosbox};
use eisodos_core::{cache::CacheManager, runner, EisodosConfig};
use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};
use ratatui::prelude::*;
use ratatui::widgets::ListState;
use std::collections::HashSet;
use std::io;
use std::time::Duration;

pub struct App {
    pub games: Vec<Game>,
    pub filtered: Vec<(usize, u32)>,
    pub selected: usize,
    pub search_query: String,
    pub detail_game: Option<Game>,
    pub cached_set: HashSet<String>,
    pub config: EisodosConfig,
    pub dosbox: Option<ResolvedDosbox>,
    pub should_quit: bool,
    pub needs_redraw: bool,
    pub message: Option<String>,
    pub list_state: ListState,
}

impl App {
    pub fn new(config: EisodosConfig) -> Result<Self> {
        let (games, message) = if config.source_path.as_os_str().is_empty() {
            (
                Vec::new(),
                Some(format!(
                    "source_path not configured. Edit: {}",
                    EisodosConfig::config_path().display()
                )),
            )
        } else {
            match catalog::resolve_xml_path(&config.source_path, &config.cache_dir) {
                Ok(xml_path) => match GameIndex::load_or_build(&xml_path, &config.index_path) {
                    Ok(index) => {
                        let games = index.games().to_vec();
                        let msg = if games.is_empty() {
                            Some(
                                "No games found. Check your source path configuration.".to_string(),
                            )
                        } else {
                            None
                        };
                        (games, msg)
                    }
                    Err(e) => (Vec::new(), Some(format!("Failed to load games: {}", e))),
                },
                Err(e) => (Vec::new(), Some(format!("XML catalog: {}", e))),
            }
        };

        let dosbox = resolve(&config);

        let cache_manager = CacheManager::new(&config);
        let cached = cache_manager.list_cached()?;
        let cached_set: HashSet<String> = cached.into_iter().map(|c| c.game_id).collect();

        let filtered: Vec<(usize, u32)> = (0..games.len()).map(|i| (i, 0)).collect();

        let mut list_state = ListState::default();
        if !filtered.is_empty() {
            list_state.select(Some(0));
        }

        let detail_game = if !filtered.is_empty() && !games.is_empty() {
            games.first().cloned()
        } else {
            None
        };

        Ok(Self {
            games,
            filtered,
            selected: 0,
            search_query: String::new(),
            detail_game,
            cached_set,
            config,
            dosbox,
            should_quit: false,
            needs_redraw: false,
            message,
            list_state,
        })
    }

    pub fn run<B: Backend>(&mut self, terminal: &mut Terminal<B>) -> Result<()>
    where
        <B as Backend>::Error: Send + Sync + std::error::Error + 'static,
    {
        loop {
            if self.needs_redraw {
                terminal.clear()?;
                self.needs_redraw = false;
            }

            terminal.draw(|f| super::ui::draw(f, self))?;

            if self.should_quit {
                break;
            }

            if event::poll(Duration::from_millis(250))? {
                if let Event::Key(key) = event::read()? {
                    if key.kind == KeyEventKind::Press && super::input::handle_key(self, key)? {
                        break;
                    }
                }
            }
        }
        Ok(())
    }

    pub fn select(&mut self, index: usize) {
        self.selected = index;
        self.list_state.select(Some(index));
        self.detail_game = self.selected_game().cloned();
    }

    pub fn filter_games(&mut self) {
        if self.search_query.is_empty() {
            self.filtered = (0..self.games.len()).map(|i| (i, 0)).collect();
        } else {
            let mut matcher = Matcher::new(Config::DEFAULT);
            let pattern = Pattern::parse(
                &self.search_query,
                CaseMatching::Smart,
                Normalization::Smart,
            );

            let mut results: Vec<(usize, u32)> = self
                .games
                .iter()
                .enumerate()
                .filter_map(|(idx, game)| {
                    let mut buf = Vec::new();
                    let haystack = Utf32Str::new(&game.title, &mut buf);
                    pattern
                        .score(haystack, &mut matcher)
                        .map(|score| (idx, score))
                })
                .collect();

            results.sort_by(|a, b| b.1.cmp(&a.1));
            self.filtered = results;
        }

        self.selected = 0;

        self.list_state.select(if self.filtered.is_empty() {
            None
        } else {
            Some(0)
        });

        self.detail_game = self.selected_game().cloned();
    }

    pub fn selected_game(&self) -> Option<&Game> {
        self.filtered
            .get(self.selected)
            .and_then(|(idx, _)| self.games.get(*idx))
    }

    pub fn launch_selected(&mut self) -> Result<()> {
        let dosbox = match &self.dosbox {
            Some(db) => db,
            None => {
                self.message = Some("No DOSBox found. Cannot launch games.".to_string());
                return Ok(());
            }
        };

        let game = match self.selected_game() {
            Some(g) => g,
            None => {
                self.message = Some("No game selected.".to_string());
                return Ok(());
            }
        };

        self.exit_tui()?;

        println!("Launching: {}", game.title);
        match runner::run_game(game, &self.config, dosbox) {
            Ok(_) => println!("Game exited successfully."),
            Err(e) => {
                eprintln!("Error launching game: {}", e);
                self.message = Some(format!("Launch error: {}", e));
            }
        }

        println!("\nPress Enter to return to the launcher...");
        let _ = io::stdin().read_line(&mut String::new());

        self.enter_tui()?;
        self.needs_redraw = true;
        self.refresh_cache_status()?;
        Ok(())
    }

    pub fn delete_cached(&mut self) -> Result<()> {
        let game = match self.selected_game() {
            Some(g) => g,
            None => {
                self.message = Some("No game selected.".to_string());
                return Ok(());
            }
        };

        if !self.cached_set.contains(&game.id) {
            self.message = Some(format!("{} is not cached.", game.title));
            return Ok(());
        }

        let cache_manager = CacheManager::new(&self.config);
        match cache_manager.remove(&game.id) {
            Ok(_) => {
                self.message = Some(format!("Deleted cache for: {}", game.title));
                self.refresh_cache_status()?;
            }
            Err(e) => {
                self.message = Some(format!("Error deleting cache: {}", e));
            }
        }

        Ok(())
    }

    pub fn refresh_cache_status(&mut self) -> Result<()> {
        let cache_manager = CacheManager::new(&self.config);
        let cached = cache_manager.list_cached()?;
        self.cached_set = cached.into_iter().map(|c| c.game_id).collect();
        Ok(())
    }

    fn exit_tui(&self) -> Result<()> {
        crossterm::terminal::disable_raw_mode()?;
        crossterm::execute!(
            io::stdout(),
            crossterm::terminal::LeaveAlternateScreen,
            crossterm::event::DisableMouseCapture
        )?;
        Ok(())
    }

    fn enter_tui(&self) -> Result<()> {
        crossterm::terminal::enable_raw_mode()?;
        crossterm::execute!(
            io::stdout(),
            crossterm::terminal::EnterAlternateScreen,
            crossterm::event::EnableMouseCapture
        )?;
        Ok(())
    }
}
