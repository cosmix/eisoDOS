use std::fs;
use std::path::{Path, PathBuf};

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
pub fn find_cfg_file(dir: &Path) -> Result<PathBuf, EisodosError> {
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
            return Ok(preferred.clone());
        }
    }

    if let Some(first) = cfg_files.into_iter().next() {
        return Ok(first);
    }

    Err(EisodosError::Runner(
        "No .cfg file found in directory".to_string(),
    ))
}

/// Adapt an 86Box config file for the given cached directory.
///
/// Rewrites path values for these keys:
/// - `hdd_NN_fn`, `cdrom_NN_image_path`, `fdd_NN_fn` (where NN is digits)
///
/// Rewriting rules:
/// - Values starting with `../../`: strip ALL leading `../` components; the
///   remainder is a path relative to `cached_dir` (the Win9x collection
///   structure is preserved inside the cache).
/// - Bare filenames matching known child VHD names (case-insensitive):
///   passed through unchanged; 86Box resolves them via `--vmpath` and the
///   child VHD is created at launch time by the VHD module.
/// - All values: backslashes replaced with forward slashes.
///
/// Output is written to `cached_dir/86box_adapted.cfg`.
pub fn adapt_cfg(cached_dir: &Path) -> Result<PathBuf, EisodosError> {
    let cfg_file = find_cfg_file(cached_dir)?;

    let content = fs::read_to_string(&cfg_file).map_err(EisodosError::Io)?;

    let adapted = rewrite_cfg(&content, cached_dir);

    let output_path = cached_dir.join("86box_adapted.cfg");
    fs::write(&output_path, adapted).map_err(EisodosError::Io)?;

    Ok(output_path)
}

