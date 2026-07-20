use std::path::{Path, PathBuf};
use std::process::Command;

use crate::EisodosError;

/// Known child VHD filenames and their corresponding parent VHD.
/// All 86Box child VHDs in the eXoWin9x collection are differenced against W98-P.vhd.
const CHILD_TO_PARENT: &[(&str, &str)] = &[
    ("W98-C.vhd", "W98-P.vhd"),
    ("W98-C-Net.vhd", "W98-P.vhd"),
    ("W98-C-Net2.vhd", "W98-P.vhd"),
    ("Win95DX8.vhd", "W98-P.vhd"),
    ("Win98Chinese.vhd", "W98-P.vhd"),
    ("win98Jap.vhd", "W98-P.vhd"),
];

/// The 86Box parent VHD directory relative to the game cache directory.
const EIGHTY_SIX_BOX_PARENT_SUBPATH: &str = "emulators/86Box98/parent";

/// Creates a child VHD for 86Box launch.
///
/// Scans the adapted config at `cfg_path` for bare VHD filenames matching
/// known child VHD names, then materializes a child VHD at `game_dir/<child_name>`.
/// Every write is bounds-checked to stay inside `game_dir` (defense-in-depth).
///
/// Two strategies are attempted, in order:
/// 1. **qemu-img** (`create -f vpc -b <parent> -F vpc <child>`): in practice the
///    `vpc` driver rejects backing files, so this path is effectively unreachable
///    and kept only as a harmless best-effort attempt.
/// 2. **Copy-on-write or full copy** (`copy_or_reflink`): performs an opportunistic
///    reflink/clone (near-instant and space-efficient on btrfs, XFS with
///    reflink support, or APFS via `clonefile`) and transparently falls back
///    to a full byte copy elsewhere. This is the real path in practice,
///    producing a fresh child (~350-450MB) each launch.
///
/// The parent VHD is expected at `game_dir/emulators/86Box98/parent/W98-P.vhd`.
pub fn create_child_vhds(game_dir: &Path, cfg_path: &Path) -> Result<(), EisodosError> {
    let cfg_content = std::fs::read_to_string(cfg_path).map_err(EisodosError::Io)?;

    for (child_name, parent_name) in CHILD_TO_PARENT {
        // Check if the config references this child VHD
        if !cfg_content.contains(child_name) {
            continue;
        }

        let child_path = game_dir.join(child_name);
        let parent_path = game_dir
            .join(EIGHTY_SIX_BOX_PARENT_SUBPATH)
            .join(parent_name);

        if !parent_path.exists() {
            tracing::warn!(
                "Parent VHD not found for {}: {}",
                child_name,
                parent_path.display()
            );
            continue;
        }

        // Defense-in-depth: refuse to write a child VHD outside the game
        // directory, even though `child_path` is derived from the already-adapted
        // config. An upstream sanitization regression must not become an
        // uncontained path-traversal write.
        ensure_within(game_dir, &child_path)?;

        // Try qemu-img first
        if try_qemu_img(&parent_path, &child_path) {
            tracing::info!(
                "Created differencing child VHD with qemu-img: {}",
                child_name
            );
            continue;
        }

        // Fallback: copy-on-write clone (or full copy) of the parent as the child.
        tracing::info!(
            "qemu-img not available, cloning parent VHD as child: {}",
            child_name
        );
        copy_or_reflink(&parent_path, &child_path).map_err(|e| {
            EisodosError::Runner(format!(
                "Failed to copy parent VHD {} to {}: {}",
                parent_path.display(),
                child_path.display(),
                e
            ))
        })?;
    }

    Ok(())
}

/// Attempt to create a differencing VHD using qemu-img.
/// Returns true on success, false if qemu-img is not available or fails.
fn try_qemu_img(parent: &Path, child: &Path) -> bool {
    let parent_abs = match parent.canonicalize() {
        Ok(p) => p,
        Err(_) => return false,
    };

    let result = Command::new("qemu-img")
        .args([
            "create",
            "-f",
            "vpc",
            "-b",
            &parent_abs.to_string_lossy(),
            "-F",
            "vpc",
            &child.to_string_lossy(),
        ])
        .output();

    match result {
        Ok(output) => {
            if output.status.success() {
                true
            } else {
                tracing::debug!(
                    "qemu-img failed: {}",
                    String::from_utf8_lossy(&output.stderr)
                );
                false
            }
        }
        Err(e) => {
            tracing::debug!("qemu-img not available: {}", e);
            false
        }
    }
}

