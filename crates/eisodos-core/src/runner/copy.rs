use std::fs;
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};
use walkdir::WalkDir;
use zip::ZipArchive;

use crate::catalog::game::Platform;
use crate::catalog::Game;
use crate::{EisodosConfig, EisodosError};

pub(crate) const WIN31_BASE_DIR: &str = "win31-base";
pub(crate) const WIN9X_BASE_DIR: &str = "win9x-base";

/// The DOSBox-X parent VHD directory path relative to the base/game directory.
/// Win9x games using DOSBox-X have parent VHD images stored here.
const WIN9X_VHD_PARENT_SUBPATH: &str = "emulators/dosbox/x98/parent";

/// The runtime VHD directory path (child VHD created by vhdmake at launch).
const WIN9X_VHD_RUNTIME_SUBPATH: &str = "emulators/dosbox/x98";

/// The 86Box parent VHD directory path relative to the base/game directory.
/// Win9x games using 86Box have parent VHDs stored here.
const EIGHTY_SIX_BOX_PARENT_SUBPATH: &str = "emulators/86Box98/parent";

/// Filenames eisodos itself writes into a game's cached directory. A tampered
/// metadata source — `!DOSmetadata.zip`/`!Win3Xmetadata.zip`/
/// `!Win9Xmetadata.zip`, or a metadata folder already extracted to disk at
/// `games_root` — must never be allowed to plant a file under one of these
/// names — doing so would let a crafted archive or on-disk folder's content
/// silently take the place of eisodos-generated output (e.g. an unsanitized
/// `dosbox_overrides.conf` that bypasses the config adapter's path rewriting
/// entirely). Checked by `is_reserved_output_filename`, applied uniformly
/// across every metadata-copy path: `extract_game_metadata` (zip), and
/// `extract_zips_single`/`copy_dir_recursive` when invoked with
/// `skip_reserved = true` (on-disk metadata folder).
///
/// Keep this in sync with every adapter's output filename: `dosbox_conf.rs`
/// (`dosbox_adapted.conf`), `dosbox_overrides.rs` (`dosbox_overrides.conf`),
/// and `eighty_six_box_conf.rs` (`86box_adapted.cfg`).
const RESERVED_OUTPUT_FILENAMES: &[&str] = &[
    "dosbox_overrides.conf",
    "dosbox_adapted.conf",
    "86box_adapted.cfg",
];

/// Marker file written into a game-data extraction leaf directory once
/// extraction has fully completed. Its presence is the authoritative "fully
/// extracted" signal — see `leaf_extraction_complete` for how it's used
/// alongside a backward-compatible non-empty-directory fallback.
const EXTRACTION_SENTINEL: &str = ".eisodos-extracted";

/// Marker file written into a game-data extraction leaf directory BEFORE any
/// entry is extracted, and removed once `EXTRACTION_SENTINEL` is written.
/// Its presence means an extraction into this leaf started but was never
/// confirmed complete — this is what lets `leaf_extraction_complete` tell a
/// fresh extraction interrupted partway through (some, but not all, files
/// already landed) apart from a legacy cache that finished successfully
/// before the sentinel existed; without it, both look identical (real files
/// present, no sentinel).
const EXTRACTION_IN_PROGRESS_MARKER: &str = ".eisodos-extracting";

/// Per-entry uncompressed size cap enforced while streaming zip entries to
/// disk. Checked against actual bytes written, not the zip's declared entry
/// size (which a malformed or hostile archive can lie about).
const MAX_ZIP_SIZE: u64 = 2 * 1024 * 1024 * 1024; // 2 GiB

/// Cumulative uncompressed-size cap across every entry of a single archive
/// extraction. Real eXoDOS/eXoWin3x/eXoWin9x game data zips are well under
/// this; it exists purely to bound disk usage from a malformed or hostile
/// archive.
const MAX_ARCHIVE_TOTAL_SIZE: u64 = 32 * 1024 * 1024 * 1024; // 32 GiB

/// Upper bound on the inner `EXTWin9x.zip` nested inside `utilWin9x.zip`. The
/// legitimate archive is ~2 GB; this caps both the read (never pre-allocate
/// from the outer zip's declared entry size) and the actual bytes copied.
const MAX_INNER_ZIP_SIZE: u64 = 8 * 1024 * 1024 * 1024; // 8 GiB

pub fn copy_game(
    game: &Game,
    config: &EisodosConfig,
    on_progress: Option<&dyn Fn(usize, usize, u64, u64)>,
) -> Result<PathBuf, EisodosError> {
    let collection_source = game.platform.collection_source();

    let root_folder = game.root_folder.as_deref().unwrap_or(&game.id);
    let root_folder_normalized = root_folder.replace('\\', "/");

    let dest = config.cache_dir.join("games").join(&game.id);

    // Extract metadata if not already cached
    let metadata_cached =
        dest.exists() && dest.read_dir().map_err(EisodosError::Io)?.next().is_some();

    let bat_stem = game
        .application_path
        .as_deref()
        .and_then(application_bat_stem);

    // If metadata is cached and game data is extracted (or not needed),
    // return immediately without requiring the games source directory.
    if metadata_cached
        && (bat_stem.is_none()
            || is_game_data_extracted(&dest, collection_source.data_extraction_subdir))
    {
        tracing::debug!("Game '{}' fully cached at {:?}", game.title, dest);
        return Ok(dest);
    }

    // Need to extract from source — games_root is required (platform-aware)
    let games_root = match game.platform {
        Platform::Win3x => config.resolved_win3x_root(),
        Platform::Win9x => config.resolved_win9x_root(),
        _ => config.resolved_games_root(),
    }
    .ok_or_else(|| {
        EisodosError::Runner(
            "Games source not available and game is not fully cached. Is the drive mounted?"
                .to_string(),
        )
    })?;

    if !metadata_cached {
        fs::create_dir_all(&dest).map_err(EisodosError::Io)?;

        let source = games_root.join(&root_folder_normalized);

        let metadata_result = if source.exists() {
            let has_zip = WalkDir::new(&source)
                .follow_links(false)
                .max_depth(1)
                .into_iter()
                .filter_map(Result::ok)
                .any(|e| {
                    e.path()
                        .extension()
                        .and_then(|s| s.to_str())
                        .map(|s| s.eq_ignore_ascii_case("zip"))
                        .unwrap_or(false)
                });

            // This branch mirrors extract_game_metadata's zip-based path
            // (same conceptual "metadata" data, just already extracted to
            // disk under `games_root` instead of packed in
            // !DOSmetadata.zip), so it gets the same reserved-output-
            // filename protection: skip_reserved = true.
            if has_zip {
                extract_zips(&source, &dest, on_progress, true)
            } else {
                copy_dir_recursive(&source, &dest, on_progress, true)
            }
        } else {
            tracing::info!(
                "Game folder not on disk, extracting metadata from zip for '{}'",
                game.title
            );
            extract_game_metadata(
                games_root,
                &root_folder_normalized,
                &dest,
                collection_source.metadata_zip_name,
                on_progress,
            )
        };

        if let Err(e) = metadata_result {
            let _ = fs::remove_dir_all(&dest);
            return Err(e);
        }
    } else {
        tracing::debug!(
            "Game '{}' metadata already cached at {:?}",
            game.title,
            dest
        );
    }

    // Always ensure game data is extracted (idempotent check inside)
    if let Err(e) = extract_game_data_zip(
        games_root,
        bat_stem.as_deref(),
        &dest,
        on_progress,
        collection_source.game_data_prefix,
        collection_source.data_extraction_subdir,
    ) {
        if !metadata_cached {
            let _ = fs::remove_dir_all(&dest);
        }
        return Err(e);
    }

    Ok(dest)
}

fn is_game_data_extracted(dest: &Path, data_extraction_subdir: &str) -> bool {
    leaf_extraction_complete(&dest.join(data_extraction_subdir))
}

/// True if `extract_dest` (or, for the Win9x year-subdirectory layout, one of
/// its immediate child directories) shows a genuinely completed extraction.
///
/// This is checked without knowing which collection layout applies — the
/// caller may not have `games_root` available at all (e.g. an already-cached
/// game with an unmounted source drive) — by inspecting up to two levels:
/// - `extract_dest` itself: DOS/Win3x extract directly here, with no further
///   subdirectory layer (`{dest}/eXoDOS/...` / `{dest}/eXoWin3x/...`).
/// - Each immediate child directory of `extract_dest`: Win9x's year
///   subdirectories (`{dest}/eXoWin9x/1998/...`).
///
/// A level counts as complete if it contains the completion sentinel
/// (authoritative for extractions performed by this version of eisodos), or
/// — backward compatibility for caches fully extracted before the sentinel
/// existed — it contains at least one regular file. A bare, otherwise-empty
/// subdirectory does NOT count: that is exactly finding 3.1's wedge, where
/// Win9x's year directory is `create_dir_all`'d before any file is written
/// into it, so treating "the year directory exists" (as the old
/// `dest/eXoWin9x` non-emptiness check effectively did) as "extracted" let an
/// interrupted extraction wedge permanently.
fn leaf_extraction_complete(extract_dest: &Path) -> bool {
    if dir_is_extraction_leaf(extract_dest) {
        return true;
    }
    let Ok(entries) = fs::read_dir(extract_dest) else {
        return false;
    };
    entries
        .filter_map(Result::ok)
        .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
        .any(|e| dir_is_extraction_leaf(&e.path()))
}

/// True if `dir` is a completed extraction leaf: it directly contains the
/// completion sentinel, or (legacy caches predating the sentinel) at least
/// one regular file. A directory containing only further subdirectories does
/// not count.
fn dir_is_extraction_leaf(dir: &Path) -> bool {
    // The sentinel is authoritative and wins even over a stray in-progress
    // marker: if the process crashed between writing the sentinel and
    // removing the marker, extraction already fully succeeded, so a
    // leftover marker must not force a needless re-extraction.
    if dir.join(EXTRACTION_SENTINEL).is_file() {
        return true;
    }
    // An in-progress marker with no sentinel means an extraction into this
    // leaf started but was never confirmed complete — always incomplete,
    // regardless of how many files already landed.
    if dir.join(EXTRACTION_IN_PROGRESS_MARKER).is_file() {
        return false;
    }
    // Backward compatibility: a cache fully extracted before either marker
    // existed has real files and neither marker present. Exclude both
    // marker filenames themselves from counting as "a regular file".
    match fs::read_dir(dir) {
        Ok(entries) => entries.filter_map(Result::ok).any(|e| {
            let name = e.file_name();
            let is_marker = name == EXTRACTION_SENTINEL || name == EXTRACTION_IN_PROGRESS_MARKER;
            !is_marker && e.file_type().map(|t| t.is_file()).unwrap_or(false)
        }),
        Err(_) => false,
    }
}

fn application_bat_stem(application_path: &str) -> Option<String> {
    let normalized = application_path.replace('\\', "/");
    let filename = normalized.rsplit('/').next()?;
    let (stem, ext) = filename.rsplit_once('.')?;
    if ext.eq_ignore_ascii_case("bat") && !stem.is_empty() {
        Some(stem.to_string())
    } else {
        None
    }
}

