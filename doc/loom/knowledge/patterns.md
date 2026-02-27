# Architectural Patterns

> Discovered patterns in the codebase that help agents understand how things work.
> This file is append-only - agents add discoveries, never delete.

(Add patterns as you discover them)

## DOSBox Resolution — Enum Dispatch

DosboxVariant enum (DosboxX, Staging, Classic) with Display impl.
Each resolver module (native, flatpak, snap, macos) returns Vec<ResolvedDosbox>.
Orchestrator collects all, applies priority: dosbox-x > dosbox-staging > dosbox, native > flatpak > snap.
Config override via preferred_dosbox field.

## Fuzzy Search — nucleo-matcher

nucleo-matcher (powers helix editor) for sub-millisecond fuzzy matching across 7,600+ game titles.
GameIndex holds Vec<Game>, search() returns ranked results with match scores.

## Index Caching — bincode v2

GameIndex serialized with bincode for instant startup (<100ms for 7,600+ games).
Cache invalidation: mtime comparison between XML source and cached index.bin.
load_or_build() pattern: check cache freshness, rebuild if stale.

## Configuration — Builder/Default Pattern

EisodosConfig with Default impl providing XDG paths.
load() reads TOML or creates default. save() writes back.
First-run: creates config with empty source_path, user must configure.

## TUI Architecture — ratatui Event Loop

Single-threaded event loop: poll crossterm events → handle input → draw frame.
App struct holds all state. Type-to-filter: immediate nucleo search on every keypress.
Temporarily exit TUI for game launch, re-enter on return.

## Workspace Structure

Two-crate workspace: eisodos-core (library with thiserror errors) and eisodos (binary with anyhow). Clean separation: core has no UI dependencies, binary imports core.

## Error Handling Pattern

- eisodos-core: Custom EisodosError enum with thiserror, #[from] for io::Error and quick_xml::DeError
- eisodos binary: Uses anyhow::Result for CLI error presentation with .context() for wrapping

## DOSBox Resolution Priority

DosboxX > Staging > Classic, and within each: native > flatpak > snap. Configurable via preferred_dosbox in config.

## Security Patterns

- Zip extraction: Use enclosed_name() for zip slip protection (skip entries returning None)
- Copy operations: Use WalkDir::follow_links(false) to prevent symlink attacks
- Cache operations: Validate game_id has no path separators before constructing paths
- Unix permissions from archives: Mask to 0o0755 to strip setuid/setgid bits

## DOSBox Configuration Adaptation

### Windows to Linux Path Conversion
- dosbox.conf files use Windows-style relative paths: `.\eXoDOS\kyra1`
- Mount commands can be QUOTED or UNQUOTED:
  - `mount c .\eXoDOS\kyra1` (unquoted)
  - `imgmount d ".\path\file.cue"` (quoted)
- Both forms must be rewritten for Linux compatibility
- DOSBox working directory must be the cached game root so relative paths resolve

