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

## Divergent Parallel Config Adapters Enabled a Real Path-Traversal Bypass

**What happened:** `dosbox_conf.rs` and `eighty_six_box_conf.rs` each reimplemented "the same"
path-confinement logic independently, and they diverged. The 86Box adapter's absolute/drive-letter
rejection ran only once, before its leading-`../`-strip loop; stripping one `../` from
`..//etc/passwd` left a residual-rooted `/etc/passwd` that was never re-checked, and the function
returned it as a raw string — there was no join/re-confinement step at all (`cached_dir` was an
unused parameter). `hdd_01_fn=/etc/passwd` landed straight into the launched 86Box config: arbitrary
host file read, read-write for hard-disk keys. The DOSBox adapter wasn't exploitable the same way
only because its result always passed through `resolve_path_case_insensitive`, which structurally
could only *append* onto `base_dir` — an incidental safety net, not a designed one. A prior
knowledge-file pass had already generalized "both adapters fully confine" from one adapter to both
without re-verifying each protection in each file (see the "DOSBox Conf Adapter Passes Absolute
Paths Through Unchanged" entry above for the earlier half of this same pattern).
**Why:** No shared primitive existed; each adapter was written at a different time to a different
security bar.
**Prevention:** When two modules claim to implement "the same" security property, verify the actual
code path in each — don't trust a shared description that was written once and never re-checked
against edits to either side. Extract shared security-critical logic into one primitive the first
time a second caller needs "the same" behavior, rather than letting each caller reimplement it.
**Fix:** `crates/eisodos-core/src/path_sanitizer.rs` — a single `confine()`/`sanitize_relative()`
pair used by `dosbox_conf.rs`, `eighty_six_box_conf.rs`, and `dosbox_overrides.rs`, structured so
returning an unconfined raw string is impossible: the only way out is `base.join(<only
Component::Normal parts>)`, with rootedness re-checked both before AND after leading-`../`
stripping.

## Zip Extraction Had Three Loops With Three Different Security Postures

**What happened:** eisodos had three independent zip-extraction code paths
(`extract_game_metadata`, `extract_zips_single`, `extract_vhd_parents_from_zip`, all in
`runner/copy.rs`) that were assumed to share the same protections but didn't. Only
`extract_zips_single`/`extract_vhd_parents_from_zip` used `enclosed_name()` for zip-slip
protection; `extract_game_metadata` reimplemented it with a hand-rolled
`relative.contains("..")` substring check. That check missed two cases: a directory-entry
`create_dir_all` ran *before* the check, so a traversal directory entry could create directories
outside the destination; and a double-slash after the game prefix made the joined path absolute
(`PathBuf::join` discards the base on an absolute argument), bypassing the substring check entirely
since it contained no `..`.
**Why:** The three loops were added at different times for different zip sources (metadata zip,
game-data zip, nested VHD-parent zip inside `utilWin9x.zip`), and nobody audited them side by side
even though patterns.md documented "zip extraction: use `enclosed_name()`" as a project-wide rule.
**Prevention:** When a security rule is documented as project-wide ("always use X"), grep every
call site in the relevant category to confirm it's actually applied everywhere — not just in the
newest code, and not just where a test happens to cover it.
**Fix:** `extract_game_metadata` now calls `entry.enclosed_name()` exactly like the other two
extractors, and only `create_dir_all`s an already-validated enclosed path.

## The DOSBox autoexec MOUNT/IMGMOUNT Rewriter Leaked Paths in Three Successive Ways

**What happened:** `dosbox_conf.rs::rewrite_line` sanitizes MOUNT/IMGMOUNT/VHDMAKE path arguments in
a game's `[autoexec]` (and, since finding 2.1, a zip-planted `dosbox_overrides.conf`'s autoexec
lines). Three separate bypasses were found and fixed in sequence, each a variant of "a token that
should have been confined was emitted raw":
1. **Only dot-prefixed tokens rewritten** — the original loop only called the path rewriter for
   tokens starting with `.\`/`./`/`..\`/`../`, so a bare unquoted absolute/drive/UNC (`mount c /etc`)
   sailed through (finding 2.4).
2. **`past_flags` heuristic** — a fix for #1 added "once a switch (`-t`) is seen, nothing after it is
   a path," but DOSBox parses switches ORDER-INDEPENDENTLY, so `IMGMOUNT D -t iso /etc/passwd`
   leaked the trailing positional. And a two-mode design (quoted char-loop vs. a separate unquoted
   pass, chosen by `line.contains('"')`) leaked the unquoted token in a mixed line
   `IMGMOUNT D ".\a.vhd" /etc/passwd` (findings 2.4/2.5, re-opened).
3. **Emulator-variant-specific switch table** — the correct fix (a single quote-aware tokenizer +
   a value-consuming switch table) encoded DOSBox-X's switches (`-ide`/`-o`). Under vanilla/Classic
   DOSBox (reachable because `AnyDosbox` resolves DosboxX > Staging > Classic), those switches do NOT
   consume a value, so `IMGMOUNT D -ide /etc/passwd` had `/etc/passwd` skipped as `-ide`'s "value"
   and emitted raw — the same order/position assumption as #2, one layer down.
**Why:** Each fix reasoned about token *position/order* ("after a dot prefix", "after a flag",
"the value slot of switch X") on a command language that is order-independent and whose switch
semantics differ across emulator variants. Position-based reasoning about an attacker-controlled,
variant-parsed command line is inherently leaky.
**Prevention:** Sanitize by *what a token is*, not *where it sits*. Exclude a token from confinement
only if it is definitively a switch or the value of one — and even then, fail safe: if a switch's
value is itself rooted/traversal (never legitimate for a type/size/label/option), confine it anyway,
so the sanitizer is correct regardless of which switches a given emulator consumes. Never pick a
quoted-only vs unquoted-only pass by `line.contains('"')` — mixed quoting on one line leaks the
unquoted token; tokenize once, quote-aware.
**Fix:** `rewrite_mount_line` + `tokenize_mount_line` (single quote-aware pass) + `MountKind`
value-consuming switch tables, with `emit_path` routing every path position AND every rooted
switch-value through `rewrite_path_token` (which confines via `path_sanitizer`).

## A `#[cfg(unix)]` Test That Creates a Non-UTF-8 Filename Fails on macOS

