# Architectural Patterns

> Discovered patterns in the codebase that help agents understand how things work.
> This file is append-only - agents add discoveries, never delete.

(Add patterns as you discover them)

## DOSBox Resolution — Enum Dispatch

DosboxVariant enum (DosboxX, Staging, Classic) with Display impl.
Each resolver module (native, flatpak, snap, macos) returns Vec<ResolvedDosbox>.
Orchestrator collects all, applies priority: dosbox-x > dosbox-staging > dosbox, native > flatpak > snap.
Config override via preferred_dosbox field.

## Fuzzy Search — nucleo-matcher

nucleo-matcher (powers helix editor) for sub-millisecond fuzzy matching across 7,600+ game titles.
GameIndex holds Vec<Game>, search() returns ranked results with match scores.

## Index Caching — bincode v2

GameIndex serialized with bincode for instant startup (<100ms for 7,600+ games).
Cache invalidation: mtime comparison between XML source and cached index.bin.
load_or_build() pattern: check cache freshness, rebuild if stale.

## Configuration — Builder/Default Pattern

EisodosConfig with Default impl providing XDG paths.
load() reads TOML or creates default. save() writes back.
First-run: creates config with empty source_path, user must configure.

## TUI Architecture — ratatui Event Loop

Single-threaded event loop: poll crossterm events → handle input → draw frame.
App struct holds all state. Type-to-filter: immediate nucleo search on every keypress.
Temporarily exit TUI for game launch, re-enter on return.

## Workspace Structure

Two-crate workspace: eisodos-core (library with thiserror errors) and eisodos (binary with anyhow). Clean separation: core has no UI dependencies, binary imports core.

## Error Handling Pattern

- eisodos-core: Custom EisodosError enum with thiserror, #[from] for io::Error and quick_xml::DeError
- eisodos binary: Uses anyhow::Result for CLI error presentation with .context() for wrapping

## DOSBox Resolution Priority

DosboxX > Staging > Classic, and within each: native > flatpak > snap. Configurable via preferred_dosbox in config.

## Security Patterns

- Zip extraction: Use enclosed_name() for zip slip protection (skip entries returning None)
- Copy operations: Use WalkDir::follow_links(false) to prevent symlink attacks
- Cache operations: Validate game_id has no path separators before constructing paths
- Unix permissions from archives: Mask to 0o0755 to strip setuid/setgid bits

## DOSBox Configuration Adaptation

### Windows to Linux Path Conversion
- dosbox.conf files use Windows-style relative paths: `.\eXoDOS\kyra1`
- Mount commands can be QUOTED or UNQUOTED:
  - `mount c .\eXoDOS\kyra1` (unquoted)
  - `imgmount d ".\path\file.cue"` (quoted)
- Both forms must be rewritten for Linux compatibility
- DOSBox working directory must be the cached game root so relative paths resolve