/// Verifies that `dest` (a child VHD write target) resolves to a location inside
/// `base_dir` after canonicalization.
///
/// This is defense-in-depth against a path-traversal write should upstream conf
/// sanitization ever regress: child VHD destinations are derived from an
/// already-adapted config, and we refuse to write outside the game's cached
/// directory. Mirrors the extraction guard in `copy.rs`: `base_dir` and the
/// destination's existing parent directory are canonicalized (resolving symlinks
/// and `..`), then the resolved destination must start with the resolved base.
fn ensure_within(base_dir: &Path, dest: &Path) -> Result<(), EisodosError> {
    let canonical_base = base_dir.canonicalize().map_err(|e| {
        EisodosError::Runner(format!(
            "Failed to canonicalize child VHD base dir {}: {}",
            base_dir.display(),
            e
        ))
    })?;

    // The destination file may not exist yet, so fall back to canonicalizing its
    // parent directory and re-joining the file name.
    let canonical_dest = dest.canonicalize().or_else(|_| {
        dest.parent()
            .and_then(|p| p.canonicalize().ok())
            .and_then(|p| dest.file_name().map(|f| p.join(f)))
            .ok_or_else(|| {
                EisodosError::Runner(format!(
                    "Failed to resolve child VHD destination: {}",
                    dest.display()
                ))
            })
    })?;

    if !canonical_dest.starts_with(&canonical_base) {
        return Err(EisodosError::Runner(format!(
            "Refusing to write child VHD outside cached directory: {} escapes {}",
            canonical_dest.display(),
            canonical_base.display()
        )));
    }

    Ok(())
}

/// Copies `parent` to `child`, attempting an opportunistic copy-on-write (reflink
/// or clone) first for a near-instant, space-efficient copy on filesystems that
/// support it, and falling back to a full byte copy elsewhere. The child is
/// always (over)written, preserving fresh-slate-per-session semantics.
///
/// The CoW mechanism is OS-specific, so the attempted command differs:
/// - **Linux**: shells out to `cp --reflink=auto --sparse=always` (GNU
///   coreutils), which performs a reflink on btrfs / XFS-with-reflink and
///   transparently falls back to a full copy otherwise.
/// - **macOS**: shells out to `cp -c`, which uses `clonefile(2)` on APFS.
///   macOS ships BSD `cp`, which has no `--reflink` flag — that GNU-specific
///   flag would simply fail to CoW on macOS, hence the separate command.
/// - **Other platforms** (including if the OS-specific `cp` invocation above
///   cannot be spawned or exits non-zero): a plain `std::fs::copy`.
fn copy_or_reflink(parent: &Path, child: &Path) -> std::io::Result<u64> {
    #[cfg(target_os = "linux")]
    {
        let result = Command::new("cp")
            .args(["--reflink=auto", "--sparse=always"])
            .arg(parent)
            .arg(child)
            .status();
        match result {
            // `cp` does not report bytes written; the count is unused by callers.
            Ok(status) if status.success() => return Ok(0),
            Ok(status) => tracing::debug!(
                "cp --reflink failed (status {:?}), falling back to full copy",
                status.code()
            ),
            Err(e) => tracing::debug!("cp not available ({}), falling back to full copy", e),
        }
    }

    #[cfg(target_os = "macos")]
    {
        let result = Command::new("cp").arg("-c").arg(parent).arg(child).status();
        match result {
            Ok(status) if status.success() => return Ok(0),
            Ok(status) => tracing::debug!(
                "cp -c (clonefile) failed (status {:?}), falling back to full copy",
                status.code()
            ),
            Err(e) => tracing::debug!("cp not available ({}), falling back to full copy", e),
        }
    }

    std::fs::copy(parent, child)
}

