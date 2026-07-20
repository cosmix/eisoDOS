use std::fs;
use std::io;
use std::path::{Path, PathBuf};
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

            if has_zip {
                extract_zips(&source, &dest, on_progress)
            } else {
                copy_dir_recursive(&source, &dest, on_progress)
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
    let extract_dest = dest.join(data_extraction_subdir);
    if let Ok(mut entries) = fs::read_dir(&extract_dest) {
        return entries.next().is_some();
    }
    false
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
            if entry.name().to_ascii_lowercase().starts_with(&prefix_lower) {
                total_bytes += entry.size();
            }
        }
    }
    let mut bytes_extracted: u64 = 0;
    let mut extracted_count = 0;

    for i in 0..total_entries {
        if let Some(cb) = on_progress {
            cb(i + 1, total_entries, bytes_extracted, total_bytes);
        }

        let mut entry = archive
            .by_index(i)
            .map_err(|e| EisodosError::Runner(format!("Failed to access zip entry: {}", e)))?;

        let entry_name = entry.name().to_string();
        if !entry_name.to_ascii_lowercase().starts_with(&prefix_lower) {
            continue;
        }

        let entry_size = entry.size();
        let relative = &entry_name[prefix.len()..];
        if relative.is_empty() || entry.is_dir() {
            if !relative.is_empty() {
                let dir_path = dest.join(relative);
                fs::create_dir_all(&dir_path).map_err(EisodosError::Io)?;
            }
            continue;
        }

        // Zip-slip protection: check for .. components
        if relative.contains("..") {
            tracing::warn!("Skipping entry with .. component: {}", relative);
            continue;
        }

        let outpath = dest.join(relative);

        // Validate that the resolved path stays under dest
        let canonical_dest = dest
            .canonicalize()
            .map_err(|e| EisodosError::Runner(format!("Failed to canonicalize dest: {}", e)))?;
        if let Some(parent) = outpath.parent() {
            fs::create_dir_all(parent).map_err(EisodosError::Io)?;
        }
        let canonical_outpath = outpath.canonicalize().or_else(|_| {
            // If file doesn't exist yet, canonicalize parent and join filename
            outpath
                .parent()
                .and_then(|p| p.canonicalize().ok())
                .and_then(|p| outpath.file_name().map(|f| p.join(f)))
                .ok_or_else(|| EisodosError::Runner("Failed to resolve output path".to_string()))
        })?;

        if !canonical_outpath.starts_with(&canonical_dest) {
            tracing::warn!("Skipping entry outside dest: {}", relative);
            continue;
        }

        let mut outfile = fs::File::create(&outpath).map_err(EisodosError::Io)?;
        io::copy(&mut entry, &mut outfile).map_err(EisodosError::Io)?;
        bytes_extracted += entry_size;
        extracted_count += 1;
    }

    tracing::info!("Extracted {} metadata files for game", extracted_count);
    Ok(())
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

    // Check if game data already extracted
    let base_extract_dest = dest.join(data_extraction_subdir);
    if base_extract_dest.exists() {
        if let Ok(mut entries) = fs::read_dir(&base_extract_dest) {
            if entries.next().is_some() {
                tracing::debug!("Game data already extracted at {:?}", base_extract_dest);
                return Ok(());
            }
        }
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

    fs::create_dir_all(&extract_dest).map_err(EisodosError::Io)?;

    extract_zips_single(&zip_path, &extract_dest, on_progress)?;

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

fn extract_zips_single(
    zip_path: &Path,
    dest: &Path,
    on_progress: Option<&dyn Fn(usize, usize, u64, u64)>,
) -> Result<(), EisodosError> {
    let file = fs::File::open(zip_path).map_err(EisodosError::Io)?;
    let mut archive = ZipArchive::new(file)
        .map_err(|e| EisodosError::Runner(format!("Failed to open zip archive: {}", e)))?;

    const MAX_ZIP_SIZE: u64 = 2 * 1024 * 1024 * 1024; // 2GB
    let total = archive.len();

    // Pre-compute total uncompressed bytes for accurate progress/ETA.
    let mut total_bytes: u64 = 0;
    for i in 0..total {
        if let Ok(entry) = archive.by_index(i) {
            total_bytes += entry.size();
        }
    }
    let mut bytes_extracted: u64 = 0;

    for i in 0..total {
        if let Some(cb) = on_progress {
            cb(i + 1, total, bytes_extracted, total_bytes);
        }
        let mut file = archive.by_index(i).map_err(|e| {
            EisodosError::Runner(format!("Failed to access zip entry {}: {}", i, e))
        })?;

        // Check file size limit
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

        if file.is_dir() {
            fs::create_dir_all(&outpath).map_err(EisodosError::Io)?;
        } else {
            if let Some(parent) = outpath.parent() {
                fs::create_dir_all(parent).map_err(EisodosError::Io)?;
            }
            let mut outfile = fs::File::create(&outpath).map_err(EisodosError::Io)?;
            io::copy(&mut file, &mut outfile).map_err(EisodosError::Io)?;
        }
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

fn extract_zips(
    source: &Path,
    dest: &Path,
    on_progress: Option<&dyn Fn(usize, usize, u64, u64)>,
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
            extract_zips_single(path, dest, on_progress)?;
        }
    }
    Ok(())
}

fn copy_dir_recursive(
    src: &Path,
    dst: &Path,
    on_progress: Option<&dyn Fn(usize, usize, u64, u64)>,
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
    extract_zips_single(&zip_path, temp_dir.path(), None)?;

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
    copy_dir_recursive(&extracted_windows, &windows_dir, None)?;

    // Copy CONFIG.SYS and AUTOEXEC.BAT if they exist
    for filename in &["CONFIG.SYS", "AUTOEXEC.BAT"] {
        let src = game_root.join(filename);
        if src.exists() {
            fs::copy(&src, base_dir.join(filename)).map_err(EisodosError::Io)?;
        }
    }

    tracing::info!("Win3.1 base created at: {}", base_dir.display());
    Ok(base_dir)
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
/// Files are only hardlinked when both copies have identical sizes. On
/// cross-device or permission errors, the original copy is silently restored.
/// Returns the number of files successfully hardlinked.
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

        // Remove the game copy and create hardlink from base
        match fs::remove_file(entry.path()) {
            Ok(()) => {}
            Err(e) => {
                tracing::debug!("Could not remove file for hardlink: {}", e);
                continue;
            }
        }

        match fs::hard_link(&base_file, entry.path()) {
            Ok(()) => count += 1,
            Err(e) => {
                // Fall back silently on cross-device or permission errors
                tracing::debug!("Hardlink failed, restoring copy: {}", e);
                // Try to restore by copying from base
                let _ = fs::copy(&base_file, entry.path());
            }
        }
    }

    Ok(count)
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
            copy_dir_recursive(&source_dosbox_dir, &cached_dosbox_dir, on_progress)?;
        }

        if eighty_six_box_source_has_vhd {
            tracing::info!(
                "Copying 86Box parent VHDs from pre-extracted source: {}",
                source_86box_dir.display()
            );
            fs::create_dir_all(&cached_86box_dir).map_err(EisodosError::Io)?;
            copy_dir_recursive(&source_86box_dir, &cached_86box_dir, on_progress)?;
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
        let mut entry = archive.by_index(i).map_err(|e| {
            EisodosError::Runner(format!("Failed to access zip entry {}: {}", i, e))
        })?;

        let entry_name = entry.name().to_string();
        if !entry_name.to_ascii_lowercase().ends_with(&inner_name_lower) {
            continue;
        }

        // Read the inner zip bytes
        let mut data = Vec::with_capacity(entry.size() as usize);
        io::copy(&mut entry, &mut data).map_err(EisodosError::Io)?;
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
            let entry_lower = entry.name().to_ascii_lowercase();
            if !entry.is_dir() && entry_matches_prefixes(&entry_lower, prefixes) {
                total_bytes += entry.size();
            }
        }
    }
    total_bytes
}

/// Writes `reader` to `outpath`, creating parent directories as needed.
fn write_entry_to_path(reader: &mut impl io::Read, outpath: &Path) -> Result<(), EisodosError> {
    if let Some(parent) = outpath.parent() {
        fs::create_dir_all(parent).map_err(EisodosError::Io)?;
    }
    let mut outfile = fs::File::create(outpath).map_err(EisodosError::Io)?;
    io::copy(reader, &mut outfile).map_err(EisodosError::Io)?;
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
        let entry_lower = entry.name().to_ascii_lowercase();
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
            write_entry_to_path(&mut entry, &outpath)?;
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

        copy_dir_recursive(src, &dst, None).unwrap();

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
}
