use std::path::{Path, PathBuf};

use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

use crate::EisodosError;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EisodosConfig {
    pub source_path: PathBuf,
    pub cache_dir: PathBuf,
    pub index_path: PathBuf,
    pub preferred_dosbox: Option<String>,
    /// Root directory of the eXoDOS collection. If not set, falls back to source_path
    /// when source_path is a directory.
    #[serde(default)]
    pub games_root: Option<PathBuf>,
}

impl Default for EisodosConfig {
    fn default() -> Self {
        let dirs = ProjectDirs::from("", "", "eisodos");
        let cache_dir = match &dirs {
            Some(d) => d.cache_dir().to_path_buf(),
            None => {
                let home = PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| "/tmp".into()));
                home.join(".cache").join("eisodos")
            }
        };

        let index_path = cache_dir.join("index.bin");

        Self {
            source_path: PathBuf::new(),
            cache_dir,
            index_path,
            preferred_dosbox: None,
            games_root: None,
        }
    }
}

impl EisodosConfig {
    pub fn load() -> Result<Self, EisodosError> {
        Self::load_from(&Self::config_path())
    }

    pub fn save(&self) -> Result<(), EisodosError> {
        self.save_to(&Self::config_path())
    }

    pub fn config_path() -> PathBuf {
        let dirs = ProjectDirs::from("", "", "eisodos");
        match dirs {
            Some(d) => d.config_dir().join("config.toml"),
            None => {
                let home = PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| "/tmp".into()));
                home.join(".config").join("eisodos").join("config.toml")
            }
        }
    }

    /// Returns the eXoDOS root directory.
    /// Uses `games_root` if set, otherwise falls back to `source_path` if it's a directory.
    pub fn resolved_games_root(&self) -> Option<&Path> {
        if let Some(ref root) = self.games_root {
            if !root.as_os_str().is_empty() {
                return Some(root);
            }
        }
        if !self.source_path.as_os_str().is_empty() && self.source_path.is_dir() {
            return Some(&self.source_path);
        }
        None
    }

    pub fn ensure_dirs(&self) -> Result<(), EisodosError> {
        std::fs::create_dir_all(&self.cache_dir).map_err(EisodosError::Io)?;
        if let Some(parent) = self.index_path.parent() {
            std::fs::create_dir_all(parent).map_err(EisodosError::Io)?;
        }
        Ok(())
    }

    pub fn load_from(path: &Path) -> Result<Self, EisodosError> {
        if path.exists() {
            let content = std::fs::read_to_string(path).map_err(EisodosError::Io)?;
            toml::from_str(&content).map_err(|e| EisodosError::Config(e.to_string()))
        } else {
            let config = Self::default();
            config.save_to(path)?;
            Ok(config)
        }
    }

    pub fn save_to(&self, path: &Path) -> Result<(), EisodosError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(EisodosError::Io)?;
        }
        let content =
            toml::to_string_pretty(self).map_err(|e| EisodosError::Config(e.to_string()))?;
        std::fs::write(path, content).map_err(EisodosError::Io)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn test_default_values() {
        let config = EisodosConfig::default();
        assert!(config.source_path.as_os_str().is_empty());
        assert!(config.cache_dir.to_string_lossy().contains("eisodos"));
        assert!(config.index_path.to_string_lossy().contains("index.bin"));
        assert!(config.preferred_dosbox.is_none());
    }

    #[test]
    fn test_save_and_load_roundtrip() {
        let temp_dir = TempDir::new().unwrap();
        let config_path = temp_dir.path().join("config.toml");

        let mut config = EisodosConfig::default();
        config.source_path = PathBuf::from("/test/source");
        config.preferred_dosbox = Some("dosbox-x".to_string());

        config.save_to(&config_path).unwrap();
        assert!(config_path.exists());

        let loaded = EisodosConfig::load_from(&config_path).unwrap();
        assert_eq!(loaded.source_path, config.source_path);
        assert_eq!(loaded.preferred_dosbox, config.preferred_dosbox);
        assert_eq!(loaded.cache_dir, config.cache_dir);
        assert_eq!(loaded.index_path, config.index_path);
    }

    #[test]
    fn test_load_from_nonexistent_creates_default() {
        let temp_dir = TempDir::new().unwrap();
        let config_path = temp_dir.path().join("config.toml");

        assert!(!config_path.exists());
        let config = EisodosConfig::load_from(&config_path).unwrap();
        assert!(config_path.exists());
        assert!(config.source_path.as_os_str().is_empty());
    }

    #[test]
    fn test_ensure_dirs_creates_directories() {
        let temp_dir = TempDir::new().unwrap();
        let cache_dir = temp_dir.path().join("cache");
        let index_path = cache_dir.join("nested").join("index.bin");

        let config = EisodosConfig {
            source_path: PathBuf::new(),
            cache_dir: cache_dir.clone(),
            index_path: index_path.clone(),
            preferred_dosbox: None,
            games_root: None,
        };

        assert!(!cache_dir.exists());
        assert!(!index_path.parent().unwrap().exists());

        config.ensure_dirs().unwrap();

        assert!(cache_dir.exists());
        assert!(index_path.parent().unwrap().exists());
    }
}
