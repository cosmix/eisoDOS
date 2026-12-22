# Coding Conventions

> Discovered coding conventions in the codebase.
> Keep this file current: describe the convention as it exists today. Update an entry in place
> when the convention changes; do not append dated "correction" notes. Historical lessons belong
> in mistakes.md.

## Language & Edition

- Rust 2021 edition
- Target platforms: Linux, macOS, and Windows

## Error Handling

- Library crate (`eisodos-core`): `thiserror` for typed errors (`EisodosError` enum)
- Binary crate (`eisodos`): `anyhow` for ergonomic error propagation
- Pattern: library returns `Result<T, EisodosError>`, binary wraps with `anyhow::Result`

## Serialization

- `serde` with derive for all data types (Game, EisodosConfig)
- XML: `quick-xml` with serde feature for LaunchBox XML
- Config: `toml` for config files
- Index cache: `bincode-next` with the bincode 2 wire format

## Path Conventions

- XDG paths via `directories` crate (ProjectDirs for "eisodos")
- Config: `~/.config/eisodos/config.toml`
- Cache: `~/.cache/eisodos/` (games at `games/<game_id>/`)
- Index: `~/.cache/eisodos/index.bin`

## Platform Conditionals

- `#[cfg(target_os = "linux")]` — native/flatpak/snap resolver probes
- `#[cfg(target_os = "macos")]` — `.app` bundle / Homebrew resolver probes
- `#[cfg(target_os = "windows")]` — Program Files / PATH resolver probes
- eisodos targets Linux, macOS, and Windows (see README.md)

## Naming

- Modules: snake_case (dosbox_conf, not dosboxConf)
- Structs: PascalCase (CacheManager, GameIndex)
- Functions: snake_case (resolve_all, run_game)

## Rust Workspace Layout

- Root Cargo.toml: workspace members only, resolver = 2
- crates/eisodos-core: Library crate with thiserror errors, no UI deps
- crates/eisodos: Binary crate with clap CLI + ratatui TUI, uses anyhow

## Error Handling Convention

- Library (eisodos-core): Custom EisodosError with thiserror, #[from] for standard errors
- Binary (eisodos): anyhow::Result with .context() for error wrapping
- Never unwrap/expect in non-test code

## Dependency Management

- Use `cargo add` for deps, never hand-edit Cargo.toml manifests
- `bincode-next` is imported as `bincode` in `eisodos-core`
- quick-xml with "serialize" feature for serde support

## String Safety

- Never use byte slicing (&s[..n]) on user-facing strings
- Always use chars().take(n) for character-aware truncation
- Game titles contain Unicode (accented chars, special characters)

## Security Conventions

- Zip extraction: Always use enclosed_name() for zip slip protection
- File copy: Use WalkDir::follow_links(false)
- Path construction: Validate inputs contain no path separators or ".."
- Unix permissions from archives: Mask to 0o0755

## Logging & Tracing

- Use `tracing` crate for structured logging
- TUI mode: redirect output to file (`~/.cache/eisodos/eisodos.log`)
- CLI mode: output to stderr for immediate feedback
- Never log to stdout/stderr when TUI is active (corrupts rendering)

## Path Handling for eXoDOS

- Game data zips named by bat stem from `<ApplicationPath>`, not `<Title>`
- Extract bat filename: split on backslashes, take last component, remove .bat extension
- Game data always extracted to `{cache_dir}/games/{game_id}/eXoDOS/` subdirectory
- Metadata (conf, bat) goes to `{cache_dir}/games/{game_id}/` root
- This structure ensures dosbox.conf relative paths resolve correctly

## DOSBox Configuration

- Always rewrite Windows paths (`.\eXoDOS\game`) to Linux paths (`./eXoDOS/game`)
- Handle both quoted and unquoted mount commands
- Set DOSBox working directory to cached game root before launch
- Preserve path structure from original conf files

## TUI Keybindings

### Navigation
- Arrow Up/Down: Move selection
- PageUp/PageDown: Jump 10 items
- Home/End: Jump to first/last item

### Actions
- Enter: Launch selected game
- Delete or Ctrl+D: Delete game from cache
- Ctrl+Q or Esc: Quit application

### Search
- Type any character: Add to search query (always active, no special mode)
- Backspace: Remove character from search query
- Search filters game list in real-time using fuzzy matching
