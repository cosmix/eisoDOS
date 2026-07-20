use crate::catalog::game::Platform;
use crate::catalog::Game;
use crate::EisodosError;
use quick_xml::de::from_reader;
use serde::Deserialize;
use std::fs;
use std::io::Cursor;
use std::path::Path;

/// Represents a single child element inside `<LaunchBox>`.
/// Using `$value` + enum allows interleaved element types (e.g. `<Game>` and
/// `<AlternateName>`) without triggering "duplicate field" errors.
#[derive(Debug, Deserialize)]
enum LaunchBoxItem {
    Game(Box<GameXml>),
    #[serde(other)]
    Other,
}

#[derive(Debug, Deserialize)]
#[serde(rename = "LaunchBox")]
struct LaunchBoxXml {
    #[serde(rename = "$value", default)]
    items: Vec<LaunchBoxItem>,
}

#[derive(Debug, Deserialize)]
struct GameXml {
    #[serde(rename = "ID")]
    id: Option<String>,
    #[serde(rename = "Title")]
    title: Option<String>,
    #[serde(rename = "ReleaseDate")]
    release_date: Option<String>,
    #[serde(rename = "Developer")]
    developer: Option<String>,
    #[serde(rename = "Publisher")]
    publisher: Option<String>,
    #[serde(rename = "Genre")]
    genre: Option<String>,
    #[serde(rename = "RootFolder")]
    root_folder: Option<String>,
    #[serde(rename = "ApplicationPath")]
    application_path: Option<String>,
    #[serde(rename = "Notes")]
    notes: Option<String>,
    #[serde(rename = "Platform")]
    platform: Option<String>,
    #[serde(rename = "SortTitle")]
    sort_title: Option<String>,
    #[serde(rename = "MaxPlayers")]
    max_players: Option<String>,
    #[serde(rename = "CommunityStarRating")]
    rating: Option<String>,
    #[serde(rename = "Completed")]
    completed: Option<bool>,
}

/// Returns true if `value` — a relative path using either `/` or `\`
/// separators, as LaunchBox XML ships them (e.g.
/// `eXo\eXoDOS\!dos\captlsm\Capitalism (1995).bat`) — could escape a base
/// directory it's later joined onto: null bytes, `..` traversal components,
/// a leading `/` (also catches UNC paths like `\\server\share`, which
/// normalize to `//server/share`), or a Windows drive-letter prefix.
/// Backslashes and subdirectories on their own are legitimate and allowed.
fn is_unsafe_relative_path(value: &str) -> bool {
    if value.contains('\0') {
        return true;
    }

    let normalized = value.replace('\\', "/");
    let has_windows_drive_prefix = normalized.len() >= 2
        && normalized.as_bytes()[1] == b':'
        && normalized.as_bytes()[0].is_ascii_alphabetic();
    let is_rooted = normalized.starts_with('/');
    let has_traversal = value.split(['/', '\\']).any(|c| c == "..");

    has_traversal || is_rooted || has_windows_drive_prefix
}

impl TryFrom<GameXml> for Game {
    type Error = &'static str;

    fn try_from(xml: GameXml) -> Result<Self, Self::Error> {
        let id = xml.id.ok_or("Game missing required ID field")?;
        let title = xml.title.ok_or("Game missing required Title field")?;

        // Validate game ID doesn't contain path traversal characters
        if id.contains('/') || id.contains('\\') || id.contains("..") || id.contains('\0') {
            return Err("Game ID contains invalid path characters");
        }

        if let Some(ref folder) = xml.root_folder {
            if is_unsafe_relative_path(folder) {
                return Err("Game root_folder contains path traversal");
            }
        }

        if let Some(ref app_path) = xml.application_path {
            if is_unsafe_relative_path(app_path) {
                return Err("Game application_path contains path traversal");
            }
        }

        Ok(Game {
            id,
            title,
            release_date: xml.release_date,
            developer: xml.developer,
            publisher: xml.publisher,
            genre: xml.genre,
            root_folder: xml.root_folder,
            application_path: xml.application_path,
            notes: xml.notes,
            platform: xml
                .platform
                .as_deref()
                .map(Platform::from_xml_str)
                .unwrap_or(Platform::Dos),
            sort_title: xml.sort_title,
            max_players: xml.max_players.and_then(|s| s.parse::<u8>().ok()),
            rating: xml.rating.and_then(|s| s.parse::<f32>().ok()),
            completed: xml.completed.unwrap_or(false),
        })
    }
}

