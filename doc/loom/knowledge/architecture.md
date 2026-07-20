# Architecture

> High-level component relationships, data flow, and module dependencies.
> This file is append-only - agents add discoveries, never delete.

(Add architecture diagrams and component relationships as you discover them)

## Workspace Layout

```text
eisodos/
├── Cargo.toml                    # Workspace root (members: eisodos-core, eisodos)
├── crates/
│   ├── eisodos-core/             # Library crate — all business logic
│   │   └── src/
│   │       ├── lib.rs            # Module declarations, EisodosError, re-exports
│   │       ├── catalog/
│   │       │   ├── mod.rs        # Re-exports Game
│   │       │   ├── game.rs       # Game struct (all LaunchBox fields)
│   │       │   ├── parser.rs     # quick-xml + serde XML parsing
│   │       │   └── index.rs      # Cached index + nucleo fuzzy search
│   │       ├── resolver/
│   │       │   ├── mod.rs        # DosboxVariant, ResolvedDosbox, orchestration
│   │       │   ├── native.rs     # PATH lookup
│   │       │   ├── flatpak.rs    # flatpak detection
│   │       │   ├── snap.rs       # snap detection
│   │       │   └── macos.rs      # .app bundles, Homebrew (cfg macos)
│   │       ├── runner/
│   │       │   ├── mod.rs        # run_game lifecycle
│   │       │   ├── copy.rs       # Copy/extract game to cache
│   │       │   ├── dosbox_conf.rs # Adapt mount paths
│   │       │   └── launch.rs     # Spawn DOSBox process
│   │       ├── cache.rs          # CacheManager — list, remove, clear, sizes
│   │       └── config.rs         # EisodosConfig — TOML, XDG paths
│   └── eisodos/                  # Binary crate (CLI + TUI)
│       └── src/
│           ├── main.rs           # Clap dispatch: no subcommand → TUI
│           ├── cli/              # Subcommand handlers
│           └── tui/              # Ratatui TUI interface
```

## Data Flow

1. User runs `eisodos` → main.rs loads config, dispatches to TUI or CLI handler
2. Catalog: XML source → parser → Vec<Game> → GameIndex (bincode cached)
3. Search: query → nucleo-matcher fuzzy match → ranked results
4. Launch: resolve DOSBox → copy game to cache → adapt dosbox.conf paths → spawn DOSBox
5. Cache: games stored at `<cache_dir>/games/<game_id>/`

## Module Dependencies

- `eisodos` (binary) depends on `eisodos-core` (library)
- `catalog` depends on: quick-xml, serde, nucleo-matcher, bincode
- `resolver` depends on: std::process (which, flatpak, snap commands)
- `runner` depends on: catalog::Game, config, cache, resolver
- `config` depends on: directories (XDG), toml, serde
- `cache` depends on: config, walkdir

## Crate Layout

- Root: Cargo.toml workspace with resolver = 2
- crates/eisodos-core: Library - catalog (parser, index, game), resolver (native, flatpak, snap, macos), runner (copy, dosbox_conf, launch), cache, config
- crates/eisodos: Binary - cli (list, run, info, cache, config, scan, resolve), tui (app, input, ui), main.rs

## Key Dependencies

- quick-xml 0.39 (XML parsing), bincode 2 (index caching), nucleo-matcher 0.3 (fuzzy search)
- ratatui 0.30 + crossterm 0.29 (TUI), clap 4 (CLI), thiserror 2 + anyhow 1 (errors)
- zip 7.4 (game extraction), walkdir 2.5 (directory traversal), toml 0.9 (config)

## Data Flow

1. LaunchBox XML -> parser -> Vec<Game> -> GameIndex (cached as bincode)
2. Config (TOML) -> EisodosConfig with XDG-compliant paths via directories crate
3. Resolver discovers DOSBox installations via native/flatpak/snap/macos probes
4. Runner: copy game to cache -> adapt dosbox.conf paths -> launch DOSBox process

