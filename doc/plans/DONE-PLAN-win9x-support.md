# Plan: eXoWin9x Support

## Context

eisodos already supports eXoDOS (7,600+ DOS games) and eXoWin3x (1,140 Windows 3.x games). The eXoWin9x collection adds 635+ Windows 9x games (1994-1996 volumes). eXoWin9x differs significantly from prior collections:

- Games boot from **VHD images** via DOSBox-X's Win9x boot mode
- A **parent/child VHD differencing architecture** keeps disk usage minimal — 7 shared parent VHDs (~2.1 GB) contain the Windows 9x OS installations, while per-game VHDs (~6-19 MB) hold only game-specific data
- At launch, DOSBox-X's `vhdmake -f -l` command creates a temporary differencing child from the parent, giving each session a clean OS slate
- Games are organized in **year-based subdirectories** and use `Play.conf` (~96KB DOSBox-X config) instead of `dosbox.conf`

## Goals

- Parse eXoWin9x XML catalog (635+ games) and display alongside eXoDOS/eXoWin3x
- Cache Win9x games locally with existing mechanisms
- Extract and cache shared parent VHDs once (from nested `utilWin9x.zip` → `EXTWin9x.zip`)
- Hardlink parent VHDs into per-game cache dirs (same pattern as Win3x shared base)
- Handle year-based subdirectory structure for game data zips
- Handle `vhdmake` + VHD IMGMOUNT path rewriting in Play.conf
- Platform filtering in TUI (P key cycle) and CLI (--platform flag)
- Separate source directory configuration for eXoWin9x

## VHD Parent/Child Architecture

Every Win9x game's `[autoexec]` section follows this pattern:

```
vhdmake -f -l .\emulators\dosbox\x98\parent\<PARENT>.vhd .\emulators\dosbox\x98\<TARGET>.vhd
IMGMOUNT c .\emulators\dosbox\x98\<TARGET>.vhd
IMGMOUNT d ".\eXoWin9x\<YEAR>\<Game>\<Game>.vhd"
IMGMOUNT e <media_path> -t cdrom -ide 2m    (or MOUNT e for zips)
BOOT -l c
```

**Parent VHDs** (7 unique, shared across all games):

| Parent VHD | Games | Size | Purpose |
|---|---|---|---|
| `W98-C.vhd` | 544 | 378 MB | Standard Windows 98 |
| `W98-C-Net.vhd` | 59 | 376 MB | Win98 + networking |
| `win98Jap.vhd` | 20 | 448 MB | Japanese Windows 98 |
| `W98-C-Net2.vhd` | 8 | 374 MB | Network variant 2 |
| `Win95DX8.vhd` | 3 | 252 MB | Windows 95 + DirectX 8 |
| `Win98Chinese.vhd` | 1 | 260 MB | Chinese Windows 98 |

**Source:** Parent VHDs live inside `eXo/util/utilWin9x.zip` → `EXTWin9x.zip` → `emulators/dosbox/x98/parent/`. If the collection has been set up on Windows, they may also exist pre-extracted at `eXo/emulators/dosbox/x98/parent/`.

**How it works at runtime:**
1. `vhdmake -f -l parent target` — DOSBox-X built-in creates a fresh differencing child VHD
2. `IMGMOUNT c target` — mounts the child as C: (boots Windows 9x from it)
3. `IMGMOUNT d game.vhd` — mounts the per-game VHD as D: (game data)
4. `BOOT -l c` — boots from C:

The `-f` flag means force-overwrite: child VHD is recreated fresh each launch (clean OS slate).

**Disk space strategy for eisodos:**
- Extract parent VHDs once to `~/.cache/eisodos/win9x-base/parent/` (~2.1 GB total)
- Hardlink parent VHDs into each game's cache dir at `emulators/dosbox/x98/parent/` (zero extra space)
- Create `emulators/dosbox/x98/` directory for the runtime child VHD (created by `vhdmake` at launch)
- Per-game VHD + media extracted normally (~6-50 MB per game)

This matches stock eXoWin9x disk usage — no bloat.

## Key Differences from eXoDOS/eXoWin3x

| Aspect | eXoDOS | eXoWin3x | eXoWin9x |
|---|---|---|---|
| XML catalog | `xml/all/MS-DOS.xml` | `xml/Windows 3x.xml` | `xml/all/1994-1996.9x` |
| Metadata zip | `Content/!DOSmetadata.zip` | `Content/!Win3Xmetadata.zip` | `Content/!Win9Xmetadata.zip` |
| XML zip | `Content/XODOSMetadata.zip` | `Content/XOWin3xMetadata.zip` | `Content/XOWin9xMetadata.zip` |
| Game data layout | `eXo/eXoDOS/<stem>.zip` | `eXo/eXoWin3x/<stem>.zip` | `eXo/eXoWin9x/<YEAR>/<Game>.zip` |
| Game zip contents | Raw game files | Raw game files + Win3.1 | VHD + media files |
| Config file | `dosbox.conf` | `dosbox.conf` | `Play.conf` (~96KB DOSBox-X config) |
| Platform tag | `MS-DOS` | `Windows 3x` | `Windows 9x` |
| Metadata prefix | `eXo/eXoDOS/!dos/<game>/` | `eXo/eXoWin3x/!win3x/<game>/` | `eXo/eXoWin9x/!win9x/<YEAR>/<game>/` |
| Space optimization | N/A | Shared Win3.1 base + hardlinks | Shared parent VHDs + hardlinks |
| Parent source | N/A | Any game zip (WINDOWS dir) | `utilWin9x.zip` → `EXTWin9x.zip` |
| Autoexec commands | MOUNT/IMGMOUNT | MOUNT/IMGMOUNT | **vhdmake** + IMGMOUNT + BOOT |

