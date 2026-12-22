# Architecture

> High-level component relationships, data flow, and module dependencies.
> Keep this file current: describe the system as it exists today. Update or replace entries in
> place when the code changes. Do not append dated "correction" sections, "(Updated)"/"(Final)"
> markers, or narratives about what used to be true — historical lessons belong in mistakes.md.

## Workspace Layout

```text
eisodos/
├── Cargo.toml                    # Workspace root (members: eisodos-core, eisodos)
├── crates/
│   ├── eisodos-core/             # Library crate — all business logic
│   │   └── src/
│   │       ├── lib.rs            # Module declarations, EisodosError, re-exports
│   │       ├── catalog/
│   │       │   ├── mod.rs        # Re-exports Game, resolve_xml_path(_for)
│   │       │   ├── game.rs       # Game struct, Platform, CollectionSource
│   │       │   ├── parser.rs     # quick-xml + serde XML parsing
│   │       │   └── index.rs      # Cached index + nucleo fuzzy search
│   │       ├── resolver/
│   │       │   ├── mod.rs        # DosboxVariant, ResolvedDosbox, resolve_for_platform, resolve_variant
│   │       │   ├── native.rs     # PATH lookup (unconditional — compiled on all platforms)
│   │       │   ├── flatpak.rs    # flatpak detection (cfg linux)
│   │       │   ├── snap.rs       # snap detection (cfg linux)
│   │       │   ├── macos.rs      # .app bundles, Homebrew (cfg macos)
│   │       │   └── windows.rs    # Program Files / PATH (cfg windows)
│   │       ├── runner/
│   │       │   ├── mod.rs        # prepare_game/run_game lifecycle, emulator_variant routing
│   │       │   ├── copy.rs       # Copy/extract game to cache, VHD parent hardlinking
│   │       │   ├── dosbox_conf.rs # Adapt DOSBox conf mount paths
│   │       │   ├── dosbox_overrides.rs # Per-game config field overrides
│   │       │   ├── eighty_six_box_conf.rs # Adapt 86Box .cfg INI paths
│   │       │   ├── vhd.rs        # Win9x differencing child VHD creation
│   │       │   └── launch.rs     # Spawn DOSBox/86Box process
│   │       ├── path_sanitizer.rs # Shared path-confinement primitives (sanitize_relative, confine)
│   │       ├── cache.rs          # CacheManager — list, remove, clear, sizes, clear-bases
│   │       └── config.rs         # EisodosConfig — TOML, XDG paths, resolved_*_root()
│   └── eisodos/                  # Binary crate (CLI + TUI)
│       └── src/
│           ├── main.rs           # Clap dispatch: no subcommand → TUI
│           ├── cli/              # Subcommand handlers (list, run, info, cache, config, scan, resolve)
│           └── tui/              # Ratatui TUI interface (app, ui, input, config_editor, settings, text_field, details, widgets, theme)
```

## Data Flow

1. User runs `eisodos` → main.rs loads config, dispatches to TUI or CLI handler
2. Catalog: XML source(s) (DOS/Win3x/Win9x) → parser → Vec<Game> → merged GameIndex (cached with `bincode-next`)
3. Search: query → nucleo-matcher fuzzy match → ranked results
4. Launch: `prepare_game` detects config type (dosbox.conf vs 86Box `.cfg`) → copies/extracts game
   to cache → adapts config paths → `resolve_variant` picks the matching emulator → spawns process
5. Cache: games stored at `<cache_dir>/games/<game_id>/`

## Module Dependencies

- `eisodos` (binary) depends on `eisodos-core` (library)
- `catalog` depends on: quick-xml, serde, nucleo-matcher, bincode-next
- `resolver` depends on: std::process and `which` (native/flatpak/snap/macos/windows probes)
- `runner` depends on: catalog::Game, config, cache, resolver
- `config` depends on: directories (XDG), toml, serde
- `cache` depends on: config, walkdir

See stack.md for exact dependency versions.

## Configuration & Source Resolution

`EisodosConfig.source_path` (eXoDOS), `win3x_source_path` (eXoWin3x), and `win9x_source_path`
(eXoWin9x) each hold the root directory of a mounted/extracted collection, not the XML path
directly. `resolved_games_root()` / `resolved_win3x_root()` / `resolved_win9x_root()` return
`Some(&Path)` when the corresponding field is a non-empty existing directory.

