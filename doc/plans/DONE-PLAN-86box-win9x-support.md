# Plan: 86Box Emulator Support for Win9x Games

## Context

Win9x games in eisodos currently fail with `"No .conf file found in directory"` because the eXoWin9x collection uses **86Box** (a PC hardware emulator), not DOSBox-X. The game metadata contains `Play.cfg` (86Box INI format) instead of `Play.conf` (DOSBox format). The runner assumes all games use DOSBox and searches only for `.conf` files.

The previous Win9x plan (`DONE-PLAN-win9x-support.md`) assumed DOSBox-X with VHD boot. This was incorrect — the actual collection uses 86Box for hardware-accurate Windows 9x emulation with VHD images.

### Evidence

Cached Win9x game (`EF 2000: Special Edition`):

```
~/.cache/eisodos/games/68f77c80-.../
├── Play.cfg                          ← 86Box config (NOT DOSBox .conf)
├── EF 2000 Special Edition (1996).bat
├── Install.bat
├── emulators/dosbox/x98/parent/      ← Parent VHDs (already working)
│   ├── W98-C.vhd
│   └── ...
└── eXoWin9x/1996/EF 2000.../        ← Game data (already working)
    ├── EF 2000 Special Edition (1996).vhd
    └── EF2000 v2.0 (USA).cue
```

The game batch file (`EF 2000 Special Edition (1996).bat`) navigates to `util/9xlaunch86Box.bat`, confirming 86Box is the intended emulator.

### 86Box Play.cfg Format

```ini
[General]
host_cpu = ...
uuid = ...

[Machine]
cpu_family = pentiumpro
machine = 686bx
mem_size = 1048576

[Video]
gfxcard = voodoo3_3k_agp

[Hard disks]
hdd_01_fn = W98-C.vhd                                    ← Parent VHD (bare name)
hdd_02_fn = ../../eXoWin9x/1996/GameName/game.vhd        ← Game VHD (relative)

[Floppy and CD-ROM drives]
cdrom_01_image_path = ../../eXoWin9x/1996/GameName/cd.cue ← CD image (relative)
```

Paths to rewrite:
- `hdd_*_fn` — VHD image paths
- `cdrom_*_image_path` — CD-ROM image paths
- `fdd_*_fn` — Floppy image paths (if any)

### 86Box CLI

```
86Box --vmpath <dir> --config <file> [--noconfirm] [--fullscreen]
```

Key flags: `-P`/`--vmpath` (VM directory), `-C`/`--config` (config file path), `-N`/`--noconfirm` (skip quit dialog), `-F`/`--fullscreen`.

## Goals

- Discover 86Box installations (native PATH, Flatpak, Snap)
- Add `eighty_six_box_path` config option for explicit 86Box path
- Adapt 86Box `Play.cfg` paths (VHD, CD-ROM) to point at cached game files
- Launch 86Box with correct `--vmpath` and `--config` arguments
- Route Win9x games to 86Box instead of DOSBox in runner, CLI, and TUI
- Display 86Box in `eisodos resolve` output
- Provide clear error messages when 86Box is not found for Win9x games

## Non-Goals

- Full 86Box settings management UI (86Box has its own settings dialog via `-S`)
- Supporting 86Box for DOS or Win3x games (those use DOSBox)
- Modifying the existing DOSBox resolution or launch logic

## Execution Diagram

```
[knowledge-bootstrap] → [resolver-and-config] → [runner-cli-integration] → [integration-verify]
```

All stages are sequential due to code dependencies: resolver types → runner imports → CLI/TUI calls runner.

---

## Stages

### 1. Knowledge Bootstrap

**Purpose:** Update knowledge files with 86Box-specific architecture details. Correct the previous assumption that Win9x uses DOSBox-X.

**Tasks:**
- Run `loom knowledge check` to assess current coverage
- Update `architecture.md` with 86Box emulator details (CLI, config format, path rewriting needs)
- Update `mistakes.md` with the DOSBox-X vs 86Box discovery
- Update `patterns.md` with 86Box-specific patterns (config adaptation, launch flow)
- Update `entry-points.md` if new module entry points are relevant

**Files:** `doc/loom/knowledge/**`

**Acceptance:** Knowledge files updated with 86Box details; `loom knowledge check` passes.

---

### 2. Resolver and Config

**Purpose:** Add 86Box as a recognized emulator variant with discovery across platforms and a config option.

