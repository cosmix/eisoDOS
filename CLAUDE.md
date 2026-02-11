# eisodos

A Linux-native DOS game launcher for eXoDOS collections. Browse, search, and launch 7,600+ DOS games with DOSBox integration.

## Workspace

```
eisodos/
├── Cargo.toml                      # Workspace root (resolver = 2)
├── crates/
│   ├── eisodos-core/               # Library crate — all business logic
│   │   └── src/
│   │       ├── lib.rs              # Module declarations, EisodosError, re-exports
│   │       ├── catalog/            # XML parsing (quick-xml), Game struct, fuzzy index (nucleo)
│   │       ├── resolver/           # DOSBox discovery: native, flatpak, snap, macos
│   │       ├── runner/             # Game launch: copy, dosbox_conf adaptation, process spawn
│   │       ├── cache.rs            # CacheManager — list, remove, clear, sizes
│   │       └── config.rs           # EisodosConfig — TOML, XDG paths
│   └── eisodos/                    # Binary crate (CLI + TUI)
│       └── src/
│           ├── main.rs             # Clap dispatch: no subcommand → TUI
│           ├── cli/                # Subcommands: list, run, info, cache, config, scan, resolve
│           └── tui/                # Ratatui TUI: app state, input handling, rendering
└── doc/
    └── loom/knowledge/             # Architecture knowledge files
```

## Build & Test

```bash
cargo build                         # Build all crates
cargo build --release               # Release build
cargo test                          # Run all tests
cargo clippy -- -D warnings         # Lint (treat warnings as errors)
cargo fmt --check                   # Check formatting
```

Binary output: `target/release/eisodos`

## Key Patterns

- **Error handling**: eisodos-core uses `thiserror` (`EisodosError` enum), binary uses `anyhow` with `.context()`
- **Serialization**: `serde` throughout — `quick-xml` for LaunchBox XML, `toml` for config, `bincode` v2 for index cache
- **Fuzzy search**: `nucleo-matcher` for sub-millisecond matching across 7,600+ titles
- **Index caching**: bincode-serialized `GameIndex` with mtime-based invalidation
- **TUI**: `ratatui` + `crossterm` single-threaded event loop; exits TUI for game launch
- **DOSBox resolution**: Enum dispatch (DosboxX > Staging > Classic), probes native > flatpak > snap
- **XDG paths**: `directories` crate — config at `~/.config/eisodos/`, cache at `~/.cache/eisodos/`

## Conventions

- Rust 2021 edition, targets Linux, macOS, and Windows
- Modules: `snake_case` | Structs: `PascalCase` | Functions: `snake_case`
- Never `unwrap()`/`expect()` in non-test code
- String truncation: always `chars().take(n)` — never byte slicing (Unicode safety)
- Zip extraction: always `enclosed_name()` for zip slip protection
- File copy: `WalkDir::follow_links(false)` to prevent symlink attacks
- Dependencies: use `cargo add`, never hand-edit Cargo.toml
- `bincode` must be v2 (v3 is a joke crate with `compile_error!`)

## Known Issues

- `source_path` config field used inconsistently: as XML file path (parser) and as root directory (runner). Needs split into `xml_path` + `games_root`.
- Runner hardcodes `eXo/eXoDOS/!dos` instead of using `game.root_folder` from XML.
- No automated eXoDOS setup — users must manually extract metadata zips.
