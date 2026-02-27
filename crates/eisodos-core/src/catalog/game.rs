use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum Platform {
    #[default]
    #[serde(rename = "MS-DOS")]
    Dos,
    #[serde(rename = "Windows 3x")]
    Win3x,
    #[serde(rename = "Windows 9x")]
    Win9x,
}

impl Platform {
    pub fn from_xml_str(s: &str) -> Self {
        match s {
            "Windows 3x" => Self::Win3x,
            "Windows 9x" => Self::Win9x,
            _ => Self::Dos,
        }
    }

    pub fn collection_source(&self) -> CollectionSource {
        match self {
            Self::Dos => CollectionSource::exodos(),
            Self::Win3x => CollectionSource::win3x(),
            Self::Win9x => CollectionSource::win9x(),
        }
    }
}

impl fmt::Display for Platform {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Dos => write!(f, "MS-DOS"),
            Self::Win3x => write!(f, "Windows 3x"),
            Self::Win9x => write!(f, "Windows 9x"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct CollectionSource {
    pub xml_filename: &'static str,
    pub xml_zip_name: &'static str,
    pub metadata_zip_name: &'static str,
    pub game_data_prefix: &'static str,
    pub data_extraction_subdir: &'static str,
}

impl CollectionSource {
    pub fn exodos() -> Self {
        Self {
            xml_filename: "xml/all/MS-DOS.xml",
            xml_zip_name: "Content/XODOSMetadata.zip",
            metadata_zip_name: "Content/!DOSmetadata.zip",
            game_data_prefix: "eXo/eXoDOS",
            data_extraction_subdir: "eXoDOS",
        }
    }

    pub fn win3x() -> Self {
        Self {
            xml_filename: "xml/Windows 3x.xml",
            xml_zip_name: "Content/XOWin3xMetadata.zip",
            metadata_zip_name: "Content/!Win3Xmetadata.zip",
            game_data_prefix: "eXo/eXoWin3x",
            data_extraction_subdir: "eXoWin3x",
        }
    }

    pub fn win9x() -> Self {
        Self {
            xml_filename: "xml/all/1994-1996.9x",
            xml_zip_name: "Content/XOWin9xMetadata.zip",
            metadata_zip_name: "Content/!Win9Xmetadata.zip",
            game_data_prefix: "eXo/eXoWin9x",
            data_extraction_subdir: "eXoWin9x",
        }
    }
}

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
    #[serde(default)]
    pub platform: Platform,
    pub sort_title: Option<String>,
    pub max_players: Option<u8>,
    pub rating: Option<f32>,
    #[serde(default)]
    pub completed: bool,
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
            platform: Platform::Dos,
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