`catalog::resolve_xml_path_for(source_path, cache_dir, &CollectionSource)` locates the LaunchBox
XML catalog for a collection root, in order:
1. `source_path` itself, if it's already a file
2. `{source_path}/{xml_filename}` (already extracted in place)
3. `{cache_dir}/xml/{xml_basename}` (extracted by eisodos on a previous run)
4. Extract from `{source_path}/{xml_zip_name}` (e.g. `Content/XODOSMetadata.zip`) into the cache

`config.load_index()` is the single entry point used by both CLI and TUI: it resolves and merges
the XML catalogs for every configured collection (DOS/Win3x/Win9x) into one `GameIndex`.

Per-game metadata (dosbox.conf/.bat, or Play.cfg/Play.conf) is extracted on demand from the
collection's metadata zip (`!DOSmetadata.zip`, `!Win3Xmetadata.zip`, `!Win9Xmetadata.zip`) the
first time a game is copied to cache — see `runner/copy.rs::extract_game_metadata`.

## CollectionSource Pattern

All collection-specific paths (XML filenames, zip names, data-directory prefixes) are centralized
in `CollectionSource` factory methods — `CollectionSource::exodos()`, `::win3x()`, `::win9x()` —
dispatched via `Platform::collection_source()`. No code should hardcode eXoDOS/eXoWin3x/eXoWin9x
paths outside `CollectionSource`; see patterns.md "CollectionSource Pattern" for the usage rule.

## eXoDOS Distribution Structure

```text
<exodos_root>/
  Content/
    XODOSMetadata.zip     <- Contains xml/all/MS-DOS.xml (LaunchBox catalog)
    !DOSmetadata.zip      <- Contains eXo/eXoDOS/!dos/<game>/{dosbox.conf, *.bat}
  eXo/
    eXoDOS/
      <game>.zip files    <- Game data archives (7,600+ games), named by bat_stem
```

- **Game catalog XML**: `xml/all/MS-DOS.xml`, auto-extracted from `Content/XODOSMetadata.zip`
- **Game metadata**: `eXo/eXoDOS/!dos/<game_folder>/dosbox.conf` (+ `.bat`), auto-extracted from
  `Content/!DOSmetadata.zip` on demand
- **Game data zips**: `eXo/eXoDOS/<bat_stem>.zip`, extracted to cache on launch

### XML Structure

LaunchBox `<Game>` entries contain:
- `<RootFolder>eXo\eXoDOS\!dos\captlsm</RootFolder>` (Windows backslash paths, relative to root)
- `<ApplicationPath>eXo\eXoDOS\!dos\captlsm\Capitalism (1995).bat</ApplicationPath>`
- `<ID>` — a UUID
- Fields not parsed: Rating (text), StarRatingFloat, CommunityStarRatingTotalVotes, DateAdded,
  DateModified, Source, Installed, ConfigurationPath, etc.

### Game Data Archives

- Game data zip names come from the bat_stem — the filename portion of `<ApplicationPath>` with
  `.bat` stripped — not from `<Title>` (titles and filenames can differ).
- Inside the zip, game files live in a subdirectory (e.g. `kyra1/`) that becomes the DOSBox mount
  target; dosbox.conf paths like `.\eXoDOS\kyra1` depend on this structure being preserved.

### Cache Layout

- Metadata: `{cache_dir}/games/{game_id}/` (dosbox.conf, .bat files)
- Game data: `{cache_dir}/games/{game_id}/eXoDOS/` (actual game files)
- Metadata and game-data extraction are independent — a metadata cache hit must not skip game-data
  extraction, and vice versa.

## Multi-Version Game Handling