### Path Rewriting Rules
- Convert Windows backslashes to forward slashes
- Preserve quoting: `".\path"` → `"./path"`, unquoted `.\path` → `./path`
- Handle `[midi]` section paths: `.\mt32\` → `./mt32/`

## Game Copy Pipeline

### Two-Stage Extraction
Metadata and game data extraction are INDEPENDENT operations:
1. **Metadata extraction**: From `!DOSmetadata.zip` → `{cache_dir}/games/{game_id}/` (dosbox.conf, .bat)
2. **Game data extraction**: From `eXo/eXoDOS/{bat_stem}.zip` → `{cache_dir}/games/{game_id}/eXoDOS/`

### Critical Invariants
- Cache-hit check must NOT prevent game data extraction
- Metadata cached ≠ game data cached
- Game data goes to `{cached_dir}/eXoDOS/` subdirectory (not root) for path compatibility
- `extract_game_data_zip()` must be idempotent (check before extracting)

### Bat Stem Matching
- Game data zip names match the bat filename from `<ApplicationPath>`, not `<Title>`
- Extract bat_stem: `eXo\eXoDOS\!dos\Legend of Kyrandia Book 1 (1992)\Legend of Kyrandia Book 1 (1992).bat`
  → bat_stem = "Legend of Kyrandia Book 1 (1992)"
- Look for zip at `{games_root}/eXo/eXoDOS/{bat_stem}.zip`

## TUI Logging Isolation

### Problem: Tracing Corrupts Rendering
- Default tracing output goes to stderr
- stderr output bleeds through ratatui's terminal UI
- Log messages corrupt the visual layout

### Solution: File-Based Logging
- When in TUI mode, redirect tracing to log file: `~/.cache/eisodos/eisodos.log`
- CLI mode can still use stderr for immediate feedback
- Use `tracing_subscriber::fmt().with_writer()` to redirect output

### Terminal State Management
- After launching a game, terminal state may be corrupted
- When re-entering TUI, set `needs_redraw = true` to force `terminal.clear()`
- Ensures clean rendering after external process returns

## TUI Input Handling

### Type-to-Search Pattern
- All typing goes directly to search query
- No special "search mode" needed
- Use modifier keys for actions:
  - `Ctrl+D` for details
  - `Ctrl+Q` or `Esc` to quit
- Backspace to clear search
- Arrow keys for navigation

## TUI List Scrolling with ListState

### Problem: Selection Without Viewport Scrolling
- Initial implementation tracked selected index but didn't update viewport
- Selected item could move offscreen, invisible to user

### Solution: ratatui ListState
- Use `ratatui::widgets::ListState` to manage both selection and viewport
- Call `list_state.select(Some(index))` to update selection
- ratatui automatically scrolls viewport to keep selection visible
- `StatefulWidget::render()` updates scroll position based on ListState

### Implementation Pattern
```rust
let mut list_state = ListState::default();
list_state.select(Some(selected_index));
frame.render_stateful_widget(list_widget, area, &mut list_state);
```

## TUI Visual Enhancements

### ASCII Logo Header
- Displays "eisodos" ASCII art logo at top of TUI
- Uses ratatui Paragraph widget for multiline text
- Improves visual identity and polish

### DOSBox Status Display
- Shows DOSBox installation details in status bar:
  - Variant (dosbox-x, dosbox-staging, dosbox)
  - Installation kind (native, flatpak, snap)
  - Full path to executable
- Format: `DOSBox: {variant} ({kind}) at {path}`
- Helps users verify correct DOSBox installation detected

## CollectionSource Pattern

### Overview
All collection-specific paths (XML filenames, zip names, data prefixes) are centralized in
`CollectionSource` factory methods (`exodos()` and `win3x()`). The `Platform` enum dispatches
to the correct source via `platform.collection_source()`.

### Key Rule
NEVER hardcode eXoDOS/eXoWin3x paths outside `CollectionSource`. All code must go through:
- `game.platform.collection_source()` for per-game context
- `CollectionSource::win3x()` or `CollectionSource::exodos()` for platform-level context

### Multi-Source Index Loading
Use `config.load_index()` (not `resolve_xml_path` + `load_or_build`) to get a merged index
containing both DOS and Win3x games. All UI entry points (TUI, CLI) must use this method.

### Platform-Aware Root Resolution
Use `runner::resolved_root_for_platform()` or match on `game.platform` to get the correct
games root (`resolved_games_root()` for DOS, `resolved_win3x_root()` for Win3x).

## Nested Zip Extraction Pattern (Win9x)

Win9x parent VHDs use a nested-zip pattern (utilWin9x.zip -> EXTWin9x.zip -> parent/*.vhd).
`extract_inner_zip()` reads inner zip to memory, writes to tempdir, then extracts via `extract_vhd_parents_from_zip()`.
Tempdir is RAII-cleaned on failure. All extractions use `enclosed_name()` for zip-slip protection.

## Year-Based Game Data Resolution

`resolve_zip_path()` implements a two-phase search:
1. Check top-level: `{data_dir}/{stem}.zip` (fast path for DOS/Win3x)
2. Fallback: search one level of subdirectories (year dirs like `1998/` for Win9x)
Backwards-compatible - existing DOS/Win3x zips always hit the fast path.
