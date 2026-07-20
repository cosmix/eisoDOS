# Architectural Patterns

> Discovered patterns in the codebase that help agents understand how things work.
> Keep this file current: describe the pattern as it exists today. Update an entry in place when
> the implementation changes; do not append dated "correction"/"hardening pass" sections narrating
> what used to be true. Historical lessons belong in mistakes.md.

## DOSBox/86Box Resolution — Enum Dispatch

`DosboxVariant` enum: `DosboxX`, `Staging`, `Classic` (DOS/Win3x), `EightySixBox` (Win9x), each
with a `Display` impl. Resolver modules (`native`, `flatpak`, `snap`, `macos`, `windows`) each
return `Vec<ResolvedDosbox>`; `resolve()` collects all and applies priority: `dosbox-x >
dosbox-staging > dosbox`, and within each, `native > flatpak > snap` on Linux (`native` only, plus
the macOS/Windows-specific probe, on those platforms). Config override via `preferred_dosbox`.

`resolve_for_platform(config, platform)` extends this with platform awareness: Win9x prefers
86Box (check `eighty_six_box_path` config, then auto-discover), falling back to DOSBox-X; DOS/Win3x
delegate to `resolve()`. `resolve_variant(config, variant)` is the post-`prepare_game` counterpart:
after `prepare_game()` detects which config file (and therefore which emulator) a game uses,
`EightySixBox` checks the explicit config path then auto-discovers, and any DOSBox variant
delegates to `resolve()`. Used by both CLI and TUI after `prepare_game` returns
`emulator_variant`.

Launch command building branches on variant: `EightySixBox` → `86Box --vmpath dir --config file
--noconfirm`; DOSBox variants → `dosbox -conf file`.

## Fuzzy Search — nucleo-matcher

nucleo-matcher (powers the helix editor) for sub-millisecond fuzzy matching across the full
catalog (~9,000 titles). `GameIndex` holds `Vec<Game>`; `search()`/`indexed_search()` return
ranked results with match scores. The TUI's `App` builds its `Matcher` once at startup and reuses
it across keystrokes rather than recreating it per search.

## Index Caching — bincode v2

`GameIndex` is bincode-serialized for fast startup. Cache invalidation compares the XML source's
mtime against the cached `index.bin`. `load_or_build()` checks cache freshness and rebuilds from
XML if stale; if the cached bytes fail to decode (corruption), it logs a warning and rebuilds from
XML rather than erroring out, overwriting the corrupt cache.

## Configuration — Builder/Default Pattern

`EisodosConfig` has a `Default` impl providing XDG paths. `load()` reads TOML or creates a default;
`save()` writes back. A first run creates a config with an empty `source_path`, which the user must
then point at a collection.

## TUI Architecture — ratatui Event Loop

