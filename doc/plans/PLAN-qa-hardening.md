# Plan: QA Hardening

## Overview

Implement all 7 findings from the QA report (QA.md) covering resilient XML parsing,
cache corruption recovery, TUI refresh correctness, config editor scroll, path
traversal neutralization, flatpak/snap detection, and preferred-DOSBox warning
accuracy. All findings touch disjoint files, enabling maximum parallelism within
a single implementation stage.

## Goals

- Fix 2 High-severity issues: XML numeric field tolerance and cache corruption fallback
- Fix 3 Medium-severity issues: TUI cached-only refresh, config editor scroll, path traversal neutralization
- Fix 2 Low-severity issues: flatpak/snap PATH detection, unreachable preferred-DOSBox warning
- Add tests for each fix
- Zero new dependencies (which crate already present)

## Execution Diagram

```
[knowledge-bootstrap] --> [qa-fixes] --> [integration-verify]
```

All 7 fixes run as parallel subagents inside the single `qa-fixes` stage (zero file overlap between findings).

---

## Stages

### 1. Knowledge Bootstrap

**Purpose:** Validate existing knowledge and refresh with QA-relevant context.

**Tasks:**
- Run `loom knowledge check` to confirm coverage
- Review existing knowledge files for relevant patterns (error handling, serde conventions)
- Note any QA-relevant conventions not yet captured

**Files:** `doc/loom/knowledge/**`

**Acceptance:** Knowledge check passes with >= 50% coverage.

---

### 2. QA Fixes (7 parallel subagents)

**Purpose:** Implement all 7 QA findings as parallel subagents. No file overlap exists between any pair of findings, so all run concurrently.

**Dependencies:** knowledge-bootstrap

#### Subagent 1 — XML Parsing Resilience (Finding 1, High)

**Files owned:** `crates/eisodos-core/src/catalog/parser.rs`

Change `max_players` from `Option<u8>` to `Option<String>` and `rating` from `Option<f32>` to `Option<String>` in `GameXml`. Convert to typed values in `TryFrom<GameXml>` using `.parse()`, logging and skipping games with unparseable values. Add test with malformed `CommunityStarRating` and `MaxPlayers` values to confirm they're skipped without aborting the parse.

#### Subagent 2 — Cache Corruption Fallback (Finding 2, High)

**Files owned:** `crates/eisodos-core/src/catalog/index.rs`

In `load_or_build`, when `should_rebuild` is false and `decode_from_slice` fails: log a warning, fall back to rebuilding from `source_xml`, and overwrite the corrupt cache. Add test that writes garbage to cache file, then verifies `load_or_build` succeeds by rebuilding from XML.

#### Subagent 3 — Cached-Only View Refresh (Finding 3, Medium)

**Files owned:** `crates/eisodos/src/tui/app.rs`

In `refresh_cache_status()`, after updating `cached_set` (and cache sizes), call `self.filter_games()` when `self.show_cached_only` is true. This ensures the visible list reflects cache mutations immediately.

#### Subagent 4 — Config Editor Downward Scroll (Finding 4, Medium)

**Files owned:** `crates/eisodos/src/tui/config_editor.rs`

In `adjust_scroll()`, add symmetric downward bound check. The function needs access to `max_visible` (computed as `area.height / 4` in `render_form`). Either pass `max_visible` as a parameter or compute it from the editor's field count. The logic:
  - if `focused < scroll_offset` then `scroll_offset = focused`
  - if `focused >= scroll_offset + max_visible` then `scroll_offset = focused - max_visible + 1`

#### Subagent 5 — Path Traversal Neutralization (Finding 5, Medium)

**Files owned:** `crates/eisodos-core/src/runner/dosbox_conf.rs`

When interior path traversal is detected (line 349-356), instead of returning the original token unchanged, comment out the line by prepending `REM ` (DOSBox no-op). Update the existing test at line 577 to assert the line is neutralized (contains `REM` or does not contain the traversal path as an active mount).

#### Subagent 6 — Flatpak/Snap PATH Detection (Finding 6, Low)

**Files owned:** `crates/eisodos-core/src/resolver/flatpak.rs`, `crates/eisodos-core/src/resolver/snap.rs`

Replace hardcoded `/usr/bin/flatpak` and `/usr/bin/snap` existence checks with `which::which("flatpak")` / `which::which("snap")`. The `which` crate is already in eisodos-core's dependencies.

#### Subagent 7 — Preferred DOSBox Warning (Finding 7, Low)

**Files owned:** `crates/eisodos/src/cli/resolve.rs`

When `config.preferred_dosbox` is set and `selected` is `Some`, compare the selected variant against the preferred string. If they don't match, print the warning. This replaces the current `selected.is_none()` check which is effectively unreachable due to fallback behavior.

