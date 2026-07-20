use std::path::PathBuf;

#[cfg(test)]
use crate::catalog::game::Platform;
use crate::catalog::Game;
use crate::runner::copy::{WIN31_BASE_DIR, WIN9X_BASE_DIR};
use crate::{EisodosConfig, EisodosError};

#[derive(Debug)]
pub struct CacheManager {
    cache_dir: PathBuf,
}

#[derive(Debug, Clone)]
pub struct CachedGame {
    pub game_id: String,
    pub path: PathBuf,
    pub size_bytes: u64,
}

impl CacheManager {
    pub fn new(config: &EisodosConfig) -> Self {
        Self {
            cache_dir: config.cache_dir.clone(),
        }
    }

    pub fn is_cached(&self, game: &Game) -> bool {
        self.cache_path(game).exists()
    }

    pub fn cache_path(&self, game: &Game) -> PathBuf {
        self.cache_dir.join("games").join(&game.id)
    }

    pub fn list_cached(&self) -> Result<Vec<CachedGame>, EisodosError> {
        let games_dir = self.cache_dir.join("games");
        if !games_dir.exists() {
            return Ok(Vec::new());
        }

        let mut cached = Vec::new();
        let entries = std::fs::read_dir(&games_dir).map_err(EisodosError::Io)?;

        for entry in entries {
            let entry = entry.map_err(EisodosError::Io)?;
            let path = entry.path();

            if path.is_dir() {
                let game_id = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .ok_or_else(|| EisodosError::Cache("Invalid game directory name".to_string()))?
                    .to_string();

                let size_bytes = calculate_dir_size(&path)?;

                cached.push(CachedGame {
                    game_id,
                    path,
                    size_bytes,
                });
            }
        }

        Ok(cached)
    }

    pub fn list_cached_ids(&self) -> Result<std::collections::HashSet<String>, EisodosError> {
        let games_dir = self.cache_dir.join("games");
        if !games_dir.exists() {
            return Ok(std::collections::HashSet::new());
        }

        let mut ids = std::collections::HashSet::new();
        for entry in std::fs::read_dir(&games_dir).map_err(EisodosError::Io)? {
            let entry = entry.map_err(EisodosError::Io)?;
            if entry.path().is_dir() {
                if let Some(name) = entry.file_name().to_str() {
                    ids.insert(name.to_string());
                }
            }
        }
        Ok(ids)
    }

    pub fn remove(&self, game_id: &str) -> Result<(), EisodosError> {
        if game_id.contains('/') || game_id.contains('\\') || game_id.contains("..") {
            return Err(EisodosError::Cache(format!(
                "Invalid game ID: '{}'",
                game_id
            )));
        }
        let path = self.cache_dir.join("games").join(game_id);
        if path.exists() {
            std::fs::remove_dir_all(&path).map_err(EisodosError::Io)?;
        }
        Ok(())
    }

    pub fn clear(&self) -> Result<(), EisodosError> {
        let games_dir = self.cache_dir.join("games");
        if games_dir.exists() {
            std::fs::remove_dir_all(&games_dir).map_err(EisodosError::Io)?;
        }
        Ok(())
    }

    pub fn total_size(&self) -> Result<u64, EisodosError> {
        let games_dir = self.cache_dir.join("games");
        if !games_dir.exists() {
            return Ok(0);
        }
        calculate_dir_size(&games_dir)
    }

    /// Remove cached Win3.1 and Win9x base files (shared VHD parents).
    pub fn clear_bases(&self) -> Result<(), EisodosError> {
        for dir_name in [WIN31_BASE_DIR, WIN9X_BASE_DIR] {
            let path = self.cache_dir.join(dir_name);
            if path.exists() {
                std::fs::remove_dir_all(&path).map_err(EisodosError::Io)?;
            }
        }
        Ok(())
    }

    /// Calculate total size of cached base files.
    pub fn bases_size(&self) -> Result<u64, EisodosError> {
        let mut total = 0u64;
        for dir_name in [WIN31_BASE_DIR, WIN9X_BASE_DIR] {
            let path = self.cache_dir.join(dir_name);
            if path.exists() {
                total += calculate_dir_size(&path)?;
            }
        }
        Ok(total)
    }
}

