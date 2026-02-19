# Mistakes & Lessons Learned

> Record mistakes made during development and how to avoid them.
> This file is append-only - agents add discoveries, never delete.
>
> Format: Describe what went wrong, why, and how to avoid it next time.

(Add mistakes and lessons as you encounter them)

## bincode v3.0.0 is a joke crate

**What happened:** `cargo add bincode` resolved to v3.0.0, which contains only `compile_error!("https://xkcd.com/2347/")`.
**Why:** The v3.0.0 release on crates.io is intentionally broken as a joke.
**How to avoid:** Always use `cargo add bincode@2` to get the actual latest usable version (2.0.1).

## TUI Arguments Must Match Function Signatures

**What happened:** TUI app.rs called GameIndex::load_or_build with swapped arguments - (index_path, cache_dir) instead of (source_path, index_path). This made the default TUI mode completely non-functional.
**Why:** The function parameters (source_xml, cache_path) have similar types (both &Path), making swap bugs easy to miss.
**How to avoid:** Named parameters would help, but in Rust use clear variable names that match parameter names. Add integration tests that exercise the full pipeline.

## Byte Slicing Panics on Multi-byte UTF-8

**What happened:** truncate() used &s[..n] which panics if n falls mid-character.
**Why:** s.len() returns bytes not chars, but slice indexing operates on bytes.
**How to avoid:** Always use s.chars().take(n).collect() or s.char_indices() for character-aware truncation. Never use byte slicing on user-facing strings.

## bincode v3 is a Joke Crate

**What happened:** bincode v3.0.0 is a joke crate (compile_error with xkcd link). Must pin to v2.
**Why:** Crate squatting / humor.
**How to avoid:** Always verify major version bumps before cargo add.

## Game Data Zip Matching by Title Fails

**What happened:** Initial implementation tried matching game data zips by `game.title`, but eXoDOS zips are named by the bat filename from `application_path`, not the title.
**Why:** Titles can differ from filenames. Example: game titled "Kyrandia" but zip is "Legend of Kyrandia Book 1 (1992).zip".
**How to avoid:** Extract bat stem from `<ApplicationPath>` XML field: split on backslashes, take last component, remove `.bat` extension. Match zips using this bat_stem.

## Wrong Game Data Extraction Destination

**What happened:** Initially extracted game data to `{cached_dir}/` root, but dosbox.conf paths like `.\eXoDOS\kyra1` failed to resolve.
**Why:** The conf file expects game data at a subdirectory path matching the original structure.
**How to avoid:** Always extract game data to `{cached_dir}/eXoDOS/` subdirectory to preserve relative path structure from dosbox.conf.

## Cache-Hit Check Too Aggressive

**What happened:** Presence of metadata files (dosbox.conf) caused cache-hit, preventing game data zip extraction. Game launches failed with "mount path not found".
**Why:** Conflated metadata caching with game data caching - they're independent.
**How to avoid:** Check for game data directory explicitly before declaring cache hit. Metadata cached ≠ game data cached.

## Tracing to stderr Corrupts TUI

**What happened:** Log messages from `tracing` appeared as random text overlaying ratatui UI, making the TUI unusable.
**Why:** Default tracing output goes to stderr, which ratatui's terminal backend also uses for drawing.
**How to avoid:** When in TUI mode, redirect tracing to a log file (`~/.cache/eisodos/eisodos.log`) using `tracing_subscriber::fmt().with_writer()`. Only use stderr logging in CLI mode.

## Conf Path Rewriter Only Handled Quoted Paths

**What happened:** Initial path rewriter only converted quoted Windows paths like `".\path"`, but unquoted commands like `mount c .\path` were passed through unchanged. DOSBox mount commands failed.
**Why:** Assumed all paths would be quoted, but DOSBox conf files use both quoted and unquoted forms.
**How to avoid:** Handle both forms: capture optional quotes, rewrite the path, preserve the quotes. Pattern: `"?(\\.[^"]*)"?` to match both quoted and unquoted Windows-style paths.

## TUI reload_games Bypassed Multi-Source Loading

What happened: TUI called catalog::resolve_xml_path() + GameIndex::load_or_build() (DOS-only) instead of config.load_index() which handles both DOS and Win3x. Win3x games were invisible in TUI.

Why: TUI code was written before multi-source support. CLI commands were updated but TUI was missed.

How to avoid: When adding multi-source support, update ALL callers. Use config.load_index() as the single entry point everywhere.

## Config Editor Used Wrong Games Root for Win3x

What happened: TUI config editor always used resolved_games_root() (DOS) instead of platform-aware root resolution.

How to avoid: Always match on game.platform when resolving games_root.

## Pre-commit Hook Shell Incompatibility

What happened: .git/hooks/pre-commit uses bin/sh but contains bash syntax (arrays, [[]], +=).

How to avoid: Use bin/bash for hooks with bash features.
