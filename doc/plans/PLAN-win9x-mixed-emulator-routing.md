# Plan: Win9x Mixed Emulator Routing + 86Box VHD Fix

## Context

Three cascading issues with Win9x game support:

1. **Mixed emulator routing**: ALL Win9x games are routed to the 86Box config adapter, but the eXoWin9x collection uses **two emulators** — 86Box (`.cfg` files) and DOSBox-X (`.conf` files). DOSBox-X games crash with "No .cfg file found".

2. **Wrong parent VHD**: The 86Box config adapter rewrites bare VHD names (e.g. `W98-C.vhd`) to `emulators/dosbox/x98/parent/W98-C.vhd` — the DOSBox-X parent VHD. This VHD has DOSBox-X hardware drivers (SB16, S3 Trio), not 86Box drivers (Voodoo 3, AWE32), causing Windows to prompt for missing drivers on every boot.

3. **No child VHD creation**: The eXoWin9x 86Box pipeline creates a fresh **differencing child VHD** from `emulators/86Box98/parent/W98-P.vhd` before each launch (`makevhd.exe -f`). We skip this step entirely, making 86Box write directly to the parent VHD — corrupting it.

## Changes

### 1. Detect config type for Win9x routing
**File:** `crates/eisodos-core/src/runner/mod.rs` — `prepare_game()` (line ~163)

Replace the unconditional 86Box routing:
- Try `eighty_six_box_conf::find_cfg_file()` first
  - Found `.cfg` → 86Box path (adapt cfg, create child VHD, set variant = EightySixBox)
  - No `.cfg` found → DOSBox-X path (adapt conf with existing `dosbox_conf::adapt_conf`, set variant = DosboxX)

Add `emulator_variant: DosboxVariant` field to `PreparedGame` struct (line ~22).

For DOS/Win3x games, set `emulator_variant` to whatever `resolve()` would pick (keep current behavior).

### 2. Extract 86Box parent VHDs
**File:** `crates/eisodos-core/src/runner/copy.rs`

Add constant:
```rust
const WIN9X_86BOX_PARENT_SUBPATH: &str = "emulators/86Box98/parent";
```

Modify `extract_vhd_parents_from_zip()` to extract from BOTH paths:
- `emulators/dosbox/x98/parent/` (existing — for DOSBox-X games)
- `emulators/86Box98/parent/` (new — for 86Box games)

Modify `ensure_win9x_parents()` to also check/create `<cache>/win9x-base/emulators/86Box98/parent/`.

Add `apply_86box_parent_links()` (or extend `apply_win9x_parent_links()`):
- Hardlink 86Box parent VHDs from `<cache>/win9x-base/emulators/86Box98/parent/` into `<game_dir>/emulators/86Box98/parent/`
- Same hardlink-with-copy-fallback pattern as existing function

### 3. Create child VHD before 86Box launch
**New file:** `crates/eisodos-core/src/runner/vhd.rs`

```rust
pub fn create_child_vhd(parent: &Path, child: &Path) -> Result<(), EisodosError>
```

Strategy (in order):
1. **`qemu-img`**: `qemu-img create -f vpc -b <parent_abs> -F vpc <child>` — fast, space-efficient (~4KB child)
2. **Fallback — file copy**: `fs::copy(parent, child)` — reliable, no external deps, uses ~500MB per game

Called from `prepare_game()` in the 86Box branch, after config adaptation. The child VHD path = `<game_dir>/W98-C.vhd` (or whichever bare name the config references).

Child-to-parent mapping: all known child VHD names → `W98-P.vhd` (the standard 86Box parent). The parent lives at `<game_dir>/emulators/86Box98/parent/W98-P.vhd` (hardlinked from cache).

### 4. Fix config adapter VHD path rewriting
**File:** `crates/eisodos-core/src/runner/eighty_six_box_conf.rs`

Change `rewrite_value()` bare VHD name handling (line ~191-202):
- **Before**: bare VHD → `emulators/dosbox/x98/parent/<name>` (wrong — DOSBox-X parent)
- **After**: bare VHD → leave as-is (bare filename, no prefix)

The child VHD is created at `<game_dir>/<bare_name>` by step 3, so 86Box resolves the bare name relative to `--vmpath` (= game_dir) and finds it.

Update `PARENT_VHD_NAMES` doc comment to clarify these are runtime/child VHD names, not parent VHD names.

Update tests: `test_bare_vhd_name_resolves_to_parent_dir` and `test_bare_vhd_name_case_insensitive` to expect bare name passthrough instead of `emulators/dosbox/x98/parent/` prefix.

### 5. Variant-aware emulator resolution
**File:** `crates/eisodos-core/src/resolver/mod.rs`

Add:
```rust
pub fn resolve_variant(config: &EisodosConfig, variant: DosboxVariant) -> Option<ResolvedDosbox>
```

- `EightySixBox` → filter discovered emulators for 86Box only (config path + auto-discover)
- Any DOSBox variant → delegate to existing `resolve(config)` (prefers DosboxX > Staging > Classic)

### 6. CLI — resolve after prepare
**File:** `crates/eisodos/src/cli/run.rs`

1. Pre-check: `resolve_for_platform()` still runs early for fail-fast
2. `prepare_game()` detects config type, returns `emulator_variant`
3. Final resolve: `resolve_variant(config, prepared.emulator_variant)` for the specific emulator
4. Launch with the correct emulator

### 7. TUI — resolve after prepare
**File:** `crates/eisodos/src/tui/app.rs` (line ~650-779)

Same pattern as CLI (step 6).

### 8. `update_cached_confs` — match routing logic
**File:** `crates/eisodos-core/src/runner/mod.rs` (line ~275)

Apply the same `.cfg` vs `.conf` detection logic here (currently routes all Win9x to 86Box).

### 9. Keep `--config` filename-only for 86Box
**File:** `crates/eisodos-core/src/runner/launch.rs` (line ~60-61)

**No change** — the current `conf_path.file_name()` is correct. 86Box resolves `--config` relative to `--vmpath`, so passing just the filename works for both Flatpak and native installs.

## File Summary

| File | Action |
|------|--------|
| `crates/eisodos-core/src/runner/mod.rs` | Add variant to PreparedGame, fix routing in prepare_game + update_cached_confs |
| `crates/eisodos-core/src/runner/copy.rs` | Extract 86Box parent VHDs, add hardlink function |
| `crates/eisodos-core/src/runner/vhd.rs` | **New** — child VHD creation (qemu-img + copy fallback) |
| `crates/eisodos-core/src/runner/eighty_six_box_conf.rs` | Fix bare VHD rewriting (leave as-is, not DOSBox-X prefix) |
| `crates/eisodos-core/src/resolver/mod.rs` | Add `resolve_variant()` |
| `crates/eisodos/src/cli/run.rs` | Resolve after prepare with variant |
| `crates/eisodos/src/tui/app.rs` | Same as CLI |
| `crates/eisodos-core/src/runner/launch.rs` | No change (filename-only is correct) |

## Verification

```bash
cargo test
cargo clippy -- -D warnings
```

Manual tests:
- Launch a DOSBox-X Win9x game (e.g. 3D Ultra Pinball) — should use DOSBox-X, not crash with "No .cfg file found"
- Launch an 86Box Win9x game (e.g. EF 2000) — should use 86Box with correct parent VHD (no driver prompts)
- Verify child VHD is created fresh before each 86Box launch
- Verify `qemu-img` fallback to copy works when qemu-img is not installed
