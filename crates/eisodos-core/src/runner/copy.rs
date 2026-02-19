use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;
use zip::ZipArchive;

#[cfg(test)]
use crate::catalog::game::Platform;
use crate::catalog::Game;
use crate::{EisodosConfig, EisodosError};

pub fn copy_game(
    game: &Game,
    config: &EisodosConfig,
    on_progress: Option<&dyn Fn(usize, usize)>,
) -> Result<PathBuf, EisodosError> {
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
    if metadata_cached && (bat_stem.is_none() || is_game_data_extracted(&dest)) {
        tracing::debug!("Game '{}' fully cached at {:?}", game.title, dest);
        return Ok(dest);
    }

    // Need to extract from source — games_root is required
    let games_root = config.resolved_games_root().ok_or_else(|| {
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
            extract_game_metadata(games_root, &root_folder_normalized, &dest)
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
    if let Err(e) = extract_game_data_zip(games_root, bat_stem.as_deref(), &dest, on_progress) {
        if !metadata_cached {
            let _ = fs::remove_dir_all(&dest);
        }
        return Err(e);
    }

    Ok(dest)
}

fn is_game_data_extracted(dest: &Path) -> bool {
    let extract_dest = dest.join("eXoDOS");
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
) -> Result<(), EisodosError> {
    let metadata_zip = games_root.join("Content/!DOSmetadata.zip");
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
    let mut extracted_count = 0;

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| EisodosError::Runner(format!("Failed to access zip entry: {}", e)))?;

        let entry_name = entry.name().to_string();
        if !entry_name.starts_with(&prefix) {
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
) -> Result<(), EisodosError> {
    let exodos_dir = games_root.join("eXo/eXoDOS");
    if !exodos_dir.exists() {
        return Ok(());
    }

    // Check if game data already extracted
    let extract_dest = dest.join("eXoDOS");
    if extract_dest.exists() {
        if let Ok(mut entries) = fs::read_dir(&extract_dest) {
            if entries.next().is_some() {
                tracing::debug!("Game data already extracted at {:?}", extract_dest);
                return Ok(());
            }
        }
    }

    // The game data zip lives at eXo/eXoDOS/{bat_stem}.zip
    // Its contents (e.g. kyra1/...) get extracted under {dest}/eXoDOS/
    // so that dosbox.conf paths like .\eXoDOS\kyra1 resolve correctly.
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
            games_root: None,
            mt32_rom_dir: None,
            dosbox_path: None,
            win3x_source_path: None,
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
        let result = extract_game_metadata(temp_dir.path(), "testfolder", &dest);
        assert!(result.is_ok());
        assert!(dest.join("valid.txt").exists());
        // The escape file should NOT exist outside dest
        assert!(!temp_dir.path().join("escape.txt").exists());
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
            games_root: None,
            mt32_rom_dir: None,
            dosbox_path: None,
            win3x_source_path: None,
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
            games_root: None,
            mt32_rom_dir: None,
            dosbox_path: None,
            win3x_source_path: None,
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
}
