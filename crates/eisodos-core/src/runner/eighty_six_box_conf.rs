use std::fs;
use std::path::{Path, PathBuf};

use crate::path_sanitizer;
use crate::EisodosError;

/// Known child/runtime VHD filenames referenced by bare name in eXoWin9x 86Box
/// game configs. These are differencing (child) VHDs created at launch time
/// under `<game_dir>/` and resolved by 86Box via `--vmpath`.
const PARENT_VHD_NAMES: &[&str] = &[
    "W98-C.vhd",
    "W98-C-Net.vhd",
    "W98-C-Net2.vhd",
    "Win95DX8.vhd",
    "Win98Chinese.vhd",
    "win98Jap.vhd",
];

/// Scan `dir` for the best 86Box .cfg file to use as input.
///
/// Selection order:
/// 1. "Play.cfg" or "86box.cfg" (preferred by name, case-insensitive)
/// 2. First file alphabetically among all `.cfg` files
///
/// "86box_adapted.cfg" (our own output) is always skipped.
///
/// Returns `Ok(None)` when the directory was read successfully but contains no
/// `.cfg` file — the expected "fall back to the DOSBox-X path" case. A genuine
/// I/O failure (permission denied, directory vanished, etc.) is returned as
/// `Err` instead, so callers can distinguish "no .cfg here" from "couldn't
/// even check" rather than conflating both into one `Err(_)` branch.
pub fn find_cfg_file(dir: &Path) -> Result<Option<PathBuf>, EisodosError> {
    let mut cfg_files = Vec::new();

    for entry in fs::read_dir(dir).map_err(EisodosError::Io)? {
        let entry = entry.map_err(EisodosError::Io)?;
        let path = entry.path();

        if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
            // Skip our own adapted output
            if name == "86box_adapted.cfg" {
                continue;
            }
        }

        if path
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| s.eq_ignore_ascii_case("cfg"))
            .unwrap_or(false)
        {
            cfg_files.push(path);
        }
    }

    cfg_files.sort_by_key(|path| {
        path.file_name()
            .and_then(|name| name.to_str())
            .map(|name| name.to_ascii_lowercase())
            .unwrap_or_default()
    });

    // Preferred names — first match wins
    for preferred_name in &["play.cfg", "86box.cfg"] {
        if let Some(preferred) = cfg_files.iter().find(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .map(|name| name.eq_ignore_ascii_case(preferred_name))
                .unwrap_or(false)
        }) {
            return Ok(Some(preferred.clone()));
        }
    }

    Ok(cfg_files.into_iter().next())
}

/// Adapt an 86Box config file for the given cached directory.
///
/// Rewrites path values for the allowlisted path-bearing keys (`hdd_NN_fn`,
/// `cdrom_NN_image_path`, `fdd_NN_fn`, `mo_NN_fn`, `zip_NN_fn`) AND, as a
/// fail-closed backstop for keys this adapter doesn't yet recognize, any
/// other key whose value looks path-like (contains a separator, `..`, or a
/// drive-letter pattern — see [`crate::path_sanitizer::looks_path_like`]).
///
/// Rewriting rules (shared with the DOSBox conf adapter via
/// [`crate::path_sanitizer`]):
/// - Values with leading `../` components (any depth): stripped, then
///   confined under `cached_dir` — the remainder becomes a path relative to
///   `cached_dir` (the Win9x collection structure is preserved inside the
///   cache).
/// - Interior traversal, absolute paths, UNC paths, and drive-letter paths
///   are neutralized by redirecting into `cached_dir`, checked both before
///   AND after leading-`../` stripping so a residual leading `/` (e.g.
///   `..//etc/passwd` after stripping one `../`) cannot survive.
/// - Bare filenames matching known child VHD names (case-insensitive):
///   passed through unchanged; 86Box resolves them via `--vmpath` and the
///   child VHD is created at launch time by the VHD module.
/// - All other values: backslashes replaced with forward slashes.
///
/// Output is written to `cached_dir/86box_adapted.cfg`.
pub fn adapt_cfg(cached_dir: &Path) -> Result<PathBuf, EisodosError> {
    let cfg_file = find_cfg_file(cached_dir)?
        .ok_or_else(|| EisodosError::Runner("No .cfg file found in directory".to_string()))?;

    let content = fs::read_to_string(&cfg_file).map_err(EisodosError::Io)?;

    let adapted = rewrite_cfg(&content, cached_dir);

    let output_path = cached_dir.join("86box_adapted.cfg");
    fs::write(&output_path, adapted).map_err(EisodosError::Io)?;

    Ok(output_path)
}