- Different game versions (e.g. King's Quest I: PCjr, EGA, SCI, 2001) appear as separate `<Game>`
  entries with unique `<ID>`/`<Title>`/`<ApplicationPath>`/`<RootFolder>`; eisodos lists and
  launches each independently.
- Some games have one XML entry with multiple variants selectable inside DOSBox itself (e.g. Heart
  of China: Sound Blaster vs. MT-32); eisodos just launches the game and the user picks in-emulator.
- `<AlternateName>` entries (8,826 in the eXoDOS catalog) are alternate/regional title metadata,
  not separate playable versions. Only 1 `<AdditionalApplication>` entry exists (a utility, not a
  game variant). Neither needs special handling.

## eXoWin3x Distribution Structure

```text
<exowin3x_root>/
  Content/
    XOWin3xMetadata.zip       <- LaunchBox XML at xml/Windows 3x.xml
    !Win3Xmetadata.zip        <- Per-game metadata: eXo/eXoWin3x/!win3x/<game>/{dosbox.conf, *.bat}
  eXo/
    eXoWin3x/
      *.zip                   <- Game data archives (1,140+ games; bat_stem.zip)
```

| Aspect         | eXoDOS                    | eXoWin3x                                |
| -------------- | -------------------------- | ---------------------------------------- |
| XML catalog    | `xml/all/MS-DOS.xml`       | `xml/Windows 3x.xml`                    |
| Metadata prefix| `eXo/eXoDOS/!dos/<game>/`  | `eXo/eXoWin3x/!win3x/<game>/`           |
| Platform tag   | `MS-DOS`                   | `Windows 3x`                            |
| Launch pattern | Direct DOS execution       | `win runexit <app>` (boots Windows 3.1) |

Win3x games run Windows 3.1 inside DOSBox: each game zip contains a full Windows 3.1 installation
(~243 files in `WINDOWS/`) plus game data; the `[autoexec]` section mounts the game dir as C: and
runs `win runexit <app>`, which auto-exits Windows when the game quits.

### Shared Win3.1 Base

Each Win3x zip duplicates the same ~10MB of core Windows 3.1 files. eisodos extracts a Win3.1 base
once to `{cache_dir}/win31-base/` (WINDOWS/ + CONFIG.SYS + AUTOEXEC.BAT), then after extracting
each game normally, replaces files in its WINDOWS/ directory that match the base (same name + size)
with hardlinks — game-specific files (WIN.INI, .GRP files, drivers, game data) stay real. Hardlink
failures (cross-device, unsupported filesystem) fall back to a real copy.

## eXoWin9x Distribution Structure

```text
<win9x_root>/
  Content/
    XOWin9xMetadata.zip        <- LaunchBox XML at xml/all/1994-1996.9x
    !Win9Xmetadata.zip         <- Per-game: Play.cfg (86Box) or Play.conf (DOSBox-X), *.bat
  eXo/
    util/
      utilWin9x.zip            <- Nested zip containing EXTWin9x.zip -> parent VHDs + emulators
    eXoWin9x/
      1994/<Game>.zip          <- Year-based subdirs; each zip: <Game>.vhd + media
      1995/<Game>.zip
      1996/<Game>.zip
```

635+ Windows 9x games (1994-1996 volumes) run via a VHD parent/child differencing setup: shared
parent VHDs (~2.1 GB total, full Windows 9x installs) are extracted once and hardlinked into each
game's cache, then a small per-game differencing child VHD (~6-50 MB of actual game data) is
created before each launch.

### Parent VHDs

Extracted from `eXo/util/utilWin9x.zip` → `EXTWin9x.zip` → cached at `{cache_dir}/win9x-base/`:

| Parent VHD         | Games | Size   | Purpose                   |
| ------------------ | ----- | ------ | ------------------------- |
| `W98-C.vhd`        | 544   | 378 MB | Standard Windows 98       |
| `W98-C-Net.vhd`    | 59    | 376 MB | Win98 + networking        |
| `win98Jap.vhd`     | 20    | 448 MB | Japanese Windows 98       |
| `W98-C-Net2.vhd`   | 8     | 374 MB | Network variant 2         |
| `Win95DX8.vhd`     | 3     | 252 MB | Windows 95 + DirectX 8    |
| `Win98Chinese.vhd` | 1     | 260 MB | Chinese Windows 98        |
| `W95-C.vhd`        | 1     | -      | Windows 95 target variant |

eisodos keeps two separate parent-VHD trees, both hardlinked from the shared base into each game's
cache dir:
- DOSBox-X parents: `emulators/dosbox/x98/parent/`
- 86Box parents: `emulators/86Box98/parent/` (all 86Box child VHDs map to `W98-P.vhd` here)

### Mixed Emulator Routing

eXoWin9x games use two different emulators depending on which config file they ship:

- `find_cfg_file()` finds a `.cfg` → **86Box path**: `eighty_six_box_conf::adapt_cfg()` rewrites
  the INI config, `vhd::create_child_vhds()` creates a differencing child VHD, then
  `resolve_variant(config, EightySixBox)` locates 86Box and launches with
  `86Box --vmpath <game_dir> --config <adapted.cfg> --noconfirm`.
- No `.cfg` found → **DOSBox-X path**: the original conf's `[autoexec]` section looks like
  `vhdmake -f -l <parent>.vhd <target>.vhd` followed by `IMGMOUNT`/`BOOT` commands.
  `dosbox_conf::adapt_conf_win9x()` rewrites the conf (forcing Win9x-specific overrides, e.g.
  vmemsize for the S3 Trio driver), `vhd::preexecute_vhdmake()` copies the parent VHD to the child
  path on the host and comments out (`REM`) the conf's own `vhdmake` line — DOSBox-X's built-in
  vhdmake produces broken parent-locator paths on Linux — then `resolve_variant(config, DosboxX)`
  launches with `dosbox-x -conf <adapted.conf>`.

`prepare_game()` performs this detection and returns the chosen `emulator_variant` on
`PreparedGame`. Both the CLI (`cli/run.rs`) and TUI (`tui/app.rs`) resolve the actual emulator
*after* `prepare_game()` via `resolve_variant`, rather than relying on the earlier
`resolve_for_platform` pre-check (which only fail-fasts and falls back to DOSBox-X when 86Box is
entirely absent).

### Child VHD Creation

`vhd::create_child_vhds` / `vhd::preexecute_vhdmake` both attempt `qemu-img create -f vpc -b
<parent> -F vpc <child>` first, but this always fails — QEMU's `vpc` (VHD) format driver does not
support backing files. In practice every child VHD write goes through `copy_or_reflink(parent,
child)`: an opportunistic, platform-specific CoW clone — Linux shells out to `cp --reflink=auto
--sparse=always` (near-instant on btrfs/XFS-reflink), macOS shells out to `cp -c` (`clonefile(2)`,
near-instant on APFS) since BSD `cp` has no `--reflink` flag — falling back to a full
`std::fs::copy` (~350-450 MB) only on filesystems without CoW support (e.g. ext4). This runs on
every launch (each session starts from a clean parent slate).
Every child-VHD write is preceded by `ensure_within(base_dir, dest)` — a canonicalize +
`starts_with` bounds check independent of the upstream config sanitizer.

### 86Box Config Adaptation (Play.cfg)

INI-style config with hardware sections ([General], [Machine], [Video], [Hard disks], [Floppy and
CD-ROM drives]). Path-bearing keys (`hdd_NN_fn`, `cdrom_NN_image_path`, `fdd_NN_fn`, `mo_NN_fn`,
`zip_NN_fn`, plus any other key whose value looks path-like — a fail-closed backstop) are rewritten
by `eighty_six_box_conf.rs` via the shared `path_sanitizer::confine` primitive (see patterns.md
"Shared Path Confinement"):
- Bare VHD names (e.g. `W98-C.vhd`) are left as-is (passthrough) — the child VHD is created at
  `<game_dir>/<bare_name>` by `vhd::create_child_vhds()`, and 86Box resolves it via `--vmpath`.
- Everything else — relative paths (with or without leading `../` traversal), absolute paths,
  drive-letter paths, and UNC paths — is unconditionally confined under the cached game dir:
  `rewrite_value` returns `cached_dir.join(<validated path components>)`, never a raw or blanked
  string. Leading `../` traversal lands relative to `cached_dir`; interior traversal, absolute, and
  rooted forms are neutralized to `cached_dir` itself.
- Backslashes are normalized to forward slashes; parent VHD name matching is case-insensitive.

Launch: `86Box --vmpath <dir> --config <file> --noconfirm [--fullscreen]`.

### Emulator Resolution & Discovery

- `DosboxVariant` enum: `DosboxX`, `Staging`, `Classic` (DOS/Win3x), `EightySixBox` (Win9x).
- `resolve_for_platform(config, platform)` — pre-check/fail-fast: Win9x prefers 86Box, falls back
  to DOSBox-X if 86Box isn't found; DOS/Win3x delegate to `resolve()`.
- `resolve_variant(config, variant)` — post-`prepare_game` resolution for the specific detected
  emulator; `EightySixBox` checks the explicit `eighty_six_box_path` config then auto-discovers,
  any DOSBox variant delegates to `resolve()` (DosboxX > Staging > Classic).
- 86Box auto-discovery is implemented in all five resolver modules: `native.rs` (PATH, all
  platforms), `flatpak.rs` (`net._86box._86Box`), `snap.rs`, `macos.rs` (.app bundle + Homebrew),
  and `windows.rs` (Program Files).
- Launch error messages use `dosbox.variant`'s `Display` impl to name the actual emulator (86Box,
  DOSBox-X, etc.) rather than hardcoding "DOSBox".

## Cache Management

`CacheManager::clear_bases()` / `bases_size()` (cache.rs) remove/measure the shared base
directories `win31-base` and `win9x-base`, exposed via `eisodos cache clear-bases`
(`CacheCommand::ClearBases`). This is separate from the per-game `cache clear`/`remove` operations
and lets users reclaim the ~2 GB Win9x parent-VHD base and the Win3.1 base.
