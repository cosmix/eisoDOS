# Concerns & Technical Debt

> Technical debt, warnings, issues, and improvements needed.
> This file is append-only - agents add discoveries, never delete.

(Add concerns as you discover them)

## source_path Config Inconsistency (HIGH PRIORITY)

The `source_path` config field is used inconsistently:

- catalog/parser.rs: Treats it as path to XML file (read_to_string)
- runner/copy.rs:12-13: Treats it as root dir, joins with "eXo/eXoDOS/!dos"
- runner/mod.rs:24-26: Same as copy.rs

These are mutually exclusive. MUST be resolved before v0.2.

### Recommended Fix

Split into two config fields: `xml_path` (LaunchBox XML) and `games_root` (eXoDOS root).
Or make source_path the root and derive XML path automatically.

## Hardcoded eXo/eXoDOS/!dos Path

runner/copy.rs and runner/mod.rs hardcode `source_path.join("eXo/eXoDOS/!dos")`.
But the XML's RootFolder field already contains the full relative path (e.g., `eXo\eXoDOS\!dos\captlsm`).
Should use game.root_folder from XML instead.

## eXoDOS Setup Not Automated

Users must manually:

1. Extract XODOSMetadata.zip to get the XML catalog
2. Extract !DOSmetadata.zip to get dosbox.conf files
3. Point config at extracted paths

eisodos should automate this setup or at least have a `setup` command.

## TUI Still Has Performance Issues for 7600+ Games

- GameIndex cloned into Vec (double memory)
- Matcher re-created on every keystroke
- No scrolling viewport in game list

## Config Adapter Absolute-Path Passthrough (security asymmetry)

`dosbox_conf.rs::rewrite_path_token` (lines 492-495) returns absolute and drive-letter paths unchanged, so a crafted/tampered `dosbox.conf` from an untrusted collection could `MOUNT C "/etc"` (or any host path) and manipulate it via attacker-controlled autoexec DOS commands — bypassing the cached-dir confinement the interior-traversal check enforces. The 86Box adapter (`eighty_six_box_conf.rs::rewrite_value`) already blanks absolute paths. Decision needed: neutralize absolute paths in dosbox_conf to match 86Box, or (if passthrough is intended for legit overrides) narrow the "full coverage" claim in patterns.md and document why.

## vhd.rs Trusts Upstream Sanitization (defense-in-depth gap)

`vhd::preexecute_vhdmake` / `parse_vhdmake_paths` (vhd.rs:124-200) `fs::copy` to paths parsed out of the already-adapted conf with no independent bounds check against the cached game dir. It is safe today only because `dosbox_conf::rewrite_path_token` neutralizes interior traversal upstream. Unlike copy.rs's zip extraction (which uses `enclosed_name()` AND a canonicalize + `starts_with` check), this outward-facing write trusts the sanitizer completely — an upstream regression becomes an uncontained path-traversal write. Add a local canonicalize + `starts_with(cached_dir)` guard.

## Per-Launch Full VHD Copy Cost (Win9x)

Because qemu-img differencing is unreachable (see architecture.md / mistakes.md), every Win9x launch copies a full parent VHD (~350-450 MB) — both the 86Box path (`create_child_vhds`) and the DOSBox-X path (`preexecute_vhdmake`). Consider caching a pristine child VHD once and reusing/CoW-copying it, or accept and document this as a known launch-latency/disk-churn cost.

## Win9x Launch Pre-Check Gives False Confidence

Both CLI (cli/run.rs) and TUI (tui/app.rs) pre-check with `resolve_for_platform(config, Win9x)`, which falls back to DOSBox when 86Box is absent, so the pre-check passes even with no 86Box installed. The actual emulator is only decided inside `prepare_game` (from whether the game ships a `.cfg` or `.conf`), after the expensive extraction + VHD copy. A `.cfg`-only game on a 86Box-less system runs the full prepare, then fails at `resolve_variant(EightySixBox)`. Consider checking 86Box presence up front for Win9x, or detecting the config type before the expensive work.

## Code-Size Violations (Rule 17) Grown by the Win9x Work

- Files over 400 lines (production): `runner/copy.rs` ~1038, `tui/app.rs` 1544, `resolver/mod.rs` 473.
- Functions over 50 lines: `runner/mod.rs::prepare_game` ~171, `dosbox_conf.rs::rewrite_paths` ~213, `copy.rs::extract_vhd_parents_from_zip` ~81 (new violation from this work), plus pre-existing `copy_game`, `extract_game_metadata`, `ensure_win9x_parents`.
- Near-duplicate logic worth collapsing: `apply_86box_parent_links` ≈ `apply_win9x_parent_links` (copy.rs), `resolve_for_platform` Win9x branch ≈ `resolve_variant` EightySixBox branch (resolver/mod.rs), and cache.rs's hardcoded `"win31-base"`/`"win9x-base"` literals vs the `WIN31_BASE_DIR`/`WIN9X_BASE_DIR` constants in copy.rs (make them `pub(crate)` and share).