### eXoWin9x Collection Structure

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
      1994/<Game>.zip         <- Each contains: <Game>/<Game>.vhd + media
      1995/<Game>.zip
      1996/<Game>.zip
      !win9x/                 <- Extracted metadata destination
        1994/<Game>/Play.conf, Install.bat, <Game>.bat
        1995/<Game>/Play.conf, Install.bat, <Game>.bat
        1996/<Game>/Play.conf, Install.bat, <Game>.bat
```

### Architecture Decisions

1. **Platform enum** — Add `Win9x` variant (same pattern as Win3x)
2. **CollectionSource** — Add `win9x()` factory method
3. **Config** — Add `win9x_source_path: Option<PathBuf>`
4. **Year-based search** — Extend `extract_game_data_zip` to search subdirectories
5. **Parent VHD caching** — `ensure_win9x_parents()` extracts parents from nested zips to shared cache (analogous to `ensure_win31_base()`)
6. **Parent VHD hardlinking** — `apply_win9x_parent_links()` hardlinks parents into game cache dirs (analogous to `apply_win31_hardlinks()`)
7. **Play.conf adaptation** — Add `VHDMAKE` to `rewrite_line()` in `dosbox_conf.rs` (existing `rewrite_unquoted_mount` logic handles the path positions correctly)
8. **Unified GameIndex** — Loads all three XML catalogs into one searchable index

### Play.conf Path Rewriting Details

The existing `rewrite_line()` handles MOUNT/IMGMOUNT. For Win9x, we add `VHDMAKE`:

```
vhdmake -f -l .\emulators\dosbox\x98\parent/W98-C.vhd .\emulators\dosbox\x98\W98-C.vhd
```

Split by whitespace: `[vhdmake, -f, -l, .\emulators\..., .\emulators\...]`

The existing `rewrite_unquoted_mount()` checks `i >= 2 && starts_with(".\")` — positions 3 and 4 pass this check, and `-f`/`-l` are filtered by `!starts_with('-')`. So the rewriting logic already works; we just need to add `VHDMAKE` to the condition in `rewrite_line()`.

## Execution Diagram

```
[knowledge-bootstrap] --> [platform-and-catalog] --> [runner-tui-cli] --> [integration-verify]
```

All stages are sequential: `platform-and-catalog` creates `Platform::Win9x` and `CollectionSource::win9x()` that `runner-tui-cli` imports. Within each implementation stage, parallel subagents handle non-overlapping files.

---

## Stages

### 1. Knowledge Bootstrap

**Purpose:** Update knowledge base with eXoWin9x VHD architecture details.

**Tasks:**

- Run `loom knowledge check` to assess current coverage
- Update architecture.md with eXoWin9x structure:
  - VHD parent/child differencing architecture (7 parent VHDs, ~2.1 GB shared)
  - `vhdmake -f -l` DOSBox-X internal command creates runtime child VHDs
  - Year-based subdirectories under `eXo/eXoWin9x/`
  - Parent VHDs sourced from `utilWin9x.zip` → `EXTWin9x.zip`
  - XML catalog at `xml/all/1994-1996.9x` (.9x extension), Platform tag "Windows 9x"
  - Play.conf contains full DOSBox-X config + [autoexec] with vhdmake/IMGMOUNT/BOOT
  - Space optimization: shared parent hardlinks (same pattern as Win3x WINDOWS dir)

**Files:** `doc/loom/knowledge/**`

**Acceptance:** Knowledge files contain eXoWin9x VHD architecture documentation.

---

### 2. Platform and Catalog

**Purpose:** Add Win9x variant to Platform enum, CollectionSource, config, and catalog loading. This is the foundation stage 3 depends on.

**Dependencies:** knowledge-bootstrap

**Tasks (3 parallel subagents + main agent integration):**

_Subagent A - Platform + CollectionSource (game.rs):_

- Add `Win9x` variant to `Platform` enum with `#[serde(rename = "Windows 9x")]`
- Add `"Windows 9x" => Self::Win9x` to `Platform::from_xml_str()`
- Add `Self::Win9x => CollectionSource::win9x()` to `Platform::collection_source()`
- Add `Self::Win9x => write!(f, "Windows 9x")` to Display impl
- Add `CollectionSource::win9x()` factory:
  - `xml_filename: "xml/all/1994-1996.9x"`
  - `xml_zip_name: "Content/XOWin9xMetadata.zip"`
  - `metadata_zip_name: "Content/!Win9Xmetadata.zip"`
  - `game_data_prefix: "eXo/eXoWin9x"`
  - `data_extraction_subdir: "eXoWin9x"`

_Subagent B - Config + catalog loading (config.rs):_

- Add `win9x_source_path: Option<PathBuf>` to `EisodosConfig` with `#[serde(default)]`
- Add `resolved_win9x_root(&self) -> Option<&Path>` method (same pattern as `resolved_win3x_root`)
- Update `load_index()` to try Win9x source when `win9x_source_path` is configured
- Add `win9x_source_path: None` to Default impl and ALL test constructors

_Subagent C - Catalog XML resolution (catalog/mod.rs):_

- Verify `resolve_xml_path_for` handles `.9x` extension (no extension filtering exists)
- Verify `extract_xml_from_zip` handles `.9x` entry name (archive.by_name uses exact string)
- If any `.xml`-specific filtering exists, add `.9x` support

_Main agent:_ Fix compile errors across crates, run `cargo test`, `cargo clippy -- -D warnings`.

**Files:** `crates/eisodos-core/src/catalog/game.rs`, `crates/eisodos-core/src/config.rs`, `crates/eisodos-core/src/catalog/mod.rs`, `crates/eisodos-core/src/lib.rs`

**Acceptance:** `cargo test`, `cargo clippy -- -D warnings`

---

### 3. Runner, TUI & CLI

**Purpose:** Win9x-aware runner with parent VHD caching, year-based zip search, `vhdmake` path rewriting, TUI platform support, CLI platform filter. These touch completely non-overlapping files so they run as parallel subagents.

**Dependencies:** platform-and-catalog

**Tasks (5 parallel subagents + main agent):**

_Subagent A - Runner copy.rs (VHD parent caching + year-based zip search):_

Assignment: Add Win9x parent VHD management and year-based subdirectory search.
Files owned: `crates/eisodos-core/src/runner/copy.rs`
Files read-only: `crates/eisodos-core/src/catalog/game.rs`, `crates/eisodos-core/src/config.rs`

Tasks:

- Add `ensure_win9x_parents(cache_dir, games_root) -> Result<PathBuf, EisodosError>`:
  - Returns path to `{cache_dir}/win9x-base/` (analogous to `ensure_win31_base`)
  - Check if parent VHDs already cached at `{cache_dir}/win9x-base/parent/`
  - Try 1: Check for pre-extracted parents at `{games_root}/eXo/emulators/dosbox/x98/parent/`
    - If found, copy them to shared cache
  - Try 2: Extract from nested zips:
    - Open `{games_root}/eXo/util/utilWin9x.zip`
    - Extract `EXTWin9x.zip` entry to temp dir
    - Open extracted `EXTWin9x.zip`
    - Extract entries matching `emulators/dosbox/x98/parent/*.vhd` to `{cache_dir}/win9x-base/parent/`
    - Clean up temp dir
  - Return error if neither source is available
- Add `apply_win9x_parent_links(cached_dir, base_dir) -> Result<usize, EisodosError>`:
  - Creates `{cached_dir}/emulators/dosbox/x98/parent/` directory structure
  - Hardlinks each parent VHD from `{base_dir}/parent/` into game cache
  - Creates `{cached_dir}/emulators/dosbox/x98/` for the runtime child VHD (vhdmake target)
  - Returns count of hardlinked files (analogous to `apply_win31_hardlinks`)
- Modify `extract_game_data_zip` to handle year-based subdirectories:
  - After constructing `zip_path` from `exodos_dir.join(format!("{}.zip", stem))`:
  - If zip NOT found at top level, search one level of subdirectories under `exodos_dir`
  - When found in a subdirectory (e.g., "1995"), extract to `dest/data_extraction_subdir/subdir_name/` to preserve year directory so Play.conf VHD references resolve correctly
  - IMPORTANT: Do NOT break existing DOS/Win3x extraction behavior (subdirectory search only when zip not found at top level)
- Add tests for: year-based zip search, ensure_win9x_parents (with mock zips), apply_win9x_parent_links

_Subagent B - Runner dosbox_conf.rs (vhdmake support):_

Assignment: Add VHDMAKE command to path rewriting.
Files owned: `crates/eisodos-core/src/runner/dosbox_conf.rs`
Files read-only: none needed

Tasks:

- In `rewrite_line()`, add `VHDMAKE` to the condition:
  Change: `if upper.contains("MOUNT") || upper.contains("IMGMOUNT")`
  To: `if upper.contains("MOUNT") || upper.contains("IMGMOUNT") || upper.contains("VHDMAKE")`
  The existing `rewrite_unquoted_mount()` already handles the path positions correctly
- Add tests:
  - Test vhdmake path rewriting: `vhdmake -f -l .\emulators\dosbox\x98\parent/W98-C.vhd .\emulators\dosbox\x98\W98-C.vhd` → both paths rewritten to cached_dir
  - Test that -f and -l flags are NOT rewritten
  - Test full Win9x Play.conf [autoexec] rewriting: vhdmake + IMGMOUNT c + IMGMOUNT d (quoted) + BOOT

_Subagent C - Runner mod.rs (Win9x routing + parent VHD orchestration):_

Assignment: Route Win9x games to correct source root and orchestrate parent VHD setup.
Files owned: `crates/eisodos-core/src/runner/mod.rs`
Files read-only: `crates/eisodos-core/src/runner/copy.rs`, `crates/eisodos-core/src/catalog/game.rs`, `crates/eisodos-core/src/config.rs`

Tasks:

- Add `Platform::Win9x => config.resolved_win9x_root()` to `resolved_root_for_platform()`
- Add Win9x error message in `prepare_game()`: `Platform::Win9x => EisodosError::Runner("win9x_source_path not configured".to_string())`
- Add Win9x parent VHD handling in `prepare_game()` (same pattern as Win3x block):
  - Before game copy: call `copy::ensure_win9x_parents(&config.cache_dir, games_root)` for Win9x games
  - After game copy: call `copy::apply_win9x_parent_links(&cached_dir, &win9x_base)` to hardlink parents
  - Best-effort with tracing::warn on failure (same as Win3x)
- Update `update_cached_confs()`:
  - Add: `let win9x_root = config.resolved_win9x_root();`
  - Add: `Platform::Win9x => win9x_root` to the match

_Subagent D - TUI (app.rs, input.rs, ui.rs):_

Assignment: Win9x settings field, platform filter, badges.
Files owned: `crates/eisodos/src/tui/app.rs`, `crates/eisodos/src/tui/input.rs`, `crates/eisodos/src/tui/ui.rs`
Files read-only: `crates/eisodos-core/src/catalog/game.rs`, `crates/eisodos-core/src/config.rs`

Tasks:

- In app.rs: SETTINGS_FIELD_COUNT 5 -> 6
- In app.rs SettingsForm::field_label(): insert at index 2 "eXoWin9x Source Path", shift existing indices 2-4 to 3-5:
  - 0: "eXoDOS Source Path"
  - 1: "eXoWin3x Source Path"
  - 2: "eXoWin9x Source Path" (NEW)
  - 3: "Preferred DOSBox" (was 2)
  - 4: "MT-32 ROM Dir (optional)" (was 3)
  - 5: "DOSBox Path (optional)" (was 4)
- field_placeholder(2): "/path/to/eXoWin9x" or "Z:\eXoWin9x"
- Update open_settings() fields array: 6 elements, insert win9x_source_path at index 2
- Update save_settings(): wire field 2 to config.win9x_source_path
  - Track win9x_changed like win3x_changed, include in index invalidation
  - Shift field indices: field 3->preferred_dosbox, 4->mt32_rom_dir, 5->dosbox_path
- Extend cycle_platform_filter(): None -> Some(Dos) -> Some(Win3x) -> Some(Win9x) -> None
- In ui.rs render_game_list(): add [W9x] badge (use yellow or cyan color)
- In ui.rs game list title: add "Win9x" display for filter state
- In launch_selected(): add Platform::Win9x root availability check
- In save_config_editor/edit_config_external: add Platform::Win9x => config.resolved_win9x_root()

_Subagent E - CLI (cli/mod.rs, list.rs, run.rs):_

Assignment: Win9x variant in PlatformFilter.
Files owned: `crates/eisodos/src/cli/mod.rs`, `crates/eisodos/src/cli/list.rs`, `crates/eisodos/src/cli/run.rs`
Files read-only: `crates/eisodos-core/src/catalog/game.rs`

Tasks:

- Add `Win9x` variant to `PlatformFilter` enum (with clap ValueEnum)
- Wire `PlatformFilter::Win9x` -> `Platform::Win9x` in `matches()`

_Main agent:_

- Run `cargo test` and `cargo clippy -- -D warnings`
- Verify Play.conf path rewriting works correctly with the vhdmake addition

**Files:** `crates/eisodos-core/src/runner/**`, `crates/eisodos/src/tui/**`, `crates/eisodos/src/cli/**`

**Acceptance:** `cargo test`, `cargo clippy -- -D warnings`

---

### 4. Integration Verification

**Purpose:** Final verification that all features are wired up and functional. Code review, knowledge curation.

**Dependencies:** runner-tui-cli

**Tasks:**

_Build/Lint/Test:_
- `cargo build` (clean compile)
- `cargo test` (all tests pass)
- `cargo clippy -- -D warnings` (zero warnings)
- `cargo fmt --check` (formatting correct)

_Functional Verification (MANDATORY):_
- Platform enum: verify Display outputs "Windows 9x" for Win9x
- CollectionSource: verify win9x() returns correct path constants
- Config: create config with win9x_source_path, verify serializes/deserializes
- CLI wiring: run `cargo run -- list --help` and verify --platform includes win9x
- TUI: verify platform_filter cycle includes Win9x (code inspection)
- Runner: verify resolved_root_for_platform includes Win9x routing
- Runner: verify extract_game_data_zip searches subdirectories for Win9x zips
- Runner: verify ensure_win9x_parents extracts from nested zips correctly
- Runner: verify apply_win9x_parent_links creates correct directory structure
- dosbox_conf: verify rewrite_line handles VHDMAKE command paths
- Settings: verify SETTINGS_FIELD_COUNT is 6 and field labels are correct

_Code Review (spawn parallel subagents):_
- Architecture review (senior-software-engineer):
  - No hardcoded Win9x paths outside CollectionSource::win9x()
  - Year-based search is backwards-compatible with DOS/Win3x
  - Parent VHD management follows Win3x shared-base pattern
  - Platform enum used consistently across all match arms
- Security review (code-reviewer):
  - Zip extraction still uses enclosed_name() for zip-slip protection
  - Nested zip extraction (utilWin9x → EXTWin9x) validates entries
  - Year subdirectory search validates directory entries
  - VHD path rewriting does not introduce traversal risks
  - Hardlink targets validated
- Test coverage review:
  - Platform Win9x variant tested
  - CollectionSource::win9x() factory tested
  - Config win9x_source_path tested
  - Year-based zip search tested
  - ensure_win9x_parents tested
  - apply_win9x_parent_links tested
  - VHDMAKE path rewriting tested

_Knowledge Curation (MANDATORY):_
- Read all stage memory: `loom memory show --all`
- Curate valuable insights to knowledge
- Update architecture.md with final Win9x integration details

**Acceptance:** `cargo test`, `cargo clippy -- -D warnings`, `cargo build`, `cargo fmt --check`

---

<!-- loom METADATA -->

```yaml
loom:
  version: 1
  sandbox:
    enabled: true
    auto_allow: true
    excluded_commands:
      - "loom"
    network:
      allowed_domains: []
    filesystem:
      deny_read:
        - "~/.ssh/**"
        - "~/.aws/**"
        - "~/.gnupg/**"
      deny_write:
        - ".work/stages/**"
        - "doc/loom/knowledge/**"
  stages:
    - id: knowledge-bootstrap
      name: "Bootstrap eXoWin9x Knowledge"
      stage_type: knowledge
      description: |
        Update existing knowledge base with eXoWin9x VHD parent/child architecture.

        Use parallel subagents and skills to maximize performance.

        Step 0 - CHECK EXISTING KNOWLEDGE:
          Run: loom knowledge check
          Review output to identify gaps.
          doc/loom/knowledge/ already has eXoDOS and eXoWin3x documented.

        Step 1 - UPDATE KNOWLEDGE FOR WIN9X VHD ARCHITECTURE:
          Update architecture.md with eXoWin9x collection structure:
            - VHD parent/child differencing architecture:
              7 shared parent VHDs (~2.1 GB total) contain Windows 9x OS installations
              Per-game VHDs (~6-19 MB) hold only game-specific data on D: drive
              DOSBox-X vhdmake -f -l creates runtime differencing child from parent
              Child VHD discarded after each session (clean slate)
            - Parent VHD source: eXo/util/utilWin9x.zip -> EXTWin9x.zip
              -> emulators/dosbox/x98/parent/*.vhd
              Or pre-extracted at eXo/emulators/dosbox/x98/parent/ (if setup was run)
            - 7 parent VHDs: W98-C.vhd (544 games), W98-C-Net.vhd (59),
              win98Jap.vhd (20), W98-C-Net2.vhd (8), Win95DX8.vhd (3),
              Win98Chinese.vhd (1), W95-C.vhd (1 target variant)
            - Year-based subdirectories: eXo/eXoWin9x/1994/, 1995/, 1996/
            - XML catalog at xml/all/1994-1996.9x (note: .9x extension, not .xml)
              Platform tag: "Windows 9x", 635+ games
            - Metadata zip: Content/!Win9Xmetadata.zip
              Contains: eXo/eXoWin9x/!win9x/<YEAR>/<Game>/Play.conf, Install.bat, <Game>.bat
            - XML zip: Content/XOWin9xMetadata.zip
            - Game data: eXo/eXoWin9x/<YEAR>/<Game>.zip
              Each zip contains: <Game>/<Game>.vhd + media files (ISO/CUE/ZIP)
            - Play.conf: ~96KB DOSBox-X config, [autoexec] has:
              vhdmake + IMGMOUNT c (OS) + IMGMOUNT d (game) + IMGMOUNT e (media) + BOOT
            - Space optimization: shared parent VHD hardlinks into per-game cache
              (same pattern as Win3x ensure_win31_base + apply_win31_hardlinks)
            - E: drive: 324 CUE/BIN, 143 ISO, 132 ZIP, ~20 multi-disc CUE

        Step 2 - VERIFY EXTENSION POINTS:
          Confirm these files need modification for Win9x support:
            - catalog/game.rs: Platform::Win9x, CollectionSource::win9x()
            - config.rs: win9x_source_path, load_index() Win9x source
            - runner/copy.rs: ensure_win9x_parents(), apply_win9x_parent_links(),
              year-based subdirectory search in extract_game_data_zip
            - runner/dosbox_conf.rs: add VHDMAKE to rewrite_line()
            - runner/mod.rs: resolved_root_for_platform Win9x, prepare_game parent VHD flow
            - tui/app.rs: settings form Win9x field, platform filter cycle
            - cli/mod.rs: PlatformFilter::Win9x

        MEMORY RECORDING:
        - Record insights: loom memory note "observation"
        - Record decisions: loom memory decision "choice" --context "why"
        - Before completing: loom memory list
      dependencies: []
      acceptance:
        - "rg -q 'eXoWin9x' doc/loom/knowledge/architecture.md"
        - "rg -q 'vhdmake' doc/loom/knowledge/architecture.md"
        - "rg -q 'parent VHD' doc/loom/knowledge/architecture.md"
      files:
        - "doc/loom/knowledge/**"
      working_dir: "."
      artifacts:
        - "doc/loom/knowledge/architecture.md"

    - id: platform-and-catalog
      name: "Platform::Win9x, CollectionSource, Config, Catalog"
      stage_type: standard
      description: |
        Add Win9x variant to Platform enum, CollectionSource abstraction,
        multi-collection config, and catalog loading. This is the foundation
        that the next stage depends on.

        Use parallel subagents and skills to maximize performance.

        EXECUTION PLAN (3 parallel subagents):

        Subagent A - Platform enum + CollectionSource (game.rs):
          Assignment: Add Win9x to Platform and CollectionSource
          Files owned: crates/eisodos-core/src/catalog/game.rs
          Files read-only: crates/eisodos-core/src/catalog/mod.rs, crates/eisodos-core/src/config.rs

          Tasks:
          - Add Win9x variant to Platform enum:
              #[serde(rename = "Windows 9x")]
              Win9x,
          - Add to Platform::from_xml_str(): "Windows 9x" => Self::Win9x
          - Add to Platform::collection_source(): Self::Win9x => CollectionSource::win9x()
          - Add to Display impl: Self::Win9x => write!(f, "Windows 9x")
          - Add CollectionSource::win9x() factory method:
              xml_filename: "xml/all/1994-1996.9x"
              xml_zip_name: "Content/XOWin9xMetadata.zip"
              metadata_zip_name: "Content/!Win9Xmetadata.zip"
              game_data_prefix: "eXo/eXoWin9x"
              data_extraction_subdir: "eXoWin9x"

        Subagent B - Config + catalog loading (config.rs):
          Assignment: Add win9x config field, update load_index
          Files owned: crates/eisodos-core/src/config.rs
          Files read-only: crates/eisodos-core/src/catalog/game.rs, crates/eisodos-core/src/catalog/mod.rs

          Tasks:
          - Add field to EisodosConfig:
              #[serde(default)]
              pub win9x_source_path: Option<PathBuf>,
          - Add method:
              pub fn resolved_win9x_root(&self) -> Option<&Path>
              (same pattern as resolved_win3x_root)
          - Update Default impl: win9x_source_path: None
          - Update load_index() to include Win9x source:
              After the Win3x block, add analogous block for Win9x
              using CollectionSource::win9x() and resolve_xml_path_for()
          - Update ALL test EisodosConfig constructors to include win9x_source_path: None

        Subagent C - Catalog XML resolution (catalog/mod.rs):
          Assignment: Verify .9x extension handled, fix if needed
          Files owned: crates/eisodos-core/src/catalog/mod.rs
          Files read-only: crates/eisodos-core/src/catalog/game.rs

          Tasks:
          - Read resolve_xml_path_for() and verify it handles .9x extension
            (no extension filtering should exist - it uses exact filename from CollectionSource)
          - Read extract_xml_from_zip() and verify it handles .9x entry name
            (archive.by_name uses exact string, so "xml/all/1994-1996.9x" should work)
          - If ANY .xml-specific filtering or extension checks exist, add .9x support
          - Run existing tests to verify nothing breaks

        After subagents - Main agent integration:
          - Fix compile errors in binary crate (exhaust match arms for new Platform variant)
          - Run cargo test and cargo clippy -- -D warnings

        MEMORY RECORDING (use memory ONLY - never knowledge):
        - Record insights: loom memory note "observation"
        - Record decisions: loom memory decision "choice" --context "why"
      dependencies: ["knowledge-bootstrap"]
      acceptance:
        - "cargo test"
        - "cargo clippy -- -D warnings"
      files:
        - "crates/eisodos-core/src/catalog/game.rs"
        - "crates/eisodos-core/src/config.rs"
        - "crates/eisodos-core/src/catalog/mod.rs"
        - "crates/eisodos-core/src/lib.rs"
      working_dir: "."
      artifacts:
        - "crates/eisodos-core/src/catalog/game.rs"
        - "crates/eisodos-core/src/config.rs"
      truths:
        - "cargo test"
        - "cargo clippy -- -D warnings"
      wiring:
        - source: "crates/eisodos-core/src/catalog/game.rs"
          pattern: "Win9x"
          description: "Platform enum has Win9x variant"
        - source: "crates/eisodos-core/src/catalog/game.rs"
          pattern: "win9x"
          description: "CollectionSource::win9x() factory method exists"
        - source: "crates/eisodos-core/src/config.rs"
          pattern: "win9x_source_path"
          description: "Optional Win9x collection source path in config"
        - source: "crates/eisodos-core/src/config.rs"
          pattern: "resolved_win9x_root"
          description: "Method to resolve Win9x source path"

    - id: runner-tui-cli
      name: "Runner VHD Support, TUI & CLI Win9x"
      stage_type: standard
      description: |
        All remaining implementation: runner with parent VHD caching, year-based
        subdirectory search, vhdmake path rewriting, TUI platform support, CLI filter.

        These touch completely non-overlapping files (copy.rs vs dosbox_conf.rs vs
        mod.rs vs tui/ vs cli/) so they run as 5 parallel subagents.

        Use parallel subagents and skills to maximize performance.

        EXECUTION PLAN (5 parallel subagents):

        Subagent A - Runner copy.rs (VHD parent caching + year-based zip search):
          Assignment: Add ensure_win9x_parents, apply_win9x_parent_links, year-based search
          Files owned: crates/eisodos-core/src/runner/copy.rs
          Files read-only: crates/eisodos-core/src/catalog/game.rs, crates/eisodos-core/src/config.rs

          Tasks:
          - Add ensure_win9x_parents(cache_dir, games_root) -> Result<PathBuf, EisodosError>:
            Returns {cache_dir}/win9x-base/. Checks for cached parents first, then
            pre-extracted at {games_root}/eXo/emulators/dosbox/x98/parent/, then
            extracts from nested zips: {games_root}/eXo/util/utilWin9x.zip -> EXTWin9x.zip
            -> emulators/dosbox/x98/parent/*.vhd
          - Add apply_win9x_parent_links(cached_dir, base_dir) -> Result<usize, EisodosError>:
            Creates {cached_dir}/emulators/dosbox/x98/parent/ and hardlinks parent VHDs.
            Also creates {cached_dir}/emulators/dosbox/x98/ for runtime child VHD.
          - Modify extract_game_data_zip for year-based subdirectory search:
            If zip NOT found at top level, search one level of subdirectories.
            When found in subdir, extract to dest/data_extraction_subdir/subdir_name/
          - Add copy_game Platform::Win9x routing (same pattern as Win3x)
          - Add tests for all new functions

        Subagent B - Runner dosbox_conf.rs (vhdmake path rewriting):
          Assignment: Add VHDMAKE to rewrite_line condition
          Files owned: crates/eisodos-core/src/runner/dosbox_conf.rs
          Files read-only: none needed

          Tasks:
          - In rewrite_line(), add VHDMAKE to the condition check:
            upper.contains("MOUNT") || upper.contains("IMGMOUNT") || upper.contains("VHDMAKE")
          - Add tests: vhdmake path rewriting, full Win9x autoexec section rewriting

        Subagent C - Runner mod.rs (Win9x routing + parent VHD orchestration):
          Assignment: Route Win9x, orchestrate parent VHD setup in prepare_game
          Files owned: crates/eisodos-core/src/runner/mod.rs
          Files read-only: crates/eisodos-core/src/runner/copy.rs, crates/eisodos-core/src/catalog/game.rs

          Tasks:
          - Add Platform::Win9x to resolved_root_for_platform()
          - Add Win9x parent VHD handling in prepare_game() (same pattern as Win3x):
            Before copy: ensure_win9x_parents. After copy: apply_win9x_parent_links.
          - Update update_cached_confs() with Win9x routing

        Subagent D - TUI (app.rs, input.rs, ui.rs):
          Assignment: Win9x settings field, platform filter, badges
          Files owned: crates/eisodos/src/tui/app.rs, crates/eisodos/src/tui/input.rs,
                       crates/eisodos/src/tui/ui.rs
          Files read-only: crates/eisodos-core/src/catalog/game.rs, crates/eisodos-core/src/config.rs

          Tasks:
          - SETTINGS_FIELD_COUNT 5 -> 6, insert "eXoWin9x Source Path" at index 2
          - Shift existing fields 2-4 to indices 3-5
          - Update open_settings, save_settings, field_label, field_placeholder
          - Extend cycle_platform_filter: None -> Dos -> Win3x -> Win9x -> None
          - Add [W9x] badge in ui.rs, "Win9x" filter display
          - Add Platform::Win9x in launch_selected, save_config_editor, edit_config_external

        Subagent E - CLI (cli/mod.rs, list.rs, run.rs):
          Assignment: Win9x variant in PlatformFilter
          Files owned: crates/eisodos/src/cli/mod.rs, crates/eisodos/src/cli/list.rs,
                       crates/eisodos/src/cli/run.rs
          Files read-only: crates/eisodos-core/src/catalog/game.rs

          Tasks:
          - Add Win9x variant to PlatformFilter enum (with clap ValueEnum)
          - Wire PlatformFilter::Win9x -> Platform::Win9x in matches()

        After subagents - Main agent:
          - Run cargo test and cargo clippy -- -D warnings

        MEMORY RECORDING (use memory ONLY - never knowledge):
        - Record insights: loom memory note "observation"
        - Record decisions: loom memory decision "choice" --context "why"
      dependencies: ["platform-and-catalog"]
      acceptance:
        - "cargo test"
        - "cargo clippy -- -D warnings"
      files:
        - "crates/eisodos-core/src/runner/**"
        - "crates/eisodos/src/tui/**"
        - "crates/eisodos/src/cli/**"
      working_dir: "."
      artifacts:
        - "crates/eisodos-core/src/runner/copy.rs"
        - "crates/eisodos-core/src/runner/mod.rs"
        - "crates/eisodos-core/src/runner/dosbox_conf.rs"
        - "crates/eisodos/src/tui/app.rs"
        - "crates/eisodos/src/tui/ui.rs"
        - "crates/eisodos/src/cli/mod.rs"
      truths:
        - "cargo test"
        - "cargo clippy -- -D warnings"
      wiring:
        - source: "crates/eisodos-core/src/runner/mod.rs"
          pattern: "Win9x"
          description: "Platform-aware routing for Win9x games in prepare_game"
        - source: "crates/eisodos-core/src/runner/mod.rs"
          pattern: "ensure_win9x_parents"
          description: "Parent VHD extraction wired into prepare_game"
        - source: "crates/eisodos-core/src/runner/mod.rs"
          pattern: "apply_win9x_parent_links"
          description: "Parent VHD hardlinking wired into prepare_game"
        - source: "crates/eisodos-core/src/runner/dosbox_conf.rs"
          pattern: "VHDMAKE"
          description: "vhdmake command paths rewritten in Play.conf"
        - source: "crates/eisodos/src/tui/app.rs"
          pattern: "Win9x"
          description: "Platform filter cycle includes Win9x"
        - source: "crates/eisodos/src/tui/app.rs"
          pattern: "eXoWin9x"
          description: "Settings form has Win9x source path field"
        - source: "crates/eisodos/src/cli/mod.rs"
          pattern: "Win9x"
          description: "CLI PlatformFilter includes Win9x variant"

    - id: integration-verify
      name: "Integration Verification"
      stage_type: integration-verify
      description: |
        Final integration verification after all feature stages merge.

        Use parallel subagents and skills to maximize performance.

        CRITICAL: Verify FUNCTIONAL INTEGRATION, not just tests passing.

        CONTEXT GATHERING (first step):
        1. Read this plan from doc/plans/PLAN-win9x-support.md
        2. Run loom memory show --all to read all stage memories
        3. Read doc/loom/knowledge/*.md for architecture context

        BUILD & TEST:
        - cargo build (clean compile)
        - cargo test (all tests pass)
        - cargo clippy -- -D warnings (zero warnings)
        - cargo fmt --check (formatting correct)

        FUNCTIONAL VERIFICATION (MANDATORY):
        - Platform enum: verify Display outputs "Windows 9x" for Win9x
        - CollectionSource: verify win9x() returns correct path constants
        - Config: create config with win9x_source_path, verify serializes/deserializes
        - CLI wiring: run cargo run -- list --help and verify --platform includes win9x
        - TUI: verify platform_filter cycle includes Win9x (code inspection)
        - Runner routing: verify resolved_root_for_platform includes Win9x
        - Runner copy: verify ensure_win9x_parents extracts from nested zips
        - Runner copy: verify apply_win9x_parent_links creates correct directory structure
        - Runner copy: verify extract_game_data_zip searches year subdirectories
        - dosbox_conf: verify rewrite_line handles VHDMAKE command
        - Settings: verify SETTINGS_FIELD_COUNT is 6 and field labels correct

        CODE REVIEW (spawn parallel subagents):
        - Architecture review (senior-software-engineer):
            No hardcoded Win9x paths outside CollectionSource::win9x()
            Year-based search is backwards-compatible with DOS/Win3x
            Parent VHD management follows Win3x shared-base pattern exactly
            Platform enum used consistently across all match arms
            Nested zip extraction is robust (utilWin9x.zip -> EXTWin9x.zip)
        - Security review (code-reviewer):
            Zip extraction still uses enclosed_name() for zip-slip protection
            Nested zip extraction validates entries (no path traversal)
            Year subdirectory search validates directory entries
            VHD path rewriting does not introduce traversal risks
            Hardlink targets validated (same filesystem check)
        - Test coverage review:
            Platform Win9x variant tested
            CollectionSource::win9x() factory tested
            Config win9x_source_path tested
            Year-based zip search tested
            ensure_win9x_parents tested
            apply_win9x_parent_links tested
            VHDMAKE path rewriting tested
            Full Win9x autoexec section rewriting tested

        KNOWLEDGE CURATION (MANDATORY):
        - Read all stage memory: loom memory show --all
        - Curate valuable insights to knowledge
        - Update architecture.md with final Win9x integration details

        MEMORY RECORDING:
        - Record insights: loom memory note "observation"
        - Before completing: loom memory list
      dependencies: ["runner-tui-cli"]
      acceptance:
        - "cargo test"
        - "cargo clippy -- -D warnings"
        - "cargo build"
        - "cargo fmt --check"
      files: []
      working_dir: "."
      truths:
        - "cargo test"
        - "cargo clippy -- -D warnings"
        - "cargo build"
        - "cargo fmt --check"
      wiring:
        - source: "crates/eisodos-core/src/catalog/game.rs"
          pattern: "Win9x"
          description: "Platform enum has Win9x variant with CollectionSource factory"
        - source: "crates/eisodos-core/src/config.rs"
          pattern: "win9x_source_path"
          description: "Win9x source path in config with resolver method"
        - source: "crates/eisodos-core/src/runner/mod.rs"
          pattern: "Win9x"
          description: "Runner routes Win9x games with parent VHD orchestration"
        - source: "crates/eisodos-core/src/runner/mod.rs"
          pattern: "ensure_win9x_parents"
          description: "Parent VHD extraction wired into game preparation"
        - source: "crates/eisodos-core/src/runner/dosbox_conf.rs"
          pattern: "VHDMAKE"
          description: "vhdmake command recognized for path rewriting"
        - source: "crates/eisodos/src/tui/app.rs"
          pattern: "Win9x"
          description: "TUI has Win9x in platform filter cycle and settings"
        - source: "crates/eisodos/src/cli/mod.rs"
          pattern: "Win9x"
          description: "CLI PlatformFilter includes Win9x"
```

<!-- END loom METADATA -->