**Dependencies:** knowledge-bootstrap

**Tasks:**

1. Add `EightySixBox` variant to `DosboxVariant` enum in `resolver/mod.rs`
2. Update `Display` impl for the new variant (display as "86Box")
3. Add 86Box binary discovery to `resolver/native.rs` — search PATH for `86Box`, `86box`
4. Add 86Box Flatpak discovery (app ID: `net._86box._86Box` if it exists)
5. Add `resolve_for_platform(config, platform)` function to `resolver/mod.rs`:
   - For `Platform::Win9x` → prefer 86Box, fall back to DOSBox-X
   - For `Platform::Dos` / `Platform::Win3x` → existing DOSBox logic
6. Add `eighty_six_box_path: Option<PathBuf>` to `EisodosConfig` in `config.rs`
7. Add unit tests for 86Box discovery and platform-aware resolution

**EXECUTION PLAN — Use parallel subagents:**

Subagent A (resolver):
  - Files owned: `crates/eisodos-core/src/resolver/mod.rs`, `crates/eisodos-core/src/resolver/native.rs`, `crates/eisodos-core/src/resolver/flatpak.rs`
  - Add EightySixBox variant, Display impl, discovery, resolve_for_platform(), tests

Subagent B (config):
  - Files owned: `crates/eisodos-core/src/config.rs`
  - Add eighty_six_box_path field, resolved_eighty_six_box_path() method, default/serde handling
  - Ensure TOML serialization roundtrips correctly

**Files:** `crates/eisodos-core/src/resolver/**`, `crates/eisodos-core/src/config.rs`

**Acceptance:**
- `cargo test -p eisodos-core`
- `cargo clippy -p eisodos-core -- -D warnings`
- `rg -q 'EightySixBox' crates/eisodos-core/src/resolver/mod.rs`
- `rg -q 'eighty_six_box_path' crates/eisodos-core/src/config.rs`

**Verification:**
- `resolver/mod.rs` contains `EightySixBox` variant and `resolve_for_platform()` function
- `config.rs` contains `eighty_six_box_path` field
- Unit tests pass for 86Box discovery and platform-aware resolution

---

### 3. Runner, CLI, and TUI Integration

**Purpose:** Adapt 86Box configs, launch 86Box with correct arguments, and wire everything into the CLI and TUI.

**Dependencies:** resolver-and-config

**Tasks:**

_Runner (86Box config adaptation):_
1. Create `runner/eighty_six_box_conf.rs` — 86Box config adapter:
   - `find_cfg_file(dir)` — find `.cfg` files (like `find_conf_file` but for 86Box)
   - `adapt_cfg(game_dir, cached_dir)` — rewrite paths in 86Box config:
     - `hdd_*_fn` paths: resolve relative `../../` paths to cached game data
     - `hdd_*_fn` bare names (e.g. `W98-C.vhd`): resolve to `emulators/dosbox/x98/parent/`
     - `cdrom_*_image_path` paths: resolve relative paths to cached data
     - `fdd_*_fn` paths: same treatment if present
     - Use case-insensitive filesystem resolution (reuse `resolve_path_case_insensitive`)
   - Write adapted config as `86box_adapted.cfg`
   - Include comprehensive unit tests

2. Modify `runner/mod.rs` — `prepare_game()`:
   - After copy/extraction, detect emulator type from game platform
   - For Win9x: call `eighty_six_box_conf::adapt_cfg()` instead of `dosbox_conf::adapt_conf()`
   - Return `PreparedGame` with the adapted 86Box config path
   - Pass emulator variant info (add to PreparedGame or resolve at launch time)

3. Modify `runner/launch.rs` — `build_command()`:
   - Branch on `DosboxVariant::EightySixBox`:
     - Use `--vmpath <cached_dir>` and `--config <adapted_cfg_path>` and `--noconfirm`
   - For DOSBox variants: existing `-conf` logic unchanged

_CLI integration:_
4. Modify `cli/run.rs` — use platform-aware resolution:
   - Call `resolver::resolve_for_platform()` instead of `resolver::resolve()`
   - Provide clear error when 86Box not found for Win9x games
5. Modify `cli/resolve.rs` — display 86Box installations in output

_TUI integration:_
6. Modify `tui/app.rs` — use platform-aware resolution in `launch_selected()`:
   - Detect game platform before resolving emulator
   - Call `resolve_for_platform()` for the selected game
   - Handle case where 86Box is missing (show error popup)
   - Update settings form to show 86Box path option

