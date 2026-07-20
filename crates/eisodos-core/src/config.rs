use std::path::{Path, PathBuf};

use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

use crate::EisodosError;

fn project_dirs() -> Option<ProjectDirs> {
    ProjectDirs::from("", "", "eisodos")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EisodosConfig {
    pub source_path: PathBuf,
    pub cache_dir: PathBuf,
    pub index_path: PathBuf,
    pub preferred_dosbox: Option<String>,
    /// Directory containing MT-32 ROM files and SoundCanvas soundfont.
    /// When set, dosbox conf files will have mt32.romdir / romdir / soundfont paths
    /// rewritten to point here, enabling MT-32 sound in games.
    #[serde(default)]
    pub mt32_rom_dir: Option<PathBuf>,
    /// Explicit path to a DOSBox executable. When set, skips auto-detection entirely.
    #[serde(default)]
    pub dosbox_path: Option<PathBuf>,
    /// Root directory of the eXoWin3x collection. When set, Windows 3.x games
    /// are loaded alongside DOS games.
    #[serde(default)]
    pub win3x_source_path: Option<PathBuf>,
    /// Root directory of the eXoWin9x collection. When set, Windows 9x games
    /// are loaded alongside DOS and Win3x games.
    #[serde(default)]
    pub win9x_source_path: Option<PathBuf>,
    /// Explicit path to an 86Box executable. When set, Win9x games prefer this
    /// over auto-detected 86Box installations.
    #[serde(default)]
    pub eighty_six_box_path: Option<PathBuf>,
    /// Catch-all for TOML keys this version of eisodos doesn't know about, so
    /// `save()` round-trips them instead of silently dropping them (comments
    /// are still lost — TOML comments aren't representable in a parsed value).
    #[serde(flatten)]
    pub extra: toml::Table,
}

impl Default for EisodosConfig {
    fn default() -> Self {
        let dirs = project_dirs();
        let cache_dir = match &dirs {
            Some(d) => d.cache_dir().to_path_buf(),
            None => {
                let home = std::env::var_os("HOME")
                    .or_else(|| std::env::var_os("USERPROFILE"))
                    .map(PathBuf::from)
                    .unwrap_or_else(|| {
                        eprintln!("Warning: home directory not found, using temp dir as fallback");
                        std::env::temp_dir().join("eisodos-fallback")
                    });
                home.join(".cache").join("eisodos")
            }
        };

        let index_path = cache_dir.join("index.bin");

        Self {
            source_path: PathBuf::new(),
            cache_dir,
            index_path,
            preferred_dosbox: None,
            mt32_rom_dir: None,
            dosbox_path: None,
            win3x_source_path: None,
            win9x_source_path: None,
            eighty_six_box_path: None,
            extra: toml::Table::new(),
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
        let dirs = project_dirs();
        match dirs {
            Some(d) => d.config_dir().join("config.toml"),
            None => {
                let home = std::env::var_os("HOME")
                    .or_else(|| std::env::var_os("USERPROFILE"))
                    .map(PathBuf::from)
                    .unwrap_or_else(|| {
                        eprintln!("Warning: home directory not found, using temp dir as fallback");
                        std::env::temp_dir().join("eisodos-fallback")
                    });
                home.join(".config").join("eisodos").join("config.toml")
            }
        }
    }

    /// Returns the eXoDOS root directory from `source_path` if it's a non-empty directory.
    pub fn resolved_games_root(&self) -> Option<&Path> {
        if !self.source_path.as_os_str().is_empty() && self.source_path.is_dir() {
            return Some(&self.source_path);
        }
        None
    }

    /// Returns the eXoWin3x root directory if configured and an existing directory.
    pub fn resolved_win3x_root(&self) -> Option<&Path> {
        self.win3x_source_path
            .as_deref()
            .filter(|p| !p.as_os_str().is_empty() && p.is_dir())
    }

    /// Returns the eXoWin9x root directory if configured and an existing directory.
    pub fn resolved_win9x_root(&self) -> Option<&Path> {
        self.win9x_source_path
            .as_deref()
            .filter(|p| !p.as_os_str().is_empty() && p.is_dir())
    }

    /// Returns the 86Box executable path if configured and non-empty.
    pub fn resolved_eighty_six_box_path(&self) -> Option<&Path> {
        self.eighty_six_box_path
            .as_deref()
            .filter(|p| !p.as_os_str().is_empty())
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
        let content = self.to_toml()?;
        std::fs::write(path, content).map_err(EisodosError::Io)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
        }
        Ok(())
    }

    pub fn to_toml(&self) -> Result<String, EisodosError> {
        toml::to_string_pretty(self).map_err(|e| EisodosError::Config(e.to_string()))
    }

    pub fn load_index(&self) -> Result<crate::catalog::GameIndex, EisodosError> {
        use crate::catalog::game::CollectionSource;

        if self.source_path.as_os_str().is_empty() {
            return crate::catalog::GameIndex::load_from_cache(&self.index_path).ok_or_else(|| {
                EisodosError::Config(format!(
                    "source_path is not configured. Please edit the config file at: {}",
                    Self::config_path().display()
                ))
            });
        }

        // (label, configured root, collection metadata) for every collection
        // eisodos can merge into one index. DOS is always attempted since
        // source_path is required (checked above); Win3x/Win9x are optional.
        let collections: [(&str, Option<PathBuf>, CollectionSource); 3] = [
            (
                "DOS",
                Some(self.source_path.clone()),
                CollectionSource::exodos(),
            ),
            (
                "Win3x",
                self.win3x_source_path.clone(),
                CollectionSource::win3x(),
            ),
            (
                "Win9x",
                self.win9x_source_path.clone(),
                CollectionSource::win9x(),
            ),
        ];

        // Collect XML sources to load: (xml_path, original_source_root)
        let mut sources: Vec<(PathBuf, PathBuf)> = Vec::new();
        let mut first_error: Option<EisodosError> = None;

        for (label, root, source) in collections {
            let Some(root) = root else { continue };
            match crate::catalog::resolve_xml_path_for(&root, &self.cache_dir, &source) {
                Ok(xml_path) => sources.push((xml_path, root)),
                Err(e) => {
                    tracing::warn!("{} source unavailable ({}), skipping", label, e);
                    if first_error.is_none() {
                        first_error = Some(e);
                    }
                }
            }
        }

        if sources.is_empty() {
            tracing::warn!("No collection sources available, attempting cached index");
            return crate::catalog::GameIndex::load_from_cache(&self.index_path).ok_or_else(|| {
                first_error.unwrap_or_else(|| {
                    EisodosError::Config(
                        "No collection sources available and no cached index found".to_string(),
                    )
                })
            });
        }

        if sources.len() == 1 {
            return crate::catalog::GameIndex::load_or_build(&sources[0].0, &self.index_path);
        }

        // Multiple sources — use multi-source loading
        let source_refs: Vec<(&Path, &Path)> = sources
            .iter()
            .map(|(xml, orig)| (xml.as_path(), orig.as_path()))
            .collect();
        crate::catalog::GameIndex::load_or_build_multi(&source_refs, &self.index_path)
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
        assert!(config.win3x_source_path.is_none());
        assert!(config.win9x_source_path.is_none());
        assert!(config.eighty_six_box_path.is_none());
    }

    #[test]
    fn test_save_and_load_roundtrip() {
        let temp_dir = TempDir::new().unwrap();
        let config_path = temp_dir.path().join("config.toml");

        let config = EisodosConfig {
            source_path: PathBuf::from("/test/source"),
            preferred_dosbox: Some("dosbox-x".to_string()),
            ..Default::default()
        };

        config.save_to(&config_path).unwrap();
        assert!(config_path.exists());

        let loaded = EisodosConfig::load_from(&config_path).unwrap();
        assert_eq!(loaded.source_path, config.source_path);
        assert_eq!(loaded.preferred_dosbox, config.preferred_dosbox);
        assert_eq!(loaded.cache_dir, config.cache_dir);
        assert_eq!(loaded.index_path, config.index_path);
    }

    #[test]
    fn test_unknown_toml_keys_round_trip() {
        // A newer eisodos version (or a hand-edited config) may add keys this
        // build doesn't know about. save() must not silently drop them.
        let temp_dir = TempDir::new().unwrap();
        let config_path = temp_dir.path().join("config.toml");

        std::fs::write(
            &config_path,
            "source_path = \"/test/source\"\ncache_dir = \"/tmp/cache\"\nindex_path = \"/tmp/index.bin\"\nfuture_feature_flag = true\n",
        )
        .unwrap();

        let loaded = EisodosConfig::load_from(&config_path).unwrap();
        assert_eq!(
            loaded.extra.get("future_feature_flag"),
            Some(&toml::Value::Boolean(true))
        );

        let resaved_path = temp_dir.path().join("resaved.toml");
        loaded.save_to(&resaved_path).unwrap();
        let reloaded = EisodosConfig::load_from(&resaved_path).unwrap();
        assert_eq!(
            reloaded.extra.get("future_feature_flag"),
            Some(&toml::Value::Boolean(true))
        );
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
            mt32_rom_dir: None,
            dosbox_path: None,
            win3x_source_path: None,
            win9x_source_path: None,
            eighty_six_box_path: None,
            extra: toml::Table::new(),
        };

        assert!(!cache_dir.exists());
        assert!(!index_path.parent().unwrap().exists());

        config.ensure_dirs().unwrap();

        assert!(cache_dir.exists());
        assert!(index_path.parent().unwrap().exists());
    }

    #[test]
    fn test_resolved_games_root_from_source_path() {
        let temp_dir = TempDir::new().unwrap();
        let source = temp_dir.path().to_path_buf();

        let config = EisodosConfig {
            source_path: source.clone(),
            cache_dir: temp_dir.path().join("cache"),
            index_path: temp_dir.path().join("index.bin"),
            preferred_dosbox: None,
            mt32_rom_dir: None,
            dosbox_path: None,
            win3x_source_path: None,
            win9x_source_path: None,
            eighty_six_box_path: None,
            extra: toml::Table::new(),
        };

        assert_eq!(config.resolved_games_root(), Some(source.as_path()));
    }

    #[test]
    fn test_resolved_games_root_returns_none_when_unconfigured() {
        let config = EisodosConfig {
            source_path: PathBuf::new(),
            cache_dir: PathBuf::from("/tmp/cache"),
            index_path: PathBuf::from("/tmp/index.bin"),
            preferred_dosbox: None,
            mt32_rom_dir: None,
            dosbox_path: None,
            win3x_source_path: None,
            win9x_source_path: None,
            eighty_six_box_path: None,
            extra: toml::Table::new(),
        };

        assert!(config.resolved_games_root().is_none());
    }

    #[test]
    fn test_resolved_games_root_returns_none_when_nonexistent() {
        let temp_dir = TempDir::new().unwrap();
        let config = EisodosConfig {
            source_path: temp_dir.path().join("does-not-exist"),
            ..EisodosConfig::default()
        };

        assert!(config.resolved_games_root().is_none());
    }

    #[test]
    fn test_resolved_win3x_root() {
        let temp_dir = TempDir::new().unwrap();
        let config_none = EisodosConfig {
            source_path: PathBuf::new(),
            cache_dir: PathBuf::from("/tmp/cache"),
            index_path: PathBuf::from("/tmp/index.bin"),
            preferred_dosbox: None,
            mt32_rom_dir: None,
            dosbox_path: None,
            win3x_source_path: None,
            win9x_source_path: None,
            eighty_six_box_path: None,
            extra: toml::Table::new(),
        };
        assert!(config_none.resolved_win3x_root().is_none());

        let config_empty = EisodosConfig {
            win3x_source_path: Some(PathBuf::new()),
            ..config_none.clone()
        };
        assert!(config_empty.resolved_win3x_root().is_none());

        let config_set = EisodosConfig {
            win3x_source_path: Some(temp_dir.path().to_path_buf()),
            ..config_empty
        };
        assert_eq!(config_set.resolved_win3x_root(), Some(temp_dir.path()));
    }

    #[test]
    fn test_resolved_win3x_root_returns_none_when_nonexistent() {
        let temp_dir = TempDir::new().unwrap();
        let config = EisodosConfig {
            win3x_source_path: Some(temp_dir.path().join("does-not-exist")),
            ..EisodosConfig::default()
        };

        assert!(config.resolved_win3x_root().is_none());
    }

    #[test]
    fn test_resolved_win9x_root() {
        let temp_dir = TempDir::new().unwrap();
        let config_none = EisodosConfig {
            source_path: PathBuf::new(),
            cache_dir: PathBuf::from("/tmp/cache"),
            index_path: PathBuf::from("/tmp/index.bin"),
            preferred_dosbox: None,
            mt32_rom_dir: None,
            dosbox_path: None,
            win3x_source_path: None,
            win9x_source_path: None,
            eighty_six_box_path: None,
            extra: toml::Table::new(),
        };
        assert!(config_none.resolved_win9x_root().is_none());

        let config_empty = EisodosConfig {
            win9x_source_path: Some(PathBuf::new()),
            ..config_none.clone()
        };
        assert!(config_empty.resolved_win9x_root().is_none());

        let config_set = EisodosConfig {
            win9x_source_path: Some(temp_dir.path().to_path_buf()),
            ..config_empty
        };
        assert_eq!(config_set.resolved_win9x_root(), Some(temp_dir.path()));
    }

    #[test]
    fn test_resolved_win9x_root_returns_none_when_nonexistent() {
        let temp_dir = TempDir::new().unwrap();
        let config = EisodosConfig {
            win9x_source_path: Some(temp_dir.path().join("does-not-exist")),
            ..EisodosConfig::default()
        };

        assert!(config.resolved_win9x_root().is_none());
    }

    #[test]
    fn test_eighty_six_box_path_serialization() {
        let temp_dir = TempDir::new().unwrap();
        let config_path = temp_dir.path().join("config.toml");

        let config = EisodosConfig {
            eighty_six_box_path: Some(PathBuf::from("/usr/bin/86Box")),
            ..Default::default()
        };

        config.save_to(&config_path).unwrap();
        let loaded = EisodosConfig::load_from(&config_path).unwrap();
        assert_eq!(
            loaded.eighty_six_box_path,
            Some(PathBuf::from("/usr/bin/86Box"))
        );
    }

    #[test]
    fn test_resolved_eighty_six_box_path() {
        let config_none = EisodosConfig {
            source_path: PathBuf::new(),
            cache_dir: PathBuf::from("/tmp/cache"),
            index_path: PathBuf::from("/tmp/index.bin"),
            preferred_dosbox: None,
            mt32_rom_dir: None,
            dosbox_path: None,
            win3x_source_path: None,
            win9x_source_path: None,
            eighty_six_box_path: None,
            extra: toml::Table::new(),
        };
        assert!(config_none.resolved_eighty_six_box_path().is_none());

        let config_empty = EisodosConfig {
            eighty_six_box_path: Some(PathBuf::new()),
            ..config_none.clone()
        };
        assert!(config_empty.resolved_eighty_six_box_path().is_none());

        let config_set = EisodosConfig {
            eighty_six_box_path: Some(PathBuf::from("/usr/bin/86Box")),
            ..config_empty
        };
        assert_eq!(
            config_set.resolved_eighty_six_box_path(),
            Some(Path::new("/usr/bin/86Box"))
        );
    }

    #[test]
    fn test_default_eighty_six_box_path_is_none() {
        let config = EisodosConfig::default();
        assert!(config.eighty_six_box_path.is_none());
    }
}