fn calculate_dir_size(path: &std::path::Path) -> Result<u64, EisodosError> {
    let mut total = 0u64;
    for entry in walkdir::WalkDir::new(path).follow_links(false) {
        let entry = entry.map_err(|e| EisodosError::Io(std::io::Error::other(e)))?;
        if entry.file_type().is_file() {
            total += entry
                .metadata()
                .map_err(|e| EisodosError::Io(std::io::Error::other(e)))?
                .len();
        }
    }
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn create_test_config(temp_dir: &TempDir) -> EisodosConfig {
        let cache_dir = temp_dir.path().join("cache");
        let index_path = cache_dir.join("index.bin");
        EisodosConfig {
            source_path: PathBuf::new(),
            cache_dir,
            index_path,
            preferred_dosbox: None,
            mt32_rom_dir: None,
            dosbox_path: None,
            win3x_source_path: None,
            win9x_source_path: None,
            eighty_six_box_path: None,
        }
    }

    fn create_test_game(id: &str, title: &str) -> Game {
        Game {
            id: id.to_string(),
            title: title.to_string(),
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
        }
    }

    #[test]
    fn test_is_cached_returns_false_for_uncached_game() {
        let temp_dir = TempDir::new().unwrap();
        let config = create_test_config(&temp_dir);
        let manager = CacheManager::new(&config);
        let game = create_test_game("test-game", "Test Game");

        assert!(!manager.is_cached(&game));
    }

    #[test]
    fn test_is_cached_returns_true_after_creating_dir() {
        let temp_dir = TempDir::new().unwrap();
        let config = create_test_config(&temp_dir);
        let manager = CacheManager::new(&config);
        let game = create_test_game("test-game", "Test Game");

        let cache_path = manager.cache_path(&game);
        std::fs::create_dir_all(&cache_path).unwrap();

        assert!(manager.is_cached(&game));
    }

    #[test]
    fn test_cache_path_returns_correct_path() {
        let temp_dir = TempDir::new().unwrap();
        let config = create_test_config(&temp_dir);
        let manager = CacheManager::new(&config);
        let game = create_test_game("doom", "DOOM");

        let path = manager.cache_path(&game);
        assert!(path.ends_with(PathBuf::from("cache").join("games").join("doom")));
    }

    #[test]
    fn test_list_cached_with_multiple_games() {
        let temp_dir = TempDir::new().unwrap();
        let config = create_test_config(&temp_dir);
        let manager = CacheManager::new(&config);

        let game1 = create_test_game("game1", "Game 1");
        let game2 = create_test_game("game2", "Game 2");

        std::fs::create_dir_all(manager.cache_path(&game1)).unwrap();
        std::fs::create_dir_all(manager.cache_path(&game2)).unwrap();
        std::fs::write(manager.cache_path(&game1).join("file.dat"), b"test data").unwrap();

        let cached = manager.list_cached().unwrap();
        assert_eq!(cached.len(), 2);

        let ids: Vec<_> = cached.iter().map(|c| c.game_id.as_str()).collect();
        assert!(ids.contains(&"game1"));
        assert!(ids.contains(&"game2"));

        let game1_cached = cached.iter().find(|c| c.game_id == "game1").unwrap();
        assert_eq!(game1_cached.size_bytes, 9);
    }

    #[test]
    fn test_list_cached_returns_empty_when_no_games_dir() {
        let temp_dir = TempDir::new().unwrap();
        let config = create_test_config(&temp_dir);
        let manager = CacheManager::new(&config);

        let cached = manager.list_cached().unwrap();
        assert_eq!(cached.len(), 0);
    }

    #[test]
    fn test_remove_deletes_game() {
        let temp_dir = TempDir::new().unwrap();
        let config = create_test_config(&temp_dir);
        let manager = CacheManager::new(&config);
        let game = create_test_game("test-game", "Test Game");

        let cache_path = manager.cache_path(&game);
        std::fs::create_dir_all(&cache_path).unwrap();
        assert!(cache_path.exists());

        manager.remove("test-game").unwrap();
        assert!(!cache_path.exists());
    }

    #[test]
    fn test_remove_succeeds_when_game_not_cached() {
        let temp_dir = TempDir::new().unwrap();
        let config = create_test_config(&temp_dir);
        let manager = CacheManager::new(&config);

        manager.remove("nonexistent").unwrap();
    }

    #[test]
    fn test_clear_removes_all_games() {
        let temp_dir = TempDir::new().unwrap();
        let config = create_test_config(&temp_dir);
        let manager = CacheManager::new(&config);

        let game1 = create_test_game("game1", "Game 1");
        let game2 = create_test_game("game2", "Game 2");

        std::fs::create_dir_all(manager.cache_path(&game1)).unwrap();
        std::fs::create_dir_all(manager.cache_path(&game2)).unwrap();

        manager.clear().unwrap();

        let cached = manager.list_cached().unwrap();
        assert_eq!(cached.len(), 0);
    }

    #[test]
    fn test_total_size_calculation() {
        let temp_dir = TempDir::new().unwrap();
        let config = create_test_config(&temp_dir);
        let manager = CacheManager::new(&config);

        let game1 = create_test_game("game1", "Game 1");
        let game2 = create_test_game("game2", "Game 2");

        std::fs::create_dir_all(manager.cache_path(&game1)).unwrap();
        std::fs::create_dir_all(manager.cache_path(&game2)).unwrap();
        std::fs::write(manager.cache_path(&game1).join("file1.dat"), b"12345").unwrap();
        std::fs::write(manager.cache_path(&game2).join("file2.dat"), b"123").unwrap();

        let total = manager.total_size().unwrap();
        assert_eq!(total, 8);
    }

    #[test]
    fn test_total_size_returns_zero_when_no_games() {
        let temp_dir = TempDir::new().unwrap();
        let config = create_test_config(&temp_dir);
        let manager = CacheManager::new(&config);

        let total = manager.total_size().unwrap();
        assert_eq!(total, 0);
    }

    #[test]
    fn test_remove_rejects_path_traversal() {
        let temp_dir = TempDir::new().unwrap();
        let config = create_test_config(&temp_dir);
        let manager = CacheManager::new(&config);

        // All of these should be rejected
        assert!(manager.remove("../escape").is_err());
        assert!(manager.remove("game/../../escape").is_err());
        assert!(manager.remove("game\\..\\escape").is_err());
    }

    #[test]
    fn test_bases_size_returns_zero_when_no_base_dirs() {
        let temp_dir = TempDir::new().unwrap();
        let config = create_test_config(&temp_dir);
        let manager = CacheManager::new(&config);

        let size = manager.bases_size().unwrap();
        assert_eq!(size, 0);
    }

    #[test]
    fn test_bases_size_counts_win31_and_win9x() {
        let temp_dir = TempDir::new().unwrap();
        let config = create_test_config(&temp_dir);
        let manager = CacheManager::new(&config);

        let win31_dir = config.cache_dir.join("win31-base");
        let win9x_dir = config.cache_dir.join("win9x-base");
        std::fs::create_dir_all(&win31_dir).unwrap();
        std::fs::create_dir_all(&win9x_dir).unwrap();
        std::fs::write(win31_dir.join("base.vhd"), b"win31data").unwrap(); // 9 bytes
        std::fs::write(win9x_dir.join("base.vhd"), b"win9xdata!").unwrap(); // 10 bytes

        let size = manager.bases_size().unwrap();
        assert_eq!(size, 19);
    }

    #[test]
    fn test_bases_size_counts_partial_dirs() {
        let temp_dir = TempDir::new().unwrap();
        let config = create_test_config(&temp_dir);
        let manager = CacheManager::new(&config);

        // Only win9x-base exists
        let win9x_dir = config.cache_dir.join("win9x-base");
        std::fs::create_dir_all(&win9x_dir).unwrap();
        std::fs::write(win9x_dir.join("base.vhd"), b"hello").unwrap(); // 5 bytes

        let size = manager.bases_size().unwrap();
        assert_eq!(size, 5);
    }

    #[test]
    fn test_clear_bases_removes_both_dirs() {
        let temp_dir = TempDir::new().unwrap();
        let config = create_test_config(&temp_dir);
        let manager = CacheManager::new(&config);

        let win31_dir = config.cache_dir.join("win31-base");
        let win9x_dir = config.cache_dir.join("win9x-base");
        std::fs::create_dir_all(&win31_dir).unwrap();
        std::fs::create_dir_all(&win9x_dir).unwrap();
        std::fs::write(win31_dir.join("base.vhd"), b"data").unwrap();
        std::fs::write(win9x_dir.join("base.vhd"), b"data").unwrap();

        manager.clear_bases().unwrap();

        assert!(!win31_dir.exists());
        assert!(!win9x_dir.exists());
    }

    #[test]
    fn test_clear_bases_succeeds_when_no_base_dirs_exist() {
        let temp_dir = TempDir::new().unwrap();
        let config = create_test_config(&temp_dir);
        let manager = CacheManager::new(&config);

        // Should not error even when neither dir exists
        manager.clear_bases().unwrap();
    }

    #[test]
    fn test_clear_bases_removes_only_existing_dir() {
        let temp_dir = TempDir::new().unwrap();
        let config = create_test_config(&temp_dir);
        let manager = CacheManager::new(&config);

        // Only win31-base exists
        let win31_dir = config.cache_dir.join("win31-base");
        std::fs::create_dir_all(&win31_dir).unwrap();
        std::fs::write(win31_dir.join("base.vhd"), b"data").unwrap();

        manager.clear_bases().unwrap();

        assert!(!win31_dir.exists());
        // win9x-base was never created, clear_bases should not error
    }
}