**What happened:** `cache::tests::test_list_cached_skips_non_utf8_dir_name` was gated `#[cfg(unix)]`
and did `std::fs::create_dir(games_dir.join(OsStr::from_bytes(b"bad\xFFname"))).unwrap()`. It passed
on the Linux `check` job but panicked on the macOS test matrix with
`Os { code: 92, ... message: "Illegal byte sequence" }` (EILSEQ), failing CI for the v0.3.1 release.
**Why:** macOS filesystems (APFS/HFS+) enforce valid UTF-8 in filenames at the syscall level, so a
non-UTF-8 name cannot be created at all — the scenario the test constructs is physically impossible
there. `#[cfg(unix)]` covers both Linux and macOS, but only Linux (and BSDs) permit arbitrary bytes
in filenames. The Linux-only `check` job never exercised the macOS path, so it went unnoticed until
the tag push ran the macOS matrix.
**Prevention:** Tests that construct non-UTF-8 (or otherwise byte-arbitrary) filenames must be gated
`#[cfg(target_os = "linux")]`, not `#[cfg(unix)]`. More generally, remember the CI asymmetry: the
`check` job runs the FULL lint+test suite on Linux only; the macos/windows matrix runs `cargo test`
alone. A `#[cfg(unix)]` test therefore first executes on macOS at tag-push time — after release.sh
has already committed and pushed the tag.
**Fix:** Re-gated the test to `#[cfg(target_os = "linux")]` with a comment explaining the EILSEQ
constraint. The production behavior under test (`list_cached` skipping non-UTF-8 dir names) still has
Linux coverage via the `check` job.
