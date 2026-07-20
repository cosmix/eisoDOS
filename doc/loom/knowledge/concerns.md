# Concerns & Technical Debt

> Technical debt, warnings, and improvements needed — current and open only.
> Update or delete an entry in place once it's resolved. Do not append "fixed"/"resolved" notes,
> dated status-update sections, or historical pass logs — this file should read as a snapshot of
> what's wrong today. Historical lessons belong in mistakes.md.

## Per-Launch Full VHD Copy Cost (Win9x, non-CoW filesystems)

Every Win9x launch creates a fresh differencing child VHD by copying the parent VHD
(`vhd::create_child_vhds` for 86Box, `vhd::preexecute_vhdmake` for DOSBox-X). `copy_or_reflink`
attempts a platform-specific CoW clone first (Linux: `cp --reflink=auto --sparse=always`,
near-instant on btrfs/XFS-reflink; macOS: `cp -c` i.e. `clonefile(2)`, near-instant on APFS) but
falls back to a full ~350-450 MB `fs::copy` on filesystems without CoW support (e.g. ext4), adding
a few seconds of I/O to every launch on those filesystems. No `reflink-copy` crate dependency is
used — the CoW attempt shells out to `cp`.

## Win9x Launch Pre-Check Gives False Confidence

`resolve_for_platform(config, Win9x)` — the early fail-fast check in both `cli/run.rs` and
`tui/app.rs` — falls back to DOSBox-X when 86Box is absent, so the pre-check passes even on a
system with no 86Box installed. The actual emulator is only decided inside `prepare_game` (from
whether the game ships a `.cfg` or `.conf`), after the expensive copy/extraction work. A
`.cfg`-only game on a 86Box-less system runs the full prepare, then fails at
`resolve_variant(EightySixBox)`. Both callers show a warning up front when
`resolve_variant(EightySixBox)` is `None` for a Win9x game, but this is a warning, not a hard gate
— config-type detection ahead of the expensive prepare step is not implemented.

## Code-Size Violations (Rule 17)

Files over the 400-line ceiling: `runner/copy.rs` (2605), `runner/dosbox_conf.rs` (1708),
`tui/app.rs` (1632), `runner/dosbox_overrides.rs` (771), `resolver/mod.rs` (655),
`runner/eighty_six_box_conf.rs` (603), `tui/config_editor.rs` (499). All grew further with the
2026-07-21 security remediation (adversarial test corpora, shared-sanitizer routing,
mo_NN_fn/zip_NN_fn coverage, sentinel-based extraction tracking). `tui/settings.rs` dropped below
the ceiling (319, was 410) after its text-field/picker logic was extracted into
`tui/text_field.rs`. Functions over the 50-line ceiling: `runner/mod.rs::prepare_game` (179 lines),
`dosbox_conf.rs::rewrite_paths` (212 lines). Module splits have been deliberately deferred as too
risky to do incidentally alongside feature work; needs a dedicated pass.
