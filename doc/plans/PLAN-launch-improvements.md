# Plan: Launch Flow Improvements

## Context

Three related issues with the game launch experience:

1. **Misleading "Launching" message during download** — When a game isn't cached and must be fetched from a network share, the TUI shows "Launching: GameTitle" during the entire copy/extraction phase. Should show "Downloading" first, then "Launching" once ready.

2. **Multi-disc games broken on macOS** — Command & Conquer (and other multi-disc games) asks for CD even though disc images exist. Root cause: macOS `.app` bundles are launched via `open -a AppName.app --args`, which does NOT propagate `.current_dir()` to the spawned DOSBox process. Any relative paths that survive conf rewriting break.

3. **"Game exited successfully" before game starts on macOS** — Same root cause: `open -a` returns immediately (async launch), so `child.wait()` completes before DOSBox even opens.

Issues 2 and 3 share the same root cause and fix.

---

## Changes

### A. Fix macOS `.app` bundle launching (fixes issues 2 & 3)

**File: `crates/eisodos-core/src/resolver/macos.rs`**

Instead of constructing `launch_cmd: ["open", "-a", "AppName.app", "--args"]`, find the actual binary inside the `.app` bundle at `AppName.app/Contents/MacOS/` and use it directly.

Add a `find_app_binary(app_path)` function that:

- Looks in `{app_path}/Contents/MacOS/` for executable files (checks `mode & 0o111`)
- Returns the first executable found (DOSBox bundles have exactly one)
- Returns `None` if no binary found (skip the bundle, log a warning)

Change the discovery loop so that when a `.app` bundle is found:

- Call `find_app_binary()` to resolve the real binary path
- Set `path` to the binary path (e.g., `/Applications/DOSBox-X.app/Contents/MacOS/dosbox-x`)
- Set `launch_cmd` to `[binary_path]` (direct execution, no `open`)
- Source remains `DosboxSource::AppBundle`

This means `Command::new(binary_path)` executes DOSBox directly, so `.current_dir()` propagates and `.wait()` blocks correctly.

### B. Split `run_game()` into prepare + launch (fixes issue 1)

**File: `crates/eisodos-core/src/runner/mod.rs`**

Add a `PreparedGame` struct:

```rust
pub struct PreparedGame {
    pub conf_path: PathBuf,
    pub cached_dir: PathBuf,
    pub was_downloaded: bool,
}
```

Add `prepare_game(game, config) -> Result<PreparedGame>` — does validate + copy + adapt_conf. Sets `was_downloaded = !cache_manager.is_cached(game)` (checked before `copy_game()`).

Add `launch_game(prepared, dosbox) -> Result<ExitStatus>` — calls `launch::launch()`.

Keep `run_game()` as a convenience wrapper calling both (backward compatible).

### C. Update TUI caller

**File: `crates/eisodos/src/tui/app.rs` — `launch_selected()`**

Replace `runner::run_game()` with two-phase flow:

1. Check `self.cached_set.contains(&game.id)` — if not cached, print `"Downloading: {title}"`
2. Call `runner::prepare_game(game, &self.config)`
3. Print `"Launching: {title}"`
4. Call `runner::launch_game(&prepared, dosbox)`
5. Print exit status from the returned `ExitStatus`

### D. Update CLI caller

**File: `crates/eisodos/src/cli/run.rs`**

Same two-phase flow:

1. Create `CacheManager`, check `is_cached(game)` — if not cached, print `"Downloading '{title}'..."`
2. Call `runner::prepare_game(game, config)`
3. Print `"Running '{title}' with {variant}..."`
4. Call `runner::launch_game(&prepared, &dosbox)`

Add `cache::CacheManager` to the existing `eisodos_core` import.

---

## Files Modified

| File                                        | Change                                                                              |
| ------------------------------------------- | ----------------------------------------------------------------------------------- |
| `crates/eisodos-core/src/resolver/macos.rs` | Replace `open -a` with direct binary execution from inside `.app` bundle            |
| `crates/eisodos-core/src/runner/mod.rs`     | Add `PreparedGame`, `prepare_game()`, `launch_game()`; keep `run_game()` as wrapper |
| `crates/eisodos/src/tui/app.rs`             | Update `launch_selected()` for two-phase messaging                                  |
| `crates/eisodos/src/cli/run.rs`             | Update `execute()` for two-phase messaging                                          |

---

## Verification

```bash
cargo build                      # Compiles on all platforms
cargo test                       # All existing tests pass
cargo clippy -- -D warnings      # No warnings
```

Manual testing:

- Run an uncached game: verify "Downloading" then "Launching" messages appear in sequence
- Run a cached game: verify only "Launching" appears (no download message)
- On macOS with `.app` bundle: verify DOSBox blocks until exit, "Game exited" appears only after quitting DOSBox
- On macOS: verify multi-disc game (e.g., Command & Conquer) mounts CD images correctly
