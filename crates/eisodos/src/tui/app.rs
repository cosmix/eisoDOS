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
use std::fmt;
use std::io;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortOrder {
    TitleAsc,
    TitleDesc,
    YearAsc,
    YearDesc,
    RatingDesc,
    RatingAsc,
}

impl SortOrder {
    pub fn next(self) -> Self {
        match self {
            SortOrder::TitleAsc => SortOrder::TitleDesc,
            SortOrder::TitleDesc => SortOrder::YearAsc,
            SortOrder::YearAsc => SortOrder::YearDesc,
            SortOrder::YearDesc => SortOrder::RatingDesc,
            SortOrder::RatingDesc => SortOrder::RatingAsc,
            SortOrder::RatingAsc => SortOrder::TitleAsc,
        }
    }
}

impl fmt::Display for SortOrder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SortOrder::TitleAsc => write!(f, "A-Z"),
            SortOrder::TitleDesc => write!(f, "Z-A"),
            SortOrder::YearAsc => write!(f, "Year ↑"),
            SortOrder::YearDesc => write!(f, "Year ↓"),
            SortOrder::RatingDesc => write!(f, "Rating ↓"),
            SortOrder::RatingAsc => write!(f, "Rating ↑"),
        }
    }
}

pub struct App {
    pub(super) games: Vec<Game>,
    pub(super) filtered: Vec<(usize, u32)>,
    pub(super) selected: usize,
    pub(super) search_query: String,
    pub(super) cached_set: HashSet<String>,
    pub(super) config: EisodosConfig,
    pub(super) dosbox: Option<ResolvedDosbox>,
    pub(super) should_quit: bool,
    pub(super) needs_redraw: bool,
    pub(super) message: Option<String>,
    pub(super) sort_order: SortOrder,
    pub(super) show_cached_only: bool,
    pub(super) list_state: ListState,
    matcher: Matcher,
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
                        let games = index.into_games();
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
        let cached_set = cache_manager.list_cached_ids()?;

        let mut app = Self {
            games,
            filtered: Vec::new(),
            selected: 0,
            search_query: String::new(),
            cached_set,
            config,
            dosbox,
            should_quit: false,
            needs_redraw: false,
            message,
            sort_order: SortOrder::TitleAsc,
            show_cached_only: false,
            list_state: ListState::default(),
            matcher: Matcher::new(Config::DEFAULT),
        };
        app.filter_games();
        Ok(app)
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
    }

    pub fn filter_games(&mut self) {
        if self.search_query.is_empty() {
            self.filtered = (0..self.games.len()).map(|i| (i, 0)).collect();
        } else {
            let pattern = Pattern::parse(
                &self.search_query,
                CaseMatching::Smart,
                Normalization::Smart,
            );

            let results: Vec<(usize, u32)> = self
                .games
                .iter()
                .enumerate()
                .filter_map(|(idx, game)| {
                    let mut buf = Vec::new();
                    let haystack = Utf32Str::new(&game.title, &mut buf);
                    pattern
                        .score(haystack, &mut self.matcher)
                        .map(|score| (idx, score))
                })
                .collect();

            self.filtered = results;
        }

        if self.show_cached_only {
            self.filtered
                .retain(|(idx, _)| self.cached_set.contains(&self.games[*idx].id));
        }

        self.apply_sort();
        self.selected = 0;

        self.list_state.select(if self.filtered.is_empty() {
            None
        } else {
            Some(0)
        });
    }

    pub fn toggle_cached_filter(&mut self) {
        self.show_cached_only = !self.show_cached_only;
        self.filter_games();
    }

    pub fn cycle_sort(&mut self) {
        self.sort_order = self.sort_order.next();
        self.apply_sort();
        self.selected = 0;
        self.list_state.select(if self.filtered.is_empty() {
            None
        } else {
            Some(0)
        });
    }

    fn apply_sort(&mut self) {
        let games = &self.games;
        match self.sort_order {
            SortOrder::TitleAsc => {
                self.filtered.sort_by(|a, b| {
                    games[a.0]
                        .title
                        .to_lowercase()
                        .cmp(&games[b.0].title.to_lowercase())
                });
            }
            SortOrder::TitleDesc => {
                self.filtered.sort_by(|a, b| {
                    games[b.0]
                        .title
                        .to_lowercase()
                        .cmp(&games[a.0].title.to_lowercase())
                });
            }
            SortOrder::YearAsc => {
                self.filtered.sort_by(|a, b| {
                    let ya = games[a.0].year().unwrap_or("9999");
                    let yb = games[b.0].year().unwrap_or("9999");
                    ya.cmp(yb)
                });
            }
            SortOrder::YearDesc => {
                self.filtered.sort_by(|a, b| {
                    let ya = games[a.0].year().unwrap_or("0000");
                    let yb = games[b.0].year().unwrap_or("0000");
                    yb.cmp(ya)
                });
            }
            SortOrder::RatingDesc => {
                self.filtered.sort_by(|a, b| {
                    let ra = games[a.0].rating.unwrap_or(0.0);
                    let rb = games[b.0].rating.unwrap_or(0.0);
                    rb.partial_cmp(&ra).unwrap_or(std::cmp::Ordering::Equal)
                });
            }
            SortOrder::RatingAsc => {
                self.filtered.sort_by(|a, b| {
                    let ra = games[a.0].rating.unwrap_or(0.0);
                    let rb = games[b.0].rating.unwrap_or(0.0);
                    ra.partial_cmp(&rb).unwrap_or(std::cmp::Ordering::Equal)
                });
            }
        }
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
        self.cached_set = cache_manager.list_cached_ids()?;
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