**EXECUTION PLAN — Use parallel subagents:**

Subagent A (runner):
  - Files owned: `crates/eisodos-core/src/runner/eighty_six_box_conf.rs` (NEW), `crates/eisodos-core/src/runner/mod.rs`, `crates/eisodos-core/src/runner/launch.rs`
  - Read-only: `crates/eisodos-core/src/runner/dosbox_conf.rs` (reference pattern), `crates/eisodos-core/src/resolver/mod.rs` (import types)
  - Tasks: Create 86Box config adapter, modify prepare_game routing, modify launch command building
  - Must add `pub mod eighty_six_box_conf;` to runner/mod.rs

Subagent B (CLI/TUI):
  - Files owned: `crates/eisodos/src/cli/run.rs`, `crates/eisodos/src/cli/resolve.rs`, `crates/eisodos/src/tui/app.rs`
  - Read-only: `crates/eisodos-core/src/resolver/mod.rs` (import resolve_for_platform)
  - Tasks: Wire platform-aware resolution into run command, resolve display, TUI launch flow
  - The resolver exposes `resolve_for_platform(config: &EisodosConfig, platform: Platform) -> Option<ResolvedDosbox>` — use this function

**Files:** `crates/eisodos-core/src/runner/**`, `crates/eisodos/src/cli/**`, `crates/eisodos/src/tui/**`

**Acceptance:**
- `cargo test`
- `cargo clippy -- -D warnings`
- `cargo build`
- `rg -q 'eighty_six_box_conf' crates/eisodos-core/src/runner/mod.rs`
- `rg -q 'adapt_cfg' crates/eisodos-core/src/runner/eighty_six_box_conf.rs`
- `rg -q 'resolve_for_platform' crates/eisodos/src/cli/run.rs`
- `rg -q 'resolve_for_platform' crates/eisodos/src/tui/app.rs`
- `rg -q 'EightySixBox' crates/eisodos-core/src/runner/launch.rs`

**Verification:**
- `86box_adapted.cfg` path rewriting works for VHD and CD paths
- Launch command uses `--vmpath` and `--config` for 86Box
- CLI run resolves 86Box for Win9x games
- TUI launch resolves 86Box for Win9x games

---

### 4. Integration Verification

**Purpose:** Final verification that 86Box support is fully wired, functional, and code-reviewed.

**Dependencies:** runner-cli-integration

**Tasks:**

_Build & Test:_
1. Full test suite: `cargo test`
2. Lint: `cargo clippy -- -D warnings`
3. Build: `cargo build`
4. Format: `cargo fmt --check`

_Functional Verification (CRITICAL):_
5. Verify `eisodos resolve` shows 86Box if installed
6. Verify Win9x game preparation produces `86box_adapted.cfg` with correct paths:
   - Parent VHD paths resolve to `emulators/dosbox/x98/parent/`
   - Game VHD paths resolve to `eXoWin9x/YEAR/GameName/`
   - CD image paths resolve correctly
   - No `../../` relative paths remain in adapted config
7. Verify launch command for Win9x games uses `--vmpath` and `--config` (not `-conf`)
8. Verify DOS and Win3x games still use DOSBox (no regression)
9. Verify error message when 86Box is not found for Win9x games

_Code Review (MANDATORY):_
10. Spawn parallel review subagents:
    - security-engineer: Input validation on config paths, zip-slip style concerns in path rewriting, no path traversal in adapted config
    - senior-software-engineer: Code organization, pattern consistency with DOSBox adapter, error handling, naming conventions
    - /testing skill: Unit test coverage for 86Box config adapter, edge cases (missing VHDs, empty paths, unusual casing)

_Knowledge Curation:_
11. Read all stage memory: `loom memory show --all`
12. Curate valuable insights to knowledge files
13. Update architecture.md with final 86Box integration details

**Files:** None (verification and review only)

**Acceptance:**
- `cargo test`
- `cargo clippy -- -D warnings`
- `cargo build`
- `cargo fmt --check`
- `rg -q 'EightySixBox' crates/eisodos-core/src/resolver/mod.rs`
- `rg -q 'adapt_cfg' crates/eisodos-core/src/runner/eighty_six_box_conf.rs`
- `rg -q 'resolve_for_platform' crates/eisodos/src/cli/run.rs`
- `rg -q 'vmpath' crates/eisodos-core/src/runner/launch.rs`

