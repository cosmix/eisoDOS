# Entry Points

> Key files agents should read first to understand the codebase.
> Keep this file current: update an entry in place when it changes; do not append historical
> narratives. Historical lessons belong in mistakes.md.

## Binary Entry Point

- `crates/eisodos/src/main.rs` — Clap-based dispatch
  - No subcommand → `tui::run_tui(config)`
  - Subcommands: list, run, info, cache, config, scan, resolve

## Library Public API

- `crates/eisodos-core/src/lib.rs` — Module declarations and re-exports
  - `pub use config::EisodosConfig` — Configuration type
  - `pub use catalog::Game` — Core game type
  - `EisodosError` — Unified error enum (thiserror)

## Key Module Entry Points

- `catalog/mod.rs` — Re-exports `Game`, `Platform`, `CollectionSource`, `GameIndex`,
  `SearchResult`, `parse_launchbox_xml`; also `resolve_xml_path`/`resolve_xml_path_for`
- `resolver/mod.rs` — `resolve()`/`resolve_all()` (DOSBox discovery), `resolve_for_platform()`
  and `resolve_variant()` (platform/variant-aware resolution, including 86Box)
- `runner/mod.rs` — `prepare_game()` (copy + adapt + detect emulator) and `run_game()`
  (lifecycle orchestration)
- `config.rs` — `EisodosConfig::load()`, `save()`, `config_path()`, `load_index()`
- `cache.rs` — `CacheManager::new(config)` for cache operations

## CLI Entry Points

- crates/eisodos/src/main.rs - Binary entry, parses Args with clap, dispatches to cli::execute or tui::run_tui
- crates/eisodos/src/cli/mod.rs - Command enum with 7 subcommands: List, Run, Info, Cache, Config, Scan, Resolve

## Library Entry Points

- crates/eisodos-core/src/lib.rs - Exports: catalog, resolver, runner, cache, config modules + EisodosConfig, Game, EisodosError
- crates/eisodos-core/src/config.rs - EisodosConfig::load() / config_path() for XDG config
- crates/eisodos-core/src/catalog/index.rs - GameIndex::load_or_build(source_xml, cache_path) for index management
- crates/eisodos-core/src/resolver/mod.rs - resolve(config) / resolve_all(config) for DOSBox discovery
- crates/eisodos-core/src/runner/mod.rs - run_game(game, config, dosbox) orchestrates copy+adapt+launch
