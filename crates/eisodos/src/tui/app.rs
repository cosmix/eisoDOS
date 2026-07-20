use anyhow::{Context, Result};
use crossterm::event::{self, Event, KeyEventKind};
use eisodos_core::catalog::{Game, GameIndex};
use eisodos_core::resolver::{
    self, resolve, resolve_for_platform, resolve_requirement, resolve_variant, ResolvedDosbox,
};
use eisodos_core::runner::dosbox_overrides;
use eisodos_core::{cache::CacheManager, runner, EisodosConfig, EisodosError, Platform};
use nucleo_matcher::{Config, Matcher};
use ratatui::prelude::*;
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Screen {
    Main,
    Settings,
    ConfigEditor,
}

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

pub(super) const SETTINGS_FIELD_COUNT: usize = 6;

pub(super) struct SettingsForm {
    pub fields: [String; SETTINGS_FIELD_COUNT],
    pub focused: usize,
    pub cursor_pos: usize,
    /// (display label, config value) for each detected DOSBox
    pub detected_dosbox: Vec<(String, String)>,
    pub dosbox_picking: bool,
    pub dosbox_pick_index: usize,
}

impl SettingsForm {
    pub fn field_label(index: usize) -> &'static str {
        match index {
            0 => "eXoDOS Source Path",
            1 => "eXoWin3x Source Path",
            2 => "eXoWin9x Source Path",
            3 => "Preferred DOSBox",
            4 => "MT-32 ROM Dir (optional)",
            5 => "DOSBox Path (optional)",
            _ => "",
        }
    }

    pub fn field_placeholder(index: usize) -> &'static str {
        match index {
            0 => {
                if cfg!(target_os = "windows") {
                    "Z:\\eXoDOS"
                } else {
                    "/path/to/eXoDOS"
                }
            }
            1 => {
                if cfg!(target_os = "windows") {
                    "Z:\\eXoWin3x"
                } else {
                    "/path/to/eXoWin3x"
                }
            }
            2 => {
                if cfg!(target_os = "windows") {
                    "Z:\\eXoWin9x"
                } else {
                    "/path/to/eXoWin9x"
                }
            }
            3 => "press Enter to select",
            4 => {
                if cfg!(target_os = "windows") {
                    "C:\\Users\\you\\mt32-roms"
                } else {
                    "/path/to/mt32/roms"
                }
            }
            5 => {
                if cfg!(target_os = "windows") {
                    "C:\\DOSBox-X\\dosbox-x.exe"
                } else {
                    "/usr/bin/dosbox-x"
                }
            }
            _ => "",
        }
    }
}

pub(super) struct ConfigEditorState {
    pub game_title: String,
    pub game_id: String,
    pub dosbox_variant: String,
    pub cached_dir: PathBuf,
    pub fields: Vec<ConfigField>,
    pub focused: usize,
    pub cursor_pos: usize,
    pub scroll_offset: usize,
    pub picker_active: bool,
    pub picker_index: usize,
    /// Number of fields visible at once; updated each render frame from the
    /// actual terminal area height so that `adjust_scroll` can enforce the
    /// downward scroll boundary without access to render geometry.
    pub max_visible: usize,
}

pub(super) struct ConfigField {
    pub section: &'static str,
    pub key: &'static str,
    pub label: &'static str,
    pub group: &'static str,
    pub value: String,
    pub base_value: String,
    pub field_type: ConfigFieldType,
}

pub(super) enum ConfigFieldType {
    Text,
    Picker(Vec<&'static str>),
}

impl ConfigEditorState {
    pub fn field_definitions() -> Vec<(
        &'static str,
        &'static str,
        &'static str,
        &'static str,
        ConfigFieldType,
    )> {
        vec![
            (
                "dosbox",
                "machine",
                "Machine Type",
                "Machine & Memory",
                ConfigFieldType::Picker(vec![
                    "hercules",
                    "cga",
                    "tandy",
                    "pcjr",
                    "ega",
                    "vgaonly",
                    "svga_s3",
                    "svga_et3000",
                    "svga_et4000",
                    "svga_paradise",
                    "vesa_nolfb",
                    "vesa_oldvbe",
                ]),
            ),
            (
                "dosbox",
                "memsize",
                "Memory (MB)",
                "Machine & Memory",
                ConfigFieldType::Text,
            ),
            (
                "cpu",
                "core",
                "CPU Core",
                "CPU",
                ConfigFieldType::Picker(vec!["auto", "dynamic", "normal", "simple", "full"]),
            ),
            (
                "cpu",
                "cputype",
                "CPU Type",
                "CPU",
                ConfigFieldType::Picker(vec![
                    "auto",
                    "386",
                    "386_slow",
                    "486_slow",
                    "pentium_slow",
                    "386_prefetch",
                ]),
            ),
            ("cpu", "cycles", "CPU Cycles", "CPU", ConfigFieldType::Text),
            (
                "render",
                "frameskip",
                "Frame Skip",
                "Display",
                ConfigFieldType::Text,
            ),
            (
                "render",
                "aspect",
                "Aspect Correction",
                "Display",
                ConfigFieldType::Picker(vec!["true", "false"]),
            ),
            (
                "render",
                "scaler",
                "Scaler",
                "Display",
                ConfigFieldType::Picker(vec![
                    "normal2x",
                    "normal3x",
                    "advmame2x",
                    "advmame3x",
                    "hq2x",
                    "hq3x",
                    "2xsai",
                    "super2xsai",
                    "supereagle",
                    "advinterp2x",
                    "advinterp3x",
                    "tv2x",
                    "tv3x",
                    "scan2x",
                    "scan3x",
                ]),
            ),
            (
                "sdl",
                "fullscreen",
                "Fullscreen",
                "Display",
                ConfigFieldType::Picker(vec!["true", "false"]),
            ),
            (
                "dos",
                "xms",
                "XMS (Extended)",
                "Memory",
                ConfigFieldType::Picker(vec!["true", "false"]),
            ),
            (
                "dos",
                "ems",
                "EMS (Expanded)",
                "Memory",
                ConfigFieldType::Picker(vec!["true", "false"]),
            ),
            (
                "dos",
                "umb",
                "UMB (Upper)",
                "Memory",
                ConfigFieldType::Picker(vec!["true", "false"]),
            ),
            (
                "sblaster",
                "sbtype",
                "Sound Blaster",
                "Sound",
                ConfigFieldType::Picker(vec![
                    "sb1", "sb2", "sbpro1", "sbpro2", "sb16", "gb", "none",
                ]),
            ),
            (
                "gus",
                "gus",
                "Gravis Ultrasound",
                "Sound",
                ConfigFieldType::Picker(vec!["true", "false"]),
            ),
        ]
    }
}

fn parse_command_line(command: &str) -> Option<(String, Vec<String>)> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut chars = command.chars().peekable();
    let mut in_single = false;
    let mut in_double = false;

