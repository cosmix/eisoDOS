use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Game {
    pub id: String,
    pub title: String,
    pub release_date: Option<String>,
    pub developer: Option<String>,
    pub publisher: Option<String>,
    pub genre: Option<String>,
    pub root_folder: Option<String>,
    pub application_path: Option<String>,
    pub notes: Option<String>,
    #[serde(default = "default_platform")]
    pub platform: String,
    pub sort_title: Option<String>,
    pub max_players: Option<u8>,
    pub rating: Option<f32>,
    #[serde(default)]
    pub completed: bool,
}

fn default_platform() -> String {
    "MS-DOS".to_string()
}

impl Default for Game {
    fn default() -> Self {
        Self {
            id: String::new(),
            title: String::new(),
            release_date: None,
            developer: None,
            publisher: None,
            genre: None,
            root_folder: None,
            application_path: None,
            notes: None,
            platform: default_platform(),
            sort_title: None,
            max_players: None,
            rating: None,
            completed: false,
        }
    }
}

impl Game {
    pub fn year(&self) -> Option<&str> {
        self.release_date.as_deref()?.split('-').next()
    }
}

impl fmt::Display for Game {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.title)
    }
}
