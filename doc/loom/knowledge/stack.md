# Stack & Dependencies

> Project technology stack, frameworks, and key dependencies.
> Keep this file current: one authoritative version table per crate, kept in sync with Cargo.toml.
> Update version numbers in place; do not append dated "refresh" sections with before/after tables.
> Historical lessons (yanked versions, joke crates, upgrade gotchas) belong in mistakes.md.

## eisodos-core Dependencies

| Crate          | Version | Purpose                                       |
| -------------- | ------- | --------------------------------------------- |
| quick-xml      | 0.43.0  | LaunchBox XML parsing (with serde feature)    |
| serde          | 1.0.230 | Serialization framework (with derive)         |
| nucleo-matcher | 0.3.1   | Sub-millisecond fuzzy matching (helix engine) |
| bincode-next   | 3.2.1   | Binary serialization for index cache          |
| thiserror      | 2.0.21  | Typed error derivation for library crate      |
| tracing        | 0.1.45  | Structured logging/diagnostics                |
| walkdir        | 3.1.1   | Recursive directory traversal (cache sizes)   |
| zip            | 9.10.0  | ZIP extraction for archived games             |
| toml           | 1.2.3   | TOML config file parsing/writing              |
| directories    | 6.0.0   | XDG/platform-native directory paths           |
| which          | 8.0.7   | PATH-based binary discovery (resolver)        |

## eisodos Dependencies

| Crate              | Version | Purpose                                 |
| ------------------ | ------- | ---------------------------------------- |
| eisodos-core       | path    | Local library crate                     |
| clap               | 4.6.10  | CLI argument parsing (with derive)      |
| ratatui            | 0.30.2  | TUI framework                           |
| crossterm          | 0.29.0  | Terminal backend for ratatui            |
| anyhow             | 1.0.105 | Ergonomic error handling for binary     |
| tracing            | 0.1.45  | Structured logging                      |
| tracing-subscriber | 0.3.24  | Log output formatting (with env-filter) |

## Notable Version Choices

- `bincode-next` replaces the unmaintained `bincode` crate (RUSTSEC-2025-0141) and uses the `bincode` import name. It preserves the bincode 2 index format and the decode limit. The released cache fixture covers offline lookup and byte-for-byte compatibility.
- zip 9.x can return an error when decoding an entry name. Archive readers use `enclosed_name()` to validate output paths and propagate filename errors when selecting entries for extraction.
- toml 1.x supports TOML spec 1.1.0.

## Tooling

Use `cargo upgrade` for compatible dependency bumps and `cargo upgrade --incompatible --package <name>` for major upgrades. Run `cargo audit` against the refreshed lockfile.
