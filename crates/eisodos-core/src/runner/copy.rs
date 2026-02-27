use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;
use zip::ZipArchive;

use crate::catalog::game::Platform;
use crate::catalog::Game;
use crate::{EisodosConfig, EisodosError};

const WIN31_BASE_DIR: &str = "win31-base";

pub fn copy_game(
    game: &Game,
    config: &EisodosConfig,
    on_progress: Option<&dyn Fn(usize, usize)>,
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
                extract_zips(&source, &dest)
            } else {
                copy_dir_recursive(&source, &dest)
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
    let mut extracted_count = 0;

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| EisodosError::Runner(format!("Failed to access zip entry: {}", e)))?;

        let entry_name = entry.name().to_string();
        if !entry_name.to_ascii_lowercase().starts_with(&prefix_lower) {
            continue;
        }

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
        extracted_count += 1;
    }

    tracing::info!("Extracted {} metadata files for game", extracted_count);
    Ok(())
}

fn extract_game_data_zip(
    games_root: &Path,
    bat_stem: Option<&str>,
    dest: &Path,
    on_progress: Option<&dyn Fn(usize, usize)>,
    game_data_prefix: &str,
    data_extraction_subdir: &str,
) -> Result<(), EisodosError> {
    let exodos_dir = games_root.join(game_data_prefix);
    if !exodos_dir.exists() {
        return Ok(());
    }

    // Check if game data already extracted
    let extract_dest = dest.join(data_extraction_subdir);
    if extract_dest.exists() {
        if let Ok(mut entries) = fs::read_dir(&extract_dest) {
            if entries.next().is_some() {
                tracing::debug!("Game data already extracted at {:?}", extract_dest);
                return Ok(());
            }
        }
    }

    // The game data zip lives at {game_data_prefix}/{bat_stem}.zip
    // Its contents get extracted under {dest}/{data_extraction_subdir}/
    // so that dosbox.conf paths resolve correctly.
    let zip_path = bat_stem.map(|stem| exodos_dir.join(format!("{}.zip", stem)));

    let zip_path = match zip_path {
        Some(p) if p.exists() => p,
        _ => {
            if let Some(stem) = bat_stem {
                return Err(EisodosError::Runner(format!(
                    "Game data not found: {}.zip in {}. \
                     The game archive may be missing from the collection.",
                    stem,
                    exodos_dir.display()
                )));
            }
            return Ok(());
        }
    };

    tracing::info!("Extracting game data from: {}", zip_path.display());

    fs::create_dir_all(&extract_dest).map_err(EisodosError::Io)?;

    extract_zips_single(&zip_path, &extract_dest, on_progress)?;

    Ok(())
}

fn extract_zips_single(
    zip_path: &Path,
    dest: &Path,
    on_progress: Option<&dyn Fn(usize, usize)>,
) -> Result<(), EisodosError> {
    let file = fs::File::open(zip_path).map_err(EisodosError::Io)?;
    let mut archive = ZipArchive::new(file)
        .map_err(|e| EisodosError::Runner(format!("Failed to open zip archive: {}", e)))?;

    const MAX_ZIP_SIZE: u64 = 2 * 1024 * 1024 * 1024; // 2GB
    let total = archive.len();

    for i in 0..total {
        if let Some(cb) = on_progress {
            cb(i + 1, total);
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

        let outpath = match file.enclosed_name() {
            Some(path) => dest.join(path),
            None => continue,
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

fn extract_zips(source: &Path, dest: &Path) -> Result<(), EisodosError> {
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
            extract_zips_single(path, dest, None)?;
        }
    }
    Ok(())
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), EisodosError> {
    for entry in WalkDir::new(src)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
    {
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
            fs::copy(path, &target).map_err(EisodosError::Io)?;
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
    copy_dir_recursive(&extracted_windows, &windows_dir)?;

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

#[cfg(test)]
mod tests {
    use super::*;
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

        copy_dir_recursive(src, &dst).unwrap();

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
        use std::io::Write;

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
        );
        assert!(result.is_ok());
        assert!(dest.join("valid.txt").exists());
        // The escape file should NOT exist outside dest
        assert!(!temp_dir.path().join("escape.txt").exists());
    }

    #[test]
    fn test_extract_game_metadata_case_insensitive_prefix() {
        use std::io::Write;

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
}