## 86Box Discovery Missing on snap / macOS / Windows

86Box auto-discovery is implemented only in `resolver/native.rs` (PATH) and `resolver/flatpak.rs`. `snap.rs`, `macos.rs`, and `windows.rs` have no 86Box entry, so macOS/Windows users get no auto-discovery and must set `eighty_six_box_path` manually. Add 86Box to the macOS `.app`/Homebrew scan and the Windows Program Files scan, or document as an explicit limitation.

## Resolution Pass (2026-07-20)

> Status update on the concerns above after a hardening pass. This section records
> what was fixed, what remains, and which earlier concerns were already stale.

### Fixed

- **Absolute-path passthrough (dosbox_conf)** — `rewrite_path_token`
  (dosbox_conf.rs:491-529) now redirects absolute (`/…`) and drive-letter (`X:…`)
  tokens into `cached_dir` via `path_to_dosbox_string(cached_dir)`, matching the
  interior-`ParentDir` confinement already in the same function. Chose *redirect*
  (keeps `MOUNT`/`IMGMOUNT` syntactically valid) over the 86Box adapter's *blank*.
  Tests: `test_absolute_paths_unchanged` → `test_absolute_paths_neutralized`, plus
  new `test_drive_letter_paths_neutralized`. Both adapters now confine absolute
  paths (dosbox redirects, 86Box blanks) — the earlier asymmetry is closed.
- **vhd.rs defense-in-depth** — new `ensure_within(base_dir, dest)` (vhd.rs:141)
  canonicalizes base + destination (parent-dir fallback for the not-yet-existing
  child) and rejects any write escaping the cached dir. Called before every child
  write in `create_child_vhds` (base = game_dir) and `preexecute_vhdmake`
  (base = `conf_path.parent()`). Protects the qemu-img, reflink, and copy paths.
- **86Box discovery on snap/macOS/Windows** — added `DosboxVariant::EightySixBox`
  entries to `snap.rs`, `macos.rs` (`.app` + Homebrew), and `windows.rs`
  (Program Files) `discover()`, matching the native/flatpak pattern.
- **Resolver duplication** — `resolve_for_platform` Win9x branch and
  `resolve_variant` EightySixBox branch now share `resolve_86box(config)`
  (resolver/mod.rs:171). Public signatures unchanged.
- **copy.rs duplication** — `apply_win9x_parent_links` / `apply_86box_parent_links`
  now delegate to private `apply_parent_links_inner` (copy.rs:923); public
  signatures preserved. `WIN31_BASE_DIR`/`WIN9X_BASE_DIR` are `pub(crate)` and
  `cache.rs` imports them instead of the `"win31-base"`/`"win9x-base"` literals.
  `extract_vhd_parents_from_zip` split under the 50-line ceiling.

### Mitigated (not fully closed)

- **Per-launch full VHD copy** — `copy_or_reflink` (vhd.rs:185) attempts an
  opportunistic CoW clone (`cp --reflink=auto --sparse=always` on unix) before a
  full `fs::copy`, replacing both former `fs::copy` calls. Near-instant on
  btrfs / XFS-reflink / APFS; on ext4 and other non-CoW filesystems it still does
  a full ~350-450 MB copy per launch (unchanged cost, now the documented fallback).
  `reflink-copy` crate was *not* added (toolchain-add was unavailable in the
  environment); revisit if a cross-platform CoW dependency is wanted.
- **Win9x pre-check false confidence** — CLI (`cli/run.rs`) now warns up front when
  `resolve_variant(config, EightySixBox)` is `None` for a Win9x game, and the TUI
  surfaces a themed warning at launch. The general `resolve_for_platform` pre-check
  still intentionally falls back to DOSBox (a `.conf`-shipping Win9x game is valid),
  so this is a *warning*, not a hard gate. Full config-type detection before the
  expensive prepare is still not done.

### Remaining (Rule 17 code-size debt — deliberately deferred)

Full module splits were judged too risky for this pass. Still over the 400-line
ceiling: `runner/copy.rs` (~1780), `runner/dosbox_conf.rs` (~1473),
`tui/app.rs` (~1569), `tui/config_editor.rs` (~587), `tui/settings.rs` (~410).
Functions still over 50 lines: `runner/mod.rs::prepare_game`,
`dosbox_conf.rs::rewrite_paths`. `tui/ui.rs` was brought back under 400.

### Stale / superseded (do NOT re-open)

- **`source_path` config inconsistency** and **hardcoded `eXo/eXoDOS/!dos`** (the two
  HIGH-PRIORITY entries at the top of this file) are superseded by the
  `resolved_games_root()` / `resolved_win3x_root()` / `resolved_win9x_root()` +
  `load_index()` + `CollectionSource` evolution. `source_path` is now the eXoDOS
  root directory; XML is auto-discovered via `resolve_xml_path`.
- **TUI perf ("matcher re-created on every keystroke", "no scrolling viewport")** —
  already resolved before this pass: the `Matcher` is built once and stored on the
  `App` struct, and `ListState` provides viewport scrolling.