    while let Some(ch) = chars.next() {
        match ch {
            '\'' if !in_double => in_single = !in_single,
            '"' if !in_single => in_double = !in_double,
            '\\' if !in_single && !in_double => {
                if let Some(next) = chars.next() {
                    current.push(next);
                } else {
                    current.push(ch);
                }
            }
            c if c.is_whitespace() && !in_single && !in_double => {
                if !current.is_empty() {
                    parts.push(std::mem::take(&mut current));
                }
            }
            c => current.push(c),
        }
    }

    if in_single || in_double {
        return None;
    }

    if !current.is_empty() {
        parts.push(current);
    }

    if parts.is_empty() {
        return None;
    }

    let program = parts.remove(0);
    Some((program, parts))
}

pub struct App {
    pub(super) index: GameIndex,
    pub(super) filtered: Vec<(usize, u32)>,
    pub(super) selected: usize,
    pub(super) search_query: String,
    pub(super) cached_set: HashSet<String>,
    pub(super) cache_sizes: HashMap<String, u64>,
    pub(super) cache_total_size: u64,
    pub(super) config: EisodosConfig,
    pub(super) dosbox: Option<ResolvedDosbox>,
    pub(super) dos_root_available: bool,
    pub(super) win3x_root_available: bool,
    pub(super) win9x_root_available: bool,
    pub(super) should_quit: bool,
    pub(super) needs_redraw: bool,
    pub(super) message: Option<String>,
    pub(super) sort_order: SortOrder,
    pub(super) show_cached_only: bool,
    pub(super) platform_filter: Option<Platform>,
    pub(super) screen: Screen,
    pub(super) settings_form: Option<SettingsForm>,
    pub(super) config_editor: Option<ConfigEditorState>,
    /// Animation phase counter, advanced on idle event-loop ticks; drives
    /// the logo sheen sweep, selection pulse and blinking search cursor.
    pub(super) anim_tick: u64,
    /// First visible row of the game list window (managed by the renderer).
    pub(super) list_offset: usize,
    pending_reload: bool,
    /// Set when a cache-size scan (Ctrl+F) has been requested but not yet
    /// run, so the "Computing…" message renders for a frame before the
    /// blocking `WalkDir` pass executes — mirrors `pending_reload`.
    pending_cache_size_load: bool,
    matcher: Matcher,
}

impl App {
    pub fn new(config: EisodosConfig) -> Result<Self> {
        let first_run = config.source_path.as_os_str().is_empty();

        let dosbox = resolve(&config);
        let (dos_root_available, win3x_root_available, win9x_root_available) =
            Self::check_games_roots(&config);
        let cache_manager = CacheManager::new(&config);
        let cached_set = cache_manager.list_cached_ids()?;

        let mut app = Self {
            index: GameIndex::build_index(Vec::new()),
            filtered: Vec::new(),
            selected: 0,
            search_query: String::new(),
            cached_set,
            cache_sizes: HashMap::new(),
            cache_total_size: 0,
            config,
            dosbox,
            dos_root_available,
            win3x_root_available,
            win9x_root_available,
            should_quit: false,
            needs_redraw: false,
            message: None,
            sort_order: SortOrder::TitleAsc,
            show_cached_only: false,
            platform_filter: None,
            screen: Screen::Main,
            settings_form: None,
            config_editor: None,
            anim_tick: 0,
            list_offset: 0,
            pending_reload: false,
            pending_cache_size_load: false,
            matcher: Matcher::new(Config::DEFAULT),
        };

        if first_run {
            app.open_settings();
        } else {
            app.reload_games()?;
        }

        Ok(app)
    }

    pub fn run<B: Backend>(&mut self, terminal: &mut Terminal<B>) -> Result<()>
    where
        <B as Backend>::Error: Send + Sync + std::error::Error + 'static,
    {
        let mut needs_render = true;

        loop {
            if self.needs_redraw {
                terminal.clear()?;
                self.needs_redraw = false;
                needs_render = true;
            }

            if needs_render {
                terminal.draw(|f| super::ui::draw(f, self))?;
                needs_render = false;
            }

            if self.pending_reload {
                self.pending_reload = false;
                if let Err(e) = self.reload_games() {
                    self.message = Some(format!("Reload failed: {e}"));
                } else if self.message.as_deref() == Some("Loading game indices\u{2026}") {
                    self.message = Some("Settings saved.".to_string());
                }
                needs_render = true;
                continue;
            }

            if self.pending_cache_size_load {
                self.pending_cache_size_load = false;
                self.load_cache_sizes();
                self.filter_games();
                if self.message.as_deref() == Some("Computing cache sizes\u{2026}") {
                    self.message = None;
                }
                needs_render = true;
                continue;
            }

            if self.should_quit {
                break;
            }

            // Wait up to ~90ms for the first event; on timeout, advance the
            // animation phase and redraw (terminal diffing keeps this cheap —
            // only the sheen band and pulse cells actually change).
            if event::poll(Duration::from_millis(90))? {
                // Drain all queued events before rendering — collapses rapid
                // key repeats (e.g. holding an arrow key) into a single frame.
                loop {
                    let ev = event::read()?;
                    match ev {
                        Event::Key(key) if key.kind == KeyEventKind::Press => {
                            needs_render = true;
                            if super::input::handle_key(self, key)? {
                                self.should_quit = true;
                                break;
                            }
                        }
                        Event::Resize(_, _) => {
                            needs_render = true;
                        }
                        _ => {}
                    }
                    // Poll with zero timeout — grab the next event only if
                    // already available, otherwise stop draining and render.
                    if !event::poll(Duration::ZERO)? {
                        break;
                    }
                }
            } else {
                self.anim_tick = self.anim_tick.wrapping_add(1);
                needs_render = true;
            }
        }
        Ok(())
    }