/// Returns `true` when `key` is a path-bearing 86Box key we should rewrite.
///
/// Recognised patterns (`NN` is one or more ASCII digits):
/// - `hdd_NN_fn`            (hard disk image filename)
/// - `cdrom_NN_image_path`  (CD-ROM image path)
/// - `fdd_NN_fn`            (floppy disk image filename)
/// - `mo_NN_fn`             (magneto-optical image filename)
/// - `zip_NN_fn`            (ZIP removable-media image filename)
///
/// This allowlist is not the only protection — [`rewrite_cfg`] also applies
/// [`crate::path_sanitizer::looks_path_like`] as a fail-closed backstop for
/// keys not covered here (security review finding 2.6).
fn is_path_key(key: &str) -> bool {
    let k = key.trim().to_ascii_lowercase();

    const PATTERNS: &[(&str, &str)] = &[
        ("hdd_", "_fn"),
        ("fdd_", "_fn"),
        ("mo_", "_fn"),
        ("zip_", "_fn"),
        ("cdrom_", "_image_path"),
    ];

    for (prefix, suffix) in PATTERNS {
        if let Some(rest) = k.strip_prefix(prefix) {
            if let Some(idx) = rest.find('_') {
                let (digits, found_suffix) = rest.split_at(idx);
                if !digits.is_empty()
                    && digits.chars().all(|c| c.is_ascii_digit())
                    && found_suffix == *suffix
                {
                    return true;
                }
            }
        }
    }

    false
}

/// Returns `true` if `basename` (case-insensitive) matches a known parent VHD name.
fn is_parent_vhd(basename: &str) -> bool {
    PARENT_VHD_NAMES
        .iter()
        .any(|name| name.eq_ignore_ascii_case(basename))
}

/// Rewrite a single path value from an 86Box config.
///
/// Bare filenames matching a known child VHD name pass through unqualified
/// (86Box resolves them relative to `--vmpath` at launch time). Every other
/// value is routed through the shared [`path_sanitizer::confine`], which
/// strips leading `../` traversal, rejects interior traversal and rooted
/// (absolute/UNC/drive-letter) forms both before AND after stripping, and
/// rebuilds the result exclusively from validated path components joined
/// onto `cached_dir` — this is what actually uses the `cached_dir`
/// parameter, closing the finding-2.2 hole where it sat unused and the
/// adapter returned a bare, unconfined string.
fn rewrite_value(value: &str, cached_dir: &Path) -> String {
    let normalised = path_sanitizer::normalize_separators(value);

    if !normalised.contains('/') && is_parent_vhd(&normalised) {
        return normalised;
    }

    path_sanitizer::to_forward_slash_string(&path_sanitizer::confine(cached_dir, &normalised))
}