/// Pre-execute `vhdmake` operations from a DOSBox-X adapted conf file.
///
/// DOSBox-X's internal `vhdmake` command creates VHD differencing disks with
/// Windows-style parent locator paths (backslashes), which fail on Linux.
/// This function:
/// 1. Scans the adapted conf for `vhdmake` lines
/// 2. Materializes the child VHD from its parent on the host filesystem via
///    `copy_or_reflink` (opportunistic copy-on-write clone, else a full copy),
///    bounds-checked to stay inside the cached game directory
/// 3. Comments out the `vhdmake` lines so DOSBox-X skips them
///
/// The adapted conf is written to `<cached_dir>/dosbox_adapted.conf`, so the
/// cached game directory (the write-bounds root) is `conf_path`'s parent.
pub fn preexecute_vhdmake(conf_path: &Path) -> Result<(), EisodosError> {
    let content = std::fs::read_to_string(conf_path).map_err(EisodosError::Io)?;

    let cached_dir = conf_path.parent().ok_or_else(|| {
        EisodosError::Runner(format!(
            "Adapted conf has no parent directory: {}",
            conf_path.display()
        ))
    })?;

    let mut modified = String::with_capacity(content.len());
    let mut changed = false;

    for line in content.lines() {
        if line.trim().to_uppercase().starts_with("VHDMAKE") {
            if let Some((parent, child)) = parse_vhdmake_paths(line) {
                if parent.exists() {
                    tracing::info!(
                        "Pre-creating child VHD: {} -> {}",
                        parent.display(),
                        child.display()
                    );
                    if let Some(parent_dir) = child.parent() {
                        std::fs::create_dir_all(parent_dir).map_err(EisodosError::Io)?;
                    }
                    // Defense-in-depth: the child path comes from the adapted
                    // conf; refuse to write it outside the cached game directory.
                    ensure_within(cached_dir, &child)?;
                    copy_or_reflink(&parent, &child).map_err(|e| {
                        EisodosError::Runner(format!(
                            "Failed to copy parent VHD {} to {}: {}",
                            parent.display(),
                            child.display(),
                            e
                        ))
                    })?;
                } else {
                    tracing::warn!("vhdmake parent VHD not found: {}", parent.display());
                }
            }
            // Comment out the vhdmake line so DOSBox-X doesn't re-run it
            modified.push_str("REM ");
            modified.push_str(line);
            modified.push('\n');
            changed = true;
        } else {
            modified.push_str(line);
            modified.push('\n');
        }
    }

    if changed {
        std::fs::write(conf_path, modified).map_err(EisodosError::Io)?;
    }

    Ok(())
}

