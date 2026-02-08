# Stack & Dependencies

> Project technology stack, frameworks, and key dependencies.
> This file is append-only - agents add discoveries, never delete.

(Add stack information as you discover it)

## eisodos-core Dependencies

| Crate          | Version | Purpose                                       |
| -------------- | ------- | --------------------------------------------- |
| quick-xml      | 0.39.0  | LaunchBox XML parsing (with serde feature)    |
| serde          | 1.0.228 | Serialization framework (with derive)         |
| nucleo-matcher | 0.3.1   | Sub-millisecond fuzzy matching (helix engine) |
| bincode        | 2.0.1   | Binary serialization for index cache          |
| thiserror      | 2.0.18  | Typed error derivation for library crate      |
| tracing        | 0.1.44  | Structured logging/diagnostics                |
| walkdir        | 2.5.0   | Recursive directory traversal (cache sizes)   |
| zip            | 7.4.0   | ZIP extraction for archived games             |
| toml           | 0.9.11  | TOML config file parsing/writing              |
| directories    | 6.0.0   | XDG/platform-native directory paths           |

## eisodos Dependencies

| Crate              | Version | Purpose                                 |
| ------------------ | ------- | --------------------------------------- |
| eisodos-core       | path    | Local library crate                     |
| clap               | 4.5.57  | CLI argument parsing (with derive)      |
| ratatui            | 0.30.0  | TUI framework                           |
| crossterm          | 0.29.0  | Terminal backend for ratatui            |
| anyhow             | 1.0.101 | Ergonomic error handling for binary     |
| tracing            | 0.1.44  | Structured logging                      |
| tracing-subscriber | 0.3.22  | Log output formatting (with env-filter) |

## Notable Version Choices

- bincode v2 (not v3 which is a joke crate with compile_error!)
- ratatui 0.30 + crossterm 0.29 (latest compatible pair)
- quick-xml 0.39 (latest, serde feature for direct deserialization)
- zip 7.4 (major rewrite from v2, better API)
- toml 0.9.11 (spec 1.1.0 support)