    pub fn select(&mut self, index: usize) {
        self.selected = if self.filtered.is_empty() {
            0
        } else {
            index.min(self.filtered.len() - 1)
        };
    }

    pub fn filter_games(&mut self) {
        self.filtered = self
            .index
            .indexed_search_with(&mut self.matcher, &self.search_query);

        if let Some(pf) = self.platform_filter {
            let games = self.index.games();
            self.filtered.retain(|(idx, _)| games[*idx].platform == pf);
        }

        if self.show_cached_only {
            let games = self.index.games();
            self.filtered
                .retain(|(idx, _)| self.cached_set.contains(&games[*idx].id));
        }

        self.apply_sort();
        self.selected = 0;
    }

    pub fn toggle_cached_filter(&mut self) {
        self.show_cached_only = !self.show_cached_only;
        if self.show_cached_only {
            // Defer the (potentially expensive) recursive cache-size walk to
            // the next frame so "Computing…" actually renders first, rather
            // than blocking the event loop with no visible feedback.
            self.pending_cache_size_load = true;
            self.message = Some("Computing cache sizes\u{2026}".to_string());
        } else {
            self.filter_games();
        }
    }

    pub fn cycle_platform_filter(&mut self) {
        self.platform_filter = match self.platform_filter {
            None => Some(Platform::Dos),
            Some(Platform::Dos) => Some(Platform::Win3x),
            Some(Platform::Win3x) => Some(Platform::Win9x),
            Some(Platform::Win9x) => None,
        };
        self.filter_games();
    }

    fn load_cache_sizes(&mut self) {
        let cache_manager = CacheManager::new(&self.config);
        match cache_manager.list_cached() {
            Ok(cached) => {
                self.cache_sizes.clear();
                self.cache_total_size = 0;
                for cg in cached {
                    self.cache_total_size += cg.size_bytes;
                    self.cache_sizes.insert(cg.game_id, cg.size_bytes);
                }
            }
            Err(_) => {
                self.cache_sizes.clear();
                self.cache_total_size = 0;
            }
        }
    }

    pub fn cycle_sort(&mut self) {
        self.sort_order = self.sort_order.next();
        self.apply_sort();
        self.selected = 0;
    }

    fn apply_sort(&mut self) {
        let games = self.index.games();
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
            .and_then(|(idx, _)| self.index.games().get(*idx))
    }

    /// True if `root` is configured and points at a directory that actually
    /// contains something (an empty/missing mount looks identical to
    /// "unconfigured" from the UI's perspective).
    fn root_has_contents(root: Option<&std::path::Path>) -> bool {
        root.map(|p| p.is_dir() && p.read_dir().ok().and_then(|mut d| d.next()).is_some())
            .unwrap_or(false)
    }

    /// Freshly checks all three collection roots. Used both at startup and
    /// whenever the underlying mounts may have changed (reload, launch)
    /// rather than trusting a possibly-stale cached flag.
    fn check_games_roots(config: &EisodosConfig) -> (bool, bool, bool) {
        (
            Self::root_has_contents(config.resolved_games_root()),
            Self::root_has_contents(config.resolved_win3x_root()),
            Self::root_has_contents(config.resolved_win9x_root()),
        )
    }

    /// Per-platform counterpart to the `games_root_available` flag this
    /// replaces — DOS/Win3x/Win9x games each depend on their own configured
    /// source root, not a single shared bool (finding 3.5).
    pub(super) fn root_available_for(&self, platform: Platform) -> bool {
        match platform {
            Platform::Dos => self.dos_root_available,
            Platform::Win3x => self.win3x_root_available,
            Platform::Win9x => self.win9x_root_available,
        }
    }

