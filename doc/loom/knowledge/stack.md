# Stack & Dependencies

> Project technology stack, frameworks, and key dependencies.
> Keep this file current: one authoritative version table per crate, kept in sync with Cargo.toml.
> Update version numbers in place; do not append dated "refresh" sections with before/after tables.
> Historical lessons (yanked versions, joke crates, upgrade gotchas) belong in mistakes.md.

## eisodos-core Dependencies

| Crate          | Version | Purpose                                       |
| -------------- | ------- | --------------------------------------------- |
| quick-xml      | 0.41.0  | LaunchBox XML parsing (with serde feature)    |
| serde          | 1.0.229 | Serialization framework (with derive)         |
| nucleo-matcher | 0.3.1   | Sub-millisecond fuzzy matching (helix engine) |
| bincode        | 2.0.1   | Binary serialization for index cache          |
| thiserror      | 2.0.19  | Typed error derivation for library crate      |
| tracing        | 0.1.44  | Structured logging/diagnostics                |
| walkdir        | 2.5.0   | Recursive directory traversal (cache sizes)   |
| zip            | 8.6.0   | ZIP extraction for archived games             |
| toml           | 1.1.3   | TOML config file parsing/writing              |
| directories    | 6.0.0   | XDG/platform-native directory paths           |
| which          | 8.0.5   | PATH-based binary discovery (resolver)        |

## eisodos Dependencies

| Crate              | Version | Purpose                                 |
| ------------------ | ------- | ---------------------------------------- |
| eisodos-core       | path    | Local library crate                     |
| clap               | 4.6.3   | CLI argument parsing (with derive)      |
| ratatui            | 0.30.2  | TUI framework                           |
| crossterm          | 0.29.0  | Terminal backend for ratatui            |
| anyhow             | 1.0.104 | Ergonomic error handling for binary     |
| tracing            | 0.1.44  | Structured logging                      |
| tracing-subscriber | 0.3.23  | Log output formatting (with env-filter) |

## Notable Version Choices

- bincode v2 (never v3 — v3.0.0 is a joke crate that only contains `compile_error!`)
- zip 8.x (major rewrite from the v2-era API; the workspace's usage — `ZipArchive::new`,
  `by_index`, `enclosed_name` (the zip-slip boundary), `ZipWriter`, `SimpleFileOptions` — is stable
  across the 7→8 bump)
- toml 1.x (spec 1.1.0 support)

## Tooling

Dependency bumps are driven with `cargo upgrade` (cargo-edit): compatible bumps via `cargo upgrade`,
majors via `cargo upgrade --incompatible --package <name>`. Always exclude bincode
(`--exclude bincode`) from incompatible/major upgrades — see mistakes.md.

`cargo` lives at `~/.cargo/bin/cargo`; reads outside the project directory are sandbox-blocked, so
`cargo` commands that touch the global registry/cache need the sandbox disabled.