## eXoDOS Distribution Structure (from /mnt/exodos)

The eXoDOS distribution has this layout:

```
<exodos_root>/
  Content/
    XODOSMetadata.zip     <- Contains xml/all/MS-DOS.xml (37MB LaunchBox catalog)
    !DOSmetadata.zip      <- Contains eXo/eXoDOS/!dos/<game>/{dosbox.conf, *.bat}
    LaunchBox.zip         <- LaunchBox app (Windows)
  eXo/
    eXoDOS/
      <game>.zip files    <- Actual game data archives (7600+ games)
    util/
```

### Key File Locations

- **Game catalog XML**: Inside `Content/XODOSMetadata.zip` at `xml/all/MS-DOS.xml`
- **Game metadata (dosbox.conf)**: Inside `Content/!DOSmetadata.zip` at `eXo/eXoDOS/!dos/<game_folder>/dosbox.conf`
- **Game data zips**: At `eXo/eXoDOS/<game_name>.zip`

### XML Structure

The LaunchBox XML has <Game> entries with:

- `<RootFolder>eXo\eXoDOS\!dos\captlsm</RootFolder>` (Windows backslash paths, relative to root)
- `<ApplicationPath>eXo\eXoDOS\!dos\captlsm\Capitalism (1995).bat</ApplicationPath>`
- `<ID>` is a UUID like `0a84694c-91f2-40bb-921f-c9f276fedb30`
- Fields not in our parser: Rating (text), StarRatingFloat, CommunityStarRatingTotalVotes, DateAdded, DateModified, Source, Installed, ConfigurationPath, etc.

### CRITICAL: source_path Inconsistency (Must Fix)

Current code uses `source_path` for TWO incompatible purposes:

1. **As XML file path**: `parse_launchbox_xml(&config.source_path)` in list/run/info/scan
2. **As root directory**: `config.source_path.join("eXo/eXoDOS/!dos")` in runner/copy.rs

The runner ALSO hardcodes `eXo/eXoDOS/!dos` but the XML's RootFolder already contains this path prefix. Fix: use `game.root_folder` directly instead of hardcoding.

### Setup Steps Required

1. Extract `Content/XODOSMetadata.zip` -> get `xml/all/MS-DOS.xml`
2. Extract `Content/!DOSmetadata.zip` -> get game dosbox.conf files at `eXo/eXoDOS/!dos/`
3. Game data zips at `eXo/eXoDOS/` are extracted on-demand by eisodos runner

### Future Work: source_path Fix

- Split into `xml_path` (path to MS-DOS.xml) and `games_root` (path to eXoDOS root)
- OR: make `source_path` the eXoDOS root and auto-discover XML at known locations
- Use `game.root_folder` from XML instead of hardcoding `eXo/eXoDOS/!dos`

## eXoDOS v6 Game Data Structure

### Directory Layout

```
<exodos_root>/
  Content/
    XODOSMetadata.zip           <- XML catalog at xml/all/MS-DOS.xml
    !DOSmetadata.zip            <- Per-game metadata (dosbox.conf, .bat files)
  eXo/
    eXoDOS/
      *.zip                     <- Individual game data archives
```

### Game Data Archives

- Game data stored as `{bat_stem}.zip` (e.g., "Legend of Kyrandia Book 1 (1992).zip")
- The `bat_stem` comes from `<ApplicationPath>` XML field: `eXo\eXoDOS\!dos\Legend of Kyrandia Book 1 (1992)\Legend of Kyrandia Book 1 (1992).bat` → bat_stem is "Legend of Kyrandia Book 1 (1992)"
- Inside the zip: game files are in a subdirectory like `kyra1/` which becomes the DOSBox mount target

### Metadata Structure

- `!DOSmetadata.zip` contains metadata organized by `root_folder` paths
- Each game has: dosbox.conf, .bat launcher, sometimes extras/docs
- dosbox.conf uses Windows-style relative paths (e.g., `.\eXoDOS\kyra1`)