fn extract_game_metadata(
    games_root: &Path,
    root_folder: &str,
    dest: &Path,
    metadata_zip_name: &str,
    on_progress: Option<&dyn Fn(usize, usize, u64, u64)>,
) -> Result<(), EisodosError> {
    let metadata_zip = games_root.join(metadata_zip_name);
    if !metadata_zip.exists() {
        return Err(EisodosError::Runner(format!(
            "Metadata zip not found: {}",
            metadata_zip.display()
        )));
    }

    let file = fs::File::open(&metadata_zip).map_err(EisodosError::Io)?;
    let mut archive = ZipArchive::new(file)
        .map_err(|e| EisodosError::Runner(format!("Failed to open metadata zip: {}", e)))?;

    let prefix = format!("{}/", root_folder);
    // LaunchBox XML may use different case than zip entries (e.g. eXoWin3X vs eXoWin3x).
    // Use case-insensitive matching since these are Windows-origin paths.
    let prefix_lower = prefix.to_ascii_lowercase();

    // Pre-compute total bytes for matching entries to enable determinate progress.
    let total_entries = archive.len();
    let mut total_bytes: u64 = 0;
    for i in 0..total_entries {
        if let Ok(entry) = archive.by_index(i) {
            if entry
                .name()
                .is_ok_and(|name| name.to_ascii_lowercase().starts_with(&prefix_lower))
            {
                total_bytes += entry.size();
            }
        }
    }
    let mut bytes_extracted: u64 = 0;
    let mut extracted_count = 0;
    // Cumulative uncompressed size actually written across all matching
    // metadata entries, checked against MAX_ARCHIVE_TOTAL_SIZE via
    // enforce_cumulative_cap below — the same cumulative cap
    // extract_zips_single enforces on the game-data path. Real metadata
    // entries are tiny; this is defense-in-depth against a hostile archive.
    let mut cumulative_actual: u64 = 0;

    // Number of path components in the game-folder prefix, used to strip it
    // from each matching entry's validated path by component (not by
    // byte-slicing the raw name — see the comment below on why that matters).
    let prefix_component_count = Path::new(root_folder).components().count();

    for i in 0..total_entries {
        if let Some(cb) = on_progress {
            cb(i + 1, total_entries, bytes_extracted, total_bytes);
        }

        let mut entry = archive
            .by_index(i)
            .map_err(|e| EisodosError::Runner(format!("Failed to access zip entry: {}", e)))?;

        let entry_name = entry.name().map_err(|e| {
            EisodosError::Runner(format!("Failed to decode metadata zip entry {i} name: {e}"))
        })?;
        if !entry_name.to_ascii_lowercase().starts_with(&prefix_lower) {
            continue;
        }

        let entry_size = entry.size();

        // Fast pre-check against the declared size (cheap, but not itself
        // sufficient — a hostile archive can lie about the declared size;
        // see the actual-bytes-written check at the write below). Mirrors
        // extract_zips_single's per-entry cap (finding 4.2).
        if entry_size > MAX_ZIP_SIZE {
            return Err(EisodosError::Runner(format!(
                "Metadata zip entry {} exceeds size limit: {} bytes",
                entry_name, entry_size
            )));
        }

        // Validate the full entry path structurally (zip-slip protection)
        // before touching the filesystem at all — exactly like
        // extract_zips_single and extract_vhd_parents_from_zip.
        let enclosed = match entry.enclosed_name() {
            Some(path) => path,
            None => {
                tracing::warn!("Skipping entry with unsafe path: {}", entry_name);
                continue;
            }
        };

        // Strip the game-folder prefix by component count rather than
        // byte-slicing `entry_name`. A doubled separator right after the
        // prefix (e.g. "TestGame//etc/passwd") would leave a residual
        // leading slash if sliced as a string, making the "relative" path
        // absolute and causing `dest.join(relative)` to silently discard
        // `dest`. Component-based stripping on the already-validated
        // `enclosed` path can't reintroduce that: redundant separators never
        // produce an extra root component.
        let relative: PathBuf = enclosed.components().skip(prefix_component_count).collect();

        if relative.as_os_str().is_empty() {
            // Entry is the game-folder root itself; nothing to create.
            continue;
        }

        // Defense-in-depth: `enclosed_name()` already guarantees `enclosed`
        // has no absolute prefix and no `..` component anywhere, but
        // re-check the stripped remainder explicitly, since it's the piece
        // that actually gets joined onto `dest`.
        let has_unsafe_component = relative.is_absolute()
            || relative.components().any(|c| {
                matches!(
                    c,
                    Component::ParentDir | Component::RootDir | Component::Prefix(_)
                )
            });
        if has_unsafe_component {
            tracing::warn!("Skipping entry with unsafe relative path: {}", entry_name);
            continue;
        }

        if entry.is_dir() {
            fs::create_dir_all(dest.join(&relative)).map_err(EisodosError::Io)?;
            continue;
        }

        if is_reserved_output_filename(&relative) {
            tracing::warn!(
                "Skipping metadata entry matching a reserved eisodos output filename: {}",
                entry_name
            );
            continue;
        }

        let outpath = dest.join(&relative);
        // write_entry_to_path streams at most MAX_ZIP_SIZE + 1 bytes and
        // errors if that limit is actually reached — it never trusts
        // entry_size (the zip's declared size, which a hostile archive can
        // lie about); see the fast pre-check above for the cheap
        // declared-size rejection.
        let actual_written = write_entry_to_path(&mut entry, &outpath, MAX_ZIP_SIZE)?;

        cumulative_actual += actual_written;
        enforce_cumulative_cap(cumulative_actual, MAX_ARCHIVE_TOTAL_SIZE)?;

        bytes_extracted += entry_size;
        extracted_count += 1;
    }

    tracing::info!("Extracted {} metadata files for game", extracted_count);
    Ok(())
}

/// True if `relative`'s final path component case-insensitively matches one
/// of eisodos's own reserved output filenames (see
/// `RESERVED_OUTPUT_FILENAMES`), meaning a metadata zip entry at this path
/// must not be allowed to overwrite eisodos-generated output.
fn is_reserved_output_filename(relative: &Path) -> bool {
    relative
        .file_name()
        .and_then(|f| f.to_str())
        .map(|f| {
            RESERVED_OUTPUT_FILENAMES
                .iter()
                .any(|reserved| f.eq_ignore_ascii_case(reserved))
        })
        .unwrap_or(false)
}

fn extract_game_data_zip(
    games_root: &Path,
    bat_stem: Option<&str>,
    dest: &Path,
    on_progress: Option<&dyn Fn(usize, usize, u64, u64)>,
    game_data_prefix: &str,
    data_extraction_subdir: &str,
) -> Result<(), EisodosError> {
    let exodos_dir = games_root.join(game_data_prefix);
    if !exodos_dir.exists() {
        return Ok(());
    }

    // Check if game data already extracted (see leaf_extraction_complete for
    // the sentinel + backward-compat heuristic).
    let base_extract_dest = dest.join(data_extraction_subdir);
    if leaf_extraction_complete(&base_extract_dest) {
        tracing::debug!("Game data already extracted at {:?}", base_extract_dest);
        return Ok(());
    }

    // The game data zip lives at {game_data_prefix}/{bat_stem}.zip
    // Its contents get extracted under {dest}/{data_extraction_subdir}/
    // so that dosbox.conf paths resolve correctly.
    //
    // Win9x zips may be organized in year subdirectories:
    // {game_data_prefix}/1998/{bat_stem}.zip
    // When found in a subdirectory, extract into {dest}/{data_extraction_subdir}/{year}/
    let zip_info = bat_stem.map(|stem| resolve_zip_path(&exodos_dir, stem));

    let (zip_path, subdir) = match zip_info {
        Some(Ok(info)) => info,
        Some(Err(e)) => return Err(e),
        None => return Ok(()),
    };

    tracing::info!("Extracting game data from: {}", zip_path.display());

    let extract_dest = match &subdir {
        Some(year_dir) => dest.join(data_extraction_subdir).join(year_dir),
        None => dest.join(data_extraction_subdir),
    };

    // A previous attempt may have left an incomplete remnant here (finding
    // 3.1: the leaf directory — e.g. Win9x's year subdirectory — is created
    // before any file is written into it, so a crash/kill mid-extraction
    // wedges it). Since leaf_extraction_complete() above already determined
    // this leaf is NOT complete, wipe any stale remnant — including any
    // stray marker file, whatever its permissions, since remove_dir_all's
    // ability to unlink entries depends on the directory's own write bit,
    // not each entry's — before re-extracting, so partial files from the
    // earlier attempt can't linger alongside fresh ones.
    if extract_dest.exists() {
        fs::remove_dir_all(&extract_dest).map_err(EisodosError::Io)?;
    }
    fs::create_dir_all(&extract_dest).map_err(EisodosError::Io)?;

    // Mark this leaf as in-progress before extracting any entry, so an
    // interruption partway through — even after some files have already
    // landed — is unambiguously detected as incomplete next time, instead
    // of being mistaken for a legacy (pre-sentinel) complete cache merely
    // because files happen to be present.
    fs::write(extract_dest.join(EXTRACTION_IN_PROGRESS_MARKER), b"").map_err(EisodosError::Io)?;

    extract_zips_single(&zip_path, &extract_dest, on_progress, false)?;

    // Mark this leaf as fully extracted only now that extraction actually
    // succeeded — the authoritative signal the fast path above checks for —
    // then clear the in-progress marker.
    fs::write(extract_dest.join(EXTRACTION_SENTINEL), b"").map_err(EisodosError::Io)?;
    fs::remove_file(extract_dest.join(EXTRACTION_IN_PROGRESS_MARKER)).map_err(EisodosError::Io)?;

    Ok(())
}

/// Resolves the zip path for a bat stem, searching top-level first then one level of subdirectories.
///
/// Returns `(zip_path, Option<subdir_name>)` where `subdir_name` is `Some` if found in a subdir.
fn resolve_zip_path(
    exodos_dir: &Path,
    stem: &str,
) -> Result<(PathBuf, Option<String>), EisodosError> {
    let top_level = exodos_dir.join(format!("{}.zip", stem));
    if top_level.exists() {
        return Ok((top_level, None));
    }

    // Search one level of subdirectories (e.g. year directories like 1998/)
    let read_result = fs::read_dir(exodos_dir);
    if let Ok(entries) = read_result {
        for entry in entries.filter_map(Result::ok) {
            let entry_path = entry.path();
            if !entry_path.is_dir() {
                continue;
            }
            let candidate = entry_path.join(format!("{}.zip", stem));
            if candidate.exists() {
                let dir_name = entry_path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map(|s| s.to_string())
                    .ok_or_else(|| {
                        EisodosError::Runner(format!(
                            "Invalid subdirectory name under {}",
                            exodos_dir.display()
                        ))
                    })?;
                return Ok((candidate, Some(dir_name)));
            }
        }
    }

    Err(EisodosError::Runner(format!(
        "Game data not found: {}.zip in {}. \
         The game archive may be missing from the collection.",
        stem,
        exodos_dir.display()
    )))
}

/// Extracts every entry of `zip_path` into `dest`. When `skip_reserved` is
/// true, any non-directory entry whose final filename case-insensitively
/// matches `RESERVED_OUTPUT_FILENAMES` is skipped with a warning — only the
/// on-disk metadata-folder call site (via `extract_zips`) passes `true`;
/// game-data extraction (`extract_game_data_zip`) and the Win3.1 base
/// extraction (`ensure_win31_base`) pass `false`, since a legitimately-named
/// game file must never be silently dropped.
fn extract_zips_single(
    zip_path: &Path,
    dest: &Path,
    on_progress: Option<&dyn Fn(usize, usize, u64, u64)>,
    skip_reserved: bool,
) -> Result<(), EisodosError> {
    let file = fs::File::open(zip_path).map_err(EisodosError::Io)?;
    let mut archive = ZipArchive::new(file)
        .map_err(|e| EisodosError::Runner(format!("Failed to open zip archive: {}", e)))?;

    let total = archive.len();

    // Pre-compute total uncompressed bytes for accurate progress/ETA. This is
    // display-only and trusts the zip's declared sizes; the actual security
    // enforcement below streams through `.take()` and checks bytes actually
    // written, since declared sizes can lie.
    let mut total_bytes: u64 = 0;
    for i in 0..total {
        if let Ok(entry) = archive.by_index(i) {
            total_bytes += entry.size();
        }
    }
    let mut bytes_extracted: u64 = 0;
    let mut cumulative_actual: u64 = 0;

    for i in 0..total {
        if let Some(cb) = on_progress {
            cb(i + 1, total, bytes_extracted, total_bytes);
        }
        let mut file = archive.by_index(i).map_err(|e| {
            EisodosError::Runner(format!("Failed to access zip entry {}: {}", i, e))
        })?;

        // Fast pre-check against the declared size (cheap, but not itself
        // sufficient — see the actual-bytes-written check below).
        if file.size() > MAX_ZIP_SIZE {
            return Err(EisodosError::Runner(format!(
                "Zip entry {} exceeds size limit: {} bytes",
                i,
                file.size()
            )));
        }

        let entry_size = file.size();

        let outpath = match file.enclosed_name() {
            Some(path) => dest.join(path),
            None => {
                bytes_extracted += entry_size;
                continue;
            }
        };

        if skip_reserved && !file.is_dir() && is_reserved_output_filename(&outpath) {
            tracing::warn!(
                "Skipping metadata zip entry matching a reserved eisodos output filename: {}",
                outpath.display()
            );
            bytes_extracted += entry_size;
            continue;
        }

        let actual_written = if file.is_dir() {
            fs::create_dir_all(&outpath).map_err(EisodosError::Io)?;
            0
        } else {
            if let Some(parent) = outpath.parent() {
                fs::create_dir_all(parent).map_err(EisodosError::Io)?;
            }
            let mut outfile = fs::File::create(&outpath).map_err(EisodosError::Io)?;
            // Never trust the declared entry size alone: stream at most
            // MAX_ZIP_SIZE + 1 bytes and treat hitting that extra byte as
            // exceeding the limit, regardless of what the header claimed.
            let mut limited = file.by_ref().take(MAX_ZIP_SIZE + 1);
            io::copy(&mut limited, &mut outfile).map_err(EisodosError::Io)?
        };

        if actual_written > MAX_ZIP_SIZE {
            return Err(EisodosError::Runner(format!(
                "Zip entry {} exceeded the size limit while streaming: {} bytes",
                i, actual_written
            )));
        }

        cumulative_actual += actual_written;
        enforce_cumulative_cap(cumulative_actual, MAX_ARCHIVE_TOTAL_SIZE)?;

        bytes_extracted += entry_size;

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if let Some(mode) = file.unix_mode() {
                let safe_mode = mode & 0o0755;
                if outpath.exists() {
                    fs::set_permissions(&outpath, fs::Permissions::from_mode(safe_mode))
                        .map_err(EisodosError::Io)?;
                }
            }
        }
    }
    Ok(())
}

/// Extracts every top-level zip found directly under `source` into `dest`.
/// `skip_reserved` is forwarded to `extract_zips_single` unchanged — see its
/// doc comment.
fn extract_zips(
    source: &Path,
    dest: &Path,
    on_progress: Option<&dyn Fn(usize, usize, u64, u64)>,
    skip_reserved: bool,
) -> Result<(), EisodosError> {
    for entry in WalkDir::new(source)
        .follow_links(false)
        .max_depth(1)
        .into_iter()
        .filter_map(Result::ok)
    {
        let path = entry.path();
        if path
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| s.eq_ignore_ascii_case("zip"))
            .unwrap_or(false)
        {
            tracing::debug!("Extracting zip: {:?}", path);
            extract_zips_single(path, dest, on_progress, skip_reserved)?;
        }
    }
    Ok(())
}

