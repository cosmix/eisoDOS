//! Shared path-sanitization primitives for the DOSBox and 86Box config
//! adapters (`runner::dosbox_conf`, `runner::eighty_six_box_conf`,
//! `runner::dosbox_overrides`).
//!
//! Both adapters process path-like values from an untrusted, semi-trusted
//! source (a collection metadata zip) and must confine every resulting path
//! to the cached game directory. Before this module existed, each adapter
//! reimplemented that confinement independently and diverged: the 86Box
//! adapter's absolute/drive-letter check ran only once, before its leading
//! `../` strip loop, which let `..//etc/passwd` survive the strip as a
//! residual-rooted `/etc/passwd` with no re-confinement step (2026-07-21
//! security review, finding 2.2).
//!
//! The fix is structural, not just an added check: [`confine`] and
//! [`sanitize_relative`] are built so that returning attacker-controlled
//! raw bytes is impossible. Both walk the normalized token's
//! [`std::path::Component`]s and copy forward only `Component::Normal`
//! parts — `RootDir`, `Prefix` (drive letters), and `ParentDir` (interior
//! traversal) are structurally excluded from the output rather than
//! detected-and-rejected by a separate check that a future edit could skip.

use std::path::{Component, Path, PathBuf};

/// Normalize path separators: DOSBox/86Box config values use Windows-style
/// backslashes; everything downstream (including this module) works on
/// forward slashes.
pub(crate) fn normalize_separators(input: &str) -> String {
    input.replace('\\', "/")
}