---

## Technical Design Notes

### 86Box Config Path Rewriting Strategy

The `Play.cfg` uses paths relative to its original location in the eXoWin9x collection. After extraction to the cache, these need rewriting:

| Original Path | Meaning | Rewritten To |
|---|---|---|
| `W98-C.vhd` | Parent VHD (bare name) | `emulators/dosbox/x98/parent/W98-C.vhd` |
| `../../eXoWin9x/YEAR/Game/game.vhd` | Game VHD (relative) | `eXoWin9x/YEAR/Game/game.vhd` |
| `../../eXoWin9x/YEAR/Game/cd.cue` | CD image (relative) | `eXoWin9x/YEAR/Game/cd.cue` |

All rewritten paths are relative to the cached game directory (which becomes `--vmpath`).

**Key regex for path-bearing keys:** `^(hdd_\d+_fn|cdrom_\d+_image_path|fdd_\d+_fn)\s*=\s*(.+)$`

**Parent VHD bare name resolution:** If a VHD filename has no directory component and matches a known parent VHD name (W98-C.vhd, W98-C-Net.vhd, etc.), prepend `emulators/dosbox/x98/parent/`.

**Relative path resolution:** Strip leading `../../` components. The remainder is the path relative to the collection root, which maps directly to the cached directory structure (game data is extracted preserving the `eXoWin9x/YEAR/GameName/` hierarchy).

### Resolver Platform-Aware Selection

```
resolve_for_platform(config, Platform::Win9x):
  1. Check config.eighty_six_box_path (explicit override)
  2. Search for 86Box via discover() functions
  3. If 86Box not found: fall back to DOSBox-X (for VHD boot compatibility)
  4. If nothing found: return None (caller shows appropriate error)

resolve_for_platform(config, Platform::Dos | Platform::Win3x):
  1. Delegate to existing resolve() logic
```

### Launch Command Building