pub fn parse_launchbox_xml(path: &Path) -> Result<Vec<Game>, EisodosError> {
    let content = fs::read_to_string(path)?;

    // Some XML files (e.g. eXoWin9x metadata) are "merge fragments" with no
    // <?xml?> declaration and no <LaunchBox> root — they start directly with
    // <Game> elements.  Wrap them so the deserializer sees a valid document.
    let owned;
    let xml = if content.contains("<LaunchBox") {
        &content
    } else {
        owned = format!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<LaunchBox>\n{content}\n</LaunchBox>"
        );
        &owned
    };

    let launchbox: LaunchBoxXml = from_reader(Cursor::new(xml.as_bytes()))?;

    let mut games = Vec::new();
    let game_xmls = launchbox.items.into_iter().filter_map(|item| match item {
        LaunchBoxItem::Game(g) => Some(*g),
        _ => None,
    });
    for (idx, game_xml) in game_xmls.enumerate() {
        match Game::try_from(game_xml) {
            Ok(game) => games.push(game),
            Err(err) => {
                tracing::warn!("Skipping malformed game at index {}: {}", idx, err);
            }
        }
    }

    Ok(games)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::NamedTempFile;

    const SAMPLE_XML: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<LaunchBox>
  <Game>
    <ID>abc-123</ID>
    <Title>DOOM</Title>
    <ReleaseDate>1993-12-10T00:00:00-08:00</ReleaseDate>
    <Developer>id Software</Developer>
    <Publisher>id Software</Publisher>
    <Genre>First-Person Shooter</Genre>
    <RootFolder>DOOM</RootFolder>
    <ApplicationPath>./eXo/eXoDOS/!dos/DOOM/dosbox.conf</ApplicationPath>
    <Notes>Classic FPS</Notes>
    <Platform>MS-DOS</Platform>
    <SortTitle>DOOM</SortTitle>
    <MaxPlayers>4</MaxPlayers>
    <CommunityStarRating>4.5</CommunityStarRating>
    <Completed>false</Completed>
  </Game>
  <Game>
    <ID>def-456</ID>
    <Title>Wolfenstein 3D</Title>
    <ReleaseDate>1992-05-05T00:00:00-08:00</ReleaseDate>
    <Developer>id Software</Developer>
    <Genre>First-Person Shooter</Genre>
    <Platform>MS-DOS</Platform>
    <CommunityStarRating>4.2</CommunityStarRating>
  </Game>
  <Game>
    <ID>ghi-789</ID>
    <Title>Commander Keen</Title>
    <Developer>id Software</Developer>
    <Publisher>Apogee</Publisher>
    <Genre>Platformer</Genre>
  </Game>
  <Game>
    <ID>jkl-012</ID>
    <Title>Prince of Persia</Title>
    <ReleaseDate>1989-10-03T00:00:00-08:00</ReleaseDate>
    <Developer>Broderbund</Developer>
    <Genre>Action-Adventure</Genre>
    <MaxPlayers>1</MaxPlayers>
  </Game>
  <Game>
    <ID>mno-345</ID>
    <Title>SimCity</Title>
    <ReleaseDate>1989-01-01T00:00:00-08:00</ReleaseDate>
    <Developer>Maxis</Developer>
    <Publisher>Maxis</Publisher>
    <Genre>Simulation</Genre>
    <CommunityStarRating>4.8</CommunityStarRating>
    <Completed>true</Completed>
  </Game>