    pub fn launch_selected(&mut self) -> Result<()> {
        // Get game info first to determine platform
        let (game_platform, game_id) = match self.selected_game() {
            Some(g) => (g.platform, g.id.clone()),
            None => {
                self.message = Some("No game selected.".to_string());
                return Ok(());
            }
        };

        // Pre-check: ensure some emulator is available for this platform.
        // This provides a fast failure message before doing any expensive work.
        if resolve_for_platform(&self.config, game_platform).is_none() {
            if game_platform == Platform::Win9x {
                self.message = Some(
                    "No emulator found for Windows 9x games. \
                     Install 86Box or DOSBox-X, or set paths in config."
                        .to_string(),
                );
            } else {
                self.message = Some("No DOSBox found. Cannot launch games.".to_string());
            }
            return Ok(());
        }

        // Win9x games are best served by 86Box; if it is absent we still
        // proceed via the DOSBox fallback, but surface a themed warning.
        if game_platform == Platform::Win9x
            && resolve_variant(&self.config, resolver::DosboxVariant::EightySixBox).is_none()
        {
            self.message = Some(
                "86Box not found — running under DOSBox fallback (Win9x compatibility may vary)."
                    .to_string(),
            );
        }

        // Recheck all three roots fresh (a mount can appear/disappear between
        // frames) and refresh the cached per-platform flags the UI reads.
        let (dos_root_available, win3x_root_available, win9x_root_available) =
            Self::check_games_roots(&self.config);
        self.dos_root_available = dos_root_available;
        self.win3x_root_available = win3x_root_available;
        self.win9x_root_available = win9x_root_available;
        let root_available = match game_platform {
            Platform::Win3x => win3x_root_available,
            Platform::Win9x => win9x_root_available,
            Platform::Dos => dos_root_available,
        };

        if !root_available && !self.cached_set.contains(&game_id) {
            self.message =
                Some("Cannot launch: drive is not mounted and game is not cached.".to_string());
            return Ok(());
        }

        let is_cached = self.cached_set.contains(&game_id);

        let game = self.selected_game().unwrap();

        self.exit_tui()?;

        // Shared state for the background spinner thread.
        let progress = Arc::new(AtomicUsize::new(0));
        let total_files = Arc::new(AtomicUsize::new(0));
        let bytes_extracted = Arc::new(AtomicU64::new(0));
        let bytes_total = Arc::new(AtomicU64::new(0));
        let done = Arc::new(AtomicBool::new(false));
        let downloading = Arc::new(AtomicBool::new(!is_cached));

        let spinner_done = Arc::clone(&done);
        let spinner_progress = Arc::clone(&progress);
        let spinner_total = Arc::clone(&total_files);
        let spinner_bytes = Arc::clone(&bytes_extracted);
        let spinner_bytes_total = Arc::clone(&bytes_total);
        let spinner_downloading = Arc::clone(&downloading);
        let title_for_spinner = game.title.clone();

        let spinner_handle = std::thread::spawn(move || {
            const FRAMES: &[char] = &['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];
            const DOT_TRACK_LEN: usize = 8;
            const BAR_WIDTH: usize = 30;

            let mut tick: usize = 0;
            let mut stderr = io::stderr();
            let mut extract_start: Option<std::time::Instant> = None;

            while !spinner_done.load(Ordering::Relaxed) {
                let f = FRAMES[tick % FRAMES.len()];
                let cur = spinner_progress.load(Ordering::Relaxed);
                let tot = spinner_total.load(Ordering::Relaxed);
                let b_done = spinner_bytes.load(Ordering::Relaxed);
                let b_total = spinner_bytes_total.load(Ordering::Relaxed);
                let has_progress = tot > 0;

                if has_progress {
                    // Track when extraction started for elapsed/ETA.
                    if extract_start.is_none() {
                        extract_start = Some(std::time::Instant::now());
                    }
                    let elapsed_secs = extract_start
                        .map(|t| t.elapsed().as_secs_f64())
                        .unwrap_or(0.0);

                    // Progress bar based on bytes for accurate percentage.
                    let (pct, filled) = match b_total {
                        0 => (cur * 100 / tot, (cur * BAR_WIDTH) / tot),
                        _ => {
                            let p = (b_done * 100 / b_total) as usize;
                            let f = (b_done as usize * BAR_WIDTH) / b_total as usize;
                            (p, f.min(BAR_WIDTH))
                        }
                    };
                    let empty = BAR_WIDTH - filled;
                    let bar: String = std::iter::repeat_n('█', filled)
                        .chain(std::iter::repeat_n('░', empty))
                        .collect();

                    let elapsed_display = format_duration_secs(elapsed_secs as u64);

                    // ETA based on byte throughput.
                    let eta_display = if b_done > 0 && b_done < b_total {
                        let rate = elapsed_secs / b_done as f64;
                        let remaining = rate * (b_total - b_done) as f64;
                        format!("~{} remaining", format_duration_secs(remaining as u64))
                    } else if b_done >= b_total && b_total > 0 {
                        "done".to_string()
                    } else {
                        "calculating\u{2026}".to_string()
                    };

                    let _ = write!(
                        stderr,
                        "\r\x1b[2K\x1b[36m{}\x1b[0m  \x1b[1mDownloading\x1b[0m  \x1b[33m{}\x1b[0m  {}/{}  {}%  [{}, {}]",
                        f, bar, cur, tot, pct, elapsed_display, eta_display
                    );
                } else if spinner_downloading.load(Ordering::Relaxed) {
                    // Indeterminate phase: metadata copy before game data size is known.
                    let half = DOT_TRACK_LEN - 1;
                    let pos_in_cycle = tick % (half * 2);
                    let dot_pos = if pos_in_cycle <= half {
                        pos_in_cycle
                    } else {
                        half * 2 - pos_in_cycle
                    };
                    let mut track = vec!['·'; DOT_TRACK_LEN];
                    track[dot_pos] = '●';
                    if dot_pos + 1 < DOT_TRACK_LEN {
                        track[dot_pos + 1] = '◉';
                    }
                    let track_str: String = track.into_iter().collect();
                    let _ = write!(
                        stderr,
                        "\r\x1b[2K\x1b[36m{}\x1b[0m  \x1b[1mDownloading\x1b[0m  [{}]  {}",
                        f, track_str, title_for_spinner
                    );
                }

                let _ = stderr.flush();
                tick += 1;
                std::thread::sleep(Duration::from_millis(80));
            }
            // Final "Downloaded" line
            if spinner_downloading.load(Ordering::Relaxed) || extract_start.is_some() {
                let _ = write!(
                    stderr,
                    "\r\x1b[2K\x1b[32m\x1b[1m\u{2714}\x1b[0m  Downloaded: {}\n",
                    title_for_spinner
                );
                let _ = stderr.flush();
            }
        });

        let cb_progress = Arc::clone(&progress);
        let cb_total = Arc::clone(&total_files);
        let cb_bytes = Arc::clone(&bytes_extracted);
        let cb_bytes_total = Arc::clone(&bytes_total);
        let cb_downloading = Arc::clone(&downloading);
        let progress_cb = move |current: usize, total: usize, b_done: u64, b_total: u64| {
            cb_downloading.store(false, Ordering::Relaxed);
            cb_total.store(total, Ordering::Relaxed);
            cb_progress.store(current, Ordering::Relaxed);
            cb_bytes.store(b_done, Ordering::Relaxed);
            cb_bytes_total.store(b_total, Ordering::Relaxed);
        };
        let prepare_result = runner::prepare_game(game, &self.config, Some(&progress_cb));

        // Stop the spinner thread and clear the line.
        done.store(true, Ordering::Relaxed);
        let _ = spinner_handle.join();
        eprint!("\r\x1b[2K");

        match prepare_result {
            Ok(prepared) => {
                // Resolve the specific emulator for the requirement detected during preparation.
                let dosbox = match resolve_requirement(&self.config, prepared.emulator_requirement)
                {
                    Some(db) => db,
                    None => {
                        eprintln!("No {} installation found", prepared.emulator_requirement);
                        self.message = Some(format!(
                            "No {} found. Cannot launch game.",
                            prepared.emulator_requirement
                        ));
                        let _ = crossterm::terminal::disable_raw_mode();
                        println!("\nPress Enter to return to the launcher...");
                        let _ = io::stdin().read_line(&mut String::new());
                        self.enter_tui()?;
                        self.needs_redraw = true;
                        self.refresh_cache_status()?;
                        return Ok(());
                    }
                };

                println!("Launching: {}", game.title);
                match runner::launch_game(&prepared, &dosbox) {
                    Ok(status) => {
                        if status.success() {
                            println!("Game exited successfully.");
                        } else {
                            eprintln!(
                                "Game exited with status: {}",
                                status
                                    .code()
                                    .map_or("unknown".to_string(), |c| c.to_string())
                            );
                        }
                    }
                    Err(e) => {
                        eprintln!("Error launching game: {}", e);
                        self.message = Some(format!("Launch error: {}", e));
                    }
                }
            }
            Err(e) => {
                eprintln!("Error preparing game: {}", e);
                self.message = Some(format!("Launch error: {}", e));
            }
        }

        // Re-ensure cooked mode after DOSBox exits — on Windows, DOSBox may
        // have modified the console mode, leaving stdin in a broken state.
        let _ = crossterm::terminal::disable_raw_mode();

        println!("\nPress Enter to return to the launcher...");
        let _ = io::stdin().read_line(&mut String::new());

        self.enter_tui()?;
        self.needs_redraw = true;
        self.refresh_cache_status()?;
        Ok(())
    }

    pub fn delete_cached(&mut self) -> Result<()> {
        let (game_id, game_title) = match self.selected_game() {
            Some(g) => (g.id.clone(), g.title.clone()),
            None => {
                self.message = Some("No game selected.".to_string());
                return Ok(());
            }
        };

        if !self.cached_set.contains(&game_id) {
            self.message = Some(format!("{} is not cached.", game_title));
            return Ok(());
        }

        let cache_manager = CacheManager::new(&self.config);
        match cache_manager.remove(&game_id) {
            Ok(true) => {
                self.message = Some(format!("Deleted cache for: {}", game_title));
                // Update the in-memory cache state directly instead of
                // re-walking the whole cache dir (refresh_cache_status /
                // load_cache_sizes) — we already know exactly which entry
                // just disappeared, so there's nothing left to discover.
                self.cached_set.remove(&game_id);
                if let Some(removed_size) = self.cache_sizes.remove(&game_id) {
                    self.cache_total_size = self.cache_total_size.saturating_sub(removed_size);
                }
                if self.show_cached_only {
                    self.filter_games();
                }
            }
            Ok(false) => {
                self.message = Some(format!("{} is not cached.", game_title));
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
        if self.show_cached_only {
            self.load_cache_sizes();
            self.filter_games();
        }
        Ok(())
    }

    pub fn open_settings(&mut self) {
        let mut detected: Vec<(String, String)> =
            vec![("Auto-detect (recommended)".to_string(), String::new())];
        detected.extend(resolver::resolve_all(&self.config).iter().map(|db| {
            let label = format!("{} ({})", db.variant, db.source);
            let value = match db.variant {
                resolver::DosboxVariant::DosboxX => "dosbox-x".to_string(),
                resolver::DosboxVariant::Staging => "dosbox-staging".to_string(),
                resolver::DosboxVariant::Classic => "dosbox".to_string(),
                resolver::DosboxVariant::EightySixBox => "86box".to_string(),
            };
            (label, value)
        }));

        let fields = [
            self.config.source_path.display().to_string(),
            self.config
                .win3x_source_path
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
            self.config
                .win9x_source_path
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
            self.config.preferred_dosbox.clone().unwrap_or_default(),
            self.config
                .mt32_rom_dir
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
            self.config
                .dosbox_path
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
        ];

        let cursor_pos = fields[0].chars().count();

        self.settings_form = Some(SettingsForm {
            fields,
            focused: 0,
            cursor_pos,
            detected_dosbox: detected,
            dosbox_picking: false,
            dosbox_pick_index: 0,
        });
        self.screen = Screen::Settings;
    }

    pub fn close_settings(&mut self) {
        self.settings_form = None;
        self.screen = Screen::Main;
        self.needs_redraw = true;
    }

    pub fn save_settings(&mut self) -> Result<()> {
        let form = match &self.settings_form {
            Some(f) => f,
            None => return Ok(()),
        };

        if form.fields[0].trim().is_empty() {
            self.message = Some("Source path cannot be empty.".to_string());
            return Ok(());
        }

        let new_source = PathBuf::from(form.fields[0].trim());
        let source_changed = self.config.source_path != new_source;

        let win3x_changed = {
            let old = self
                .config
                .win3x_source_path
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_default();
            let new_val = form.fields[1].trim().to_string();
            old != new_val
        };

        let win9x_changed = {
            let old = self
                .config
                .win9x_source_path
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_default();
            let new_val = form.fields[2].trim().to_string();
            old != new_val
        };

        self.config.source_path = new_source;
        self.config.win3x_source_path = if form.fields[1].trim().is_empty() {
            None
        } else {
            Some(PathBuf::from(form.fields[1].trim()))
        };
        self.config.win9x_source_path = if form.fields[2].trim().is_empty() {
            None
        } else {
            Some(PathBuf::from(form.fields[2].trim()))
        };
        self.config.preferred_dosbox = if form.fields[3].trim().is_empty() {
            None
        } else {
            Some(form.fields[3].trim().to_string())
        };
        self.config.mt32_rom_dir = if form.fields[4].trim().is_empty() {
            None
        } else {
            Some(PathBuf::from(form.fields[4].trim()))
        };
        self.config.dosbox_path = if form.fields[5].trim().is_empty() {
            None
        } else {
            Some(PathBuf::from(form.fields[5].trim()))
        };

        self.config.save().context("Failed to save config")?;

        let needs_reload =
            source_changed || win3x_changed || win9x_changed || self.index.games().is_empty();

        if needs_reload {
            // Source directories changed — invalidate the cached index so it
            // is rebuilt from the new XML sources rather than serving stale data
            // (e.g. a DOS-only cache when Win3x was just added).
            if source_changed || win3x_changed || win9x_changed {
                let _ = std::fs::remove_file(&self.config.index_path);
            }
            // Defer the reload so one render frame shows the loading message
            // before the blocking XML parse begins.
            self.pending_reload = true;
            self.message = Some("Loading game indices\u{2026}".to_string());
        } else {
            self.message = Some("Settings saved.".to_string());
        }

        self.dosbox = resolve(&self.config);
        self.close_settings();
        Ok(())
    }

    pub fn reload_games(&mut self) -> Result<()> {
        let (index, message) = if self.config.source_path.as_os_str().is_empty() {
            (
                GameIndex::build_index(Vec::new()),
                Some("source_path not configured.".to_string()),
            )
        } else {
            match self.config.load_index() {
                Ok(index) => {
                    let msg = if index.games().is_empty() {
                        Some("No games found. Check your source path configuration.".to_string())
                    } else {
                        None
                    };
                    (index, msg)
                }
                Err(e) => Self::fallback_to_cache(&self.config.index_path, e),
            }
        };

        self.index = index;
        if let Some(msg) = message {
            self.message = Some(msg);
        }
        self.dosbox = resolve(&self.config);
        let (dos_root_available, win3x_root_available, win9x_root_available) =
            Self::check_games_roots(&self.config);
        self.dos_root_available = dos_root_available;
        self.win3x_root_available = win3x_root_available;
        self.win9x_root_available = win9x_root_available;
        self.refresh_cache_status()?;
        self.filter_games();
        Ok(())
    }

    fn fallback_to_cache(
        index_path: &std::path::Path,
        original_error: impl std::fmt::Display,
    ) -> (GameIndex, Option<String>) {
        match GameIndex::load_from_cache(index_path) {
            Some(index) => {
                let count = index.games().len();
                if count == 0 {
                    (
                        GameIndex::build_index(Vec::new()),
                        Some(format!("{}", original_error)),
                    )
                } else {
                    (
                        index,
                        Some(format!(
                            "Source unavailable (using {} cached games). {}",
                            count, original_error
                        )),
                    )
                }
            }
            None => (
                GameIndex::build_index(Vec::new()),
                Some(format!("{}", original_error)),
            ),
        }
    }

    fn exit_tui(&self) -> Result<()> {
        crossterm::terminal::disable_raw_mode()?;
        crossterm::execute!(io::stdout(), crossterm::terminal::LeaveAlternateScreen)?;
        Ok(())
    }

    fn enter_tui(&self) -> Result<()> {
        crossterm::terminal::enable_raw_mode()?;
        crossterm::execute!(io::stdout(), crossterm::terminal::EnterAlternateScreen)?;
        Ok(())
    }

    pub fn open_config_editor(&mut self) -> Result<()> {
        let game = match self.selected_game() {
            Some(g) => g,
            None => {
                self.message = Some("No game selected.".to_string());
                return Ok(());
            }
        };

        if !self.cached_set.contains(&game.id) {
            self.message = Some(format!(
                "{} is not cached. Cache the game first before editing its config.",
                game.title
            ));
            return Ok(());
        }

        let cache_manager = CacheManager::new(&self.config);
        let cached_dir = cache_manager.cache_path(game);

        let dosbox_variant = match &self.dosbox {
            Some(db) => format!("{}", db.variant),
            None => "Unknown".to_string(),
        };

        let base_ini = match runner::dosbox_conf::find_conf_file(&cached_dir) {
            Ok(conf_path) => {
                let content = std::fs::read_to_string(&conf_path)
                    .context("Failed to read base DOSBox config")?;
                dosbox_overrides::DosboxIni::parse(&content)
            }
            // Runner("No .conf file found") is expected (e.g. 86Box-only Win9x
            // games); anything else is a real I/O failure and must surface.
            Err(EisodosError::Runner(_)) => dosbox_overrides::DosboxIni::default(),
            Err(e) => return Err(e).context("Failed to locate base DOSBox config"),
        };
        let overrides = dosbox_overrides::read_overrides(&cached_dir)
            .context("Failed to read overrides")?
            .unwrap_or_default();

        let field_defs = ConfigEditorState::field_definitions();
        let fields: Vec<ConfigField> = field_defs
            .into_iter()
            .map(|(section, key, label, group, field_type)| {
                let base_value = base_ini.get(section, key).unwrap_or_default().to_string();
                let value = overrides.get(section, key).unwrap_or_default().to_string();

                ConfigField {
                    section,
                    key,
                    label,
                    group,
                    value,
                    base_value,
                    field_type,
                }
            })
            .collect();

        self.config_editor = Some(ConfigEditorState {
            game_title: game.title.clone(),
            game_id: game.id.clone(),
            dosbox_variant,
            cached_dir,
            fields,
            focused: 0,
            cursor_pos: 0,
            scroll_offset: 0,
            picker_active: false,
            picker_index: 0,
            max_visible: 5,
        });
        self.screen = Screen::ConfigEditor;
        Ok(())
    }

    pub fn close_config_editor(&mut self) {
        self.config_editor = None;
        self.screen = Screen::Main;
        self.needs_redraw = true;
    }

    pub fn save_config_editor(&mut self) -> Result<()> {
        let editor = match &self.config_editor {
            Some(e) => e,
            None => return Ok(()),
        };

        let mut overrides = dosbox_overrides::DosboxIni::default();

        for field in &editor.fields {
            let trimmed = field.value.trim();
            if !trimmed.is_empty() {
                overrides.set(field.section, field.key, trimmed.to_string());
            }
        }

        dosbox_overrides::write_overrides(&editor.cached_dir, &overrides)
            .context("Failed to write overrides")?;

        let game = self
            .index
            .games()
            .iter()
            .find(|g| g.id == editor.game_id)
            .ok_or_else(|| anyhow::anyhow!("Game not found in catalog"))?;

        let games_root = match game.platform {
            Platform::Win3x => self.config.resolved_win3x_root(),
            Platform::Win9x => self.config.resolved_win9x_root(),
            _ => self.config.resolved_games_root(),
        }
        .ok_or_else(|| anyhow::anyhow!("source_path not configured"))?;

        let root_folder = game.root_folder.as_deref().unwrap_or(&game.id);
        let root_folder_normalized = root_folder.replace('\\', "/");
        let game_source_dir = games_root.join(&root_folder_normalized);

        runner::adapt_conf(
            &game_source_dir,
            &editor.cached_dir,
            self.config.mt32_rom_dir.as_deref(),
        )
        .context("Failed to re-adapt DOSBox configuration")?;

        self.message = Some("Config overrides saved.".to_string());
        self.close_config_editor();
        Ok(())
    }

    pub fn edit_config_external(&mut self) -> Result<()> {
        let editor_state = match &self.config_editor {
            Some(e) => e,
            None => return Ok(()),
        };

        let overrides_path = dosbox_overrides::overrides_path(&editor_state.cached_dir);

        if !overrides_path.exists() {
            let template = "# User overrides\n\n[dosbox]\n\n[cpu]\n\n[render]\n\n[sdl]\n\n[dos]\n\n[sblaster]\n\n[gus]\n\n";
            std::fs::write(&overrides_path, template)
                .context("Failed to create overrides template")?;
        }

        let editor_cmd = std::env::var("VISUAL")
            .or_else(|_| std::env::var("EDITOR"))
            .unwrap_or_else(|_| {
                if cfg!(target_os = "windows") {
                    "notepad".to_string()
                } else {
                    "vi".to_string()
                }
            });
        let (editor_program, editor_args) = parse_command_line(&editor_cmd)
            .ok_or_else(|| anyhow::anyhow!("Invalid external editor command: {}", editor_cmd))?;

        self.exit_tui()?;

        let status = std::process::Command::new(&editor_program)
            .args(&editor_args)
            .arg(&overrides_path)
            .status()
            .context("Failed to launch external editor")?;

        self.enter_tui()?;
        self.needs_redraw = true;

        if status.success() {
            let game_id = editor_state.game_id.clone();
            let cached_dir = editor_state.cached_dir.clone();

            let game = self
                .index
                .games()
                .iter()
                .find(|g| g.id == game_id)
                .ok_or_else(|| anyhow::anyhow!("Game not found in catalog"))?;

            let games_root = match game.platform {
                Platform::Win3x => self.config.resolved_win3x_root(),
                Platform::Win9x => self.config.resolved_win9x_root(),
                _ => self.config.resolved_games_root(),
            }
            .ok_or_else(|| anyhow::anyhow!("source_path not configured"))?;

            let root_folder = game.root_folder.as_deref().unwrap_or(&game.id);
            let root_folder_normalized = root_folder.replace('\\', "/");
            let game_source_dir = games_root.join(&root_folder_normalized);

            runner::adapt_conf(
                &game_source_dir,
                &cached_dir,
                self.config.mt32_rom_dir.as_deref(),
            )
            .context("Failed to re-adapt DOSBox configuration")?;

            self.close_config_editor();
            self.open_config_editor()?;
        } else {
            self.message = Some("External editor exited with error.".to_string());
        }

        Ok(())
    }
}

/// Convert a number of seconds into a short human-readable string, e.g. "1m 23s".
fn format_duration_secs(secs: u64) -> String {
    if secs >= 3600 {
        let h = secs / 3600;
        let m = (secs % 3600) / 60;
        let s = secs % 60;
        format!("{}h {:02}m {:02}s", h, m, s)
    } else if secs >= 60 {
        let m = secs / 60;
        let s = secs % 60;
        format!("{}m {:02}s", m, s)
    } else {
        format!("{}s", secs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eisodos_core::catalog::Game;
    use eisodos_core::Platform;
    use nucleo_matcher::{Config, Matcher};
    use std::collections::{HashMap, HashSet};

    fn make_game(id: &str, title: &str) -> Game {
        Game {
            id: id.to_string(),
            title: title.to_string(),
            platform: Platform::Dos,
            completed: false,
            release_date: None,
            developer: None,
            publisher: None,
            genre: None,
            root_folder: None,
            application_path: None,
            notes: None,
            sort_title: None,
            max_players: None,
            rating: None,
        }
    }

    fn make_app(games: Vec<Game>, cached_ids: HashSet<String>, show_cached_only: bool) -> App {
        App {
            index: GameIndex::build_index(games),
            filtered: Vec::new(),
            selected: 0,
            search_query: String::new(),
            cached_set: cached_ids,
            cache_sizes: HashMap::new(),
            cache_total_size: 0,
            config: EisodosConfig::default(),
            dosbox: None,
            dos_root_available: false,
            win3x_root_available: false,
            win9x_root_available: false,
            should_quit: false,
            needs_redraw: false,
            message: None,
            sort_order: SortOrder::TitleAsc,
            show_cached_only,
            platform_filter: None,
            screen: Screen::Main,
            settings_form: None,
            config_editor: None,
            anim_tick: 0,
            list_offset: 0,
            pending_reload: false,
            pending_cache_size_load: false,
            matcher: Matcher::new(Config::DEFAULT),
        }
    }

    #[test]
    fn test_cached_only_filter_reflects_cache_mutations() {
        let game_a = make_game("id-alpha", "Alpha Game");
        let game_b = make_game("id-beta", "Beta Game");
        let game_c = make_game("id-gamma", "Gamma Game");

        // Only alpha and gamma are cached initially.
        let mut cached: HashSet<String> = ["id-alpha", "id-gamma"]
            .iter()
            .map(|s| s.to_string())
            .collect();

        let mut app = make_app(
            vec![game_a.clone(), game_b.clone(), game_c.clone()],
            cached.clone(),
            true,
        );

        // Initial filter: only cached games should appear.
        app.filter_games();

        let filtered_ids: Vec<&str> = app
            .filtered
            .iter()
            .map(|(idx, _)| app.index.games()[*idx].id.as_str())
            .collect();

        assert!(
            filtered_ids.contains(&"id-alpha"),
            "alpha should be in filtered (it is cached)"
        );
        assert!(
            filtered_ids.contains(&"id-gamma"),
            "gamma should be in filtered (it is cached)"
        );
        assert!(
            !filtered_ids.contains(&"id-beta"),
            "beta must not appear (not cached)"
        );
        assert_eq!(app.filtered.len(), 2, "exactly 2 cached games expected");

        // Simulate cache deletion: remove alpha from the cache set.
        cached.remove("id-alpha");
        app.cached_set = cached.clone();
        app.filter_games();

        let filtered_ids: Vec<&str> = app
            .filtered
            .iter()
            .map(|(idx, _)| app.index.games()[*idx].id.as_str())
            .collect();

        assert!(
            !filtered_ids.contains(&"id-alpha"),
            "alpha must no longer appear after cache deletion"
        );
        assert!(
            filtered_ids.contains(&"id-gamma"),
            "gamma should still appear (still cached)"
        );
        assert_eq!(
            app.filtered.len(),
            1,
            "only 1 game should remain after deletion"
        );

        // Simulate cache addition: beta is now cached.
        cached.insert("id-beta".to_string());
        app.cached_set = cached.clone();
        app.filter_games();

        let filtered_ids: Vec<&str> = app
            .filtered
            .iter()
            .map(|(idx, _)| app.index.games()[*idx].id.as_str())
            .collect();

        assert!(
            filtered_ids.contains(&"id-beta"),
            "beta should now appear after being added to the cache"
        );
        assert!(
            filtered_ids.contains(&"id-gamma"),
            "gamma should still appear"
        );
        assert!(
            !filtered_ids.contains(&"id-alpha"),
            "alpha should still be absent"
        );
        assert_eq!(app.filtered.len(), 2, "two games cached after addition");
    }

    #[test]
    fn test_parse_command_line_with_args() {
        let (program, args) = parse_command_line("code --wait").unwrap();
        assert_eq!(program, "code");
        assert_eq!(args, vec!["--wait".to_string()]);
    }

    #[test]
    fn test_parse_command_line_with_quoted_program_and_args() {
        let (program, args) =
            parse_command_line("\"/opt/My Editor/bin/editor\" --flag 'two words'").unwrap();
        assert_eq!(program, "/opt/My Editor/bin/editor");
        assert_eq!(args, vec!["--flag".to_string(), "two words".to_string()]);
    }

    #[test]
    fn test_parse_command_line_with_windows_quoted_program() {
        let (program, args) =
            parse_command_line("\"C:\\Program Files\\Editor\\editor.exe\" --wait").unwrap();
        assert_eq!(program, "C:\\Program Files\\Editor\\editor.exe");
        assert_eq!(args, vec!["--wait".to_string()]);
    }

    #[test]
    fn test_parse_command_line_rejects_unterminated_quote() {
        assert!(parse_command_line("code \"--wait").is_none());
    }

    #[test]
    fn test_root_available_for_maps_each_platform_to_its_own_flag() {
        let mut app = make_app(Vec::new(), HashSet::new(), false);
        app.dos_root_available = true;
        app.win3x_root_available = false;
        app.win9x_root_available = true;

        assert!(app.root_available_for(Platform::Dos));
        assert!(!app.root_available_for(Platform::Win3x));
        assert!(app.root_available_for(Platform::Win9x));
    }

    #[test]
    fn test_select_clamps_to_last_index_when_out_of_range() {
        let games = vec![
            make_game("id-a", "A"),
            make_game("id-b", "B"),
            make_game("id-c", "C"),
        ];
        let mut app = make_app(games, HashSet::new(), false);
        app.filter_games();
        assert_eq!(app.filtered.len(), 3);

        app.select(100);
        assert_eq!(app.selected, 2, "should clamp to the last valid index");
    }

    #[test]
    fn test_select_clamps_to_zero_when_filtered_is_empty() {
        let mut app = make_app(Vec::new(), HashSet::new(), false);
        app.filter_games();
        assert!(app.filtered.is_empty());

        app.select(5);
        assert_eq!(app.selected, 0, "should not panic or go out of bounds");
    }
}