fn rewrite_cfg(content: &str, cached_dir: &Path) -> String {
    let mut result = String::with_capacity(content.len());

    for line in content.lines() {
        let trimmed = line.trim();

        // Pass through blank lines, comments, and section headers unchanged
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with('[') {
            result.push_str(line);
            result.push('\n');
            continue;
        }

        if let Some((key, value)) = trimmed.split_once('=') {
            let value = value.trim();
            // Allowlisted path keys are always rewritten; any other key
            // whose value merely looks path-like is rewritten too, as a
            // fail-closed backstop for path-bearing keys the allowlist
            // doesn't (yet) name (finding 2.6).
            if is_path_key(key) || path_sanitizer::looks_path_like(value) {
                let rewritten = rewrite_value(value, cached_dir);
                result.push_str(key);
                result.push('=');
                result.push_str(&rewritten);
                result.push('\n');
                continue;
            }
        }

        result.push_str(line);
        result.push('\n');
    }

    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    // ── rewrite_value tests ─────────────────────────────────────────────────

    #[test]
    fn test_bare_vhd_name_passthrough() {
        let cached_dir = Path::new("/cache/mygame");
        let result = rewrite_value("W98-C.vhd", cached_dir);
        assert_eq!(result, "W98-C.vhd");
    }

    #[test]
    fn test_bare_vhd_name_case_insensitive() {
        let cached_dir = Path::new("/cache/mygame");
        // All known child VHDs — each should pass through unchanged (bare name)
        for vhd in PARENT_VHD_NAMES {
            let result = rewrite_value(vhd, cached_dir);
            assert_eq!(
                result, *vhd,
                "VHD '{}' should pass through unchanged, got: {}",
                vhd, result
            );
        }
    }

    #[test]
    fn test_relative_path_stripping() {
        let cached_dir = Path::new("/cache");
        // ../../eXoWin9x/SomeGame/... → confined under cached_dir (the
        // structural fix: every non-bare-VHD value is now rebased via
        // `path_sanitizer::confine` rather than returned as a bare string).
        let result = rewrite_value("../../eXoWin9x/SomeGame/disk.img", cached_dir);
        assert_eq!(result, "/cache/eXoWin9x/SomeGame/disk.img");
    }

    #[test]
    fn test_relative_path_many_leading_dotdot() {
        let cached_dir = Path::new("/cache");
        // More than two levels of ../ should all be stripped, then confined.
        let result = rewrite_value("../../../../deep/path/image.vhd", cached_dir);
        assert_eq!(result, "/cache/deep/path/image.vhd");
    }

    #[test]
    fn test_backslash_normalisation() {
        let cached_dir = Path::new("/cache");
        let result = rewrite_value("..\\..\\eXoWin9x\\SomeGame\\disk.img", cached_dir);
        assert_eq!(result, "/cache/eXoWin9x/SomeGame/disk.img");
    }

    #[test]
    fn test_backslash_normalisation_bare_vhd() {
        let cached_dir = Path::new("/cache");
        // Bare child VHD names should pass through unchanged
        let result = rewrite_value("W98-C-Net.vhd", cached_dir);
        assert_eq!(result, "W98-C-Net.vhd");
    }

    #[test]
    fn test_non_bare_value_confined_even_without_traversal() {
        let cached_dir = Path::new("/cache");
        // Not a known VHD name and no traversal — still confined under
        // cached_dir, since confinement is now unconditional for anything
        // that isn't a recognized bare VHD name (never return a raw string).
        let result = rewrite_value("somepath/to/file.img", cached_dir);
        assert_eq!(result, "/cache/somepath/to/file.img");
    }

    #[test]
    fn test_rewrite_rejects_interior_traversal() {
        let cached_dir = Path::new("/cache");
        // Interior traversal is neutralized by redirecting to cached_dir
        // itself (matches the DOSBox adapter's existing redirect semantics).
        let result = rewrite_value("eXoWin9x/../../etc/passwd", cached_dir);
        assert_eq!(
            result, "/cache",
            "Interior traversal should redirect to cached_dir"
        );
    }

    #[test]
    fn test_rewrite_rejects_absolute_path() {
        let cached_dir = Path::new("/cache");
        // Absolute Unix path
        let result = rewrite_value("/etc/shadow", cached_dir);
        assert_eq!(
            result, "/cache",
            "Absolute path should redirect to cached_dir"
        );
    }

    #[test]
    fn test_rewrite_rejects_windows_absolute_path() {
        let cached_dir = Path::new("/cache");
        // Windows-style absolute path
        let result = rewrite_value("C:\\Windows\\System32\\config", cached_dir);
        assert_eq!(
            result, "/cache",
            "Windows absolute path should redirect to cached_dir"
        );
    }

    #[test]
    fn test_dotdot_slashslash_prefix_confined() {
        // Finding 2.2: stripping one leading "../" from "..//etc/passwd"
        // used to leave a residual-rooted "/etc/passwd" that the old
        // pre-strip-only absolute check never re-examined, so it was
        // returned byte-for-byte. Must now redirect into cached_dir.
        let cached_dir = Path::new("/cache/mygame");
        let result = rewrite_value("..//etc/passwd", cached_dir);
        assert_eq!(result, "/cache/mygame");
        assert!(!result.contains("/etc/passwd"));
    }

    #[test]
    fn test_dotdot_backslash_prefix_confined() {
        // Windows-native form of the same 2.2 bypass.
        let cached_dir = Path::new("/cache/mygame");
        let result = rewrite_value("..\\\\etc\\passwd", cached_dir);
        assert_eq!(result, "/cache/mygame");
        assert!(!result.contains("/etc/passwd"));
    }

    #[test]
    fn test_unc_path_confined() {
        let cached_dir = Path::new("/cache/mygame");
        let result = rewrite_value("\\\\server\\share\\secrets", cached_dir);
        assert_eq!(result, "/cache/mygame");
        assert!(!result.contains("server"));
    }

    // ── is_path_key tests ───────────────────────────────────────────────────

    #[test]
    fn test_is_path_key_hdd() {
        assert!(is_path_key("hdd_01_fn"));
        assert!(is_path_key("hdd_02_fn"));
        assert!(is_path_key("HDD_01_FN")); // case insensitive
        assert!(!is_path_key("hdd_01_size"));
        assert!(!is_path_key("hdd_fn"));
    }

    #[test]
    fn test_is_path_key_cdrom() {
        assert!(is_path_key("cdrom_01_image_path"));
        assert!(is_path_key("cdrom_1_image_path"));
        assert!(is_path_key("CDROM_02_IMAGE_PATH"));
        assert!(!is_path_key("cdrom_01_type"));
    }

    #[test]
    fn test_is_path_key_fdd() {
        assert!(is_path_key("fdd_01_fn"));
        assert!(is_path_key("fdd_02_fn"));
        assert!(!is_path_key("fdd_01_type"));
    }

    #[test]
    fn test_is_path_key_mo_and_zip() {
        assert!(is_path_key("mo_01_fn"));
        assert!(is_path_key("MO_02_FN"));
        assert!(!is_path_key("mo_01_type"));
        assert!(is_path_key("zip_01_fn"));
        assert!(is_path_key("zip_1_fn"));
        assert!(!is_path_key("zip_01_type"));
    }

    // ── fail-closed heuristic (finding 2.6) ─────────────────────────────────

    #[test]
    fn test_rewrite_cfg_sanitizes_unknown_path_like_key() {
        let cached_dir = Path::new("/cache/mygame");
        let content = "[removable]\nsome_future_key=..//etc/passwd\n";
        let output = rewrite_cfg(content, cached_dir);
        assert!(
            !output.contains("/etc/passwd"),
            "Unknown key with a path-like value must still be sanitized: {}",
            output
        );
        assert!(output.contains("some_future_key=/cache/mygame"));
    }

    #[test]
    fn test_rewrite_cfg_leaves_unknown_non_path_key_untouched() {
        let cached_dir = Path::new("/cache/mygame");
        let content = "[general]\nsome_future_key = auto\n";
        let output = rewrite_cfg(content, cached_dir);
        assert!(output.contains("some_future_key = auto"));
    }

    // ── find_cfg_file tests ─────────────────────────────────────────────────

    #[test]
    fn test_find_cfg_file_prefers_play_cfg() {
        let temp_dir = TempDir::new().unwrap();

        fs::write(temp_dir.path().join("86box.cfg"), "[machine]\n").unwrap();
        fs::write(temp_dir.path().join("Play.cfg"), "[machine]\n").unwrap();
        fs::write(temp_dir.path().join("other.cfg"), "[machine]\n").unwrap();

        let found = find_cfg_file(temp_dir.path()).unwrap().unwrap();
        assert_eq!(
            found
                .file_name()
                .unwrap()
                .to_string_lossy()
                .to_ascii_lowercase(),
            "play.cfg"
        );
    }

    #[test]
    fn test_find_cfg_file_prefers_86box_cfg_over_other() {
        let temp_dir = TempDir::new().unwrap();

        fs::write(temp_dir.path().join("86box.cfg"), "[machine]\n").unwrap();
        fs::write(temp_dir.path().join("zzz.cfg"), "[machine]\n").unwrap();

        let found = find_cfg_file(temp_dir.path()).unwrap().unwrap();
        assert_eq!(
            found
                .file_name()
                .unwrap()
                .to_string_lossy()
                .to_ascii_lowercase(),
            "86box.cfg"
        );
    }

    #[test]
    fn test_find_cfg_file_skips_adapted() {
        let temp_dir = TempDir::new().unwrap();

        // Only the adapted file exists — not-found is `Ok(None)`, not an error.
        fs::write(temp_dir.path().join("86box_adapted.cfg"), "[machine]\n").unwrap();

        let result = find_cfg_file(temp_dir.path());
        assert_eq!(
            result.unwrap(),
            None,
            "Should return Ok(None) when only adapted file exists"
        );
    }

    #[test]
    fn test_find_cfg_file_fallback_sorted() {
        let temp_dir = TempDir::new().unwrap();

        fs::write(temp_dir.path().join("zzz.cfg"), "[machine]\n").unwrap();
        fs::write(temp_dir.path().join("aaa.cfg"), "[machine]\n").unwrap();

        let found = find_cfg_file(temp_dir.path()).unwrap().unwrap();
        assert_eq!(
            found
                .file_name()
                .unwrap()
                .to_string_lossy()
                .to_ascii_lowercase(),
            "aaa.cfg"
        );
    }

    #[test]
    fn test_find_cfg_file_case_insensitive_extension() {
        let temp_dir = TempDir::new().unwrap();

        // .CFG (uppercase) should still be found
        fs::write(temp_dir.path().join("Play.CFG"), "[machine]\n").unwrap();

        let found = find_cfg_file(temp_dir.path()).unwrap().unwrap();
        assert_eq!(
            found
                .file_name()
                .unwrap()
                .to_string_lossy()
                .to_ascii_uppercase(),
            "PLAY.CFG"
        );
    }

    #[test]
    fn test_find_cfg_file_missing_returns_ok_none() {
        // Not-found (empty/no-cfg directory) must be `Ok(None)`, not an `Err`,
        // so callers can distinguish it from a genuine I/O failure below.
        let temp_dir = TempDir::new().unwrap();
        let result = find_cfg_file(temp_dir.path());
        assert_eq!(result.unwrap(), None);
    }

    #[test]
    #[cfg(unix)]
    fn test_find_cfg_file_permission_denied_is_err() {
        use std::os::unix::fs::PermissionsExt;

        let temp_dir = TempDir::new().unwrap();
        let unreadable = temp_dir.path().join("locked");
        fs::create_dir(&unreadable).unwrap();
        fs::set_permissions(&unreadable, fs::Permissions::from_mode(0o000)).unwrap();

        // Skip under root (some CI containers run as root, where permission
        // bits are bypassed and read_dir would unexpectedly succeed).
        let is_root_or_bypassed = fs::read_dir(&unreadable).is_ok();
        let result = find_cfg_file(&unreadable);
        let _ = fs::set_permissions(&unreadable, fs::Permissions::from_mode(0o755));

        if is_root_or_bypassed {
            return;
        }

        assert!(
            result.is_err(),
            "A genuine I/O failure (permission denied) must be Err, not conflated with Ok(None)"
        );
    }

    // ── adapt_cfg end-to-end test ───────────────────────────────────────────

    #[test]
    fn test_adapt_cfg_end_to_end() {
        let temp_dir = TempDir::new().unwrap();
        let cached_dir = temp_dir.path();

        let play_cfg = r#"[machine]
cpu_use_dynarec = 1
mem_size = 128

[hdd]
hdd_01_fn = ..\..\eXoWin9x\SomeGame\disk.vhd
hdd_01_wp = 0
hdd_02_fn = W98-C.vhd

[fdd_and_cdrom]
fdd_01_fn = ..\..\eXoWin9x\SomeGame\floppy.img
cdrom_01_image_path = ..\..\eXoWin9x\SomeGame\cd.iso
"#;

        fs::write(cached_dir.join("Play.cfg"), play_cfg).unwrap();

        let result = adapt_cfg(cached_dir).unwrap();
        assert_eq!(result, cached_dir.join("86box_adapted.cfg"));
        assert!(result.exists());

        let adapted = fs::read_to_string(&result).unwrap();

        // Relative paths stripped — key whitespace is preserved from source
        assert!(
            adapted.contains("hdd_01_fn") && adapted.contains("eXoWin9x/SomeGame/disk.vhd"),
            "hdd_01_fn not rewritten: {}",
            adapted
        );
        // Bare child VHD → passed through as-is (resolved via --vmpath at launch)
        assert!(
            adapted.contains("hdd_02_fn") && adapted.contains("W98-C.vhd"),
            "hdd_02_fn bare VHD should pass through unchanged: {}",
            adapted
        );
        assert!(
            !adapted.contains("emulators/dosbox/x98/parent/"),
            "hdd_02_fn should NOT be prefixed with dosbox parent path: {}",
            adapted
        );
        // Floppy
        assert!(
            adapted.contains("fdd_01_fn") && adapted.contains("eXoWin9x/SomeGame/floppy.img"),
            "fdd_01_fn not rewritten: {}",
            adapted
        );
        // CD-ROM
        assert!(
            adapted.contains("cdrom_01_image_path") && adapted.contains("eXoWin9x/SomeGame/cd.iso"),
            "cdrom_01_image_path not rewritten: {}",
            adapted
        );
        // Non-path key untouched
        assert!(
            adapted.contains("hdd_01_wp = 0"),
            "Non-path key should be unchanged: {}",
            adapted
        );
    }
}