**Files (all, for stage):**
- `crates/eisodos-core/src/catalog/parser.rs`
- `crates/eisodos-core/src/catalog/index.rs`
- `crates/eisodos/src/tui/app.rs`
- `crates/eisodos/src/tui/config_editor.rs`
- `crates/eisodos-core/src/runner/dosbox_conf.rs`
- `crates/eisodos-core/src/resolver/flatpak.rs`
- `crates/eisodos-core/src/resolver/snap.rs`
- `crates/eisodos/src/cli/resolve.rs`

**Acceptance:** `cargo test --workspace` and `cargo clippy --workspace --all-targets -- -D warnings`

---

### 3. Integration Verification

**Purpose:** Verify all 7 fixes integrate correctly after merge, run full test suite, perform code review, and curate knowledge.

**Dependencies:** qa-fixes

**Tasks:**

_Build and Test:_
- `cargo test --workspace` — all tests pass
- `cargo clippy --workspace --all-targets -- -D warnings` — zero warnings
- `cargo build` — clean build

_Functional Verification:_
- Verify XML parsing with malformed numerics doesn't abort (grep for string-typed fields in parser.rs)
- Verify cache decode failure path has fallback logic (grep for rebuild-on-error in index.rs)
- Verify `filter_games` call in `refresh_cache_status` (grep in app.rs)
- Verify bidirectional scroll logic in `adjust_scroll` (grep in config_editor.rs)
- Verify traversal path is neutralized, not returned unchanged (grep in dosbox_conf.rs)
- Verify `which::which` usage in flatpak.rs and snap.rs
- Verify variant comparison in resolve.rs warning logic

_Code Review:_
- Spawn parallel review subagents (security, architecture, testing)
- Fix all issues found

_Knowledge Curation:_
- Read stage memory and promote valuable insights
- Update mistakes.md if any patterns discovered