/// True when `normalized` (already `/`-separated) is rooted in a way that
/// must never be trusted as a fragment of a confined path: a Unix absolute
/// path (`/etc/passwd`), a UNC path (`\\server\share` normalizes to
/// `//server/share`, which also starts with `/`), or a Windows drive-letter
/// path (`C:/Windows`).
fn is_rooted(normalized: &str) -> bool {
    if normalized.starts_with('/') {
        return true;
    }
    let bytes = normalized.as_bytes();
    bytes.len() > 1 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

/// Strip a leading `./` and then any run of leading `../` segments.
///
/// This does NOT strip interior traversal (`a/../b`) — that is rejected
/// entirely by [`sanitize_relative`]'s component walk. Leading traversal is
/// intentionally tolerated here because callers redirect it to a different
/// (still trusted) base directory rather than rejecting it outright — e.g.
/// `dosbox_conf::rewrite_path_token` re-bases a leading-`../` token onto
/// `game_dir` instead of `cached_dir`.
fn strip_leading_parent_dirs(normalized: &str) -> &str {
    let mut stripped = normalized.strip_prefix("./").unwrap_or(normalized);
    while let Some(rest) = stripped.strip_prefix("../") {
        stripped = rest;
    }
    if stripped == ".." || stripped == "." {
        stripped = "";
    }
    stripped
}

/// Validate an untrusted, possibly Windows-style path token and return a
/// traversal-free, non-rooted relative path safe to join onto any base
/// directory — or `None` if the token cannot be reduced to one.
///
/// `None` covers: interior traversal (`Component::ParentDir` anywhere but
/// stripped-leading position) and any token that is still rooted (absolute,
/// UNC, or drive-letter) *after* the leading-`../` strip — this second,
/// post-strip check is what closes the `..//etc/passwd` bypass (finding
/// 2.2): normalizing then stripping one leading `../` from `..//etc/passwd`
/// leaves a residual `/etc/passwd`, which the pre-strip-only check in the
/// original 86Box adapter never re-examined.
///
/// Callers that want "neutralize by redirecting into a base directory"
/// semantics (both adapters' existing behavior for absolute/drive-letter
/// paths) should treat `None` the same as an empty relative path — see
/// [`confine`].
pub fn sanitize_relative(raw: &str) -> Option<PathBuf> {
    let normalized = normalize_separators(raw);

    if is_rooted(&normalized) {
        return None;
    }

    let stripped = strip_leading_parent_dirs(&normalized);

    if is_rooted(stripped) {
        return None;
    }

    let mut safe = PathBuf::new();
    for component in Path::new(stripped).components() {
        match component {
            Component::Normal(part) => safe.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }

    Some(safe)
}

/// Confine `raw` under `base`: sanitize it via [`sanitize_relative`] and
/// join the result onto `base`.
///
/// This is the mandatory "make it structurally impossible to return a raw
/// string" step from the security review's recommended fix: the only way to
/// get a `PathBuf` out of this function is `base.join(<only-Normal-
/// components>)`, so an attacker-controlled token can never produce a path
/// outside `base` — not through a bypass this function's author forgot to
/// check for, but because the code path to do so does not exist.
///
/// A token that sanitizes to nothing (empty string, bare `.`/`..`, or a
/// rejected rooted/traversal token) returns `base` itself — this is the
/// existing "redirect into the cached/game dir" behavior both adapters use
/// instead of dropping the containing command.
pub fn confine(base: &Path, raw: &str) -> PathBuf {
    match sanitize_relative(raw) {
        Some(rel) if !rel.as_os_str().is_empty() => base.join(rel),
        _ => base.to_path_buf(),
    }
}

/// Render `path` as a forward-slash string, the form both DOSBox and 86Box
/// config files expect regardless of host OS.
pub fn to_forward_slash_string(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// Fail-closed heuristic (security review finding 2.6): true when `value`
/// looks like it might encode a filesystem path even though its key isn't
/// on an adapter's path-key allowlist. Used so an INI/config key an adapter
/// doesn't yet recognize can't smuggle a traversal/absolute/UNC/drive-letter
/// path through untouched — the allowlist stays the primary mechanism, this
/// is the backstop for keys it misses.
pub fn looks_path_like(value: &str) -> bool {
    let v = value.trim();
    if v.is_empty() {
        return false;
    }
    if v.contains('/') || v.contains('\\') || v.contains("..") {
        return true;
    }
    let bytes = v.as_bytes();
    bytes.len() > 1 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

#[cfg(test)]
mod tests {
    use super::*;

    // ── sanitize_relative: adversarial corpus ──────────────────────────

    #[test]
    fn test_dotdot_slashslash_prefix_rejected() {
        // The finding 2.2 bypass: stripping one leading "../" from
        // "..//etc/passwd" leaves a residual-rooted "/etc/passwd" that must
        // be caught by the post-strip rootedness re-check.
        assert_eq!(sanitize_relative("..//etc/passwd"), None);
    }

    #[test]
    fn test_dotdot_backslash_etc_passwd_rejected() {
        // Windows-native form of the same finding-2.2 bypass as
        // `test_dotdot_slashslash_prefix_rejected`: literal `..\\etc\passwd`
        // (double backslash after the leading dots) normalizes to the
        // identical "..//etc/passwd" that must be rejected post-strip.
        assert_eq!(sanitize_relative("..\\\\etc\\passwd"), None);
    }

    #[test]
    fn test_leading_dotdot_slashslash_mixed() {
        assert_eq!(sanitize_relative("../..//x"), None);
    }

    #[test]
    fn test_absolute_unix_path_rejected() {
        assert_eq!(sanitize_relative("/etc/passwd"), None);
    }

    #[test]
    fn test_windows_absolute_path_rejected() {
        assert_eq!(sanitize_relative("C:\\Windows\\System32"), None);
    }

    #[test]
    fn test_unc_path_rejected() {
        assert_eq!(sanitize_relative("\\\\server\\share"), None);
    }

    #[test]
    fn test_interior_traversal_rejected() {
        assert_eq!(sanitize_relative("a/../b"), None);
    }

    #[test]
    fn test_current_dir_prefix_stripped() {
        assert_eq!(sanitize_relative("./x"), Some(PathBuf::from("x")));
    }

    #[test]
    fn test_empty_string_sanitizes_to_empty_path() {
        assert_eq!(sanitize_relative(""), Some(PathBuf::from("")));
    }

    #[test]
    fn test_plain_relative_path_preserved() {
        assert_eq!(
            sanitize_relative("eXoDOS/kyra1"),
            Some(PathBuf::from("eXoDOS/kyra1"))
        );
    }

    #[test]
    fn test_bare_filename_preserved() {
        assert_eq!(
            sanitize_relative("W98-C.vhd"),
            Some(PathBuf::from("W98-C.vhd"))
        );
    }

    #[test]
    fn test_leading_traversal_stripped_to_safe_relative() {
        assert_eq!(
            sanitize_relative("../../eXoWin9x/SomeGame/disk.vhd"),
            Some(PathBuf::from("eXoWin9x/SomeGame/disk.vhd"))
        );
    }

    #[test]
    fn test_mixed_separators_normalized() {
        assert_eq!(
            sanitize_relative(".\\eXoDOS\\kyra1"),
            Some(PathBuf::from("eXoDOS/kyra1"))
        );
    }

    #[test]
    fn test_bare_dotdot_sanitizes_to_empty() {
        assert_eq!(sanitize_relative(".."), Some(PathBuf::from("")));
    }

    // ── confine: structural confinement ─────────────────────────────────

    #[test]
    fn test_confine_dotdot_slashslash_redirects_to_base() {
        let base = Path::new("/cache/game");
        assert_eq!(confine(base, "..//etc/passwd"), base);
    }

    #[test]
    fn test_confine_absolute_redirects_to_base() {
        let base = Path::new("/cache/game");
        assert_eq!(confine(base, "/etc/passwd"), base);
    }

    #[test]
    fn test_confine_relative_joins_onto_base() {
        let base = Path::new("/cache/game");
        assert_eq!(confine(base, "eXoDOS/kyra1"), base.join("eXoDOS/kyra1"));
    }

    #[test]
    fn test_confine_leading_traversal_joins_onto_base_after_strip() {
        let base = Path::new("/cache/game");
        assert_eq!(
            confine(base, "../../data/save.img"),
            base.join("data/save.img")
        );
    }

    // ── looks_path_like: fail-closed heuristic ──────────────────────────

    #[test]
    fn test_looks_path_like_detects_slashes_and_traversal() {
        assert!(looks_path_like("a/b"));
        assert!(looks_path_like("a\\b"));
        assert!(looks_path_like(".."));
        assert!(looks_path_like("C:\\Windows"));
        assert!(!looks_path_like("auto"));
        assert!(!looks_path_like("128"));
        assert!(!looks_path_like(""));
    }
}