### Path Rewriting Rules
- Convert Windows backslashes to forward slashes
- Preserve quoting: `".\path"` → `"./path"`, unquoted `.\path` → `./path`
- Handle `[midi]` section paths: `.\mt32\` → `./mt32/`

## Game Copy Pipeline

### Two-Stage Extraction
Metadata and game data extraction are INDEPENDENT operations:
1. **Metadata extraction**: From `!DOSmetadata.zip` → `{cache_dir}/games/{game_id}/` (dosbox.conf, .bat)
2. **Game data extraction**: From `eXo/eXoDOS/{bat_stem}.zip` → `{cache_dir}/games/{game_id}/eXoDOS/`

### Critical Invariants
- Cache-hit check must NOT prevent game data extraction
- Metadata cached ≠ game data cached
- Game data goes to `{cached_dir}/eXoDOS/` subdirectory (not root) for path compatibility
- `extract_game_data_zip()` must be idempotent (check before extracting)

### Bat Stem Matching
- Game data zip names match the bat filename from `<ApplicationPath>`, not `<Title>`
- Extract bat_stem: `eXo\eXoDOS\!dos\Legend of Kyrandia Book 1 (1992)\Legend of Kyrandia Book 1 (1992).bat`
  → bat_stem = "Legend of Kyrandia Book 1 (1992)"
- Look for zip at `{games_root}/eXo/eXoDOS/{bat_stem}.zip`

## TUI Logging Isolation

### Problem: Tracing Corrupts Rendering
- Default tracing output goes to stderr
- stderr output bleeds through ratatui's terminal UI
- Log messages corrupt the visual layout

### Solution: File-Based Logging
- When in TUI mode, redirect tracing to log file: `~/.cache/eisodos/eisodos.log`
- CLI mode can still use stderr for immediate feedback
- Use `tracing_subscriber::fmt().with_writer()` to redirect output

### Terminal State Management
- After launching a game, terminal state may be corrupted
- When re-entering TUI, set `needs_redraw = true` to force `terminal.clear()`
- Ensures clean rendering after external process returns

## TUI Input Handling

### Type-to-Search Pattern
- All typing goes directly to search query
- No special "search mode" needed
- Use modifier keys for actions:
  - `Ctrl+D` for details
  - `Ctrl+Q` or `Esc` to quit
- Backspace to clear search
- Arrow keys for navigation

## TUI List Scrolling with ListState

### Problem: Selection Without Viewport Scrolling
- Initial implementation tracked selected index but didn't update viewport
- Selected item could move offscreen, invisible to user

### Solution: ratatui ListState
- Use `ratatui::widgets::ListState` to manage both selection and viewport
- Call `list_state.select(Some(index))` to update selection
- ratatui automatically scrolls viewport to keep selection visible
- `StatefulWidget::render()` updates scroll position based on ListState

### Implementation Pattern
```rust
let mut list_state = ListState::default();
list_state.select(Some(selected_index));
frame.render_stateful_widget(list_widget, area, &mut list_state);
```

## TUI Visual Enhancements

### ASCII Logo Header
- Displays "eisodos" ASCII art logo at top of TUI
- Uses ratatui Paragraph widget for multiline text
- Improves visual identity and polish

### DOSBox Status Display
- Shows DOSBox installation details in status bar:
  - Variant (dosbox-x, dosbox-staging, dosbox)
  - Installation kind (native, flatpak, snap)
  - Full path to executable
- Format: `DOSBox: {variant} ({kind}) at {path}`
- Helps users verify correct DOSBox installation detected

## CollectionSource Pattern

### Overview
All collection-specific paths (XML filenames, zip names, data prefixes) are centralized in
`CollectionSource` factory methods (`exodos()` and `win3x()`). The `Platform` enum dispatches
to the correct source via `platform.collection_source()`.

### Key Rule
NEVER hardcode eXoDOS/eXoWin3x paths outside `CollectionSource`. All code must go through:
- `game.platform.collection_source()` for per-game context
- `CollectionSource::win3x()` or `CollectionSource::exodos()` for platform-level context

### Multi-Source Index Loading
Use `config.load_index()` (not `resolve_xml_path` + `load_or_build`) to get a merged index
containing both DOS and Win3x games. All UI entry points (TUI, CLI) must use this method.

### Platform-Aware Root Resolution
Use `runner::resolved_root_for_platform()` or match on `game.platform` to get the correct
games root (`resolved_games_root()` for DOS, `resolved_win3x_root()` for Win3x).

## Nested Zip Extraction Pattern (Win9x)

Win9x parent VHDs use a nested-zip pattern (utilWin9x.zip -> EXTWin9x.zip -> parent/*.vhd).
`extract_inner_zip()` reads inner zip to memory, writes to tempdir, then extracts via `extract_vhd_parents_from_zip()`.
Tempdir is RAII-cleaned on failure. All extractions use `enclosed_name()` for zip-slip protection.

## Year-Based Game Data Resolution

`resolve_zip_path()` implements a two-phase search:
1. Check top-level: `{data_dir}/{stem}.zip` (fast path for DOS/Win3x)
2. Fallback: search one level of subdirectories (year dirs like `1998/` for Win9x)
Backwards-compatible - existing DOS/Win3x zips always hit the fast path.

## 86Box Config Adaptation (vs DOSBox Conf Rewriting)

### Key Difference from DOSBox
DOSBox conf rewriting operates on [autoexec] commands (MOUNT, IMGMOUNT, VHDMAKE) — line-by-line command parsing. 86Box config adaptation operates on INI key=value pairs in hardware sections ([Hard disks], [Floppy and CD-ROM drives]) — simpler regex-based rewriting.

### 86Box Path Rewriting Rules
1. Bare VHD names (e.g., W98-C.vhd): Known runtime VHD names are left as-is (passthrough). A child VHD is created at `<game_dir>/<bare_name>` before launch by `vhd::create_child_vhds()`, so 86Box resolves them via `--vmpath`.
2. Relative paths with parent-dir traversal: Strip all leading dot-dot components, result is path relative to cached dir
3. Backslash normalization: Convert backslashes to forward slashes in all paths
4. Case-insensitive matching: Parent VHD names matched case-insensitively

### Config Adapter Pattern
find_cfg_file(dir) locates .cfg file (prefer Play.cfg, skip 86box_adapted.cfg)
adapt_cfg(cached_dir) reads, rewrites path keys, writes 86box_adapted.cfg

Key regex for path-bearing keys: ^(hdd_\d+_fn|cdrom_\d+_image_path|fdd_\d+_fn)\s*=\s*(.+)$

## Platform-Aware Emulator Resolution

### Pattern: resolve_for_platform(config, platform)
Extends the existing DOSBox-only resolve() with platform awareness:
- Win9x: prefer 86Box (check config path, then discover), fall back to DOSBox-X
- DOS / Win3x: delegate to existing DOSBox resolve() logic
- Explicit config override via eighty_six_box_path (like preferred_dosbox for DOSBox)

### Pattern: resolve_variant(config, variant)
Post-prepare variant-specific resolution. After `prepare_game()` detects the config type:
- `EightySixBox` → check explicit config path, then auto-discover 86Box
- Any DOSBox variant → delegate to standard `resolve()` (DosboxX > Staging > Classic)

Used by CLI and TUI after prepare_game returns the detected emulator_variant.

### Emulator Variant Dispatch in Launch Command

The DosboxVariant enum gains EightySixBox variant. Launch command building branches:
- EightySixBox: 86Box --vmpath dir --config file --noconfirm
- DOSBox variants: dosbox -conf file (existing behavior, unchanged)

This follows the existing enum dispatch pattern (match on variant, build args).

## Mixed Emulator Routing for Win9x

### Pattern: Config-Type Detection
eXoWin9x uses TWO emulators — 86Box (.cfg files) and DOSBox-X (.conf files).
Detection: `find_cfg_file()` → found = 86Box path, not found = DOSBox-X path.

### Win9x Launch Pipeline (86Box path)
1. `prepare_game()` calls `find_cfg_file()` → found
2. `adapt_cfg()` rewrites paths in 86Box INI config
3. `vhd::create_child_vhds()` creates differencing child VHD (qemu-img, fallback to copy)
4. `resolve_variant(config, EightySixBox)` finds 86Box installation
5. Launch: `86Box --vmpath <game_dir> --config <adapted.cfg> --noconfirm`

### Win9x Launch Pipeline (DOSBox-X path)
1. `prepare_game()` calls `find_cfg_file()` → fails (no .cfg)
2. `adapt_conf()` rewrites DOSBox conf as normal
3. `resolve_variant(config, DosboxX)` finds DOSBox-X installation
4. Launch: `dosbox-x -conf <adapted.conf>`

### Child VHD Creation (vhd.rs)
All 86Box child VHDs map to W98-P.vhd parent (at `emulators/86Box98/parent/W98-P.vhd`).
Strategy: try `qemu-img create -f vpc -b <parent> -F vpc <child>` (fast, ~4KB), fallback to `fs::copy` (~500MB).
Child created at `<game_dir>/<bare_name>` — 86Box resolves via `--vmpath`.

### Dual Parent VHD Paths
DOSBox-X parents: `emulators/dosbox/x98/parent/` (existing)
86Box parents: `emulators/86Box98/parent/` (new)
Both extracted from nested zip, cached in `win9x-base/`, hardlinked into game dirs.

## 86Box Config Path Security

When adapting emulator config files (86Box .cfg or DOSBox .conf), ALWAYS apply:
1. **Leading traversal stripping**: Remove all `../` prefixes
2. **Interior traversal rejection**: Check `Path::components()` for `ParentDir` and neutralize
3. **Absolute path rejection**: Reject paths starting with `/` or containing drive letters (e.g. `C:`)

The `dosbox_conf.rs` rewriter already had interior traversal protection; `eighty_six_box_conf.rs` was missing it until integration-verify caught it. Both now have full coverage.

Pattern: Always check `path.components().any(|c| matches!(c, Component::ParentDir))` AFTER stripping leading `../`.

## Code Review Corrections (2026-07-20)

### 86Box path-key matching is hand-rolled, not regex

The "86Box Config Adaptation" section above describes a regex `^(hdd_\d+_fn|cdrom_\d+_image_path|fdd_\d+_fn)\s*=\s*(.+)$`. There is no `regex` crate dependency in the workspace; `is_path_key` (runner/eighty_six_box_conf.rs) matches these keys with hand-rolled `strip_prefix`/`find`/`split_at` logic. Treat the "regex" wording as descriptive of intent, not implementation.

### Config-path security coverage is asymmetric between adapters

The "86Box Config Path Security" section above states both adapters have full coverage of all three protections. This is inaccurate for protection (3):

| Protection                            | dosbox_conf.rs                                                                            | eighty_six_box_conf.rs   |
| ------------------------------------- | ---------------------------------------------------------------------------------------- | ------------------------ |
| (1) leading `../` stripping           | yes                                                                                       | yes                      |
| (2) interior `ParentDir` rejection    | yes (rewrite_path_token:515)                                                              | yes (rewrite_value:182)  |
| (3) absolute / drive-letter rejection | **no — passes through verbatim** (rewrite_path_token:492-495, with a test asserting it)   | yes — blanks to `""`     |

DOSBox conf keeps absolute paths (`/…`, `C:…`) unchanged. See concerns.md for the open decision (reject to match 86Box, or narrow the doc claim if passthrough is intended).

### DOSBox-X Win9x launch pipeline (corrected)

The "Win9x Launch Pipeline (DOSBox-X path)" section above omits a real step and names the wrong function. Actual flow (runner/mod.rs:181-217): `find_cfg_file()` fails → `dosbox_conf::adapt_conf_win9x()` (not `adapt_conf()`) → `vhd::preexecute_vhdmake()` (host-side parent→child VHD copy + `REM` out vhdmake lines) → `resolve_variant(DosboxX)` → launch.

### Child VHD strategy: copy is the only working path

The "Child VHD Creation (vhd.rs)" section above lists qemu-img as the fast primary path. In practice qemu-img's `vpc` driver rejects backing files, so the `fs::copy` branch always runs (full parent-VHD copy per launch). See architecture.md "Code Review Findings" and mistakes.md.

## Hardening Pass Updates (2026-07-20)

> These supersede two claims in the sections above. See concerns.md "Resolution Pass".

### Absolute-path confinement is now symmetric

The "86Box Config Path Security" and "Code Review Corrections" tables above flagged
protection (3) as asymmetric (dosbox_conf passed absolute/drive-letter paths through;
86Box blanked them). This is now closed: `dosbox_conf.rs::rewrite_path_token`
redirects absolute (`/…`) and drive-letter (`X:…`) tokens into `cached_dir` (same
confinement it applies to interior `ParentDir`). Both adapters now confine absolute
paths — dosbox_conf **redirects** to cached_dir, 86Box **blanks** — so neither can
reference a host path outside the cached game dir.

### Child-VHD copy is now reflink-first with a bounds guard

The "Child VHD Creation (vhd.rs)" section above is updated:
- Copies go through `copy_or_reflink(parent, child)` — opportunistic CoW clone
  (`cp --reflink=auto --sparse=always` on unix, near-instant on btrfs/XFS/APFS)
  falling back to `std::fs::copy`. qemu-img is still attempted first but remains
  effectively unreachable (vpc backing files unsupported).
- Every child-VHD write is now preceded by `ensure_within(base_dir, dest)`
  (canonicalize + `starts_with`), an independent bounds check that no longer trusts
  the upstream conf sanitizer for these outward-facing writes.