**Acceptance:** Full build + test + clippy clean.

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
        - "~/.gnupg/**"
      deny_write:
        - ".work/stages/**"
        - "doc/loom/knowledge/**"
      allow_write:
        - "crates/**"
    network:
      allowed_domains: []
      allow_local_binding: false
      allow_unix_sockets: false
  stages:
    - id: knowledge-bootstrap
      name: "Bootstrap Knowledge Base"
      stage_type: knowledge
      description: |
        Validate existing knowledge coverage and refresh with QA-relevant context.

        Use parallel subagents and skills to maximize performance.

        Steps:
        1. Run loom knowledge check to confirm coverage >= 50%
        2. Read existing knowledge files (architecture, patterns, conventions)
        3. Review error handling patterns and serde conventions relevant to QA fixes
        4. Note any gaps in knowledge related to:
           - XML deserialization error handling
           - Cache invalidation/rebuild patterns
           - TUI state management after mutations
           - DOSBox conf rewriting security model
        5. Update knowledge files if meaningful gaps found

        MEMORY RECORDING:
        - Record insights: loom memory note "observation"
        - Before completing: loom memory list
      dependencies: []
      acceptance:
        - "loom knowledge check --min-coverage 50"
      files:
        - "doc/loom/knowledge/**"
      working_dir: "."
      artifacts:
        - "doc/loom/knowledge/architecture.md"

    - id: qa-fixes
      name: "QA Hardening Fixes"
      stage_type: standard
      description: |
        Implement all 7 QA findings as parallel subagents. All findings touch
        disjoint files, so all 7 subagents run concurrently with zero conflict.

        Use parallel subagents and skills to maximize performance.

        EXECUTION PLAN (7 parallel subagents):

        Subagent 1 - XML Parsing Resilience (Finding 1, High):
          Assignment: Make XML parsing tolerant of malformed numeric fields
          Files owned: crates/eisodos-core/src/catalog/parser.rs
          Files read-only: none
          Tasks:
            - Change GameXml fields max_players from Option<u8> to Option<String>
              and rating from Option<f32> to Option<String>
            - In TryFrom<GameXml>, parse these strings to their typed values using
              .parse::<u8>() and .parse::<f32>(), with None on parse failure
              (log warning for bad values, do not skip the game entirely for numeric issues)
            - Update the Game struct assignment to use the converted values
            - Add test: XML with CommunityStarRating="not-a-number" and MaxPlayers="abc"
              should parse successfully, skipping those fields (set to None) while keeping
              the game in the results
            - Verify existing tests still pass
          Acceptance: cargo test -p eisodos-core -- catalog::parser

        Subagent 2 - Cache Corruption Fallback (Finding 2, High):
          Assignment: Recover from corrupt index cache by rebuilding from XML
          Files owned: crates/eisodos-core/src/catalog/index.rs
          Files read-only: crates/eisodos-core/src/catalog/parser.rs
          Tasks:
            - In load_or_build, when should_rebuild is false: wrap the decode_from_slice
              call in a match. On decode error, log a warning and fall through to rebuild
              from source_xml (reuse the existing rebuild logic). Overwrite the corrupt cache.
            - Add test: create valid cache, overwrite with garbage bytes, call load_or_build,
              assert it succeeds and returns the correct number of games from XML source
          Acceptance: cargo test -p eisodos-core -- catalog::index

        Subagent 3 - Cached-Only View Refresh (Finding 3, Medium):
          Assignment: Re-filter game list after cache mutations in cached-only mode
          Files owned: crates/eisodos/src/tui/app.rs
          Files read-only: none
          Tasks:
            - In refresh_cache_status(), after updating cached_set and loading cache sizes,
              call self.filter_games() when self.show_cached_only is true
            - This ensures deleted/added games are immediately reflected in the visible list
          Acceptance: cargo test -p eisodos

        Subagent 4 - Config Editor Downward Scroll (Finding 4, Medium):
          Assignment: Fix config editor scroll to handle downward movement
          Files owned: crates/eisodos/src/tui/config_editor.rs
          Files read-only: none
          Tasks:
            - The adjust_scroll function currently only handles upward scroll correction
            - Add a max_visible field to ConfigEditorState (set during editor initialization
              or update it in render_form before calling adjust_scroll)
            - Alternative: pass max_visible as parameter to adjust_scroll
            - Add the downward bound: if focused >= scroll_offset + max_visible then
              scroll_offset = focused - max_visible + 1
            - Choose the simplest approach that doesn't break existing code
          Acceptance: cargo test -p eisodos

        Subagent 5 - Path Traversal Neutralization (Finding 5, Medium):
          Assignment: Neutralize dangerous mount paths instead of returning them unchanged
          Files owned: crates/eisodos-core/src/runner/dosbox_conf.rs
          Files read-only: none
          Tasks:
            - In the rewrite_token function, when interior path traversal is detected
              (the block at lines 349-356), instead of returning token.to_string(),
              return a commented-out version: format REM followed by the original line
              context, or return an empty string to effectively remove the path
            - The parent rewrite_line function should handle this: when rewrite_token
              returns an empty/sentinel value, comment out the entire mount line
            - Update test_rewrite_rejects_interior_traversal to assert the dangerous
              path is neutralized (e.g., line starts with REM or path is not present
              as an active mount/imgmount command)
          Acceptance: cargo test -p eisodos-core -- runner::dosbox_conf

        Subagent 6 - Flatpak/Snap PATH Detection (Finding 6, Low):
          Assignment: Use which::which instead of hardcoded /usr/bin paths
          Files owned: crates/eisodos-core/src/resolver/flatpak.rs,
                       crates/eisodos-core/src/resolver/snap.rs
          Files read-only: none
          Tasks:
            - In flatpak.rs discover(), replace
              std::path::Path::new("/usr/bin/flatpak").exists()
              with which::which("flatpak").is_ok()
            - In snap.rs discover(), replace
              std::path::Path::new("/usr/bin/snap").exists()
              with which::which("snap").is_ok()
            - The which crate is already a dependency of eisodos-core
          Acceptance: cargo test -p eisodos-core -- resolver

        Subagent 7 - Preferred DOSBox Warning (Finding 7, Low):
          Assignment: Fix unreachable preferred-DOSBox warning
          Files owned: crates/eisodos/src/cli/resolve.rs
          Files read-only: crates/eisodos-core/src/resolver/mod.rs (for variant matching logic)
          Tasks:
            - In the preferred_dosbox check block (lines 51-58), replace the
              selected.is_none() condition with a variant mismatch check
            - When selected is Some, compare selected.variant against the preferred
              string (lowercase matching: "dosbox-x"/"dosboxx" -> DosboxX,
              "staging"/"dosbox-staging" -> Staging, "dosbox"/"classic" -> Classic)
            - Warn when preference was set but a different variant was selected
            - Keep the existing warning message format
          Acceptance: cargo test -p eisodos

        MEMORY RECORDING (use memory ONLY - never knowledge):
        - Record insights: loom memory note "observation"
        - Record decisions: loom memory decision "choice" --context "why"
        - Before completing: loom memory list
      dependencies:
        - "knowledge-bootstrap"
      acceptance:
        - "cargo test --workspace"
        - "cargo clippy --workspace --all-targets -- -D warnings"
      files:
        - "crates/eisodos-core/src/catalog/parser.rs"
        - "crates/eisodos-core/src/catalog/index.rs"
        - "crates/eisodos/src/tui/app.rs"
        - "crates/eisodos/src/tui/config_editor.rs"
        - "crates/eisodos-core/src/runner/dosbox_conf.rs"
        - "crates/eisodos-core/src/resolver/flatpak.rs"
        - "crates/eisodos-core/src/resolver/snap.rs"
        - "crates/eisodos/src/cli/resolve.rs"
      working_dir: "."
      artifacts:
        - "crates/eisodos-core/src/catalog/parser.rs"
        - "crates/eisodos-core/src/catalog/index.rs"
        - "crates/eisodos-core/src/runner/dosbox_conf.rs"
        - "crates/eisodos-core/src/resolver/flatpak.rs"
        - "crates/eisodos-core/src/resolver/snap.rs"
        - "crates/eisodos/src/tui/app.rs"
        - "crates/eisodos/src/tui/config_editor.rs"
        - "crates/eisodos/src/cli/resolve.rs"
      wiring:
        - source: "crates/eisodos-core/src/catalog/parser.rs"
          pattern: "Option<String>"
          description: "GameXml numeric fields are parsed as strings for resilience"
        - source: "crates/eisodos-core/src/catalog/index.rs"
          pattern: "rebuild"
          description: "Cache decode failure triggers rebuild from XML"
        - source: "crates/eisodos-core/src/resolver/flatpak.rs"
          pattern: "which::which"
          description: "Flatpak detection uses PATH-based resolution"
        - source: "crates/eisodos-core/src/resolver/snap.rs"
          pattern: "which::which"
          description: "Snap detection uses PATH-based resolution"

    - id: integration-verify
      name: "Integration Verification"
      stage_type: integration-verify
      description: |
        Final verification after all QA fixes are merged.

        Use parallel subagents and skills to maximize performance.

        CRITICAL: Verify FUNCTIONAL INTEGRATION, not just tests passing.

        Build and Test:
        1. cargo test --workspace (all tests pass)
        2. cargo clippy --workspace --all-targets -- -D warnings (zero warnings)
        3. cargo build (clean build)
        4. cargo fmt --check (formatting OK)

        FUNCTIONAL VERIFICATION (MANDATORY):
        5. Verify Finding 1: grep for Option<String> in GameXml for max_players and rating
        6. Verify Finding 2: grep for fallback/rebuild logic on decode error in index.rs
        7. Verify Finding 3: grep for filter_games call in refresh_cache_status
        8. Verify Finding 4: grep for downward scroll bound in adjust_scroll
        9. Verify Finding 5: grep for REM or neutralization in traversal rejection path
        10. Verify Finding 6: grep for which::which in flatpak.rs and snap.rs
        11. Verify Finding 7: grep for variant comparison in resolve.rs warning block

        CODE REVIEW (MANDATORY):
        12. Spawn parallel review subagents:
            - security-engineer: Review path traversal fix (F5), XML parsing (F1)
            - senior-software-engineer: Architecture, error handling patterns
            - /testing skill: Coverage gaps, edge cases
        13. Fix ALL issues found by reviewers

        KNOWLEDGE CURATION (MANDATORY):
        14. Read all stage memory: loom memory show --all
        15. Curate valuable insights to knowledge files
        16. Update mistakes.md with any lessons learned
      dependencies:
        - "qa-fixes"
      acceptance:
        - "cargo test --workspace"
        - "cargo clippy --workspace --all-targets -- -D warnings"
        - "cargo build"
        - "cargo fmt --check"
      files: []
      working_dir: "."
      truths:
        - "cargo test --workspace"
        - "cargo clippy --workspace --all-targets -- -D warnings"
      wiring:
        - source: "crates/eisodos-core/src/catalog/parser.rs"
          pattern: "Option<String>"
          description: "Numeric XML fields parsed as strings for resilience"
        - source: "crates/eisodos-core/src/catalog/index.rs"
          pattern: "warn"
          description: "Cache decode failure logs warning before rebuild"
        - source: "crates/eisodos/src/tui/app.rs"
          pattern: "filter_games"
          description: "filter_games called in refresh_cache_status"
        - source: "crates/eisodos/src/tui/config_editor.rs"
          pattern: "max_visible"
          description: "Downward scroll bound uses max_visible"
        - source: "crates/eisodos-core/src/runner/dosbox_conf.rs"
          pattern: "REM"
          description: "Traversal paths are neutralized with REM"
        - source: "crates/eisodos-core/src/resolver/flatpak.rs"
          pattern: "which::which"
          description: "Flatpak uses PATH-based discovery"
        - source: "crates/eisodos-core/src/resolver/snap.rs"
          pattern: "which::which"
          description: "Snap uses PATH-based discovery"
        - source: "crates/eisodos/src/cli/resolve.rs"
          pattern: "variant"
          description: "Preferred DOSBox warning compares variants"
```

<!-- END loom METADATA -->