</LaunchBox>"#;

    fn create_temp_xml(content: &str) -> NamedTempFile {
        let mut file = NamedTempFile::new().unwrap();
        file.write_all(content.as_bytes()).unwrap();
        file.flush().unwrap();
        file
    }

    #[test]
    fn test_parse_valid_xml() {
        let file = create_temp_xml(SAMPLE_XML);
        let games = parse_launchbox_xml(file.path()).unwrap();

        assert_eq!(games.len(), 5);

        assert_eq!(games[0].id, "abc-123");
        assert_eq!(games[0].title, "DOOM");
        assert_eq!(games[0].developer, Some("id Software".to_string()));
        assert_eq!(games[0].max_players, Some(4));
        assert_eq!(games[0].rating, Some(4.5));
        assert!(!games[0].completed);

        assert_eq!(games[1].id, "def-456");
        assert_eq!(games[1].title, "Wolfenstein 3D");
        assert_eq!(games[1].publisher, None);
        assert_eq!(games[1].rating, Some(4.2));

        assert_eq!(games[2].id, "ghi-789");
        assert_eq!(games[2].title, "Commander Keen");
        assert_eq!(games[2].platform, Platform::Dos);

        assert_eq!(games[4].id, "mno-345");
        assert!(games[4].completed);
    }

    #[test]
    fn test_parse_missing_optional_fields() {
        let xml = r#"<?xml version="1.0"?>
<LaunchBox>
  <Game>
    <ID>test-001</ID>
    <Title>Minimal Game</Title>
  </Game>
</LaunchBox>"#;

        let file = create_temp_xml(xml);
        let games = parse_launchbox_xml(file.path()).unwrap();

        assert_eq!(games.len(), 1);
        assert_eq!(games[0].id, "test-001");
        assert_eq!(games[0].title, "Minimal Game");
        assert_eq!(games[0].developer, None);
        assert_eq!(games[0].rating, None);
        assert!(!games[0].completed);
    }

    #[test]
    fn test_parse_malformed_entries() {
        let xml = r#"<?xml version="1.0"?>
<LaunchBox>
  <Game>
    <ID>valid-001</ID>
    <Title>Valid Game</Title>
  </Game>
  <Game>
    <Title>Missing ID</Title>
  </Game>
  <Game>
    <ID>missing-title</ID>
  </Game>
  <Game>
    <ID>valid-002</ID>
    <Title>Another Valid Game</Title>
  </Game>
</LaunchBox>"#;

        let file = create_temp_xml(xml);
        let games = parse_launchbox_xml(file.path()).unwrap();

        assert_eq!(games.len(), 2);
        assert_eq!(games[0].id, "valid-001");
        assert_eq!(games[1].id, "valid-002");
    }

    #[test]
    fn test_parse_empty_launchbox() {
        let xml = r#"<?xml version="1.0"?>
<LaunchBox>
</LaunchBox>"#;

        let file = create_temp_xml(xml);
        let games = parse_launchbox_xml(file.path()).unwrap();

        assert_eq!(games.len(), 0);
    }

    #[test]
    fn test_parse_invalid_xml() {
        let xml = r#"<?xml version="1.0"?>
<LaunchBox>
  <Game>
    <ID>broken
  </Game>
</LaunchBox>"#;

        let file = create_temp_xml(xml);
        let result = parse_launchbox_xml(file.path());

        assert!(result.is_err());
    }

    #[test]
    fn test_parse_nonexistent_file() {
        let result = parse_launchbox_xml(Path::new("/nonexistent/path.xml"));
        assert!(result.is_err());
    }

    #[test]
    fn test_parse_numeric_edge_cases() {
        let xml = r#"<?xml version="1.0"?>
<LaunchBox>
  <Game>
    <ID>edge-001</ID>
    <Title>Edge Cases</Title>
    <MaxPlayers>255</MaxPlayers>
    <CommunityStarRating>5.0</CommunityStarRating>
  </Game>
  <Game>
    <ID>edge-002</ID>
    <Title>Zero Rating</Title>
    <CommunityStarRating>0.0</CommunityStarRating>
  </Game>
</LaunchBox>"#;

        let file = create_temp_xml(xml);
        let games = parse_launchbox_xml(file.path()).unwrap();

        assert_eq!(games.len(), 2);
        assert_eq!(games[0].max_players, Some(255));
        assert_eq!(games[0].rating, Some(5.0));
        assert_eq!(games[1].rating, Some(0.0));
    }

    #[test]
    fn test_game_id_rejects_path_traversal() {
        let xml = r#"<?xml version="1.0"?>
<LaunchBox>
  <Game>
    <ID>../../../etc/passwd</ID>
    <Title>Evil Game</Title>
  </Game>
  <Game>
    <ID>valid-game</ID>
    <Title>Good Game</Title>
  </Game>
</LaunchBox>"#;

        let file = create_temp_xml(xml);
        let games = parse_launchbox_xml(file.path()).unwrap();
        // Only the valid game should be parsed
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].id, "valid-game");
    }

    #[test]
    fn test_game_id_rejects_null_bytes() {
        let xml = "<?xml version=\"1.0\"?>\n<LaunchBox>\n  <Game>\n    <ID>game\0evil</ID>\n    <Title>Null Game</Title>\n  </Game>\n</LaunchBox>";

        let file = create_temp_xml(xml);
        let games = parse_launchbox_xml(file.path()).unwrap();
        assert_eq!(games.len(), 0);
    }

    #[test]
    fn test_root_folder_rejects_traversal() {
        let xml = r#"<?xml version="1.0"?>
<LaunchBox>
  <Game>
    <ID>game1</ID>
    <Title>Traversal Game</Title>
    <RootFolder>foo/../../../etc</RootFolder>
  </Game>
  <Game>
    <ID>game2</ID>
    <Title>Normal Game</Title>
    <RootFolder>normal/path</RootFolder>
  </Game>
</LaunchBox>"#;

        let file = create_temp_xml(xml);
        let games = parse_launchbox_xml(file.path()).unwrap();
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].id, "game2");
    }

    #[test]
    fn test_root_folder_rejects_absolute_path() {
        let xml = r#"<?xml version="1.0"?>
<LaunchBox>
  <Game>
    <ID>game1</ID>
    <Title>Absolute Path Game</Title>
    <RootFolder>/var/tmp/game</RootFolder>
  </Game>
  <Game>
    <ID>game2</ID>
    <Title>Normal Game</Title>
    <RootFolder>normal/path</RootFolder>
  </Game>
</LaunchBox>"#;

        let file = create_temp_xml(xml);
        let games = parse_launchbox_xml(file.path()).unwrap();
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].id, "game2");
    }

    #[test]
    fn test_root_folder_rejects_windows_drive_path() {
        let xml = r#"<?xml version="1.0"?>
<LaunchBox>
  <Game>
    <ID>game1</ID>
    <Title>Drive Path Game</Title>
    <RootFolder>C:\Games\Dangerous</RootFolder>
  </Game>
  <Game>
    <ID>game2</ID>
    <Title>Normal Game</Title>
    <RootFolder>normal/path</RootFolder>
  </Game>
</LaunchBox>"#;

        let file = create_temp_xml(xml);
        let games = parse_launchbox_xml(file.path()).unwrap();
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].id, "game2");
    }

    #[test]
    fn test_application_path_allows_backslash_relative_path() {
        // Legitimate LaunchBox paths are backslash-separated and multi-level,
        // e.g. eXo\eXoDOS\!dos\captlsm\Capitalism (1995).bat — these must not
        // be rejected by the traversal check.
        let xml = r#"<?xml version="1.0"?>
<LaunchBox>
  <Game>
    <ID>game1</ID>
    <Title>Capitalism</Title>
    <ApplicationPath>eXo\eXoDOS\!dos\captlsm\Capitalism (1995).bat</ApplicationPath>
  </Game>
</LaunchBox>"#;

        let file = create_temp_xml(xml);
        let games = parse_launchbox_xml(file.path()).unwrap();
        assert_eq!(games.len(), 1);
        assert_eq!(
            games[0].application_path,
            Some(r"eXo\eXoDOS\!dos\captlsm\Capitalism (1995).bat".to_string())
        );
    }

    #[test]
    fn test_application_path_rejects_traversal() {
        let xml = r#"<?xml version="1.0"?>
<LaunchBox>
  <Game>
    <ID>game1</ID>
    <Title>Traversal Game</Title>
    <ApplicationPath>eXo\eXoDOS\!dos\..\..\..\etc\passwd</ApplicationPath>
  </Game>
  <Game>
    <ID>game2</ID>
    <Title>Normal Game</Title>
    <ApplicationPath>eXo\eXoDOS\!dos\normal\normal.bat</ApplicationPath>
  </Game>
</LaunchBox>"#;

        let file = create_temp_xml(xml);
        let games = parse_launchbox_xml(file.path()).unwrap();
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].id, "game2");
    }

    #[test]
    fn test_application_path_rejects_absolute_path() {
        let xml = r#"<?xml version="1.0"?>
<LaunchBox>
  <Game>
    <ID>game1</ID>
    <Title>Absolute Path Game</Title>
    <ApplicationPath>/etc/passwd</ApplicationPath>
  </Game>
  <Game>
    <ID>game2</ID>
    <Title>Normal Game</Title>
    <ApplicationPath>eXo\eXoDOS\!dos\normal\normal.bat</ApplicationPath>
  </Game>
</LaunchBox>"#;

        let file = create_temp_xml(xml);
        let games = parse_launchbox_xml(file.path()).unwrap();
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].id, "game2");
    }

    #[test]
    fn test_application_path_rejects_windows_drive_path() {
        let xml = r#"<?xml version="1.0"?>
<LaunchBox>
  <Game>
    <ID>game1</ID>
    <Title>Drive Path Game</Title>
    <ApplicationPath>C:\Windows\System32\evil.exe</ApplicationPath>
  </Game>
  <Game>
    <ID>game2</ID>
    <Title>Normal Game</Title>
    <ApplicationPath>eXo\eXoDOS\!dos\normal\normal.bat</ApplicationPath>
  </Game>
</LaunchBox>"#;

        let file = create_temp_xml(xml);
        let games = parse_launchbox_xml(file.path()).unwrap();
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].id, "game2");
    }

    #[test]
    fn test_application_path_rejects_unc_path() {
        let xml = r#"<?xml version="1.0"?>
<LaunchBox>
  <Game>
    <ID>game1</ID>
    <Title>UNC Path Game</Title>
    <ApplicationPath>\\evilserver\share\payload.exe</ApplicationPath>
  </Game>
  <Game>
    <ID>game2</ID>
    <Title>Normal Game</Title>
    <ApplicationPath>eXo\eXoDOS\!dos\normal\normal.bat</ApplicationPath>
  </Game>
</LaunchBox>"#;

        let file = create_temp_xml(xml);
        let games = parse_launchbox_xml(file.path()).unwrap();
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].id, "game2");
    }

    #[test]
    fn test_application_path_rejects_null_bytes() {
        let xml = "<?xml version=\"1.0\"?>\n<LaunchBox>\n  <Game>\n    <ID>game1</ID>\n    <Title>Null Game</Title>\n    <ApplicationPath>eXo\\eXoDOS\\!dos\\evil\0.bat</ApplicationPath>\n  </Game>\n</LaunchBox>";

        let file = create_temp_xml(xml);
        let games = parse_launchbox_xml(file.path()).unwrap();
        assert_eq!(games.len(), 0);
    }

    #[test]
    fn test_parse_malformed_numeric_values() {
        let xml = r#"<?xml version="1.0"?>
<LaunchBox>
  <Game>
    <ID>bad-rating</ID>
    <Title>Bad Rating Game</Title>
    <MaxPlayers>not-a-number</MaxPlayers>
    <CommunityStarRating>not-a-number</CommunityStarRating>
  </Game>
  <Game>
    <ID>good-001</ID>
    <Title>Good Game</Title>
    <MaxPlayers>2</MaxPlayers>
    <CommunityStarRating>4.0</CommunityStarRating>
  </Game>
</LaunchBox>"#;

        let file = create_temp_xml(xml);
        let games = parse_launchbox_xml(file.path()).unwrap();

        // Both games should be parsed; malformed numerics fall back to None
        assert_eq!(games.len(), 2);

        assert_eq!(games[0].id, "bad-rating");
        assert_eq!(games[0].max_players, None);
        assert_eq!(games[0].rating, None);

        assert_eq!(games[1].id, "good-001");
        assert_eq!(games[1].max_players, Some(2));
        assert_eq!(games[1].rating, Some(4.0));
    }

    #[test]
    fn test_parse_rootless_xml_fragment() {
        // Simulates eXoWin9x metadata: no <?xml?> declaration, no <LaunchBox>
        // root, and <AlternateName> elements mixed in with <Game> elements.
        let xml = r#"<Game>
    <ID>win9x-001</ID>
    <Title>Age of Empires</Title>
    <Platform>Windows 9x</Platform>
  </Game>
  <AlternateName>
    <GameID>win9x-001</GameID>
    <AlternateName>AoE</AlternateName>
  </AlternateName>
  <Game>
    <ID>win9x-002</ID>
    <Title>StarCraft</Title>
    <Platform>Windows 9x</Platform>
  </Game>"#;

        let file = create_temp_xml(xml);
        let games = parse_launchbox_xml(file.path()).unwrap();

        assert_eq!(games.len(), 2);
        assert_eq!(games[0].id, "win9x-001");
        assert_eq!(games[0].title, "Age of Empires");
        assert_eq!(games[1].id, "win9x-002");
        assert_eq!(games[1].title, "StarCraft");
    }
}
