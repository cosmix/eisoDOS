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

## Win9x Emulator: DOSBox-X vs 86Box Discovery

**What happened:** Previous Win9x support plan (DONE-PLAN-win9x-support.md) assumed eXoWin9x collection uses DOSBox-X with Play.conf for config. The implementation built DOSBox-X autoexec-style path rewriting (vhdmake, MOUNT/IMGMOUNT commands in [autoexec] section). However, the actual collection uses **86Box** with Play.cfg (INI format).

**Evidence:**
- Cached Win9x game directories contain Play.cfg (86Box INI), not Play.conf (DOSBox)
- Game batch files reference util/9xlaunch86Box.bat — explicitly 86Box
- Play.cfg contains hardware sections like [Machine], [Hard disks] — 86Box format
- Runner fails with "No .conf file found" because it looks for .conf but the file is .cfg

**What is still correct:**
- The VHD parent infrastructure in runner/copy.rs (ensure_win9x_parents, apply_win9x_parent_links) works correctly — parent VHDs are the same regardless of emulator
- Game data extraction (year-based subdirs, bat_stem matching) works correctly
- The CollectionSource::win9x() factory and Platform::Win9x routing are correct

**What needs 86Box-specific handling:**
- Config adaptation: INI key=value rewriting instead of autoexec command rewriting
- Emulator discovery: 86Box binary instead of DOSBox-X
- Launch command: --vmpath + --config instead of -conf
- Config file extension: .cfg instead of .conf

**How to avoid:** When analyzing a game collection emulator, check the actual config files and launcher scripts rather than assuming based on the platform name. The batch file reference to 9xlaunch86Box.bat was the definitive clue.

## 86Box Config Adapter Missing Interior Path Traversal Protection

**What happened:** The eighty_six_box_conf.rs rewrite_value function stripped leading parent-dir prefixes but did NOT check for interior traversal (e.g., eXoWin9x followed by parent-dir components leading to /etc/passwd). The existing dosbox_conf.rs had this protection, but the new 86Box adapter was implemented without it.

**Why:** The code was modeled after DOSBox conf rewriting but the interior traversal check was missed during implementation.

**How to avoid:** When implementing path rewriting for any emulator config adapter, always copy the FULL security checklist from existing adapters: leading traversal stripping, interior traversal rejection, and absolute path rejection. Use the Component::ParentDir check pattern from dosbox_conf.rs.

## qemu-img Cannot Create a Differencing (Backing) VHD for the `vpc` Format

**What happened:** `runner/vhd.rs::create_child_vhds` tries `qemu-img create -f vpc -b <parent> -F vpc <child>` as a "fast path" expecting a small (~4 KB) differencing child. QEMU's `vpc`/VHD driver does not support backing files, so this always fails ("Backing file not supported for file format 'vpc'", observed with qemu-img 8.2.x) and every child VHD is created via a full `fs::copy` (~350-450 MB) — on every launch, since child creation re-runs each session.
**Why:** Assumed qemu-img's VHD support included differencing/backing-file creation; it does not.
**How to avoid:** For a real fast differencing child, use a tool/format that supports VHD backing files (e.g. 86Box's own `vhdmake`) rather than qemu-img `vpc`. Do not treat the `fs::copy` branch as a rare fallback — verify the "fast" branch actually runs before documenting it as the norm.

## DOSBox Conf Adapter Passes Absolute Paths Through Unchanged

**What happened:** `dosbox_conf.rs::rewrite_path_token` neutralizes relative traversal (leading `../` strip + interior `Component::ParentDir` → cached_dir) but returns absolute (`/…`) and drive-letter (`C:…`) paths verbatim (dosbox_conf.rs:492-495), and a test (`test_absolute_paths_unchanged`) asserts this. The 86Box adapter blanks absolute paths instead. Knowledge claimed both adapters had uniform coverage.
**Why:** The two config adapters were written at different times to different security bars; the doc generalized from one to both.
**How to avoid:** When documenting "full coverage" across parallel implementations, verify each protection in each file. When adding path rewriting, decide explicitly whether absolute paths are rejected or trusted, and keep the two adapters consistent (or document why they differ).

## zip 7.4.0 Was Yanked From crates.io

**What happened:** The workspace pinned `zip = "7.4.0"`. That exact release was later yanked from crates.io, so `cargo update` / any fresh resolution failed with "version 7.4.0 is yanked" and no non-yanked version satisfied `^7.4.0`. Had to jump to the 8.x major line (8.6.0).
**Why:** Exact-pinning a single patch of a fast-moving crate risks landing on a release that later gets yanked, which wedges resolution until the requirement is bumped.
**Prevention:** Prefer caret requirements that allow patch/minor updates (e.g. `zip = "7"` or `"7.4"`) for actively-developed crates so a yank of one patch does not break resolution.
**Fix:** Bumped to zip 8.6.0; our usage (`ZipArchive`/`by_index`/`enclosed_name`/`ZipWriter`/`SimpleFileOptions`, features deflate+bzip2+time+aes-crypto) compiled and all 231 tests passed unchanged.

## `cargo upgrade --incompatible` Bumps bincode to the v3 Joke Crate

**What happened:** During a dependency refresh, `cargo upgrade --incompatible` proposed bincode `2` → `3` (new req `3`). bincode 3.0.0 is the joke crate (`compile_error!` with an xkcd link — see the two bincode notes above), so accepting that row would break the build.
**Why:** cargo-edit's `--incompatible` mode blindly targets the latest major on the index; it has no way to know a given major is a deliberate non-crate.
**Prevention:** Always run incompatible upgrades with `--exclude bincode` (or review the dry-run diff and reject any bincode row). Keep the manifest requirement pinned at `"2"`, never `"3"` or bare `bincode`.
**Fix:** `cargo upgrade --exclude bincode ...`; confirmed Cargo.lock resolved bincode to 2.0.1.