/// Recursively copies `src` into `dst`. When `skip_reserved` is true (only
/// the on-disk metadata-folder copy in `copy_game` passes this), any file
/// whose name case-insensitively matches `RESERVED_OUTPUT_FILENAMES` is
/// skipped with a warning — the on-disk counterpart to
/// `extract_game_metadata`'s zip-entry filter, so a metadata folder that
/// happens to be pre-extracted on disk (rather than packed in
/// `!DOSmetadata.zip`) gets the same protection. Every other caller (the
/// Win3.1 base copy, the Win9x parent-VHD copy) passes `false`: a
/// legitimately-named game/base file must never be silently dropped.
fn copy_dir_recursive(
    src: &Path,
    dst: &Path,
    on_progress: Option<&dyn Fn(usize, usize, u64, u64)>,
    skip_reserved: bool,
) -> Result<(), EisodosError> {
    // Collect all entries first so we know the total count and byte size upfront.
    let entries: Vec<_> = WalkDir::new(src)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
        .collect();

    let total = entries.len();
    let total_bytes: u64 = entries
        .iter()
        .filter(|e| e.file_type().is_file())
        .filter_map(|e| e.metadata().ok())
        .map(|m| m.len())
        .sum();
    let mut bytes_copied: u64 = 0;

    for (i, entry) in entries.iter().enumerate() {
        if let Some(cb) = on_progress {
            cb(i + 1, total, bytes_copied, total_bytes);
        }
        let path = entry.path();
        let relative = path
            .strip_prefix(src)
            .map_err(|e| EisodosError::Runner(format!("Path strip error: {}", e)))?;
        let target = dst.join(relative);

        if entry.file_type().is_dir() {
            fs::create_dir_all(&target).map_err(EisodosError::Io)?;
        } else {
            if skip_reserved && is_reserved_output_filename(relative) {
                tracing::warn!(
                    "Skipping on-disk metadata file matching a reserved eisodos output filename: {}",
                    path.display()
                );
                continue;
            }
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(EisodosError::Io)?;
            }
            let file_size = entry.metadata().map(|m| m.len()).unwrap_or(0);
            fs::copy(path, &target).map_err(EisodosError::Io)?;
            bytes_copied += file_size;
        }
    }
    Ok(())
}

/// Extracts the Win3.1 base files (WINDOWS directory, CONFIG.SYS, AUTOEXEC.BAT)
/// from the first zip found in the eXoWin3x data directory.
///
/// Returns the path to the base directory on success. The base is extracted once
/// and reused for all Win3.x games via hardlinks.
pub fn ensure_win31_base(cache_dir: &Path, games_root: &Path) -> Result<PathBuf, EisodosError> {
    let base_dir = cache_dir.join(WIN31_BASE_DIR);
    let windows_dir = base_dir.join("WINDOWS");

    if windows_dir.exists() {
        return Ok(base_dir);
    }

    // Find first .zip in games_root/{game_data_prefix}/
    let source = crate::catalog::game::CollectionSource::win3x();
    let win3x_data_dir = games_root.join(source.game_data_prefix);
    if !win3x_data_dir.exists() {
        return Err(EisodosError::Runner(format!(
            "Win3x data directory not found: {}",
            win3x_data_dir.display()
        )));
    }

    let zip_path = WalkDir::new(&win3x_data_dir)
        .follow_links(false)
        .max_depth(1)
        .into_iter()
        .filter_map(Result::ok)
        .find(|e| {
            e.path()
                .extension()
                .and_then(|s| s.to_str())
                .map(|s| s.eq_ignore_ascii_case("zip"))
                .unwrap_or(false)
        })
        .map(|e| e.into_path());

    let zip_path = zip_path.ok_or_else(|| {
        EisodosError::Runner(format!(
            "No zip files found in {}",
            win3x_data_dir.display()
        ))
    })?;

    tracing::info!("Extracting Win3.1 base from: {}", zip_path.display());

    // Extract to temp dir first, then copy WINDOWS/ + CONFIG.SYS + AUTOEXEC.BAT
    let temp_dir = tempfile::tempdir().map_err(EisodosError::Io)?;
    extract_zips_single(&zip_path, temp_dir.path(), None, false)?;

    // Find WINDOWS directory in extracted content (could be nested)
    let extracted_windows = find_windows_dir(temp_dir.path());
    let extracted_windows = extracted_windows.ok_or_else(|| {
        EisodosError::Runner("WINDOWS directory not found in Win3x zip".to_string())
    })?;

    // The parent of WINDOWS/ contains the game root with CONFIG.SYS etc.
    let game_root = extracted_windows
        .parent()
        .unwrap_or(temp_dir.path())
        .to_path_buf();

    fs::create_dir_all(&base_dir).map_err(EisodosError::Io)?;

    // Copy WINDOWS/
    copy_dir_recursive(&extracted_windows, &windows_dir, None, false)?;

    // Copy CONFIG.SYS and AUTOEXEC.BAT if they exist
    for filename in &["CONFIG.SYS", "AUTOEXEC.BAT"] {
        let src = game_root.join(filename);
        if src.exists() {
            fs::copy(&src, base_dir.join(filename)).map_err(EisodosError::Io)?;
        }
    }

    // Mark every base file read-only now that the base is fully populated.
    // apply_win31_hardlinks() replaces matching game files with hardlinks
    // into this tree, so every hardlinked file shares one inode across every
    // game cached afterward; DOS software mounting the game dir read-write
    // and rewriting a file in place would otherwise silently corrupt the
    // shared base for every other game. A read-only base makes that failure
    // loud (a write error in-emulator) instead of silent corruption.
    mark_readonly_recursive(&base_dir)?;

    tracing::info!("Win3.1 base created at: {}", base_dir.display());
    Ok(base_dir)
}

/// Sets every regular file under `dir` (recursively) to read-only.
fn mark_readonly_recursive(dir: &Path) -> Result<(), EisodosError> {
    for entry in WalkDir::new(dir)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        let mut perms = fs::metadata(path).map_err(EisodosError::Io)?.permissions();
        perms.set_readonly(true);
        fs::set_permissions(path, perms).map_err(EisodosError::Io)?;
    }
    Ok(())
}

fn find_windows_dir(dir: &Path) -> Option<PathBuf> {
    for entry in WalkDir::new(dir)
        .follow_links(false)
        .max_depth(3)
        .into_iter()
        .filter_map(Result::ok)
    {
        if entry.file_type().is_dir() {
            if let Some(name) = entry.file_name().to_str() {
                if name.eq_ignore_ascii_case("WINDOWS") {
                    return Some(entry.into_path());
                }
            }
        }
    }
    None
}

/// Replaces duplicate Win3.x WINDOWS files in `game_dir` with hardlinks to the
/// shared `base_dir`, saving disk space.
///
/// Files are only hardlinked when both copies have identical size AND
/// content — a same-named, same-sized-but-different file (length-preserving
/// INI edits are common) is left alone. The hardlink is created at a
/// temporary name and then renamed over the original, so the original file
/// is never removed before its replacement is ready: a failure at any point
/// leaves the game's original file in place. Returns the number of files
/// successfully hardlinked.
pub fn apply_win31_hardlinks(game_dir: &Path, base_dir: &Path) -> Result<usize, EisodosError> {
    let game_windows = game_dir.join("WINDOWS");
    let base_windows = base_dir.join("WINDOWS");

    if !game_windows.exists() || !base_windows.exists() {
        return Ok(0);
    }

    let mut count = 0;

    for entry in WalkDir::new(&game_windows)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
    {
        if !entry.file_type().is_file() {
            continue;
        }

        let relative = match entry.path().strip_prefix(&game_windows) {
            Ok(r) => r,
            Err(_) => continue,
        };

        let base_file = base_windows.join(relative);
        if !base_file.exists() {
            continue;
        }

        // Check file sizes match
        let game_meta = match fs::metadata(entry.path()) {
            Ok(m) => m,
            Err(_) => continue,
        };
        let base_meta = match fs::metadata(&base_file) {
            Ok(m) => m,
            Err(_) => continue,
        };

        if game_meta.len() != base_meta.len() {
            continue;
        }

        // A same-name, same-size file can still differ in content (e.g. a
        // game ships a length-preserving edit of a shared INI/DLL); only
        // hardlink when the bytes are actually identical, or the game loses
        // its own version to the base's.
        if !files_have_identical_content(entry.path(), &base_file) {
            continue;
        }

        let file_name = match entry.path().file_name().and_then(|n| n.to_str()) {
            Some(name) => name,
            None => continue,
        };
        let temp_link = entry
            .path()
            .with_file_name(format!("{}.eisodos-hardlink-tmp", file_name));
        // Clean up any stray temp file left by a previously interrupted run.
        let _ = fs::remove_file(&temp_link);

        match fs::hard_link(&base_file, &temp_link) {
            Ok(()) => match fs::rename(&temp_link, entry.path()) {
                Ok(()) => count += 1,
                Err(e) => {
                    tracing::warn!(
                        "Failed to atomically replace {} with hardlink: {}",
                        entry.path().display(),
                        e
                    );
                    let _ = fs::remove_file(&temp_link);
                }
            },
            Err(e) => {
                // Fall back silently on cross-device or permission errors —
                // the game's original file was never touched.
                tracing::debug!("Hardlink failed for {}: {}", entry.path().display(), e);
            }
        }
    }

    Ok(count)
}

/// Returns true if `a` and `b` have byte-for-byte identical content.
/// Win3.1 base files are small (~10 MB total across the whole base), so a
/// full in-memory read is cheap and simpler than chunked comparison.
fn files_have_identical_content(a: &Path, b: &Path) -> bool {
    match (fs::read(a), fs::read(b)) {
        (Ok(a_bytes), Ok(b_bytes)) => a_bytes == b_bytes,
        _ => false,
    }
}

/// Ensures the Win9x VHD parent images are available in the cache directory.
///
/// Win9x games use DOSBox-X or 86Box with VHD disk images. The "parent" VHDs are shared
/// base images that individual game VHDs are differenced against. This function
/// locates and caches those parent VHDs from the collection source.
///
/// The function checks three locations in order:
/// 1. Already cached at both `{cache_dir}/win9x-base/emulators/dosbox/x98/parent/`
///    and `{cache_dir}/win9x-base/emulators/86Box98/parent/`
/// 2. Pre-extracted at `{games_root}/eXo/emulators/dosbox/x98/parent/` and/or
///    `{games_root}/eXo/emulators/86Box98/parent/`
/// 3. Nested inside `{games_root}/eXo/util/utilWin9x.zip` → `EXTWin9x.zip`
///
/// Returns the path to `{cache_dir}/win9x-base/` on success.
pub fn ensure_win9x_parents(
    cache_dir: &Path,
    games_root: &Path,
    on_progress: Option<&dyn Fn(usize, usize, u64, u64)>,
) -> Result<PathBuf, EisodosError> {
    let base_dir = cache_dir.join(WIN9X_BASE_DIR);
    let cached_dosbox_dir = base_dir.join(WIN9X_VHD_PARENT_SUBPATH);
    let cached_86box_dir = base_dir.join(EIGHTY_SIX_BOX_PARENT_SUBPATH);

    // 1. Already cached: check if BOTH parent dirs exist and are non-empty
    let dosbox_cached = dir_has_vhd(&cached_dosbox_dir);
    let eighty_six_box_cached = dir_has_vhd(&cached_86box_dir);

    if dosbox_cached && eighty_six_box_cached {
        tracing::debug!("Win9x parent VHDs already cached at {:?}", base_dir);
        return Ok(base_dir);
    }

    // 2. Pre-extracted at source: check if VHDs exist directly in games_root
    let source_dosbox_dir = games_root.join("eXo").join(WIN9X_VHD_PARENT_SUBPATH);
    let source_86box_dir = games_root.join("eXo").join(EIGHTY_SIX_BOX_PARENT_SUBPATH);

    let dosbox_source_has_vhd = dir_has_vhd(&source_dosbox_dir);
    let eighty_six_box_source_has_vhd = dir_has_vhd(&source_86box_dir);

    if dosbox_source_has_vhd || eighty_six_box_source_has_vhd {
        if dosbox_source_has_vhd {
            tracing::info!(
                "Copying DOSBox-X parent VHDs from pre-extracted source: {}",
                source_dosbox_dir.display()
            );
            fs::create_dir_all(&cached_dosbox_dir).map_err(EisodosError::Io)?;
            copy_dir_recursive(&source_dosbox_dir, &cached_dosbox_dir, on_progress, false)?;
        }

        if eighty_six_box_source_has_vhd {
            tracing::info!(
                "Copying 86Box parent VHDs from pre-extracted source: {}",
                source_86box_dir.display()
            );
            fs::create_dir_all(&cached_86box_dir).map_err(EisodosError::Io)?;
            copy_dir_recursive(&source_86box_dir, &cached_86box_dir, on_progress, false)?;
        }

        return Ok(base_dir);
    }

    // 3. Nested zips: extract from utilWin9x.zip → EXTWin9x.zip
    let util_zip_path = games_root.join("eXo").join("util").join("utilWin9x.zip");
    if !util_zip_path.exists() {
        return Err(EisodosError::Runner(format!(
            "Win9x parent VHD source not found. \
             Expected pre-extracted VHDs at {} or {} or utility zip at {}",
            source_dosbox_dir.display(),
            source_86box_dir.display(),
            util_zip_path.display()
        )));
    }

    tracing::info!(
        "Extracting Win9x parent VHDs from nested zip: {}",
        util_zip_path.display()
    );

    // Find and extract the inner EXTWin9x.zip from the outer utilWin9x.zip
    let inner_zip_data = extract_inner_zip(&util_zip_path, "EXTWin9x.zip")?;

    // Write the inner zip data to a temp file so we can open it as a ZipArchive
    let temp_dir = tempfile::tempdir().map_err(EisodosError::Io)?;
    let inner_zip_path = temp_dir.path().join("EXTWin9x.zip");
    fs::write(&inner_zip_path, &inner_zip_data).map_err(EisodosError::Io)?;

    // Extract VHD parent files for both DOSBox-X and 86Box from the inner zip
    extract_vhd_parents_from_zip(&inner_zip_path, &base_dir, on_progress)?;

    tracing::info!("Win9x parent VHDs cached at: {}", base_dir.display());
    Ok(base_dir)
}