/// Parse parent and child VHD paths from a vhdmake command line.
///
/// Handles the format: `vhdmake -f -l <parent_path> <child_path>`
/// Flags (-f, -l, etc.) are skipped; the first two non-flag arguments
/// are treated as parent and child paths respectively.
fn parse_vhdmake_paths(line: &str) -> Option<(PathBuf, PathBuf)> {
    let parts: Vec<&str> = line.split_whitespace().collect();
    let mut paths: Vec<&str> = Vec::new();

    // Skip "vhdmake" (index 0) and collect non-flag arguments
    for part in parts.iter().skip(1) {
        if part.starts_with('-') {
            continue;
        }
        paths.push(part);
        if paths.len() == 2 {
            break;
        }
    }

    if paths.len() == 2 {
        Some((
            PathBuf::from(paths[0].trim_matches('"')),
            PathBuf::from(paths[1].trim_matches('"')),
        ))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn test_child_to_parent_mapping_complete() {
        // All entries should map to W98-P.vhd
        for (child, parent) in CHILD_TO_PARENT {
            assert_eq!(
                *parent, "W98-P.vhd",
                "Child {} has unexpected parent",
                child
            );
        }
    }

    #[test]
    fn test_create_child_vhds_no_matching_names() {
        let temp = TempDir::new().unwrap();
        let cfg_path = temp.path().join("86box_adapted.cfg");
        std::fs::write(&cfg_path, "[Hard disks]\nhdd_01_fn=some_other.vhd\n").unwrap();

        // Should succeed with no work done (no matching VHD names in config)
        let result = create_child_vhds(temp.path(), &cfg_path);
        assert!(result.is_ok());
    }

    #[test]
    fn test_create_child_vhds_missing_parent() {
        let temp = TempDir::new().unwrap();
        let cfg_path = temp.path().join("86box_adapted.cfg");
        std::fs::write(&cfg_path, "[Hard disks]\nhdd_01_fn=W98-C.vhd\n").unwrap();

        // Should succeed (warns but doesn't fail when parent is missing)
        let result = create_child_vhds(temp.path(), &cfg_path);
        assert!(result.is_ok());
    }

    #[test]
    fn test_parse_vhdmake_paths() {
        let line = "vhdmake -f -l /cache/parent/W98-C.vhd /cache/runtime/W98-C.vhd";
        let (parent, child) = parse_vhdmake_paths(line).unwrap();
        assert_eq!(parent, Path::new("/cache/parent/W98-C.vhd"));
        assert_eq!(child, Path::new("/cache/runtime/W98-C.vhd"));
    }

    #[test]
    fn test_parse_vhdmake_paths_no_flags() {
        let line = "vhdmake /parent.vhd /child.vhd";
        let (parent, child) = parse_vhdmake_paths(line).unwrap();
        assert_eq!(parent, Path::new("/parent.vhd"));
        assert_eq!(child, Path::new("/child.vhd"));
    }

    #[test]
    fn test_parse_vhdmake_paths_insufficient() {
        assert!(parse_vhdmake_paths("vhdmake -f").is_none());
        assert!(parse_vhdmake_paths("vhdmake").is_none());
    }

    #[test]
    fn test_parse_vhdmake_paths_quoted() {
        let line = r#"vhdmake -f -l "/cache/parent/W98-C.vhd" "/cache/runtime/W98-C.vhd""#;
        let (parent, child) = parse_vhdmake_paths(line).unwrap();
        assert_eq!(parent, Path::new("/cache/parent/W98-C.vhd"));
        assert_eq!(child, Path::new("/cache/runtime/W98-C.vhd"));
    }

    #[test]
    fn test_preexecute_vhdmake_copies_and_comments() {
        let temp = TempDir::new().unwrap();
        let parent_dir = temp.path().join("parent");
        let runtime_dir = temp.path().join("runtime");
        std::fs::create_dir_all(&parent_dir).unwrap();
        std::fs::create_dir_all(&runtime_dir).unwrap();

        let parent_vhd = parent_dir.join("W98-C.vhd");
        std::fs::write(&parent_vhd, "fake parent vhd").unwrap();

        let conf_path = temp.path().join("dosbox_adapted.conf");
        let conf_content = format!(
            "[autoexec]\nvhdmake -f -l {} {}\nIMGMOUNT c {}\nBOOT -l c\n",
            parent_vhd.display(),
            runtime_dir.join("W98-C.vhd").display(),
            runtime_dir.join("W98-C.vhd").display(),
        );
        std::fs::write(&conf_path, &conf_content).unwrap();

        let result = preexecute_vhdmake(&conf_path);
        assert!(
            result.is_ok(),
            "preexecute_vhdmake failed: {:?}",
            result.err()
        );

        // Child VHD should be created
        let child_vhd = runtime_dir.join("W98-C.vhd");
        assert!(child_vhd.exists(), "Child VHD should be created");
        assert_eq!(
            std::fs::read_to_string(&child_vhd).unwrap(),
            "fake parent vhd"
        );

        // vhdmake line should be commented out
        let modified = std::fs::read_to_string(&conf_path).unwrap();
        assert!(
            modified.contains("REM vhdmake"),
            "vhdmake should be commented out: {}",
            modified
        );
        // Other lines should be unchanged
        assert!(modified.contains("IMGMOUNT c"));
        assert!(modified.contains("BOOT -l c"));
    }

    #[test]
    fn test_ensure_within_rejects_escape() {
        let temp = TempDir::new().unwrap();
        let base = temp.path().join("cached");
        let outside = temp.path().join("outside");
        std::fs::create_dir_all(&base).unwrap();
        std::fs::create_dir_all(&outside).unwrap();

        // A destination inside the base is accepted.
        assert!(ensure_within(&base, &base.join("W98-C.vhd")).is_ok());

        // A destination outside the base is rejected.
        assert!(ensure_within(&base, &outside.join("escape.vhd")).is_err());
    }

    #[test]
    fn test_preexecute_vhdmake_rejects_out_of_bounds_child() {
        let temp = TempDir::new().unwrap();
        let cached = temp.path().join("cached");
        let outside = temp.path().join("outside");
        std::fs::create_dir_all(&cached).unwrap();
        std::fs::create_dir_all(&outside).unwrap();

        let parent_vhd = cached.join("parent.vhd");
        std::fs::write(&parent_vhd, "fake parent vhd").unwrap();

        // The child destination escapes the cached dir (the conf's parent).
        let escape_child = outside.join("escape.vhd");

        let conf_path = cached.join("dosbox_adapted.conf");
        let conf_content = format!(
            "[autoexec]\nvhdmake -f -l {} {}\n",
            parent_vhd.display(),
            escape_child.display(),
        );
        std::fs::write(&conf_path, &conf_content).unwrap();

        let result = preexecute_vhdmake(&conf_path);
        assert!(
            result.is_err(),
            "out-of-bounds child destination must be rejected"
        );
        assert!(
            !escape_child.exists(),
            "escaping child VHD must not be written"
        );
    }

    #[test]
    fn test_create_child_vhds_copy_fallback() {
        let temp = TempDir::new().unwrap();
        let game_dir = temp.path();

        // Create parent VHD directory and a fake parent
        let parent_dir = game_dir.join(EIGHTY_SIX_BOX_PARENT_SUBPATH);
        std::fs::create_dir_all(&parent_dir).unwrap();
        std::fs::write(parent_dir.join("W98-P.vhd"), "fake parent vhd data").unwrap();

        // Config that references W98-C.vhd
        let cfg_path = game_dir.join("86box_adapted.cfg");
        std::fs::write(&cfg_path, "[Hard disks]\nhdd_01_fn=W98-C.vhd\n").unwrap();

        let result = create_child_vhds(game_dir, &cfg_path);
        assert!(result.is_ok());

        // Child VHD should exist (either as qemu-img diff or copy)
        let child = game_dir.join("W98-C.vhd");
        assert!(child.exists(), "Child VHD should be created");
    }
}