```
DosboxVariant::EightySixBox:
  86Box --vmpath <cached_dir> --config <cached_dir/86box_adapted.cfg> --noconfirm

DosboxVariant::DosboxX | Staging | Classic:
  <dosbox> -conf <cached_dir/dosbox_adapted.conf>   (existing behavior)
```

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
    filesystem:
      deny_read:
        - "~/.ssh/**"
        - "~/.aws/**"
        - "~/.config/gcloud/**"
        - "~/.gnupg/**"
      deny_write:
        - ".work/stages/**"
        - "doc/loom/knowledge/**"
      allow_write:
        - "crates/**"
        - "doc/**"
    network:
      allowed_domains:
        - "crates.io"
        - "static.crates.io"
        - "static.rust-lang.org"
      allow_local_binding: false
      allow_unix_sockets: false
  stages:
    - id: knowledge-bootstrap
      name: "Bootstrap Knowledge Base"
      stage_type: knowledge
      description: |
        Update knowledge files with 86Box-specific details. Correct the previous
        assumption that Win9x games use DOSBox-X — they use 86Box.

        Use parallel subagents and skills to maximize performance.

        Step 0 - CHECK EXISTING KNOWLEDGE:
          Run: loom knowledge check
          Knowledge files are already thorough. This stage focuses on CORRECTIONS
          and ADDITIONS for 86Box support.

        Step 1 - UPDATE ARCHITECTURE:
          Update architecture.md with:
          - 86Box emulator role for Win9x games (replaces DOSBox-X assumption)
          - 86Box config format (Play.cfg, INI sections: [Machine], [Hard disks], etc.)
          - 86Box CLI: --vmpath, --config, --noconfirm flags
          - Path rewriting needs (hdd_*_fn, cdrom_*_image_path keys)
          - Launch flow difference from DOSBox

        Step 2 - UPDATE MISTAKES:
          Record the DOSBox-X vs 86Box discovery:
          - Previous plan assumed Win9x uses DOSBox-X with Play.conf
          - Actual collection uses 86Box with Play.cfg
          - The runner/copy.rs VHD parent infrastructure is still correct and useful
          - But config adaptation and launch need 86Box-specific handling

        Step 3 - UPDATE PATTERNS:
          Add 86Box-specific patterns:
          - 86Box config adaptation (different from DOSBox conf rewriting)
          - Platform-aware emulator resolution
          - Emulator variant dispatch in launch command building

        CRITICAL: Use loom knowledge CLI commands, NOT Write/Edit tools.
        Commands: loom knowledge update <file> "<content>"
        For long content: loom knowledge update <file> - <<'EOF' ... EOF

        MEMORY RECORDING:
        - Record insights: loom memory note "observation"
        - Record decisions: loom memory decision "choice" --context "why"
        - Before completing: loom memory list
      dependencies: []
      acceptance:
        - "loom knowledge check"
        - "rg -q '86Box' doc/loom/knowledge/architecture.md"
        - "rg -q '86Box' doc/loom/knowledge/mistakes.md"
        - "rg -q '86Box' doc/loom/knowledge/patterns.md"
      files:
        - "doc/loom/knowledge/**"
      working_dir: "."
      artifacts:
        - "doc/loom/knowledge/architecture.md"
        - "doc/loom/knowledge/mistakes.md"
        - "doc/loom/knowledge/patterns.md"

    - id: resolver-and-config
      name: "86Box Resolver and Config"
      stage_type: standard
      description: |
        Add 86Box as a recognized emulator variant with platform-aware resolution
        and a user-configurable path.

        Use parallel subagents and skills to maximize performance.

        EXECUTION PLAN:

        Subagent A (resolver):
          Assignment: Add EightySixBox variant and 86Box discovery
          Files owned:
            - crates/eisodos-core/src/resolver/mod.rs
            - crates/eisodos-core/src/resolver/native.rs
            - crates/eisodos-core/src/resolver/flatpak.rs
          Read-only: crates/eisodos-core/src/config.rs, crates/eisodos-core/src/catalog/game.rs

          Tasks:
          1. Add EightySixBox variant to DosboxVariant enum
          2. Update Display impl to show "86Box"
          3. In native.rs: add 86Box binary detection (search for "86Box" and "86box")
          4. In flatpak.rs: add 86Box flatpak app ID (net._86box._86Box) to discovery
          5. Add resolve_for_platform(config, platform) -> Option<ResolvedDosbox>:
             - Takes Platform enum from catalog::game
             - For Win9x: check config.eighty_six_box_path first, then discover 86Box, fall back to DosboxX
             - For Dos/Win3x: delegate to existing resolve() logic
             - Import Platform from crate::catalog::game
          6. Update resolve() to also collect 86Box installations (but DOSBox variants still preferred for non-Win9x)
          7. Add unit tests for:
             - EightySixBox variant Display
             - resolve_for_platform returns 86Box-preferred for Win9x
             - resolve_for_platform returns DOSBox-preferred for Dos/Win3x
             - Priority scoring includes EightySixBox

        Subagent B (config):
          Assignment: Add eighty_six_box_path config field
          Files owned:
            - crates/eisodos-core/src/config.rs
          Read-only: none

          Tasks:
          1. Add eighty_six_box_path: Option<PathBuf> field to EisodosConfig
             - Include #[serde(default)] attribute
             - Add resolved_eighty_six_box_path() method following existing pattern
               (same as resolved_win9x_root: check non-empty + is_file or is_dir)
          2. Update Default impl
          3. Add TOML serialization test

        MEMORY RECORDING (use memory ONLY - never knowledge):
        - Record insights: loom memory note "observation"
        - Record decisions: loom memory decision "choice" --context "why"
      dependencies: ["knowledge-bootstrap"]
      acceptance:
        - "cargo test -p eisodos-core"
        - "cargo clippy -p eisodos-core -- -D warnings"
        - "rg -q 'EightySixBox' crates/eisodos-core/src/resolver/mod.rs"
        - "rg -q 'resolve_for_platform' crates/eisodos-core/src/resolver/mod.rs"
        - "rg -q 'eighty_six_box_path' crates/eisodos-core/src/config.rs"
      files:
        - "crates/eisodos-core/src/resolver/**"
        - "crates/eisodos-core/src/config.rs"
      working_dir: "."
      artifacts:
        - "crates/eisodos-core/src/resolver/mod.rs"
        - "crates/eisodos-core/src/resolver/native.rs"
        - "crates/eisodos-core/src/config.rs"
      wiring:
        - source: "crates/eisodos-core/src/resolver/mod.rs"
          pattern: "EightySixBox"
          description: "86Box variant added to DosboxVariant enum"
        - source: "crates/eisodos-core/src/resolver/mod.rs"
          pattern: "resolve_for_platform"
          description: "Platform-aware emulator resolution function exists"
        - source: "crates/eisodos-core/src/config.rs"
          pattern: "eighty_six_box_path"
          description: "86Box path config field exists"

    - id: runner-cli-integration
      name: "Runner, CLI, and TUI Integration"
      stage_type: standard
      description: |
        Create 86Box config adapter, update launch command building, and wire
        platform-aware resolution into CLI and TUI.

        Use parallel subagents and skills to maximize performance.

        IMPORTANT: This stage depends on resolver-and-config. The following types
        are available from eisodos-core:
          - DosboxVariant::EightySixBox (new variant)
          - resolver::resolve_for_platform(config, platform) -> Option<ResolvedDosbox>
          - config.eighty_six_box_path: Option<PathBuf>
          - config.resolved_eighty_six_box_path() -> Option<&Path>

        EXECUTION PLAN:

        Subagent A (runner):
          Assignment: Create 86Box config adapter and update runner/launch
          Files owned:
            - crates/eisodos-core/src/runner/eighty_six_box_conf.rs (NEW FILE)
            - crates/eisodos-core/src/runner/mod.rs
            - crates/eisodos-core/src/runner/launch.rs
          Read-only:
            - crates/eisodos-core/src/runner/dosbox_conf.rs (reference for patterns)
            - crates/eisodos-core/src/resolver/mod.rs (import types)

          Tasks:
          1. Create runner/eighty_six_box_conf.rs:
             a. find_cfg_file(dir: &Path) -> Result<PathBuf, EisodosError>
                - Scan directory for .cfg files (case-insensitive extension match)
                - Skip "86box_adapted.cfg"
                - Prefer "Play.cfg" or "86box.cfg" if present
                - Fall back to first alphabetically sorted .cfg file
                - Error with "No .cfg file found in directory" if none

             b. adapt_cfg(cached_dir: &Path) -> Result<PathBuf, EisodosError>
                - Find the .cfg file via find_cfg_file()
                - Read content line by line
                - For lines matching key = value format in relevant sections:
                  - Keys: hdd_NN_fn, cdrom_NN_image_path, fdd_NN_fn
                  - If value starts with "../../": strip all leading "../" components,
                    result is path relative to cached_dir (game data preserves collection structure)
                  - If value is a bare filename matching known parent VHD names
                    (W98-C.vhd, W98-C-Net.vhd, W98-C-Net2.vhd, Win95DX8.vhd,
                    Win98Chinese.vhd, win98Jap.vhd): prepend "emulators/dosbox/x98/parent/"
                  - Use case-insensitive matching for known VHD names
                  - Rewrite backslashes to forward slashes
                - Write to cached_dir/86box_adapted.cfg
                - Return path to adapted config

             c. Unit tests:
                - Test bare VHD name resolution to parent dir
                - Test relative path stripping (../../eXoWin9x/... -> eXoWin9x/...)
                - Test backslash normalization
                - Test find_cfg_file prefers Play.cfg
                - Test find_cfg_file skips 86box_adapted.cfg
                - Test end-to-end adapt_cfg with realistic Play.cfg content
                - Test case-insensitive extension matching

          2. Modify runner/mod.rs:
             a. Add pub mod eighty_six_box_conf; declaration
             b. In prepare_game():
                - After game copy, detect if game.platform == Platform::Win9x
                - If Win9x: call eighty_six_box_conf::adapt_cfg(&cached_dir)
                - If DOS/Win3x: call dosbox_conf::adapt_conf() as before
                - Both return the adapted config path for PreparedGame

          3. Modify runner/launch.rs:
             a. In build_command():
                - Match on dosbox.variant:
                  DosboxVariant::EightySixBox:
                    args: --vmpath <game_dir> --config <conf_file> --noconfirm
                  Other DOSBox variants:
                    args: -conf <conf_file> (existing logic)
                - The conf_file parameter already receives the adapted config path
                - game_dir is already set as current_dir

        Subagent B (CLI/TUI):
          Assignment: Wire platform-aware emulator resolution into user-facing code
          Files owned:
            - crates/eisodos/src/cli/run.rs
            - crates/eisodos/src/cli/resolve.rs
            - crates/eisodos/src/tui/app.rs
          Read-only:
            - crates/eisodos-core/src/resolver/mod.rs (import resolve_for_platform)
            - crates/eisodos-core/src/catalog/game.rs (import Platform)

          Tasks:
          1. Modify cli/run.rs:
             - After finding the game, call resolver::resolve_for_platform(config, game.platform)
               instead of resolver::resolve(config)
             - Update error message: if Win9x and no emulator, say "86Box not found"
               vs existing "DOSBox not found" for DOS/Win3x games

          2. Modify cli/resolve.rs:
             - resolve_all() already returns all discovered emulators
             - If 86Box was added to discovery, it will appear automatically
             - Verify the display formatting handles EightySixBox variant correctly
             - Consider grouping by emulator type (DOSBox variants vs 86Box)

          3. Modify tui/app.rs:
             - In launch_selected(): use resolve_for_platform(config, game.platform)
               instead of resolve(config)
             - Update error popup text for Win9x games when 86Box not found:
               "86Box is required for Windows 9x games but was not found.
                Install 86Box or set eighty_six_box_path in config."
             - In settings form detected_dosbox population: include 86Box if detected
               (the resolver's resolve_all should include it)

        MEMORY RECORDING (use memory ONLY - never knowledge):
        - Record insights: loom memory note "observation"
        - Record decisions: loom memory decision "choice" --context "why"
      dependencies: ["resolver-and-config"]
      acceptance:
        - "cargo test"
        - "cargo clippy -- -D warnings"
        - "cargo build"
        - "rg -q 'eighty_six_box_conf' crates/eisodos-core/src/runner/mod.rs"
        - "rg -q 'adapt_cfg' crates/eisodos-core/src/runner/eighty_six_box_conf.rs"
        - "rg -q 'find_cfg_file' crates/eisodos-core/src/runner/eighty_six_box_conf.rs"
        - "rg -q 'resolve_for_platform' crates/eisodos/src/cli/run.rs"
        - "rg -q 'resolve_for_platform' crates/eisodos/src/tui/app.rs"
        - "rg -q 'EightySixBox' crates/eisodos-core/src/runner/launch.rs"
        - "rg -q 'vmpath' crates/eisodos-core/src/runner/launch.rs"
      files:
        - "crates/eisodos-core/src/runner/**"
        - "crates/eisodos/src/cli/**"
        - "crates/eisodos/src/tui/**"
      working_dir: "."
      artifacts:
        - "crates/eisodos-core/src/runner/eighty_six_box_conf.rs"
      wiring:
        - source: "crates/eisodos-core/src/runner/mod.rs"
          pattern: "eighty_six_box_conf"
          description: "86Box config module declared in runner"
        - source: "crates/eisodos-core/src/runner/mod.rs"
          pattern: "Platform::Win9x"
          description: "Runner branches on Win9x platform for 86Box config"
        - source: "crates/eisodos-core/src/runner/launch.rs"
          pattern: "EightySixBox"
          description: "Launch command branches for 86Box variant"
        - source: "crates/eisodos-core/src/runner/launch.rs"
          pattern: "vmpath"
          description: "86Box launch uses --vmpath flag"
        - source: "crates/eisodos/src/cli/run.rs"
          pattern: "resolve_for_platform"
          description: "CLI run uses platform-aware resolution"
        - source: "crates/eisodos/src/tui/app.rs"
          pattern: "resolve_for_platform"
          description: "TUI launch uses platform-aware resolution"

    - id: integration-verify
      name: "Integration Verification"
      stage_type: integration-verify
      description: |
        Final integration verification — runs AFTER all feature stages complete.

        Use parallel subagents and skills to maximize performance.

        CRITICAL: This stage must verify FUNCTIONAL INTEGRATION, not just tests passing.
        Code that compiles and passes tests but is never wired up is USELESS.

        CONTEXT GATHERING (FIRST STEP):
        1. Read the plan file: doc/plans/PLAN-86box-win9x-support.md
        2. Read ALL stage memory: loom memory show --all
        3. Read knowledge files: doc/loom/knowledge/*.md

        BUILD & TEST:
        4. cargo test (full test suite, all crates)
        5. cargo clippy -- -D warnings (zero warnings)
        6. cargo build (debug build succeeds)
        7. cargo fmt --check (formatting correct)

        FUNCTIONAL VERIFICATION (CRITICAL):
        8. Verify 86Box variant exists in resolver:
           - rg 'EightySixBox' in resolver/mod.rs
           - Confirm Display shows "86Box"
        9. Verify platform-aware resolution:
           - resolve_for_platform function exists and is called from CLI and TUI
           - For Win9x platform: prefers 86Box
           - For DOS/Win3x: delegates to existing DOSBox logic
        10. Verify 86Box config adaptation:
            - eighty_six_box_conf.rs exists with find_cfg_file and adapt_cfg
            - Path rewriting handles: bare VHD names, ../../ relative paths, backslashes
            - Adapted config written as 86box_adapted.cfg
        11. Verify launch command:
            - For EightySixBox variant: uses --vmpath, --config, --noconfirm
            - For DOSBox variants: still uses -conf (no regression)
        12. Verify runner routing:
            - prepare_game() branches on Platform::Win9x for 86Box config
            - DOS and Win3x games still use dosbox_conf::adapt_conf
        13. Verify CLI integration:
            - cli/run.rs calls resolve_for_platform
            - cli/resolve.rs displays 86Box if detected
        14. Verify TUI integration:
            - tui/app.rs launch_selected uses resolve_for_platform
            - Error message mentions 86Box for Win9x games
        15. Verify config field:
            - eighty_six_box_path in config.rs with serde support

        REGRESSION CHECK:
        16. Verify existing DOS game preparation still works (dosbox_conf path)
        17. Verify existing Win3x game preparation still works
        18. Verify resolve() without platform still returns DOSBox

        CODE REVIEW (MANDATORY):
        19. Spawn PARALLEL review subagents:
            - security-engineer: Path traversal in 86Box config rewriting, no ../../
              escaping cached_dir, input validation on .cfg content, VHD path validation
            - senior-software-engineer: Pattern consistency between dosbox_conf and
              eighty_six_box_conf, naming conventions, error messages, code organization,
              DosboxVariant naming with non-DOSBox variant
            - /testing skill: Unit test coverage for 86Box config adapter edge cases
              (missing VHDs, empty paths, unusual casing, Windows-style backslashes,
              multiple ../.. levels, bare filenames that are NOT parent VHDs)
        20. FIX all issues found by reviewers

        KNOWLEDGE CURATION (MANDATORY):
        21. Read all stage memory: loom memory show --all
        22. Curate valuable insights:
            - Mistakes: loom knowledge update mistakes "..."
            - Patterns: loom knowledge update patterns "..."
            - Architecture: loom knowledge update architecture "..."
        23. Correct any remaining DOSBox-X assumptions in knowledge files
      dependencies: ["runner-cli-integration"]
      acceptance:
        - "cargo test"
        - "cargo clippy -- -D warnings"
        - "cargo build"
        - "cargo fmt --check"
        - "rg -q 'EightySixBox' crates/eisodos-core/src/resolver/mod.rs"
        - "rg -q 'resolve_for_platform' crates/eisodos-core/src/resolver/mod.rs"
        - "rg -q 'eighty_six_box_path' crates/eisodos-core/src/config.rs"
        - "rg -q 'adapt_cfg' crates/eisodos-core/src/runner/eighty_six_box_conf.rs"
        - "rg -q 'find_cfg_file' crates/eisodos-core/src/runner/eighty_six_box_conf.rs"
        - "rg -q 'vmpath' crates/eisodos-core/src/runner/launch.rs"
        - "rg -q 'resolve_for_platform' crates/eisodos/src/cli/run.rs"
        - "rg -q 'resolve_for_platform' crates/eisodos/src/tui/app.rs"
      files: []
      working_dir: "."
      truths:
        - "cargo test"
        - "cargo clippy -- -D warnings"
        - "cargo build"
      wiring:
        - source: "crates/eisodos-core/src/resolver/mod.rs"
          pattern: "EightySixBox"
          description: "86Box variant exists in DosboxVariant enum"
        - source: "crates/eisodos-core/src/resolver/mod.rs"
          pattern: "resolve_for_platform"
          description: "Platform-aware resolution function is exported"
        - source: "crates/eisodos-core/src/runner/mod.rs"
          pattern: "eighty_six_box_conf"
          description: "86Box config module is declared and used"
        - source: "crates/eisodos-core/src/runner/launch.rs"
          pattern: "vmpath"
          description: "86Box launch uses --vmpath argument"
        - source: "crates/eisodos/src/cli/run.rs"
          pattern: "resolve_for_platform"
          description: "CLI uses platform-aware emulator resolution"
        - source: "crates/eisodos/src/tui/app.rs"
          pattern: "resolve_for_platform"
          description: "TUI uses platform-aware emulator resolution"
```

<!-- END loom METADATA -->
