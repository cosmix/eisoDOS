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

## Dependency Refresh — 2026-07-21 (authoritative; supersedes version tables above)

Full dependency update of every direct dependency. Current direct-dependency versions:

| Crate              | Was     | Now     | Notes                                              |
| ------------------ | ------- | ------- | -------------------------------------------------- |
| zip                | 7.4.0   | 8.6.0   | 7.4.0 was YANKED from crates.io; major bump (7→8)  |
| toml               | 0.9.11  | 1.1.3   | major bump (0.9→1.x); from_str/to_string_pretty OK |
| quick-xml          | 0.39.0  | 0.41.0  | de::from_reader + DeError API unchanged            |
| serde              | 1.0.228 | 1.0.229 |                                                    |
| clap               | 4.5.57  | 4.6.3   |                                                    |
| ratatui            | 0.30.0  | 0.30.2  | crossterm held at 0.29.0                            |
| tracing-subscriber | 0.3.22  | 0.3.23  |                                                    |
| anyhow             | 1.0.101 | 1.0.104 |                                                    |
| thiserror          | 2.0.18  | 2.0.19  |                                                    |
| which              | 8.0.0   | 8.0.5   |                                                    |
| bincode            | 2.0.1   | 2.0.1   | HELD at v2 — v3.0.0 is the joke crate (see below)  |

Transitive lockfile fully refreshed via `cargo update` (tempfile→3.27.0, regex, time, wasm-bindgen, etc.).

Verified: `cargo build`, `cargo test --workspace` (231 passed), `cargo clippy -- -D warnings`, `cargo fmt --check` — all green. Our zip 8 usage (`ZipArchive::new`, `by_index`, `enclosed_name` — the zip-slip boundary — `ZipWriter`, `SimpleFileOptions`) compiled and passed all tests unchanged, and the `deflate`/`bzip2`/`time`/`aes-crypto` feature set is still valid on zip 8.

Tooling: `cargo` lives at `~/.cargo/bin/cargo` but reads outside the project are sandbox-blocked, so `cargo` commands must run with the sandbox disabled. Updates driven with `cargo upgrade` (cargo-edit) — compatible bumps via `cargo upgrade --exclude bincode`, majors via `cargo upgrade --incompatible --package zip --package quick-xml --package toml`.