/// Returns true if `dir` exists and contains at least one `.vhd` file (max depth 1).
fn dir_has_vhd(dir: &Path) -> bool {
    if !dir.exists() {
        return false;
    }
    WalkDir::new(dir)
        .follow_links(false)
        .max_depth(1)
        .into_iter()
        .filter_map(Result::ok)
        .any(|e| {
            e.path()
                .extension()
                .and_then(|s| s.to_str())
                .map(|s| s.eq_ignore_ascii_case("vhd"))
                .unwrap_or(false)
        })
}

/// Finds and reads the contents of an inner zip file (matched case-insensitively by name suffix)
/// from within an outer zip file.
fn extract_inner_zip(outer_zip_path: &Path, inner_zip_name: &str) -> Result<Vec<u8>, EisodosError> {
    let file = fs::File::open(outer_zip_path).map_err(EisodosError::Io)?;
    let mut archive = ZipArchive::new(file)
        .map_err(|e| EisodosError::Runner(format!("Failed to open utility zip: {}", e)))?;

    let inner_name_lower = inner_zip_name.to_ascii_lowercase();

    for i in 0..archive.len() {
        let entry = archive.by_index(i).map_err(|e| {
            EisodosError::Runner(format!("Failed to access zip entry {}: {}", i, e))
        })?;

        let entry_name = entry.name().map_err(|e| {
            EisodosError::Runner(format!("Failed to decode utility zip entry {i} name: {e}"))
        })?;
        if !entry_name.to_ascii_lowercase().ends_with(&inner_name_lower) {
            continue;
        }

        // Read the inner zip bytes. Never pre-allocate from the outer zip's
        // declared entry size (a malformed/tampered header could claim an
        // enormous size); stream at most MAX_INNER_ZIP_SIZE + 1 bytes and
        // error if that's actually hit.
        let mut data = Vec::new();
        let mut limited = entry.take(MAX_INNER_ZIP_SIZE + 1);
        io::copy(&mut limited, &mut data).map_err(EisodosError::Io)?;
        if data.len() as u64 > MAX_INNER_ZIP_SIZE {
            return Err(EisodosError::Runner(format!(
                "Inner zip {} exceeds size limit of {} bytes",
                inner_zip_name, MAX_INNER_ZIP_SIZE
            )));
        }
        return Ok(data);
    }

    Err(EisodosError::Runner(format!(
        "Could not find {} inside {}",
        inner_zip_name,
        outer_zip_path.display()
    )))
}

/// Extracts VHD files from both DOSBox-X and 86Box parent VHD paths within a zip archive
/// into `{base_dir}/emulators/dosbox/x98/parent/` and `{base_dir}/emulators/86Box98/parent/`.
/// Returns true if `entry_name_lower` (already lowercased) starts with any of the
/// (lowercased) `prefixes`.
fn entry_matches_prefixes(entry_name_lower: &str, prefixes: &[&str]) -> bool {
    prefixes
        .iter()
        .any(|prefix| entry_name_lower.starts_with(&prefix.to_ascii_lowercase()))
}

/// Sums the uncompressed size of every non-directory entry whose name matches one
/// of `prefixes`, used to pre-compute progress totals.
fn sum_matching_entry_bytes(archive: &mut ZipArchive<fs::File>, prefixes: &[&str]) -> u64 {
    let mut total_bytes: u64 = 0;
    for i in 0..archive.len() {
        if let Ok(entry) = archive.by_index(i) {
            if !entry.is_dir()
                && entry
                    .name()
                    .is_ok_and(|name| entry_matches_prefixes(&name.to_ascii_lowercase(), prefixes))
            {
                total_bytes += entry.size();
            }
        }
    }
    total_bytes
}

/// Writes `reader` to `outpath`, creating parent directories as needed.
/// Streams at most `max_size + 1` bytes (never trusting a declared/expected
/// size) and errors if that limit is actually reached, guarding against a
/// malformed or hostile archive exhausting disk space. Returns the number of
/// bytes actually written on success, so callers that also enforce a
/// cumulative cap across multiple entries (e.g. `extract_game_metadata`) can
/// accumulate it without re-deriving it from the (untrusted) declared size.
fn write_entry_to_path(
    reader: &mut impl io::Read,
    outpath: &Path,
    max_size: u64,
) -> Result<u64, EisodosError> {
    if let Some(parent) = outpath.parent() {
        fs::create_dir_all(parent).map_err(EisodosError::Io)?;
    }
    let mut outfile = fs::File::create(outpath).map_err(EisodosError::Io)?;
    let mut limited = reader.take(max_size + 1);
    let written = io::copy(&mut limited, &mut outfile).map_err(EisodosError::Io)?;
    if written > max_size {
        return Err(EisodosError::Runner(format!(
            "Entry {} exceeds size limit of {} bytes while streaming",
            outpath.display(),
            max_size
        )));
    }
    Ok(written)
}

/// Checks `cumulative` (bytes actually written so far across every entry of
/// an archive extraction) against `max_total`, erroring once it's exceeded.
/// Shared by every extraction loop that enforces a cumulative decompressed-
/// size cap across a whole archive (`extract_zips_single`,
/// `extract_game_metadata`), so the two enforcement points can't silently
/// drift out of sync the way the three zip-extraction loops once did (see
/// mistakes.md, "Zip Extraction Had Three Loops With Three Different
/// Security Postures").
fn enforce_cumulative_cap(cumulative: u64, max_total: u64) -> Result<(), EisodosError> {
    if cumulative > max_total {
        return Err(EisodosError::Runner(format!(
            "Archive exceeds cumulative decompressed size limit of {} bytes",
            max_total
        )));
    }
    Ok(())
}

fn extract_vhd_parents_from_zip(
    zip_path: &Path,
    base_dir: &Path,
    on_progress: Option<&dyn Fn(usize, usize, u64, u64)>,
) -> Result<(), EisodosError> {
    let prefixes = [WIN9X_VHD_PARENT_SUBPATH, EIGHTY_SIX_BOX_PARENT_SUBPATH];

    // Create destination dirs for both parent paths up front
    for prefix in &prefixes {
        fs::create_dir_all(base_dir.join(prefix)).map_err(EisodosError::Io)?;
    }

    let file = fs::File::open(zip_path).map_err(EisodosError::Io)?;
    let mut archive = ZipArchive::new(file)
        .map_err(|e| EisodosError::Runner(format!("Failed to open inner zip: {}", e)))?;

    let total = archive.len();
    let total_bytes = sum_matching_entry_bytes(&mut archive, &prefixes);
    let mut bytes_extracted: u64 = 0;
    let mut files_extracted: usize = 0;

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| {
            EisodosError::Runner(format!("Failed to access inner zip entry {}: {}", i, e))
        })?;

        // Only extract files under one of the VHD parent paths (case-insensitive)
        let entry_lower = entry
            .name()
            .map_err(|e| {
                EisodosError::Runner(format!("Failed to decode inner zip entry {i} name: {e}"))
            })?
            .to_ascii_lowercase();
        if entry.is_dir() || !entry_matches_prefixes(&entry_lower, &prefixes) {
            continue;
        }

        let entry_size = entry.size();
        files_extracted += 1;

        if let Some(cb) = on_progress {
            cb(files_extracted, total, bytes_extracted, total_bytes);
        }

        // Use enclosed_name for zip-slip protection
        if let Some(enclosed) = entry.enclosed_name() {
            let outpath = base_dir.join(&enclosed);
            write_entry_to_path(&mut entry, &outpath, MAX_ZIP_SIZE)?;
        }
        bytes_extracted += entry_size;
    }

    Ok(())
}

/// Links Win9x parent VHD files from the shared cache into a game's working directory.
///
/// Win9x games require the parent VHD images to be present (either as hardlinks or
/// copies) in the game-specific `emulators/dosbox/x98/parent/` directory. The runtime
/// child VHD is created by vhdmake at launch time in `emulators/dosbox/x98/`.
///
/// On hardlink failure (e.g. cross-device), falls back to copying silently.
/// Returns the number of files successfully linked.
pub fn apply_win9x_parent_links(cached_dir: &Path, base_dir: &Path) -> Result<usize, EisodosError> {
    // Create the runtime directory (for child VHD created by vhdmake at launch)
    let game_runtime_dir = cached_dir.join(WIN9X_VHD_RUNTIME_SUBPATH);
    fs::create_dir_all(&game_runtime_dir).map_err(EisodosError::Io)?;

    apply_parent_links_inner(
        cached_dir,
        base_dir,
        WIN9X_VHD_PARENT_SUBPATH,
        "VHD parent file",
    )
}

/// Hardlinks (or copies) parent VHD files under `parent_subpath` from the shared
/// `base_dir` into the game-specific `cached_dir/parent_subpath` directory.
///
/// `label` names the file kind for the copy-failure warning. On hardlink failure
/// (e.g. cross-device), falls back to copying silently. Existing destinations are
/// counted and skipped (idempotent). Returns the number of files linked or copied.
fn apply_parent_links_inner(
    cached_dir: &Path,
    base_dir: &Path,
    parent_subpath: &str,
    label: &str,
) -> Result<usize, EisodosError> {
    let game_parent_dir = cached_dir.join(parent_subpath);
    let base_parent_dir = base_dir.join(parent_subpath);

    // Create the parent directory (for hardlinked VHD parent images)
    fs::create_dir_all(&game_parent_dir).map_err(EisodosError::Io)?;

    if !base_parent_dir.exists() {
        return Ok(0);
    }

    let mut count = 0;

    for entry in WalkDir::new(&base_parent_dir)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
    {
        if !entry.file_type().is_file() {
            continue;
        }

        let relative = match entry.path().strip_prefix(&base_parent_dir) {
            Ok(r) => r,
            Err(_) => continue,
        };

        let dest_file = game_parent_dir.join(relative);

        if let Some(parent) = dest_file.parent() {
            fs::create_dir_all(parent).map_err(EisodosError::Io)?;
        }

        // Skip if destination already exists (idempotent)
        if dest_file.exists() {
            count += 1;
            continue;
        }

        match fs::hard_link(entry.path(), &dest_file) {
            Ok(()) => count += 1,
            Err(e) => {
                // Fall back silently on cross-device or permission errors
                tracing::debug!("Hardlink failed, falling back to copy: {}", e);
                match fs::copy(entry.path(), &dest_file) {
                    Ok(_) => count += 1,
                    Err(copy_err) => {
                        tracing::warn!("Failed to copy {}: {}", label, copy_err);
                    }
                }
            }
        }
    }

    Ok(count)
}