## Configuration Evolution

### source_path Disambiguation

- Added `games_root` config field to disambiguate from XML path
- `resolved_games_root()` falls back to `source_path` if it's a directory
- Auto-discovery: `resolve_xml_path()` finds XML from:
  1. Direct path if it's a file
  2. Extracted XML in standard locations
  3. XML cached from previous extraction
  4. Extract from `XODOSMetadata.zip` if found

### Cache Structure

- Game metadata: `{cache_dir}/games/{game_id}/` (dosbox.conf, .bat files)
- Game data: `{cache_dir}/games/{game_id}/eXoDOS/` (actual game files)
- The subdirectory structure ensures dosbox.conf relative paths like `.\eXoDOS\kyra1` resolve correctly

## Multi-Version Game Handling

### Separate Versions in XML

- Different game versions (e.g., King's Quest I: PCjr, EGA, SCI, 2001) appear as separate `<Game>` entries in LaunchBox XML
- Each version has unique `<ID>`, `<Title>`, `<ApplicationPath>`, and `<RootFolder>`
- eisodos displays all versions as separate entries in game list
- Users can search and launch any version independently

### Single-Entry Games with Internal Variants

- Some games have one XML entry but multiple variants selectable within DOSBox (e.g., Heart of China with Sound Blaster vs. MT-32 audio)
- Launcher bat file or DOSBox menu handles variant selection
- eisodos launches the game; user chooses variant interactively

### AlternateName Metadata

- XML contains 8,826 `<AlternateName>` entries
- These are metadata labels (alternative titles, regional names) NOT separate playable versions
- Only 1 `<AdditionalApplication>` entry exists (a utility, not a game variant)
- AlternateNames do not require special handling in launcher

## eXoWin3x Distribution Structure

The eXoWin3x collection mirrors eXoDOS with Windows 3.x games (1,140 titles):

```
<exowin3x_root>/
  Content/
    XOWin3xMetadata.zip       <- LaunchBox XML at xml/Windows 3x.xml
    !Win3Xmetadata.zip        <- Per-game metadata: eXo/eXoWin3x/!win3x/<game>/{dosbox.conf, *.bat}
  eXo/
    eXoWin3x/
      *.zip                   <- Individual game data archives (bat_stem.zip)
```

### Key Differences from eXoDOS

| Aspect                 | eXoDOS                      | eXoWin3x                                |
| ---------------------- | --------------------------- | --------------------------------------- |
| XML catalog            | `xml/all/MS-DOS.xml`        | `xml/Windows 3x.xml`                    |
| XML zip archive        | `Content/XODOSMetadata.zip` | `Content/XOWin3xMetadata.zip`           |
| Metadata zip           | `Content/!DOSmetadata.zip`  | `Content/!Win3Xmetadata.zip`            |
| Game data dir          | `eXo/eXoDOS/`               | `eXo/eXoWin3x/`                         |
| Metadata path          | `eXo/eXoDOS/!dos/<game>/`   | `eXo/eXoWin3x/!win3x/<game>/`           |
| Platform tag           | `MS-DOS`                    | `Windows 3x`                            |
| Launch pattern         | Direct DOS execution        | `win runexit <app>` (boots Windows 3.1) |
| Game count             | 7,600+                      | 1,140                                   |
| Data extraction subdir | `eXoDOS/` under cache       | `eXoWin3x/` under cache                 |

### XML Format

Identical LaunchBox XML format with Platform field = "Windows 3x":

- `<ApplicationPath>eXo\eXoWin3X\!win3x\MSEnt3\Microsoft Entertainment Pack 3 (1991).bat</ApplicationPath>`
- `<RootFolder>eXo\eXoWin3X\!win3x\MSEnt3</RootFolder>`
- `<Platform>Windows 3x</Platform>`

### Game Launch Mechanism

Win3x games use DOSBox with Windows 3.1 installed inside the game directory:

```ini
[autoexec]
mount c .\eXoWin3x\3DUP
c:
win runexit AUTORUN
exit
```

Each game zip contains a FULL Windows 3.1 installation (~243 files in WINDOWS/) plus game data.
The `runexit` utility auto-exits Windows when the game quits.

## Shared Win3.1 Base — Hardlink Optimization

Each Win3x game zip duplicates the core Windows 3.1 files (~10MB). Strategy:

1. **Cache base once**: Extract Win3.1 base from first game to `{cache_dir}/win31-base/`
   Files: WINDOWS/ directory + CONFIG.SYS + AUTOEXEC.BAT
2. **Extract game normally**: Each game cached to `{cache_dir}/games/{game_id}/` as usual
3. **Replace duplicates with hardlinks**: After extraction, scan WINDOWS/ directory -
   replace files matching the base (same name + same size) with hardlinks
4. **Game-specific files remain real**: WIN.INI, .GRP files, drivers, game data stay as real files
5. **Result**: Each cached game is a complete isolated C: drive sharing disk blocks for common files

Hardlink fallback: silently skip on cross-device or permission errors (e.g., if cache is on
different filesystem than base, or filesystem doesn't support hardlinks).

## Hardcoded Paths Requiring Parameterization

Current eXoDOS-specific hardcodings that need CollectionSource abstraction:

### catalog/mod.rs (XML resolution)

- Line 31: `"xml/all/MS-DOS.xml"` — extracted XML check path
- Line 37: `"xml".join("MS-DOS.xml")` — cached XML path
- Line 43: `"Content/XODOSMetadata.zip"` — source metadata archive
- Line 68: `"xml/all/MS-DOS.xml"` — zip entry name to extract

### runner/copy.rs (game extraction)

- Line 100: `dest.join("eXoDOS")` — game data extraction check
- Line 123: `"Content/!DOSmetadata.zip"` — metadata zip path
- Line 201: `games_root.join("eXo/eXoDOS")` — game data zip directory
- Line 207: `dest.join("eXoDOS")` — extraction destination subdir

### catalog/game.rs (defaults)

- Line 25: `"MS-DOS".to_string()` — default platform (will become Platform::Dos enum)

### Architecture Decision: CollectionSource Pattern

All hardcoded paths are encapsulated in `CollectionSource` struct with factory methods:

- `CollectionSource::exodos()` — all eXoDOS-specific paths
- `CollectionSource::win3x()` — all eXoWin3x-specific paths
- `Platform::collection_source()` — derive from Platform enum

## eXoWin3x Support

eisodos supports both eXoDOS and eXoWin3x collections. The Platform enum (Dos, Win3x) and CollectionSource struct centralize all collection-specific constants. Config has win3x_source_path for the Win3x root. Multi-XML catalog loading merges both sources into a single GameIndex.

Win3x games share a common Windows 3.1 base (WINDOWS directory, CONFIG.SYS, AUTOEXEC.BAT) extracted once to cache_dir/win31-base and hardlinked into each game's cache for disk space savings.

Key files: catalog/game.rs (Platform, CollectionSource), config.rs (load_index, resolved_win3x_root), runner/mod.rs (resolved_root_for_platform, prepare_game with win31 base), runner/copy.rs (ensure_win31_base, apply_win31_hardlinks).

## eXoWin9x Distribution Structure

The eXoWin9x collection adds 635+ Windows 9x games (1994-1996 volumes) using a VHD parent/child differencing architecture:

```
<win9x_root>/
  Content/
    !Win9Xmetadata.zip        <- Per-game: Play.conf, Install.bat, <game>.bat
    XOWin9xMetadata.zip       <- LaunchBox XML at xml/all/1994-1996.9x
  eXo/
    util/
      utilWin9x.zip           <- Contains EXTWin9x.zip (parent VHDs + emulators)
    emulators/                <- Only if Windows setup was run
      dosbox/x98/parent/      <- Shared parent VHDs (pre-extracted)
    eXoWin9x/
      1994/<Game>.zip         <- Year-based subdirs; each zip: <Game>.vhd + media
      1995/<Game>.zip
      1996/<Game>.zip
      !win9x/                 <- Extracted metadata destination
        <YEAR>/<Game>/Play.conf, Install.bat, <Game>.bat
```

### VHD Parent/Child Differencing Architecture

7 shared parent VHDs (~2.1 GB total) contain Windows 9x OS installations. Per-game VHDs (~6-19 MB) hold only game-specific data on D: drive.

At runtime, DOSBox-X's `vhdmake -f -l` creates a temporary differencing child from the parent VHD. The `-f` flag force-overwrites, so each session starts with a clean OS slate. The child is discarded after exit.

**Parent VHDs** (source: `eXo/util/utilWin9x.zip` → `EXTWin9x.zip` → `emulators/dosbox/x98/parent/`):

| Parent VHD         | Games | Size   | Purpose                   |
| ------------------ | ----- | ------ | ------------------------- |
| `W98-C.vhd`        | 544   | 378 MB | Standard Windows 98       |
| `W98-C-Net.vhd`    | 59    | 376 MB | Win98 + networking        |
| `win98Jap.vhd`     | 20    | 448 MB | Japanese Windows 98       |
| `W98-C-Net2.vhd`   | 8     | 374 MB | Network variant 2         |
| `Win95DX8.vhd`     | 3     | 252 MB | Windows 95 + DirectX 8    |
| `Win98Chinese.vhd` | 1     | 260 MB | Chinese Windows 98        |
| `W95-C.vhd`        | 1     | -      | Windows 95 target variant |

### Play.conf Autoexec Pattern

Every Win9x game's `[autoexec]` section follows:

```
vhdmake -f -l .\emulators\dosbox\x98\parent\<PARENT>.vhd .\emulators\dosbox\x98\<TARGET>.vhd
IMGMOUNT c .\emulators\dosbox\x98\<TARGET>.vhd
IMGMOUNT d ".\eXoWin9x\<YEAR>\<Game>\<Game>.vhd"
IMGMOUNT e <media_path> -t cdrom -ide 2m
BOOT -l c
```

Play.conf is ~96KB (full DOSBox-X config). E: drive media: 324 CUE/BIN, 143 ISO, 132 ZIP, ~20 multi-disc CUE.

### Key Differences from eXoDOS/eXoWin3x

| Aspect             | eXoDOS                    | eXoWin3x                       | eXoWin9x                             |
| ------------------ | ------------------------- | ------------------------------ | ------------------------------------ |
| XML catalog        | `xml/all/MS-DOS.xml`      | `xml/Windows 3x.xml`           | `xml/all/1994-1996.9x` (.9x ext)     |
| Metadata zip       | `!DOSmetadata.zip`        | `!Win3Xmetadata.zip`           | `!Win9Xmetadata.zip`                 |
| XML zip            | `XODOSMetadata.zip`       | `XOWin3xMetadata.zip`          | `XOWin9xMetadata.zip`                |
| Game data layout   | `eXo/eXoDOS/<stem>.zip`   | `eXo/eXoWin3x/<stem>.zip`      | `eXo/eXoWin9x/<YEAR>/<Game>.zip`     |
| Config file        | `dosbox.conf`             | `dosbox.conf`                  | `Play.conf` (~96KB DOSBox-X)         |
| Platform tag       | `MS-DOS`                  | `Windows 3x`                   | `Windows 9x`                         |
| Metadata prefix    | `eXo/eXoDOS/!dos/<game>/` | `eXo/eXoWin3x/!win3x/<game>/`  | `eXo/eXoWin9x/!win9x/<YEAR>/<game>/` |
| Space optimization | N/A                       | Shared Win3.1 base + hardlinks | Shared parent VHD hardlinks          |
| Autoexec commands  | MOUNT/IMGMOUNT            | MOUNT/IMGMOUNT                 | vhdmake + IMGMOUNT + BOOT            |

### Disk Space Strategy for eisodos

- Extract parent VHDs once to `{cache_dir}/win9x-base/parent/` (~2.1 GB)
- Hardlink parent VHDs into each game's `emulators/dosbox/x98/parent/` (zero extra space)
- Create `emulators/dosbox/x98/` for runtime child VHD (created by vhdmake at launch)
- Per-game VHD + media extracted normally (~6-50 MB per game)
- Same pattern as Win3x ensure_win31_base + apply_win31_hardlinks

### Extension Points for Win9x Support

Key files requiring modification:

- catalog/game.rs: Platform::Win9x variant, CollectionSource::win9x() factory
- config.rs: win9x_source_path field, resolved_win9x_root(), load_index() Win9x source
- runner/copy.rs: ensure_win9x_parents() (nested zip extraction), apply_win9x_parent_links(), year-based subdirectory search in extract_game_data_zip
- runner/dosbox_conf.rs: Add VHDMAKE to rewrite_line() condition (existing rewrite_unquoted_mount handles path positions correctly)
- runner/mod.rs: resolved_root_for_platform Win9x routing, prepare_game parent VHD flow
- tui/app.rs: SETTINGS_FIELD_COUNT 5→6, Win9x source field, platform filter cycle
- cli/mod.rs: PlatformFilter::Win9x variant

## Win9x Integration (Final)

Win9x support is fully integrated across all crates:

### Platform Routing
- `Platform::Win9x` enum variant with `from_xml_str("Windows 9x")` and `Display` -> "Windows 9x"
- `CollectionSource::win9x()` centralizes all collection-specific paths (xml, metadata, game data)
- `EisodosConfig.win9x_source_path` with `resolved_win9x_root()` resolver

### Runner Pipeline
- `resolved_root_for_platform` routes Win9x to `config.resolved_win9x_root()`
- `prepare_game` calls `ensure_win9x_parents` (3-tier: cached -> pre-extracted -> nested zip)
- `apply_win9x_parent_links` hardlinks parent VHDs into game cache (with copy fallback)
- `extract_game_data_zip` searches year subdirectories for Win9x zips (backwards-compatible)
- `dosbox_conf::rewrite_line` handles VHDMAKE command (alongside MOUNT/IMGMOUNT)

### UI/CLI
- TUI: SETTINGS_FIELD_COUNT=6, Win9x at index 2, platform filter cycle includes Win9x
- CLI: PlatformFilter::Win9x variant with `--platform win9x` option

### Key Constants (copy.rs)
- `WIN9X_BASE_DIR` = "win9x-base" (cache directory)
- `WIN9X_VHD_PARENT_SUBPATH` = "emulators/dosbox/x98/parent" (VHD parent images)
- `WIN9X_VHD_RUNTIME_SUBPATH` = "emulators/dosbox/x98" (runtime child VHD)

## 86Box Emulator for Win9x Games

### Correction: Win9x Uses 86Box, NOT DOSBox-X

The eXoWin9x collection uses **86Box** (a hardware-level PC emulator), not DOSBox-X. 86Box provides cycle-accurate x86 hardware emulation needed for Windows 9x compatibility.

Evidence: Game batch files reference util/9xlaunch86Box.bat, and game metadata contains Play.cfg (86Box INI format) instead of Play.conf (DOSBox format).

### 86Box Config Format (Play.cfg)

INI-style configuration with hardware sections:

- [General] — UUID, host CPU settings
- [Machine] — CPU family, machine type, memory size
- [Video] — Graphics card (e.g., voodoo3_3k_agp)
- [Hard disks] — VHD disk image paths (hdd_NN_fn keys)
- [Floppy and CD-ROM drives] — CD/floppy image paths

Path-bearing keys that need rewriting:
- hdd_NN_fn — VHD image paths (bare name for parent, relative for game)
- cdrom_NN_image_path — CD-ROM image paths (relative)
- fdd_NN_fn — Floppy image paths (if present)

### 86Box CLI

86Box --vmpath dir --config file [--noconfirm] [--fullscreen]

- --vmpath / -P: VM working directory (equivalent to DOSBox current_dir)
- --config / -C: Config file path
- --noconfirm / -N: Skip quit confirmation dialog
- --fullscreen / -F: Start in fullscreen

### 86Box Path Rewriting Strategy

Play.cfg paths are relative to original collection location. After cache extraction:

| Original Path | Type | Rewritten To |
| --- | --- | --- |
| W98-C.vhd (bare name) | Parent VHD | emulators/dosbox/x98/parent/W98-C.vhd |
| relative-path eXoWin9x/YEAR/Game/game.vhd | Game VHD | eXoWin9x/YEAR/Game/game.vhd |
| relative-path eXoWin9x/YEAR/Game/cd.cue | CD image | eXoWin9x/YEAR/Game/cd.cue |

Relative paths use parent-dir traversal (dot-dot) which gets stripped to produce paths relative to cached game directory (which becomes --vmpath).

### 86Box Launch Flow (vs DOSBox)

| Aspect | DOSBox (DOS/Win3x) | 86Box (Win9x) |
| --- | --- | --- |
| Config file | dosbox.conf / dosbox_adapted.conf | Play.cfg / 86box_adapted.cfg |
| Config format | DOSBox conf (sections + autoexec) | INI (hardware sections) |
| Path rewriting | Mount/imgmount commands in [autoexec] | Key=value pairs in [Hard disks] etc. |
| Launch args | -conf file | --vmpath dir --config file --noconfirm |
| Working dir | Set as current_dir | Passed via --vmpath |
| Boot mechanism | autoexec commands or BOOT | Hardware emulation boots from VHD |

### Emulator Architecture (Updated)

- DOSBox variants (DosboxX, Staging, Classic): For MS-DOS and Windows 3.x games
- 86Box (EightySixBox): For Windows 9x games — hardware-accurate PC emulator
- Platform dispatch: resolve_for_platform(config, platform) routes Win9x to 86Box, DOS/Win3x to DOSBox
- The VHD parent infrastructure in runner/copy.rs is shared (parent VHD hardlinks work for both emulators)

NOTE: copy.rs comments corrected from "DOSBox-X" to clarify both emulators are supported.

## Mixed Emulator Routing (Win9x)

The eXoWin9x collection uses TWO emulators: 86Box (.cfg files) and DOSBox-X (.conf files).

### Config-Type Detection (runner/mod.rs)
`prepare_game()` detects emulator from config file type:
- `find_cfg_file()` succeeds → 86Box path (adapt_cfg + create_child_vhds)
- `find_cfg_file()` fails → DOSBox-X path (adapt_conf)

`PreparedGame` now includes `emulator_variant: DosboxVariant` field.

### Variant-Specific Resolution (resolver/mod.rs)
`resolve_variant(config, variant)` resolves exact emulator after config detection:
- `EightySixBox` → check explicit config, auto-discover 86Box
- DOSBox variants → delegate to `resolve()`

### Child VHD Creation (runner/vhd.rs)
New module. Creates differencing child VHDs before 86Box launch:
- Strategy: qemu-img (fast, ~4KB) → fs::copy fallback (~500MB)
- All known children map to W98-P.vhd parent at `emulators/86Box98/parent/`

### Dual Parent VHD Infrastructure (runner/copy.rs)
- DOSBox-X parents: `emulators/dosbox/x98/parent/` (existing constant)
- 86Box parents: `emulators/86Box98/parent/` (new constant)
- `extract_vhd_parents_from_zip()` now extracts both paths
- `ensure_win9x_parents()` checks/creates both parent directories
- `apply_86box_parent_links()` new function mirrors `apply_win9x_parent_links()`

### CLI/TUI Flow
Both now: pre-check → prepare_game → resolve_variant(detected variant) → launch

## Emulator-Agnostic Error Messages in Launch

Launch error messages in runner/launch.rs use dosbox.variant (which implements Display) to show the correct emulator name (86Box, DOSBox-X, etc.) instead of hardcoding DOSBox. This applies to spawn errors, wait errors, and exit status warnings.

## Code Review Findings (2026-07-20)

> The following correct or extend earlier entries based on a full review of the uncommitted Win9x mixed-emulator work.

### Correction: Child VHD "fast path" (qemu-img) is unreachable — copy always runs

Earlier notes (see patterns.md "Child VHD Creation (vhd.rs)" and the "Mixed Emulator Routing" section above) describe child VHD creation as "qemu-img (fast, ~4KB) → fs::copy fallback (~500MB)", implying qemu-img is the normal path. In practice it is the reverse:

- `try_qemu_img` (runner/vhd.rs:84-95) runs `qemu-img create -f vpc -b <parent> -F vpc <child>`. QEMU's `vpc` (VHD) format driver does **not support backing files** — this fails with "Backing file not supported for file format 'vpc'" on standard qemu-img builds (observed with qemu-img 8.2.x). So `try_qemu_img` effectively always returns false.
- Result: `create_child_vhds` (vhd.rs:29-74) always falls through to a full `fs::copy` of the parent VHD (~350-450 MB per the parent-VHD size table above).
- The DOSBox-X Win9x path (`preexecute_vhdmake`, vhd.rs:124-170) never attempts qemu-img at all — it is an unconditional `fs::copy`.
- Both `create_child_vhds` and `preexecute_vhdmake` run on **every launch** (fresh-slate-per-session design), so every Win9x launch performs a full multi-hundred-MB copy. This is the real cost model — do not treat the copy branch as a rare fallback.

### Correction: DOSBox-X Win9x launch uses adapt_conf_win9x + preexecute_vhdmake

The DOSBox-X branch of the Win9x pipeline (runner/mod.rs:181-217) is:

1. `find_cfg_file()` fails (no 86Box `.cfg`)
2. `dosbox_conf::adapt_conf_win9x()` — a distinct function from `adapt_conf()` that forces Win9x-specific overrides (e.g. vmemsize for the S3 Trio driver)
3. `vhd::preexecute_vhdmake()` — copies the parent VHD to the child path on the host filesystem and comments out (`REM`) the `vhdmake` lines so DOSBox-X does not re-run them (DOSBox-X's native vhdmake produces broken Windows-style parent-locator paths on Linux)
4. `resolve_variant(config, DosboxX)` → launch

### 86Box binary discovery coverage (asymmetric)

86Box auto-discovery exists only in:

- `resolver/native.rs` — PATH lookup for "86Box"/"86box" (compiled on all platforms)
- `resolver/flatpak.rs` — `net._86box._86Box`

`resolver/snap.rs`, `resolver/macos.rs`, and `resolver/windows.rs` have **no** 86Box entry. On macOS and Windows (both listed target platforms), users must set `eighty_six_box_path` explicitly or have 86Box on PATH. Known limitation — see concerns.md.

### Cache base management (clear-bases)

`CacheManager::clear_bases()` and `bases_size()` (cache.rs:117,128) remove/measure the shared base directories `win31-base` and `win9x-base`. Exposed via the CLI `eisodos cache clear-bases` subcommand (`CacheCommand::ClearBases`, cli/cache.rs:85), which reports the reclaimable size, confirm-prompts, then deletes both shared bases. This complements the per-game `cache clear`/`remove` operations and lets users reclaim the ~2 GB Win9x parent-VHD base and the Win3.1 base.