/// Returns `true` when `key` is a path-bearing 86Box key we should rewrite.
///
/// Recognised patterns:
/// - `hdd_NN_fn`            (hard disk image filename)
/// - `cdrom_NN_image_path`  (CD-ROM image path)
/// - `fdd_NN_fn`            (floppy disk image filename)
///
/// `NN` is one or more ASCII digits.
fn is_path_key(key: &str) -> bool {
    let k = key.trim().to_ascii_lowercase();

    // hdd_NN_fn
    if let Some(rest) = k.strip_prefix("hdd_") {
        if let Some(idx) = rest.find('_') {
            let (digits, suffix) = rest.split_at(idx);
            if !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()) && suffix == "_fn" {
                return true;
            }
        }
    }

    // cdrom_NN_image_path
    if let Some(rest) = k.strip_prefix("cdrom_") {
        if let Some(idx) = rest.find('_') {
            let (digits, suffix) = rest.split_at(idx);
            if !digits.is_empty()
                && digits.chars().all(|c| c.is_ascii_digit())
                && suffix == "_image_path"
            {
                return true;
            }
        }
    }

    // fdd_NN_fn
    if let Some(rest) = k.strip_prefix("fdd_") {
        if let Some(idx) = rest.find('_') {
            let (digits, suffix) = rest.split_at(idx);
            if !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()) && suffix == "_fn" {
                return true;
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
fn rewrite_value(value: &str, _cached_dir: &Path) -> String {
    // Normalise backslashes first
    let normalised = value.replace('\\', "/");

    // Reject absolute paths — they would escape the cached directory
    if normalised.starts_with('/')
        || (normalised.len() > 1 && normalised.as_bytes().get(1) == Some(&b':'))
    {
        tracing::warn!("Rejecting absolute path in 86Box config: {}", value);
        return String::new();
    }

    // Strip all leading "../" components
    let mut stripped = normalised.as_str();
    while stripped.starts_with("../") {
        stripped = &stripped[3..];
    }
    // Also handle the single bare ".." case (shouldn't appear, but guard anyway)
    if stripped == ".." {
        stripped = "";
    }

    // Reject interior path traversal (e.g. "eXoWin9x/../../etc/passwd")
    let check_path = Path::new(stripped);
    if check_path
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        tracing::warn!("Neutralizing 86Box path with interior traversal: {}", value);
        return String::new();
    }

    // After stripping, check whether the result is a bare filename that matches
    // a known child VHD name. We only treat it as bare if there are no directory
    // separators left in the stripped portion. Return as-is — 86Box resolves
    // bare names via --vmpath, and the child VHD is created at launch time.
    if !stripped.contains('/') && is_parent_vhd(stripped) {
        return stripped.to_string();
    }

    // If there was no leading "../" at all, check if the *original* normalised
    // value is a bare child VHD name (no separators) — pass it through unchanged.
    if normalised == stripped && !normalised.contains('/') && is_parent_vhd(&normalised) {
        return normalised;
    }

    stripped.to_string()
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
            if is_path_key(key) {
                let rewritten = rewrite_value(value.trim(), cached_dir);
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
        // ../../eXoWin9x/SomeGame/... → eXoWin9x/SomeGame/...
        let result = rewrite_value("../../eXoWin9x/SomeGame/disk.img", cached_dir);
        assert_eq!(result, "eXoWin9x/SomeGame/disk.img");
    }

    #[test]
    fn test_relative_path_many_leading_dotdot() {
        let cached_dir = Path::new("/cache");
        // More than two levels of ../ should all be stripped
        let result = rewrite_value("../../../../deep/path/image.vhd", cached_dir);
        assert_eq!(result, "deep/path/image.vhd");
    }

    #[test]
    fn test_backslash_normalisation() {
        let cached_dir = Path::new("/cache");
        let result = rewrite_value("..\\..\\eXoWin9x\\SomeGame\\disk.img", cached_dir);
        assert_eq!(result, "eXoWin9x/SomeGame/disk.img");
    }

    #[test]
    fn test_backslash_normalisation_bare_vhd() {
        let cached_dir = Path::new("/cache");
        // Bare child VHD names should pass through unchanged
        let result = rewrite_value("W98-C-Net.vhd", cached_dir);
        assert_eq!(result, "W98-C-Net.vhd");
    }

    #[test]
    fn test_non_path_value_unchanged() {
        let cached_dir = Path::new("/cache");
        // A value with no leading ../ and not a known VHD name should pass through
        let result = rewrite_value("somepath/to/file.img", cached_dir);
        assert_eq!(result, "somepath/to/file.img");
    }

    #[test]
    fn test_rewrite_rejects_interior_traversal() {
        let cached_dir = Path::new("/cache");
        // Interior traversal should be neutralized (empty string)
        let result = rewrite_value("eXoWin9x/../../etc/passwd", cached_dir);
        assert_eq!(result, "", "Interior traversal should be neutralized");
    }

    #[test]
    fn test_rewrite_rejects_absolute_path() {
        let cached_dir = Path::new("/cache");
        // Absolute Unix path
        let result = rewrite_value("/etc/shadow", cached_dir);
        assert_eq!(result, "", "Absolute path should be rejected");
    }

    #[test]
    fn test_rewrite_rejects_windows_absolute_path() {
        let cached_dir = Path::new("/cache");
        // Windows-style absolute path
        let result = rewrite_value("C:\\Windows\\System32\\config", cached_dir);
        assert_eq!(result, "", "Windows absolute path should be rejected");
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

    // ── find_cfg_file tests ─────────────────────────────────────────────────

    #[test]
    fn test_find_cfg_file_prefers_play_cfg() {
        let temp_dir = TempDir::new().unwrap();

        fs::write(temp_dir.path().join("86box.cfg"), "[machine]\n").unwrap();
        fs::write(temp_dir.path().join("Play.cfg"), "[machine]\n").unwrap();
        fs::write(temp_dir.path().join("other.cfg"), "[machine]\n").unwrap();

        let found = find_cfg_file(temp_dir.path()).unwrap();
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

        let found = find_cfg_file(temp_dir.path()).unwrap();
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

        // Only the adapted file exists — should return an error
        fs::write(temp_dir.path().join("86box_adapted.cfg"), "[machine]\n").unwrap();

        let result = find_cfg_file(temp_dir.path());
        assert!(
            result.is_err(),
            "Should error when only adapted file exists"
        );
    }

    #[test]
    fn test_find_cfg_file_fallback_sorted() {
        let temp_dir = TempDir::new().unwrap();

        fs::write(temp_dir.path().join("zzz.cfg"), "[machine]\n").unwrap();
        fs::write(temp_dir.path().join("aaa.cfg"), "[machine]\n").unwrap();

        let found = find_cfg_file(temp_dir.path()).unwrap();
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

        let found = find_cfg_file(temp_dir.path()).unwrap();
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
    fn test_find_cfg_file_missing() {
        let temp_dir = TempDir::new().unwrap();
        let result = find_cfg_file(temp_dir.path());
        assert!(result.is_err());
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