Single-threaded event loop: poll crossterm events → handle input → draw frame. `App` holds all
state, including the full loaded `Vec<Game>` (see architecture.md's "Configuration & Source
Resolution" for how it's loaded). Type-to-filter runs an immediate nucleo search on every keypress.
The TUI temporarily exits (dropping the alternate screen) for game launch and re-enters on return,
forcing `terminal.clear()` via `needs_redraw` so a corrupted terminal state doesn't bleed through.

Selection uses `ratatui::widgets::ListState`, which manages both the selected index and the
viewport scroll offset automatically via `StatefulWidget::render()`.

## Workspace Structure

Two-crate workspace: `eisodos-core` (library, `thiserror` errors, no UI deps) and `eisodos`
(binary, `anyhow`, clap CLI + ratatui TUI). Clean separation: core has no UI dependencies, binary
imports core.

## Error Handling Pattern

- `eisodos-core`: `EisodosError` enum with `thiserror`, `#[from]` for `io::Error` and
  `quick_xml::DeError`
- `eisodos` binary: `anyhow::Result` for CLI error presentation, `.context()` for wrapping

## Security Patterns

- Zip extraction: use `enclosed_name()` for zip-slip protection (skip entries returning `None`)
- Copy operations: use `WalkDir::follow_links(false)` to prevent symlink attacks
- Cache operations: validate `game_id` has no path separators before constructing paths
- Unix permissions from archives: mask to `0o0755` to strip setuid/setgid bits
- Outward-facing writes derived from adapted config (e.g. Win9x child-VHD creation in `vhd.rs`) get
  their own `ensure_within(base_dir, dest)` bounds check (canonicalize + `starts_with`) rather than
  trusting the upstream config sanitizer alone

## DOSBox Configuration Adaptation

### Windows to Linux Path Conversion

- dosbox.conf files use Windows-style relative paths: `.\eXoDOS\kyra1`
- Mount commands can be quoted (`imgmount d ".\path\file.cue"`) or unquoted (`mount c
  .\eXoDOS\kyra1`) — both forms are rewritten
- DOSBox's working directory is set to the cached game root so relative paths resolve

### Path Rewriting Rules

- Convert Windows backslashes to forward slashes; preserve quoting
- Leading `../` traversal is stripped; interior `Component::ParentDir` is rejected/neutralized
  (`Path::components().any(|c| matches!(c, Component::ParentDir))`, checked after stripping
  leading `../`)
- Absolute (`/…`) and drive-letter (`C:…`) paths are redirected into the cached game dir
  (`dosbox_conf.rs::rewrite_path_token`) rather than passed through — this and the interior-
  traversal check together confine every mount path to the cached dir
- `[midi]` section paths: `.\mt32\` → `./mt32/`

The same three protections (leading-traversal strip, interior-traversal rejection, absolute/drive
rejection) apply to the 86Box `.cfg` adapter (`eighty_six_box_conf.rs::rewrite_value`), which
blanks absolute/drive paths to `""` instead of redirecting them. Both adapters fully confine mount
paths to the cached game dir; they just differ in how they neutralize the absolute-path case.
`eighty_six_box_conf.rs`'s path-key matching (`is_path_key`) is hand-rolled `strip_prefix`/`find`/
`split_at` logic, not a regex — the workspace has no `regex` crate dependency.

## Game Copy Pipeline

### Two-Stage Extraction

Metadata and game data extraction are independent operations:
1. **Metadata extraction**: from `!DOSmetadata.zip` (or the Win3x/Win9x equivalent) →
   `{cache_dir}/games/{game_id}/`
2. **Game data extraction**: from `eXo/eXoDOS/{bat_stem}.zip` (or platform equivalent) →
   `{cache_dir}/games/{game_id}/eXoDOS/`

### Critical Invariants

- A metadata cache hit must not prevent game-data extraction, and vice versa
- Game data goes to a `{cached_dir}/<CollectionData>/` subdirectory (not root) for path
  compatibility with the conf's relative paths
- `extract_game_data_zip()` is idempotent (checks before extracting)

### Bat Stem Matching

Game data zip names match the bat filename from `<ApplicationPath>`, not `<Title>` — e.g.
`eXo\eXoDOS\!dos\Legend of Kyrandia Book 1 (1992)\Legend of Kyrandia Book 1 (1992).bat` → zip at
`{games_root}/eXo/eXoDOS/Legend of Kyrandia Book 1 (1992).zip`.

## TUI Logging Isolation

`tracing` output goes to stderr by default, which collides with ratatui's terminal rendering. In
TUI mode, `tracing_subscriber::fmt().with_writer()` redirects logging to
`~/.cache/eisodos/eisodos.log` instead; CLI mode keeps stderr for immediate feedback.

## TUI Input Handling — Type-to-Search

All typing goes directly to the search query; there is no separate "search mode". Modifier keys
handle actions (`Ctrl+D` details, `Ctrl+Q`/`Esc` quit); backspace clears a character; arrow keys
navigate the (already-filtered) list.

## TUI Visual Elements

- ASCII "eisodos" logo header via a ratatui `Paragraph` widget
- Status bar shows the detected DOSBox/86Box installation as `{variant} ({kind}) at {path}`
  (variant: dosbox-x/staging/dosbox/86box; kind: native/flatpak/snap)

## CollectionSource Pattern

All collection-specific paths (XML filenames, zip names, data prefixes) are centralized in
`CollectionSource` factory methods (`exodos()`, `win3x()`, `win9x()`). `Platform` dispatches to the
correct source via `platform.collection_source()`.

**Rule**: never hardcode eXoDOS/eXoWin3x/eXoWin9x paths outside `CollectionSource`. Go through
`game.platform.collection_source()` for per-game context, or `CollectionSource::exodos()` /
`::win3x()` / `::win9x()` for platform-level context.

Use `config.load_index()` (not `resolve_xml_path` + `load_or_build` directly) to get a merged
index across all configured collections — every UI entry point (TUI, CLI) goes through this.
Use `runner::resolved_root_for_platform()` (or match on `game.platform`) to get the matching games
root (`resolved_games_root()` / `resolved_win3x_root()` / `resolved_win9x_root()`).

## Nested Zip Extraction Pattern (Win9x)

Win9x parent VHDs use a nested-zip layout: `utilWin9x.zip` → `EXTWin9x.zip` → `parent/*.vhd`.
`extract_inner_zip()` reads the inner zip to memory, writes it to a tempdir, then extracts via
`extract_vhd_parents_from_zip()`. The tempdir is RAII-cleaned on failure. All extraction steps use
`enclosed_name()` for zip-slip protection.

## Year-Based Game Data Resolution

`resolve_zip_path()` is a two-phase search: check the top-level `{data_dir}/{stem}.zip` first (fast
path for DOS/Win3x), then fall back to searching one level of subdirectories (year dirs like
`1998/` for Win9x). Existing DOS/Win3x zips always hit the fast path.

## 86Box Config Adaptation (vs DOSBox Conf Rewriting)

DOSBox conf rewriting operates on `[autoexec]` commands (MOUNT, IMGMOUNT, VHDMAKE) — line-by-line
command parsing. 86Box config adaptation operates on INI `key=value` pairs in hardware sections
(`[Hard disks]`, `[Floppy and CD-ROM drives]`) via hand-rolled key matching (see "DOSBox
Configuration Adaptation" above for the shared security model).

`find_cfg_file(dir)` locates the `.cfg` file (prefers `Play.cfg`, skips `86box_adapted.cfg`).
`adapt_cfg(cached_dir)` reads it, rewrites path keys, and writes `86box_adapted.cfg`.

Bare VHD names (e.g. `W98-C.vhd`) are left as-is by the adapter — a child VHD is created at
`<game_dir>/<bare_name>` by `vhd::create_child_vhds()` before launch, and 86Box resolves it via
`--vmpath`.

## Mixed Emulator Routing for Win9x

eXoWin9x games use two emulators depending on which config file they ship. Detection:
`find_cfg_file()` succeeds → 86Box path; fails → DOSBox-X path.

**86Box path**: `prepare_game()` → `adapt_cfg()` rewrites the INI config → `vhd::create_child_vhds()`
creates the differencing child VHD → `resolve_variant(config, EightySixBox)` finds 86Box → launch
`86Box --vmpath <game_dir> --config <adapted.cfg> --noconfirm`.

**DOSBox-X path**: `prepare_game()` → `find_cfg_file()` fails → `dosbox_conf::adapt_conf_win9x()`
rewrites the conf (forcing Win9x-specific overrides) → `vhd::preexecute_vhdmake()` copies the
parent VHD to the child path on the host and `REM`s out the conf's own `vhdmake` line (DOSBox-X's
built-in vhdmake produces broken parent-locator paths on Linux) → `resolve_variant(config,
DosboxX)` → launch `dosbox-x -conf <adapted.conf>`.

`create_child_vhds`/`preexecute_vhdmake` attempt `qemu-img create -f vpc -b <parent> -F vpc
<child>` first, but QEMU's `vpc` driver doesn't support backing files, so this always fails; the
real path is `copy_or_reflink(parent, child)` — a CoW clone via `cp --reflink=auto --sparse=always`
where the filesystem supports it, else a full ~350-450 MB `fs::copy`. Every child-VHD write is
preceded by `ensure_within(base_dir, dest)`.

Dual parent VHD paths, both hardlinked from the shared `win9x-base/` cache into each game dir:
DOSBox-X parents at `emulators/dosbox/x98/parent/`, 86Box parents at `emulators/86Box98/parent/`
(all mapping to `W98-P.vhd`).

CLI and TUI both follow: pre-check (`resolve_for_platform`, fail-fast only) → `prepare_game` →
`resolve_variant(detected variant)` → launch.
