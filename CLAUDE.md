# eisodos

A DOS/Windows game launcher for eXoDOS, eXoWin3x, and eXoWin9x collections. Runs on Linux, macOS, and Windows. Browse, search, and launch 7,600+ DOS games, 1,140+ Windows 3.x games, and 635+ Windows 9x games with DOSBox and 86Box integration.

## Workspace

```
eisodos/
├── Cargo.toml                      # Workspace root (resolver = 2)
├── crates/
│   ├── eisodos-core/               # Library crate — all business logic
│   │   └── src/
│   │       ├── lib.rs              # Module declarations, EisodosError, re-exports
│   │       ├── catalog/            # XML parsing (quick-xml), Game struct, fuzzy index (nucleo)
│   │       ├── resolver/           # DOSBox/86Box discovery: native, flatpak, snap, macos, windows
│   │       ├── runner/             # Game launch: copy, dosbox_conf/eighty_six_box_conf adaptation, vhd (Win9x), process spawn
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
- **DOSBox/86Box resolution**: Enum dispatch (DosboxX > Staging > Classic for DOS/Win3x; EightySixBox for Win9x), probes native > flatpak > snap (native > flatpak on macOS/Windows)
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

- Files over the Rule 17 400-line ceiling: `runner/copy.rs`, `runner/dosbox_conf.rs`, `tui/app.rs`, `tui/config_editor.rs`, `tui/settings.rs`, `resolver/mod.rs`. See `doc/loom/knowledge/concerns.md`.
- Win9x launches copy (or CoW-reflink) a shared parent VHD into a per-game child VHD on every launch — a few seconds of I/O on non-CoW filesystems. See `doc/loom/knowledge/concerns.md`.