/// Hardlink (or copy) 86Box parent VHD files from the shared `base_dir` into
/// the game-specific `emulators/86Box98/parent/` directory, saving disk space.
///
/// 86Box parent VHDs (e.g. `W98-P.vhd`) are large shared files used by all
/// Win9x games that run under 86Box. This function links them into each game's
/// cached directory so the VHD module can locate them via the standard subpath.
///
/// On hardlink failure (e.g. cross-device), falls back to copying silently.
/// Returns the number of files successfully linked.
pub fn apply_86box_parent_links(cached_dir: &Path, base_dir: &Path) -> Result<usize, EisodosError> {
    apply_parent_links_inner(
        cached_dir,
        base_dir,
        EIGHTY_SIX_BOX_PARENT_SUBPATH,
        "86Box parent VHD file",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::TempDir;

    #[test]
    fn test_copy_dir_recursive() {
        let temp_src = TempDir::new().unwrap();
        let temp_dst = TempDir::new().unwrap();

        let src = temp_src.path();
        let dst = temp_dst.path().join("dest");

        fs::write(src.join("file1.txt"), "content1").unwrap();
        fs::create_dir(src.join("subdir")).unwrap();
        fs::write(src.join("subdir/file2.txt"), "content2").unwrap();

        copy_dir_recursive(src, &dst, None, false).unwrap();

        assert!(dst.join("file1.txt").exists());
        assert!(dst.join("subdir/file2.txt").exists());
        assert_eq!(
            fs::read_to_string(dst.join("file1.txt")).unwrap(),
            "content1"
        );
        assert_eq!(
            fs::read_to_string(dst.join("subdir/file2.txt")).unwrap(),
            "content2"
        );
    }

    #[test]
    fn test_copy_game_already_cached() {
        let temp_cache = TempDir::new().unwrap();
        let temp_source = TempDir::new().unwrap();

        let config = EisodosConfig {
            source_path: temp_source.path().to_path_buf(),
            cache_dir: temp_cache.path().to_path_buf(),
            index_path: temp_cache.path().join("index.bin"),
            preferred_dosbox: None,
            mt32_rom_dir: None,
            dosbox_path: None,
            win3x_source_path: None,
            win9x_source_path: None,
            eighty_six_box_path: None,
            extra: toml::Table::new(),
        };

        let game = Game {
            id: "test-game".to_string(),
            title: "Test Game".to_string(),
            release_date: None,
            developer: None,
            publisher: None,
            genre: None,
            root_folder: None,
            application_path: None,
            notes: None,
            platform: Platform::Dos,
            sort_title: None,
            max_players: None,
            rating: None,
            completed: false,
        };

        let source_dir = temp_source.path().join(&game.id);
        fs::create_dir_all(&source_dir).unwrap();
        fs::write(source_dir.join("game.exe"), "binary").unwrap();

        let first_result = copy_game(&game, &config, None).unwrap();
        assert!(first_result.join("game.exe").exists());

        let second_result = copy_game(&game, &config, None).unwrap();
        assert_eq!(first_result, second_result);
    }

    #[test]
    fn test_extract_game_metadata_rejects_zip_slip() {
        // Create a zip with a "../escape.txt" entry
        let temp_dir = TempDir::new().unwrap();
        let zip_path = temp_dir.path().join("Content").join("!DOSmetadata.zip");
        fs::create_dir_all(zip_path.parent().unwrap()).unwrap();

        let file = fs::File::create(&zip_path).unwrap();
        let mut zip_writer = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default();
        zip_writer
            .start_file("testfolder/../../../escape.txt", options)
            .unwrap();
        zip_writer.write_all(b"escaped content").unwrap();
        // Also add a valid entry
        zip_writer
            .start_file("testfolder/valid.txt", options)
            .unwrap();
        zip_writer.write_all(b"valid content").unwrap();
        zip_writer.finish().unwrap();

        let dest = temp_dir.path().join("dest");
        fs::create_dir_all(&dest).unwrap();

        // Should extract valid files but skip the traversal entry
        let result = extract_game_metadata(
            temp_dir.path(),
            "testfolder",
            &dest,
            "Content/!DOSmetadata.zip",
            None,
        );
        assert!(result.is_ok());
        assert!(dest.join("valid.txt").exists());
        // The escape file should NOT exist outside dest
        assert!(!temp_dir.path().join("escape.txt").exists());
    }

    #[test]
    fn test_extract_game_metadata_case_insensitive_prefix() {
        // LaunchBox XML may use different case than zip entry paths
        // (e.g. eXoWin3X vs eXoWin3x). Extraction must match case-insensitively.
        let temp_dir = TempDir::new().unwrap();
        let zip_path = temp_dir.path().join("Content").join("!Win3Xmetadata.zip");
        fs::create_dir_all(zip_path.parent().unwrap()).unwrap();

        let file = fs::File::create(&zip_path).unwrap();
        let mut zip_writer = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default();
        // Zip uses lowercase 'x' in eXoWin3x
        zip_writer
            .start_file("eXo/eXoWin3x/!win3x/TestGame/dosbox.conf", options)
            .unwrap();
        zip_writer.write_all(b"[autoexec]\nc:\ngame.exe").unwrap();
        zip_writer
            .start_file("eXo/eXoWin3x/!win3x/TestGame/launch.bat", options)
            .unwrap();
        zip_writer.write_all(b"@echo off").unwrap();
        zip_writer.finish().unwrap();

        let dest = temp_dir.path().join("dest");
        fs::create_dir_all(&dest).unwrap();

        // Root folder from XML uses uppercase 'X' in eXoWin3X
        let result = extract_game_metadata(
            temp_dir.path(),
            "eXo/eXoWin3X/!win3x/TestGame",
            &dest,
            "Content/!Win3Xmetadata.zip",
            None,
        );
        assert!(result.is_ok());
        assert!(
            dest.join("dosbox.conf").exists(),
            "dosbox.conf should be extracted despite case mismatch"
        );
        assert!(dest.join("launch.bat").exists());
    }

    #[test]
    fn test_extract_game_metadata_rejects_directory_entry_traversal() {
        // Finding 2.3: the directory-entry branch used to run create_dir_all
        // BEFORE any zip-slip check, so a directory entry containing ".."
        // could create directories outside dest.
        let temp_dir = TempDir::new().unwrap();
        let zip_path = temp_dir.path().join("Content").join("!DOSmetadata.zip");
        fs::create_dir_all(zip_path.parent().unwrap()).unwrap();

        let file = fs::File::create(&zip_path).unwrap();
        let mut zip_writer = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default();
        // A directory entry that attempts to traverse outside the game folder.
        zip_writer
            .add_directory("testfolder/../../escape_dir", options)
            .unwrap();
        // A benign entry that must still extract correctly alongside it.
        zip_writer
            .start_file("testfolder/valid.txt", options)
            .unwrap();
        zip_writer.write_all(b"valid content").unwrap();
        zip_writer.finish().unwrap();

        let dest = temp_dir.path().join("dest");
        fs::create_dir_all(&dest).unwrap();

        let result = extract_game_metadata(
            temp_dir.path(),
            "testfolder",
            &dest,
            "Content/!DOSmetadata.zip",
            None,
        );
        assert!(result.is_ok());
        // The old bug's unresolved ".." components meant
        // dest.join("../../escape_dir") resolved (via the OS) to two levels
        // above dest, i.e. dest's grandparent — the exact location a fixed
        // implementation must never create anything at.
        let vulnerable_target = dest.parent().unwrap().parent().unwrap().join("escape_dir");
        assert!(
            !vulnerable_target.exists(),
            "traversal directory entry must not be created outside dest"
        );
        assert!(
            dest.join("valid.txt").exists(),
            "a benign co-located entry must still extract correctly"
        );
    }

    #[test]
    fn test_extract_game_metadata_rejects_double_slash_prefix_trick() {
        // Finding 2.3: entry_name[prefix.len()..] byte-slicing left a
        // residual leading slash when the entry has a doubled separator
        // right after the game-folder prefix, making the "relative" path
        // absolute and causing dest.join(relative) to discard dest entirely.
        let temp_dir = TempDir::new().unwrap();
        let zip_path = temp_dir.path().join("Content").join("!DOSmetadata.zip");
        fs::create_dir_all(zip_path.parent().unwrap()).unwrap();

        let file = fs::File::create(&zip_path).unwrap();
        let mut zip_writer = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default();
        zip_writer
            .start_file("testfolder//etc/cron.d/evil", options)
            .unwrap();
        zip_writer.write_all(b"evil content").unwrap();
        zip_writer
            .start_file("testfolder/valid.txt", options)
            .unwrap();
        zip_writer.write_all(b"valid content").unwrap();
        zip_writer.finish().unwrap();

        let dest = temp_dir.path().join("dest");
        fs::create_dir_all(&dest).unwrap();

        let result = extract_game_metadata(
            temp_dir.path(),
            "testfolder",
            &dest,
            "Content/!DOSmetadata.zip",
            None,
        );
        assert!(result.is_ok());
        assert!(
            !Path::new("/etc/cron.d/evil").exists(),
            "the double-slash trick must not escape dest onto an absolute path"
        );
        // Component-based prefix stripping collapses the doubled separator,
        // so the entry lands safely contained inside dest instead.
        assert!(
            dest.join("etc/cron.d/evil").exists(),
            "entry must land safely contained under dest, not be silently dropped"
        );
        assert!(
            dest.join("valid.txt").exists(),
            "a benign co-located entry must still extract correctly"
        );
    }

    #[test]
    fn test_extract_game_metadata_rejects_reserved_output_filename() {
        // Finding 2.1: a tampered metadata zip must not be able to plant a
        // file under eisodos's own reserved output names (e.g.
        // dosbox_overrides.conf), which would bypass config sanitization.
        let temp_dir = TempDir::new().unwrap();
        let zip_path = temp_dir.path().join("Content").join("!DOSmetadata.zip");
        fs::create_dir_all(zip_path.parent().unwrap()).unwrap();

        let file = fs::File::create(&zip_path).unwrap();
        let mut zip_writer = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default();
        zip_writer
            .start_file("testfolder/dosbox_overrides.conf", options)
            .unwrap();
        zip_writer
            .write_all(b"[autoexec]\nMOUNT C \"/\"\n")
            .unwrap();
        // Case-insensitive match must also be rejected.
        zip_writer
            .start_file("testfolder/DOSBOX_ADAPTED.CONF", options)
            .unwrap();
        zip_writer.write_all(b"malicious").unwrap();
        zip_writer
            .start_file("testfolder/86box_adapted.cfg", options)
            .unwrap();
        zip_writer.write_all(b"malicious").unwrap();
        zip_writer
            .start_file("testfolder/dosbox.conf", options)
            .unwrap();
        zip_writer.write_all(b"[autoexec]\nc:\ngame.exe").unwrap();
        zip_writer.finish().unwrap();

        let dest = temp_dir.path().join("dest");
        fs::create_dir_all(&dest).unwrap();

        let result = extract_game_metadata(
            temp_dir.path(),
            "testfolder",
            &dest,
            "Content/!DOSmetadata.zip",
            None,
        );
        assert!(result.is_ok());
        assert!(
            !dest.join("dosbox_overrides.conf").exists(),
            "reserved override filename must be skipped"
        );
        assert!(
            !dest.join("DOSBOX_ADAPTED.CONF").exists(),
            "reserved adapted-conf filename must be skipped case-insensitively"
        );
        assert!(
            !dest.join("86box_adapted.cfg").exists(),
            "reserved 86Box adapted-cfg filename must be skipped"
        );
        assert!(
            dest.join("dosbox.conf").exists(),
            "a legitimate metadata file must still extract correctly"
        );
    }

    #[test]
    fn test_copy_game_cached_without_source() {
        let temp_cache = TempDir::new().unwrap();

        // Config with no valid source path (simulates unmounted drive)
        let config = EisodosConfig {
            source_path: PathBuf::from("/nonexistent/unmounted/drive"),
            cache_dir: temp_cache.path().to_path_buf(),
            index_path: temp_cache.path().join("index.bin"),
            preferred_dosbox: None,
            mt32_rom_dir: None,
            dosbox_path: None,
            win3x_source_path: None,
            win9x_source_path: None,
            eighty_six_box_path: None,
            extra: toml::Table::new(),
        };

        let game = Game {
            id: "cached-game".to_string(),
            title: "Cached Game".to_string(),
            release_date: None,
            developer: None,
            publisher: None,
            genre: None,
            root_folder: None,
            application_path: None,
            notes: None,
            platform: Platform::Dos,
            sort_title: None,
            max_players: None,
            rating: None,
            completed: false,
        };

        // Pre-populate the cache directory (simulate a previously cached game)
        let cache_dir = temp_cache.path().join("games").join("cached-game");
        fs::create_dir_all(&cache_dir).unwrap();
        fs::write(cache_dir.join("dosbox.conf"), "[autoexec]\nc:\ngame.exe").unwrap();

        // Should succeed despite source being unavailable
        let result = copy_game(&game, &config, None).unwrap();
        assert_eq!(result, cache_dir);
    }

    #[test]
    fn test_copy_game_cached_with_game_data_without_source() {
        let temp_cache = TempDir::new().unwrap();

        let config = EisodosConfig {
            source_path: PathBuf::from("/nonexistent/unmounted/drive"),
            cache_dir: temp_cache.path().to_path_buf(),
            index_path: temp_cache.path().join("index.bin"),
            preferred_dosbox: None,
            mt32_rom_dir: None,
            dosbox_path: None,
            win3x_source_path: None,
            win9x_source_path: None,
            eighty_six_box_path: None,
            extra: toml::Table::new(),
        };

        let game = Game {
            id: "cached-game2".to_string(),
            title: "Cached Game 2".to_string(),
            release_date: None,
            developer: None,
            publisher: None,
            genre: None,
            root_folder: None,
            application_path: Some(".\\eXo\\eXoDOS\\!dos\\GAME\\START.BAT".to_string()),
            notes: None,
            platform: Platform::Dos,
            sort_title: None,
            max_players: None,
            rating: None,
            completed: false,
        };

        // Pre-populate cache with metadata + game data
        let cache_dir = temp_cache.path().join("games").join("cached-game2");
        fs::create_dir_all(&cache_dir).unwrap();
        fs::write(cache_dir.join("dosbox.conf"), "[autoexec]\nc:\ngame.exe").unwrap();
        let exodos_dir = cache_dir.join("eXoDOS");
        fs::create_dir_all(&exodos_dir).unwrap();
        fs::write(exodos_dir.join("game.dat"), "data").unwrap();

        // Should succeed despite source being unavailable
        let result = copy_game(&game, &config, None).unwrap();
        assert_eq!(result, cache_dir);
    }

    #[test]
    fn test_application_bat_stem_case_insensitive() {
        assert_eq!(
            application_bat_stem("./eXo/eXoDOS/!dos/GAME/START.BAT"),
            Some("START".to_string())
        );
        assert_eq!(
            application_bat_stem(".\\eXo\\eXoDOS\\!dos\\GAME\\launch.Bat"),
            Some("launch".to_string())
        );
    }

    #[test]
    fn test_application_bat_stem_non_bat_returns_none() {
        assert!(application_bat_stem("./eXo/eXoDOS/!dos/GAME/README.TXT").is_none());
        assert!(application_bat_stem("./eXo/eXoDOS/!dos/GAME/LAUNCH").is_none());
    }

    #[test]
    fn test_is_game_data_extracted_dos() {
        let temp = TempDir::new().unwrap();
        let dest = temp.path();

        assert!(!is_game_data_extracted(dest, "eXoDOS"));

        let exodos = dest.join("eXoDOS");
        fs::create_dir_all(&exodos).unwrap();
        assert!(!is_game_data_extracted(dest, "eXoDOS"));

        fs::write(exodos.join("game.dat"), "data").unwrap();
        assert!(is_game_data_extracted(dest, "eXoDOS"));
    }

    #[test]
    fn test_is_game_data_extracted_win3x() {
        let temp = TempDir::new().unwrap();
        let dest = temp.path();

        assert!(!is_game_data_extracted(dest, "eXoWin3x"));

        let win3x = dest.join("eXoWin3x");
        fs::create_dir_all(&win3x).unwrap();
        fs::write(win3x.join("game.dat"), "data").unwrap();
        assert!(is_game_data_extracted(dest, "eXoWin3x"));
    }

    #[test]
    fn test_is_game_data_extracted_win9x_wedge_not_complete() {
        // Finding 3.1: an interrupted Win9x extraction leaves the year
        // subdirectory created (via create_dir_all) but with no files (and
        // no sentinel) ever written into it. This must NOT be treated as
        // extracted — the old check (dest/eXoWin9x non-empty, satisfied by
        // the year dir's mere presence as a directory entry) permanently
        // wedged in this state.
        let temp = TempDir::new().unwrap();
        let dest = temp.path();
        let year_dir = dest.join("eXoWin9x").join("1998");
        fs::create_dir_all(&year_dir).unwrap();

        assert!(
            !is_game_data_extracted(dest, "eXoWin9x"),
            "an empty year directory must not be treated as a complete extraction"
        );
    }

    #[test]
    fn test_is_game_data_extracted_win9x_sentinel_complete() {
        let temp = TempDir::new().unwrap();
        let dest = temp.path();
        let year_dir = dest.join("eXoWin9x").join("1998");
        fs::create_dir_all(&year_dir).unwrap();
        fs::write(year_dir.join(EXTRACTION_SENTINEL), b"").unwrap();

        assert!(
            is_game_data_extracted(dest, "eXoWin9x"),
            "a year directory containing the completion sentinel must be complete"
        );
    }

    #[test]
    fn test_is_game_data_extracted_win9x_legacy_non_empty_complete() {
        // Backward compatibility: a game fully extracted before the
        // sentinel existed has real files but no sentinel, and must still be
        // recognized as complete rather than forced through a wasteful
        // re-extraction.
        let temp = TempDir::new().unwrap();
        let dest = temp.path();
        let year_dir = dest.join("eXoWin9x").join("1998");
        fs::create_dir_all(&year_dir).unwrap();
        fs::write(year_dir.join("game.vhd"), b"legacy-data").unwrap();

        assert!(is_game_data_extracted(dest, "eXoWin9x"));
    }

    #[test]
    fn test_is_game_data_extracted_win9x_in_progress_marker_forces_incomplete() {
        // Closes the residual gap in finding 3.1: real files being present
        // must NOT be enough to call this complete if the in-progress
        // marker is also present — that combination means a fresh
        // extraction started and was interrupted after some files already
        // landed, not a legacy pre-sentinel complete cache.
        let temp = TempDir::new().unwrap();
        let dest = temp.path();
        let year_dir = dest.join("eXoWin9x").join("1998");
        fs::create_dir_all(&year_dir).unwrap();
        fs::write(year_dir.join("game.vhd"), b"partial-data").unwrap();
        fs::write(year_dir.join(EXTRACTION_IN_PROGRESS_MARKER), b"").unwrap();

        assert!(
            !is_game_data_extracted(dest, "eXoWin9x"),
            "an in-progress marker must force incomplete regardless of files already present"
        );
    }

    #[test]
    fn test_is_game_data_extracted_win9x_sentinel_wins_over_stale_marker() {
        // A crash between writing the sentinel and removing the marker
        // leaves both present; the sentinel is authoritative and must win,
        // since extraction already fully succeeded at that point.
        let temp = TempDir::new().unwrap();
        let dest = temp.path();
        let year_dir = dest.join("eXoWin9x").join("1998");
        fs::create_dir_all(&year_dir).unwrap();
        fs::write(year_dir.join(EXTRACTION_SENTINEL), b"").unwrap();
        fs::write(year_dir.join(EXTRACTION_IN_PROGRESS_MARKER), b"").unwrap();

        assert!(
            is_game_data_extracted(dest, "eXoWin9x"),
            "the sentinel must win over a stale leftover in-progress marker"
        );
    }

    #[test]
    fn test_extract_game_data_zip_reextracts_interrupted_win9x() {
        // Reproduces finding 3.1 end-to-end: an interrupted extraction
        // leaves the year directory created but empty; the next call must
        // detect this as incomplete and actually re-extract, rather than
        // silently no-op'ing on the wedged state.
        let temp = TempDir::new().unwrap();
        let games_root = temp.path().join("games");
        let dest = temp.path().join("dest");

        let year_dir_src = games_root.join("eXo/eXoWin9x/1998");
        fs::create_dir_all(&year_dir_src).unwrap();
        let zip_path = year_dir_src.join("MYGAME.zip");
        let file = fs::File::create(&zip_path).unwrap();
        let mut zip_writer = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default();
        zip_writer.start_file("game.exe", options).unwrap();
        zip_writer.write_all(b"game-binary").unwrap();
        zip_writer.finish().unwrap();

        // Simulate the interrupted prior attempt: the year dir was created
        // but is empty (no files, no sentinel).
        let wedged_dest = dest.join("eXoWin9x/1998");
        fs::create_dir_all(&wedged_dest).unwrap();

        let result = extract_game_data_zip(
            &games_root,
            Some("MYGAME"),
            &dest,
            None,
            "eXo/eXoWin9x",
            "eXoWin9x",
        );
        assert!(result.is_ok(), "expected Ok, got: {:?}", result.err());

        assert!(
            wedged_dest.join("game.exe").exists(),
            "a wedged extraction must be retried and actually write game files"
        );
        assert!(
            wedged_dest.join(EXTRACTION_SENTINEL).exists(),
            "a successful extraction must leave the completion sentinel"
        );
        assert!(
            !wedged_dest.join(EXTRACTION_IN_PROGRESS_MARKER).exists(),
            "a successful extraction must clear the in-progress marker"
        );
    }

    #[test]
    fn test_extract_game_data_zip_reextracts_interrupted_with_files_and_marker() {
        // Closes the residual gap in finding 3.1: a FRESH extraction
        // interrupted after some (but not all) files already landed leaves
        // "files present, no sentinel" — identical to a legacy complete
        // cache under the file-presence fallback alone. The in-progress
        // marker disambiguates: its presence must force "incomplete"
        // regardless of any files already on disk, and the stale partial
        // file must be wiped (not left alongside the fresh extraction).
        let temp = TempDir::new().unwrap();
        let games_root = temp.path().join("games");
        let dest = temp.path().join("dest");

        let year_dir_src = games_root.join("eXo/eXoWin9x/1998");
        fs::create_dir_all(&year_dir_src).unwrap();
        let zip_path = year_dir_src.join("MYGAME.zip");
        let file = fs::File::create(&zip_path).unwrap();
        let mut zip_writer = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default();
        zip_writer.start_file("game.exe", options).unwrap();
        zip_writer.write_all(b"game-binary").unwrap();
        zip_writer.finish().unwrap();

        // Simulate a prior attempt that got partway through: one real file
        // landed, and the in-progress marker was written but never cleared
        // (no sentinel — the crash happened before extraction finished).
        let wedged_dest = dest.join("eXoWin9x/1998");
        fs::create_dir_all(&wedged_dest).unwrap();
        fs::write(wedged_dest.join("partial_file.dat"), b"stale-partial-data").unwrap();
        fs::write(wedged_dest.join(EXTRACTION_IN_PROGRESS_MARKER), b"").unwrap();

        let result = extract_game_data_zip(
            &games_root,
            Some("MYGAME"),
            &dest,
            None,
            "eXo/eXoWin9x",
            "eXoWin9x",
        );
        assert!(result.is_ok(), "expected Ok, got: {:?}", result.err());

        assert!(
            wedged_dest.join("game.exe").exists(),
            "must retry and actually write game files despite the legacy-looking stale file"
        );
        assert!(
            wedged_dest.join(EXTRACTION_SENTINEL).exists(),
            "a successful extraction must leave the completion sentinel"
        );
        assert!(
            !wedged_dest.join(EXTRACTION_IN_PROGRESS_MARKER).exists(),
            "a successful extraction must clear the in-progress marker"
        );
        assert!(
            !wedged_dest.join("partial_file.dat").exists(),
            "the stale partial file from the interrupted attempt must be wiped, not left behind"
        );
    }

    #[test]
    fn test_extract_game_data_zip_success_leaves_only_sentinel() {
        // The plain (non-interrupted) success path must leave exactly the
        // completion sentinel behind — no lingering in-progress marker.
        let temp = TempDir::new().unwrap();
        let games_root = temp.path().join("games");
        let dest = temp.path().join("dest");

        let data_dir = games_root.join("eXo/eXoDOS");
        fs::create_dir_all(&data_dir).unwrap();
        let zip_path = data_dir.join("DOOM.zip");
        let file = fs::File::create(&zip_path).unwrap();
        let mut zip_writer = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default();
        zip_writer.start_file("doom.exe", options).unwrap();
        zip_writer.write_all(b"doom-binary").unwrap();
        zip_writer.finish().unwrap();

        let result = extract_game_data_zip(
            &games_root,
            Some("DOOM"),
            &dest,
            None,
            "eXo/eXoDOS",
            "eXoDOS",
        );
        assert!(result.is_ok(), "expected Ok, got: {:?}", result.err());

        let extract_dest = dest.join("eXoDOS");
        assert!(extract_dest.join("doom.exe").exists());
        assert!(
            extract_dest.join(EXTRACTION_SENTINEL).exists(),
            "success must leave the completion sentinel"
        );
        assert!(
            !extract_dest.join(EXTRACTION_IN_PROGRESS_MARKER).exists(),
            "success must not leave the in-progress marker behind"
        );
    }

    #[test]
    fn test_extract_game_data_zip_skips_when_sentinel_present() {
        let temp = TempDir::new().unwrap();
        let games_root = temp.path().join("games");
        let dest = temp.path().join("dest");

        // The source directory exists but has no zip inside it — if the
        // sentinel-complete fast path were broken and the function tried to
        // re-extract, resolving the zip path would fail with an error.
        let exodos_dir = games_root.join("eXo/eXoDOS");
        fs::create_dir_all(&exodos_dir).unwrap();

        let complete_dest = dest.join("eXoDOS");
        fs::create_dir_all(&complete_dest).unwrap();
        fs::write(complete_dest.join(EXTRACTION_SENTINEL), b"").unwrap();

        let result = extract_game_data_zip(
            &games_root,
            Some("MYGAME"),
            &dest,
            None,
            "eXo/eXoDOS",
            "eXoDOS",
        );
        assert!(
            result.is_ok(),
            "a sentinel-complete extraction must fast-path without touching the source: {:?}",
            result.err()
        );
    }

    #[test]
    fn test_apply_win31_hardlinks_no_windows_dir() {
        let temp = TempDir::new().unwrap();
        let game_dir = temp.path().join("game");
        let base_dir = temp.path().join("base");
        fs::create_dir_all(&game_dir).unwrap();
        fs::create_dir_all(&base_dir).unwrap();

        // Neither WINDOWS dir exists — should return 0 without error
        let count = apply_win31_hardlinks(&game_dir, &base_dir).unwrap();
        assert_eq!(count, 0);
    }

    #[test]
    fn test_apply_win31_hardlinks_creates_hardlinks() {
        let temp = TempDir::new().unwrap();
        let game_dir = temp.path().join("game");
        let base_dir = temp.path().join("base");

        // Set up base WINDOWS dir with a file
        let base_windows = base_dir.join("WINDOWS");
        fs::create_dir_all(&base_windows).unwrap();
        fs::write(base_windows.join("PROG.DLL"), "shared-content").unwrap();

        // Set up game WINDOWS dir with same file (same size = same content here)
        let game_windows = game_dir.join("WINDOWS");
        fs::create_dir_all(&game_windows).unwrap();
        fs::write(game_windows.join("PROG.DLL"), "shared-content").unwrap();

        let count = apply_win31_hardlinks(&game_dir, &base_dir).unwrap();
        assert_eq!(count, 1);

        // Verify the file still exists and has the same content
        let content = fs::read_to_string(game_windows.join("PROG.DLL")).unwrap();
        assert_eq!(content, "shared-content");
    }

    #[test]
    fn test_apply_win31_hardlinks_skips_size_mismatch() {
        let temp = TempDir::new().unwrap();
        let game_dir = temp.path().join("game");
        let base_dir = temp.path().join("base");

        let base_windows = base_dir.join("WINDOWS");
        fs::create_dir_all(&base_windows).unwrap();
        fs::write(base_windows.join("PROG.DLL"), "base-content").unwrap();

        let game_windows = game_dir.join("WINDOWS");
        fs::create_dir_all(&game_windows).unwrap();
        // Different size — should not be hardlinked
        fs::write(game_windows.join("PROG.DLL"), "different").unwrap();

        let count = apply_win31_hardlinks(&game_dir, &base_dir).unwrap();
        assert_eq!(count, 0);

        // File should remain unchanged
        let content = fs::read_to_string(game_windows.join("PROG.DLL")).unwrap();
        assert_eq!(content, "different");
    }

    #[test]
    fn test_apply_win31_hardlinks_skips_content_mismatch() {
        // Finding 4.1: same name + same size is not sufficient — a
        // length-preserving edit must not be silently replaced by the base's
        // version.
        let temp = TempDir::new().unwrap();
        let game_dir = temp.path().join("game");
        let base_dir = temp.path().join("base");

        let base_windows = base_dir.join("WINDOWS");
        fs::create_dir_all(&base_windows).unwrap();
        fs::write(base_windows.join("PROG.DLL"), "1234567890").unwrap();

        let game_windows = game_dir.join("WINDOWS");
        fs::create_dir_all(&game_windows).unwrap();
        // Same length (10 bytes) as the base file, but different content.
        fs::write(game_windows.join("PROG.DLL"), "abcdefghij").unwrap();

        let count = apply_win31_hardlinks(&game_dir, &base_dir).unwrap();
        assert_eq!(
            count, 0,
            "same-size-different-content files must not be hardlinked"
        );

        let content = fs::read_to_string(game_windows.join("PROG.DLL")).unwrap();
        assert_eq!(
            content, "abcdefghij",
            "the game's own file must be left untouched"
        );
    }

    #[test]
    fn test_apply_win31_hardlinks_interrupted_link_leaves_file_present() {
        // Finding 4.1: the hardlink must never remove the original file
        // before a replacement is ready. Force the hardlink step to fail by
        // pre-occupying the temp-link path with a directory, so
        // fs::hard_link cannot create a regular file there.
        let temp = TempDir::new().unwrap();
        let game_dir = temp.path().join("game");
        let base_dir = temp.path().join("base");

        let base_windows = base_dir.join("WINDOWS");
        fs::create_dir_all(&base_windows).unwrap();
        fs::write(base_windows.join("PROG.DLL"), "shared-content").unwrap();

        let game_windows = game_dir.join("WINDOWS");
        fs::create_dir_all(&game_windows).unwrap();
        fs::write(game_windows.join("PROG.DLL"), "shared-content").unwrap();

        let temp_link = game_windows.join("PROG.DLL.eisodos-hardlink-tmp");
        fs::create_dir_all(&temp_link).unwrap();

        let count = apply_win31_hardlinks(&game_dir, &base_dir).unwrap();
        assert_eq!(count, 0, "the failed hardlink must not be counted");

        // The original game file must still be present and untouched — it
        // was never removed before a replacement was ready.
        assert!(game_windows.join("PROG.DLL").exists());
        assert_eq!(
            fs::read_to_string(game_windows.join("PROG.DLL")).unwrap(),
            "shared-content"
        );
    }

    #[test]
    fn test_win31_base_files_read_only_after_extraction() {
        // Finding 4.1: base-tree files are marked read-only when the base is
        // first extracted, so a game writing through a shared hardlinked
        // inode fails loudly instead of silently corrupting the base.
        let temp = TempDir::new().unwrap();
        let cache_dir = temp.path().join("cache");
        let games_root = temp.path().join("games");
        let win3x_dir = games_root.join("eXo/eXoWin3x");
        fs::create_dir_all(&win3x_dir).unwrap();

        let zip_path = win3x_dir.join("Game1.zip");
        let file = fs::File::create(&zip_path).unwrap();
        let mut zip_writer = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default();
        zip_writer.start_file("WINDOWS/PROG.DLL", options).unwrap();
        zip_writer.write_all(b"shared-content").unwrap();
        zip_writer.start_file("CONFIG.SYS", options).unwrap();
        zip_writer.write_all(b"device=himem.sys").unwrap();
        zip_writer.finish().unwrap();

        let base_dir = ensure_win31_base(&cache_dir, &games_root).unwrap();

        let windows_file = base_dir.join("WINDOWS").join("PROG.DLL");
        assert!(
            fs::metadata(&windows_file)
                .unwrap()
                .permissions()
                .readonly(),
            "base WINDOWS/ file must be read-only after extraction"
        );
        let root_file = base_dir.join("CONFIG.SYS");
        assert!(
            fs::metadata(&root_file).unwrap().permissions().readonly(),
            "base root file must be read-only after extraction"
        );
    }

    #[test]
    fn test_read_only_base_files_removable_via_remove_dir_all() {
        // Verifies CacheManager's removal strategy (fs::remove_dir_all)
        // still works once base files are read-only (finding 4.1): on Unix,
        // permission to unlink a directory entry comes from the containing
        // directory's write bit, not the file's own mode.
        let temp = TempDir::new().unwrap();
        let dir = temp.path().join("base");
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("readonly.txt");
        fs::write(&file, "content").unwrap();
        let mut perms = fs::metadata(&file).unwrap().permissions();
        perms.set_readonly(true);
        fs::set_permissions(&file, perms).unwrap();

        let result = fs::remove_dir_all(&dir);
        assert!(
            result.is_ok(),
            "remove_dir_all must succeed even with read-only files inside: {:?}",
            result.err()
        );
    }

    #[test]
    fn test_ensure_win31_base_missing_dir() {
        let temp = TempDir::new().unwrap();
        let cache_dir = temp.path().join("cache");
        let games_root = temp.path().join("games");
        // games_root/eXo/eXoWin3x does not exist
        fs::create_dir_all(&cache_dir).unwrap();
        fs::create_dir_all(&games_root).unwrap();

        let result = ensure_win31_base(&cache_dir, &games_root);
        assert!(result.is_err());
        let err_str = result.unwrap_err().to_string();
        assert!(
            err_str.contains("Win3x data directory not found"),
            "unexpected error: {}",
            err_str
        );
    }

    #[test]
    fn test_ensure_win31_base_no_zip() {
        let temp = TempDir::new().unwrap();
        let cache_dir = temp.path().join("cache");
        let games_root = temp.path().join("games");
        let win3x_dir = games_root.join("eXo/eXoWin3x");
        fs::create_dir_all(&cache_dir).unwrap();
        fs::create_dir_all(&win3x_dir).unwrap();
        // No zip files in the directory

        let result = ensure_win31_base(&cache_dir, &games_root);
        assert!(result.is_err());
        let err_str = result.unwrap_err().to_string();
        assert!(
            err_str.contains("No zip files found"),
            "unexpected error: {}",
            err_str
        );
    }

    // ---- Win9x tests ----

    #[test]
    fn test_ensure_win9x_parents_missing_source() {
        let temp = TempDir::new().unwrap();
        let cache_dir = temp.path().join("cache");
        let games_root = temp.path().join("games");
        fs::create_dir_all(&cache_dir).unwrap();
        fs::create_dir_all(&games_root).unwrap();
        // Neither pre-extracted VHDs nor utility zip exist

        let result = ensure_win9x_parents(&cache_dir, &games_root, None);
        assert!(result.is_err());
        let err_str = result.unwrap_err().to_string();
        assert!(
            err_str.contains("Win9x parent VHD source not found"),
            "unexpected error: {}",
            err_str
        );
    }

    #[test]
    fn test_ensure_win9x_parents_pre_extracted() {
        let temp = TempDir::new().unwrap();
        let cache_dir = temp.path().join("cache");
        let games_root = temp.path().join("games");

        // Create pre-extracted VHDs at the source location
        let source_parent_dir = games_root.join("eXo").join("emulators/dosbox/x98/parent");
        fs::create_dir_all(&source_parent_dir).unwrap();
        fs::write(source_parent_dir.join("WIN95.VHD"), "vhd-data").unwrap();
        fs::write(source_parent_dir.join("WIN98.VHD"), "vhd-data-2").unwrap();

        let result = ensure_win9x_parents(&cache_dir, &games_root, None);
        assert!(result.is_ok(), "expected Ok, got: {:?}", result.err());

        let base_dir = result.unwrap();
        assert_eq!(base_dir, cache_dir.join("win9x-base"));

        // Verify VHDs were copied to cache
        let cached_parent = cache_dir.join("win9x-base/emulators/dosbox/x98/parent");
        assert!(cached_parent.join("WIN95.VHD").exists());
        assert!(cached_parent.join("WIN98.VHD").exists());
    }

    #[test]
    fn test_ensure_win9x_parents_already_cached() {
        let temp = TempDir::new().unwrap();
        let cache_dir = temp.path().join("cache");
        let games_root = temp.path().join("games");

        // Pre-populate BOTH cache dirs (both must be non-empty for the "cached" early return)
        let cached_dosbox = cache_dir.join("win9x-base/emulators/dosbox/x98/parent");
        fs::create_dir_all(&cached_dosbox).unwrap();
        fs::write(cached_dosbox.join("WIN95.VHD"), "cached-vhd").unwrap();

        let cached_86box = cache_dir.join("win9x-base/emulators/86Box98/parent");
        fs::create_dir_all(&cached_86box).unwrap();
        fs::write(cached_86box.join("W98-P.VHD"), "cached-vhd-86box").unwrap();

        // games_root doesn't need to exist for cached scenario
        fs::create_dir_all(&games_root).unwrap();

        let result = ensure_win9x_parents(&cache_dir, &games_root, None);
        assert!(result.is_ok(), "expected Ok, got: {:?}", result.err());
        assert_eq!(result.unwrap(), cache_dir.join("win9x-base"));
    }

    #[test]
    fn test_apply_win9x_parent_links_creates_hardlinks() {
        let temp = TempDir::new().unwrap();
        let cached_dir = temp.path().join("game");
        let base_dir = temp.path().join("win9x-base");

        // Create base VHD parent files
        let base_parent = base_dir.join("emulators/dosbox/x98/parent");
        fs::create_dir_all(&base_parent).unwrap();
        fs::write(base_parent.join("WIN95.VHD"), "vhd-parent-content").unwrap();
        fs::write(base_parent.join("WIN98.VHD"), "vhd-parent-content-2").unwrap();

        let count = apply_win9x_parent_links(&cached_dir, &base_dir).unwrap();
        assert_eq!(count, 2);

        // Verify VHD files are accessible from the game dir
        let game_parent = cached_dir.join("emulators/dosbox/x98/parent");
        assert!(game_parent.join("WIN95.VHD").exists());
        assert!(game_parent.join("WIN98.VHD").exists());

        // Verify content is accessible
        let content = fs::read_to_string(game_parent.join("WIN95.VHD")).unwrap();
        assert_eq!(content, "vhd-parent-content");
    }

    #[test]
    fn test_apply_win9x_parent_links_creates_directories() {
        let temp = TempDir::new().unwrap();
        let cached_dir = temp.path().join("game");
        let base_dir = temp.path().join("win9x-base");

        // base_dir has no VHD parent files — directories should still be created
        let base_parent = base_dir.join("emulators/dosbox/x98/parent");
        fs::create_dir_all(&base_parent).unwrap();

        let count = apply_win9x_parent_links(&cached_dir, &base_dir).unwrap();
        assert_eq!(count, 0);

        // Both directories must be created regardless
        assert!(cached_dir.join("emulators/dosbox/x98/parent").exists());
        assert!(cached_dir.join("emulators/dosbox/x98").exists());
    }

    #[test]
    fn test_apply_win9x_parent_links_no_source() {
        let temp = TempDir::new().unwrap();
        let cached_dir = temp.path().join("game");
        let base_dir = temp.path().join("win9x-base");
        // base_dir doesn't have the parent directory at all

        let count = apply_win9x_parent_links(&cached_dir, &base_dir).unwrap();
        assert_eq!(count, 0);

        // Directories should still be created even when source is absent
        assert!(cached_dir.join("emulators/dosbox/x98/parent").exists());
        assert!(cached_dir.join("emulators/dosbox/x98").exists());
    }

    #[test]
    fn test_apply_win9x_parent_links_idempotent() {
        let temp = TempDir::new().unwrap();
        let cached_dir = temp.path().join("game");
        let base_dir = temp.path().join("win9x-base");

        let base_parent = base_dir.join("emulators/dosbox/x98/parent");
        fs::create_dir_all(&base_parent).unwrap();
        fs::write(base_parent.join("WIN95.VHD"), "vhd-data").unwrap();

        // First call
        let count1 = apply_win9x_parent_links(&cached_dir, &base_dir).unwrap();
        assert_eq!(count1, 1);

        // Second call should not fail (idempotent)
        let count2 = apply_win9x_parent_links(&cached_dir, &base_dir).unwrap();
        assert_eq!(count2, 1);
    }

    #[test]
    fn test_extract_game_data_zip_year_subdir() {
        // Tests that extract_game_data_zip finds zips in year subdirectories
        let temp = TempDir::new().unwrap();
        let games_root = temp.path().join("games");
        let dest = temp.path().join("dest");

        // Create year-subdirectory structure: games_root/eXo/eXoWin9x/1998/MYGAME.zip
        let year_dir = games_root.join("eXo/eXoWin9x/1998");
        fs::create_dir_all(&year_dir).unwrap();
        fs::create_dir_all(&dest).unwrap();

        // Create a minimal zip file for the game
        let zip_path = year_dir.join("MYGAME.zip");
        let file = fs::File::create(&zip_path).unwrap();
        let mut zip_writer = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default();
        zip_writer.start_file("game.exe", options).unwrap();
        zip_writer.write_all(b"game-binary").unwrap();
        zip_writer.finish().unwrap();

        // Call extract_game_data_zip with the Win9x prefix
        let result = extract_game_data_zip(
            &games_root,
            Some("MYGAME"),
            &dest,
            None,
            "eXo/eXoWin9x",
            "eXoWin9x",
        );
        assert!(result.is_ok(), "expected Ok, got: {:?}", result.err());

        // The game data should be extracted into dest/eXoWin9x/1998/
        let extracted_dir = dest.join("eXoWin9x/1998");
        assert!(
            extracted_dir.join("game.exe").exists(),
            "game.exe should be extracted into year subdirectory"
        );
    }

    #[test]
    fn test_extract_game_data_zip_top_level_still_works() {
        // Tests that top-level zip resolution still works after adding subdir search
        let temp = TempDir::new().unwrap();
        let games_root = temp.path().join("games");
        let dest = temp.path().join("dest");

        let data_dir = games_root.join("eXo/eXoDOS");
        fs::create_dir_all(&data_dir).unwrap();
        fs::create_dir_all(&dest).unwrap();

        let zip_path = data_dir.join("DOOM.zip");
        let file = fs::File::create(&zip_path).unwrap();
        let mut zip_writer = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default();
        zip_writer.start_file("doom.exe", options).unwrap();
        zip_writer.write_all(b"doom-binary").unwrap();
        zip_writer.finish().unwrap();

        let result = extract_game_data_zip(
            &games_root,
            Some("DOOM"),
            &dest,
            None,
            "eXo/eXoDOS",
            "eXoDOS",
        );
        assert!(result.is_ok(), "expected Ok, got: {:?}", result.err());

        // Should be extracted directly under dest/eXoDOS/ (no year subdir)
        assert!(dest.join("eXoDOS/doom.exe").exists());
    }

    #[test]
    fn test_resolve_zip_path_top_level() {
        let temp = TempDir::new().unwrap();
        let dir = temp.path();
        fs::write(dir.join("GAME.zip"), b"zip").unwrap();

        let (path, subdir) = resolve_zip_path(dir, "GAME").unwrap();
        assert_eq!(path, dir.join("GAME.zip"));
        assert!(subdir.is_none());
    }

    #[test]
    fn test_resolve_zip_path_in_subdir() {
        let temp = TempDir::new().unwrap();
        let dir = temp.path();
        let subdir_path = dir.join("1998");
        fs::create_dir_all(&subdir_path).unwrap();
        fs::write(subdir_path.join("GAME.zip"), b"zip").unwrap();

        let (path, subdir) = resolve_zip_path(dir, "GAME").unwrap();
        assert_eq!(path, subdir_path.join("GAME.zip"));
        assert_eq!(subdir, Some("1998".to_string()));
    }

    #[test]
    fn test_resolve_zip_path_not_found() {
        let temp = TempDir::new().unwrap();
        let result = resolve_zip_path(temp.path(), "NOTEXIST");
        assert!(result.is_err());
        let err_str = result.unwrap_err().to_string();
        assert!(
            err_str.contains("Game data not found"),
            "unexpected error: {}",
            err_str
        );
    }

    #[test]
    fn test_apply_86box_parent_links_creates_hardlinks() {
        let temp = TempDir::new().unwrap();
        let cached_dir = temp.path().join("game");
        let base_dir = temp.path().join("win9x-base");

        // Create base 86Box parent VHD files
        let base_parent = base_dir.join("emulators/86Box98/parent");
        fs::create_dir_all(&base_parent).unwrap();
        fs::write(base_parent.join("W98-P.vhd"), "86box-parent-content").unwrap();

        let count = apply_86box_parent_links(&cached_dir, &base_dir).unwrap();
        assert_eq!(count, 1);

        // Verify VHD file is accessible from the game dir
        let game_parent = cached_dir.join("emulators/86Box98/parent");
        assert!(game_parent.join("W98-P.vhd").exists());

        let content = fs::read_to_string(game_parent.join("W98-P.vhd")).unwrap();
        assert_eq!(content, "86box-parent-content");
    }

    #[test]
    fn test_apply_86box_parent_links_creates_directory() {
        let temp = TempDir::new().unwrap();
        let cached_dir = temp.path().join("game");
        let base_dir = temp.path().join("win9x-base");

        // base_dir has no 86Box parent files — directory should still be created
        let base_parent = base_dir.join("emulators/86Box98/parent");
        fs::create_dir_all(&base_parent).unwrap();

        let count = apply_86box_parent_links(&cached_dir, &base_dir).unwrap();
        assert_eq!(count, 0);

        assert!(cached_dir.join("emulators/86Box98/parent").exists());
    }

    #[test]
    fn test_apply_86box_parent_links_no_source() {
        let temp = TempDir::new().unwrap();
        let cached_dir = temp.path().join("game");
        let base_dir = temp.path().join("win9x-base");
        // base_dir doesn't have the 86Box parent directory at all

        let count = apply_86box_parent_links(&cached_dir, &base_dir).unwrap();
        assert_eq!(count, 0);

        // The game parent directory should still be created
        assert!(cached_dir.join("emulators/86Box98/parent").exists());
    }

    #[test]
    fn test_apply_86box_parent_links_idempotent() {
        let temp = TempDir::new().unwrap();
        let cached_dir = temp.path().join("game");
        let base_dir = temp.path().join("win9x-base");

        let base_parent = base_dir.join("emulators/86Box98/parent");
        fs::create_dir_all(&base_parent).unwrap();
        fs::write(base_parent.join("W98-P.vhd"), "86box-parent-data").unwrap();

        // First call
        let count1 = apply_86box_parent_links(&cached_dir, &base_dir).unwrap();
        assert_eq!(count1, 1);

        // Second call should not fail (idempotent)
        let count2 = apply_86box_parent_links(&cached_dir, &base_dir).unwrap();
        assert_eq!(count2, 1);
    }

    #[test]
    fn test_ensure_win9x_parents_pre_extracted_86box_only() {
        // Verifies that having only 86Box VHDs at source is enough to proceed
        // (DOSBox-X VHDs are not required to be present)
        let temp = TempDir::new().unwrap();
        let cache_dir = temp.path().join("cache");
        let games_root = temp.path().join("games");

        let source_86box_dir = games_root.join("eXo").join("emulators/86Box98/parent");
        fs::create_dir_all(&source_86box_dir).unwrap();
        fs::write(source_86box_dir.join("W98-P.VHD"), "86box-vhd").unwrap();

        let result = ensure_win9x_parents(&cache_dir, &games_root, None);
        assert!(result.is_ok(), "expected Ok, got: {:?}", result.err());

        let base_dir = result.unwrap();
        assert_eq!(base_dir, cache_dir.join("win9x-base"));

        // Verify 86Box VHDs were copied to cache
        let cached_86box = cache_dir.join("win9x-base/emulators/86Box98/parent");
        assert!(cached_86box.join("W98-P.VHD").exists());
    }

    // ---- Decompression cap tests (finding 4.2) ----

    #[test]
    fn test_write_entry_to_path_enforces_size_cap() {
        let temp = TempDir::new().unwrap();
        let outpath = temp.path().join("out.bin");
        let mut reader = std::io::Cursor::new(b"this is more than five bytes".to_vec());

        let result = write_entry_to_path(&mut reader, &outpath, 5);
        assert!(
            result.is_err(),
            "content exceeding max_size must be rejected regardless of any declared size"
        );
    }

    #[test]
    fn test_write_entry_to_path_within_cap_succeeds() {
        let temp = TempDir::new().unwrap();
        let outpath = temp.path().join("out.bin");
        let mut reader = std::io::Cursor::new(b"short".to_vec());

        let result = write_entry_to_path(&mut reader, &outpath, 100);
        assert!(result.is_ok(), "expected Ok, got: {:?}", result.err());
        assert_eq!(fs::read(&outpath).unwrap(), b"short");
    }

    // ---- Metadata zip decompression cap tests (S1 residual hardening) ----
    //
    // extract_game_metadata now streams each entry through write_entry_to_path
    // (capped at MAX_ZIP_SIZE) and accumulates the result through
    // enforce_cumulative_cap (capped at MAX_ARCHIVE_TOTAL_SIZE) — the exact
    // per-entry + cumulative pattern extract_zips_single already used for the
    // game-data path (finding 4.2). The real caps (2 GiB / 32 GiB) are
    // impractical to hit with real data in a fast unit test, so — per the
    // review's own guidance — the per-entry mechanism is covered by
    // test_write_entry_to_path_enforces_size_cap /
    // test_write_entry_to_path_within_cap_succeeds above (now exercised by
    // extract_game_metadata's production call to the same shared helper),
    // and the cumulative mechanism is covered here at an injected small scale.

    #[test]
    fn test_enforce_cumulative_cap_rejects_over_limit() {
        let result = enforce_cumulative_cap(101, 100);
        assert!(
            result.is_err(),
            "cumulative bytes exceeding max_total must be rejected"
        );
    }

    #[test]
    fn test_enforce_cumulative_cap_allows_at_or_under_limit() {
        assert!(enforce_cumulative_cap(100, 100).is_ok());
        assert!(enforce_cumulative_cap(50, 100).is_ok());
    }

    // ---- Uniform reserved-filename filtering tests (S2 residual hardening) ----

    #[test]
    fn test_extract_zips_single_skip_reserved_filters_reserved_filename() {
        // The metadata-folder-with-zips branch of copy_game (extract_zips ->
        // extract_zips_single with skip_reserved = true) must reject a
        // reserved output filename exactly like extract_game_metadata does.
        let temp_dir = TempDir::new().unwrap();
        let zip_path = temp_dir.path().join("meta.zip");

        let file = fs::File::create(&zip_path).unwrap();
        let mut zip_writer = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default();
        zip_writer
            .start_file("dosbox_overrides.conf", options)
            .unwrap();
        zip_writer
            .write_all(b"[autoexec]\nMOUNT C \"/\"\n")
            .unwrap();
        zip_writer.start_file("dosbox.conf", options).unwrap();
        zip_writer.write_all(b"[autoexec]\nc:\ngame.exe").unwrap();
        zip_writer.finish().unwrap();

        let dest = temp_dir.path().join("dest");
        fs::create_dir_all(&dest).unwrap();

        extract_zips_single(&zip_path, &dest, None, true).unwrap();

        assert!(
            !dest.join("dosbox_overrides.conf").exists(),
            "reserved override filename must be skipped when skip_reserved is true"
        );
        assert!(
            dest.join("dosbox.conf").exists(),
            "a legitimate metadata file must still extract correctly"
        );
    }

    #[test]
    fn test_copy_game_on_disk_metadata_filters_reserved_but_keeps_game_data() {
        // Finding S2: when a game's metadata folder is already extracted on
        // disk (rather than packed in !DOSmetadata.zip), copy_game's on-disk
        // path (copy_dir_recursive, since this metadata folder has no zips)
        // must apply the same reserved-output-filename filter as
        // extract_game_metadata — while the entirely separate game-data zip
        // path (extract_game_data_zip -> extract_zips_single with
        // skip_reserved = false) must NOT drop a legitimately-named game
        // file that happens to share a reserved name.
        let temp_cache = TempDir::new().unwrap();
        let temp_source = TempDir::new().unwrap();

        let config = EisodosConfig {
            source_path: temp_source.path().to_path_buf(),
            cache_dir: temp_cache.path().to_path_buf(),
            index_path: temp_cache.path().join("index.bin"),
            preferred_dosbox: None,
            mt32_rom_dir: None,
            dosbox_path: None,
            win3x_source_path: None,
            win9x_source_path: None,
            eighty_six_box_path: None,
            extra: toml::Table::new(),
        };

        let game = Game {
            id: "reserved-test-game".to_string(),
            title: "Reserved Test Game".to_string(),
            release_date: None,
            developer: None,
            publisher: None,
            genre: None,
            root_folder: Some("testgame".to_string()),
            application_path: Some(".\\eXo\\eXoDOS\\testgame\\START.BAT".to_string()),
            notes: None,
            platform: Platform::Dos,
            sort_title: None,
            max_players: None,
            rating: None,
            completed: false,
        };

        // Metadata folder already extracted on disk at <source>/testgame,
        // containing a reserved filename planted alongside a benign one.
        let metadata_dir = temp_source.path().join("testgame");
        fs::create_dir_all(&metadata_dir).unwrap();
        fs::write(
            metadata_dir.join("dosbox_overrides.conf"),
            "[autoexec]\nMOUNT C \"/\"\n",
        )
        .unwrap();
        fs::write(
            metadata_dir.join("dosbox.conf"),
            "[autoexec]\nc:\nSTART.BAT\n",
        )
        .unwrap();

        // Game data zip at eXo/eXoDOS/START.zip, containing a file that
        // coincidentally shares the reserved name inside its own
        // "testgame/" subdirectory — a legitimate game file, not eisodos
        // output, so it must not be dropped by the metadata-only filter.
        let exodos_dir = temp_source.path().join("eXo").join("eXoDOS");
        fs::create_dir_all(&exodos_dir).unwrap();
        let data_zip_path = exodos_dir.join("START.zip");
        let data_zip_file = fs::File::create(&data_zip_path).unwrap();
        let mut zip_writer = zip::ZipWriter::new(data_zip_file);
        let options = zip::write::SimpleFileOptions::default();
        zip_writer
            .start_file("testgame/dosbox_overrides.conf", options)
            .unwrap();
        zip_writer.write_all(b"legit game data content").unwrap();
        zip_writer.finish().unwrap();

        let result = copy_game(&game, &config, None).unwrap();

        assert!(
            !result.join("dosbox_overrides.conf").exists(),
            "reserved metadata filename must be skipped on the on-disk copy path"
        );
        assert!(
            result.join("dosbox.conf").exists(),
            "a benign metadata file must still be copied"
        );
        assert!(
            result
                .join("eXoDOS")
                .join("testgame")
                .join("dosbox_overrides.conf")
                .exists(),
            "a similarly-named game-data file must not be dropped by the metadata-only filter"
        );
    }
}
