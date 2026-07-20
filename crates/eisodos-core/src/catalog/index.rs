#[cfg(test)]
use crate::catalog::game::Platform;
use crate::catalog::{parser::parse_launchbox_xml, Game};
use crate::EisodosError;
use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameIndex {
    games: Vec<Game>,
    #[serde(skip)]
    id_index: HashMap<String, usize>,
    #[serde(skip)]
    title_index: HashMap<String, usize>,
}

#[derive(Debug)]
pub struct SearchResult<'a> {
    pub game: &'a Game,
    pub score: u32,
}

/// Cap on the total bytes bincode may allocate while decoding a cached index.
/// `index.bin` lives under the user's own cache dir, so this is
/// defense-in-depth rather than a hard trust boundary — generous enough for
/// the largest realistic merged catalog (DOS + Win3x + Win9x, ~9,000+ games)
/// with headroom.
const INDEX_DECODE_LIMIT: usize = 512 * 1024 * 1024; // 512 MB

fn index_decode_config() -> impl bincode::config::Config {
    bincode::config::standard().with_limit::<INDEX_DECODE_LIMIT>()
}

impl GameIndex {
    fn build_maps(games: &[Game]) -> (HashMap<String, usize>, HashMap<String, usize>) {
        let mut id_index: HashMap<String, usize> = HashMap::with_capacity(games.len());
        let mut title_index: HashMap<String, usize> = HashMap::with_capacity(games.len());
        for (i, game) in games.iter().enumerate() {
            if let Some(&prev_idx) = id_index.get(&game.id) {
                if let Some(prev_game) = games.get(prev_idx) {
                    tracing::warn!(
                        "Duplicate game ID '{}' shared by '{}' and '{}' — the earlier game \
                         becomes unreachable via find_by_id and both would share one cache dir",
                        game.id,
                        prev_game.title,
                        game.title
                    );
                }
            }
            id_index.insert(game.id.clone(), i);
            title_index.insert(game.title.to_lowercase(), i);
        }
        (id_index, title_index)
    }

    pub fn build_index(games: Vec<Game>) -> Self {
        let (id_index, title_index) = Self::build_maps(&games);
        Self {
            games,
            id_index,
            title_index,
        }
    }

    pub fn load_or_build(source_xml: &Path, cache_path: &Path) -> Result<Self, EisodosError> {
        let should_rebuild = if cache_path.exists() {
            let cache_mtime = fs::metadata(cache_path)?.modified()?;
            let source_mtime = fs::metadata(source_xml)?.modified()?;
            source_mtime > cache_mtime
        } else {
            true
        };

        if !should_rebuild {
            tracing::info!("Loading index from cache: {}", cache_path.display());
            let bytes = fs::read(cache_path)?;
            match bincode::serde::decode_from_slice::<GameIndex, _>(&bytes, index_decode_config()) {
                Ok((mut index, _)) => {
                    let (id_index, title_index) = Self::build_maps(&index.games);
                    index.id_index = id_index;
                    index.title_index = title_index;
                    return Ok(index);
                }
                Err(e) => {
                    tracing::warn!("Cache corrupt, rebuilding from XML: {}", e);
                }
            }
        }

        // Rebuild from source (cache was stale, missing, or corrupt)
        tracing::info!("Building index from XML: {}", source_xml.display());
        let games = parse_launchbox_xml(source_xml)?;
        let index = Self::build_index(games);

        if let Some(parent) = cache_path.parent() {
            fs::create_dir_all(parent)?;
        }

        let encoded = bincode::serde::encode_to_vec(&index, bincode::config::standard())
            .map_err(|e| EisodosError::Index(format!("Failed to encode index: {}", e)))?;
        fs::write(cache_path, encoded)?;

        tracing::info!("Index cached to: {}", cache_path.display());
        Ok(index)
    }

    pub fn search(&self, query: &str) -> Vec<SearchResult<'_>> {
        if query.is_empty() {
            return Vec::new();
        }

        let mut matcher = Matcher::new(Config::DEFAULT);
        let pattern = Pattern::parse(query, CaseMatching::Smart, Normalization::Smart);
        let mut buf = Vec::new();

        let mut results: Vec<SearchResult> = self
            .games
            .iter()
            .filter_map(|game| {
                buf.clear();
                let haystack = Utf32Str::new(&game.title, &mut buf);
                let score = pattern.score(haystack, &mut matcher)?;
                Some(SearchResult { game, score })
            })
            .collect();

        results.sort_by_key(|b| std::cmp::Reverse(b.score));
        results
    }

    pub fn find_by_id(&self, id: &str) -> Option<&Game> {
        self.id_index.get(id).and_then(|&i| self.games.get(i))
    }

    pub fn find_by_title(&self, title: &str) -> Option<&Game> {
        self.title_index
            .get(&title.to_lowercase())
            .and_then(|&i| self.games.get(i))
    }

    pub fn games(&self) -> &[Game] {
        &self.games
    }

    /// Load a previously cached index, returning None if the cache doesn't exist or is corrupt.
    pub fn load_from_cache(cache_path: &Path) -> Option<Self> {
        if !cache_path.exists() {
            return None;
        }
        let bytes = fs::read(cache_path).ok()?;
        let (mut index, _): (GameIndex, _) =
            bincode::serde::decode_from_slice(&bytes, index_decode_config()).ok()?;
        let (id_index, title_index) = Self::build_maps(&index.games);
        index.id_index = id_index;
        index.title_index = title_index;
        Some(index)
    }

    pub fn save_to_cache(&self, path: &Path) -> Result<(), EisodosError> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let encoded = bincode::serde::encode_to_vec(self, bincode::config::standard())
            .map_err(|e| EisodosError::Index(format!("Failed to encode index: {}", e)))?;
        fs::write(path, encoded)?;
        Ok(())
    }

    pub fn load_or_build_multi(
        sources: &[(&Path, &Path)],
        cache_path: &Path,
    ) -> Result<Self, EisodosError> {
        let should_rebuild = if cache_path.exists() {
            let cache_mtime = fs::metadata(cache_path)?.modified()?;
            // Rebuild if ANY source XML is newer than cache
            sources.iter().any(|(xml_path, _)| {
                fs::metadata(xml_path)
                    .and_then(|m| m.modified())
                    .map(|mtime| mtime > cache_mtime)
                    .unwrap_or(true) // Can't read source → rebuild
            })
        } else {
            true
        };

        if !should_rebuild {
            tracing::info!(
                "Loading multi-source index from cache: {}",
                cache_path.display()
            );
            let bytes = fs::read(cache_path)?;
            match bincode::serde::decode_from_slice::<GameIndex, _>(&bytes, index_decode_config()) {
                Ok((mut index, _)) => {
                    let (id_index, title_index) = Self::build_maps(&index.games);
                    index.id_index = id_index;
                    index.title_index = title_index;
                    return Ok(index);
                }
                Err(e) => {
                    tracing::warn!("Cache corrupt, rebuilding from XML: {}", e);
                }
            }
        }

        // Rebuild from source (cache was stale, missing, or corrupt)
        tracing::info!(
            "Building multi-source index from {} XML files",
            sources.len()
        );
        let mut all_games = Vec::new();
        for (xml_path, _) in sources {
            let games = parse_launchbox_xml(xml_path)?;
            tracing::info!("Loaded {} games from {}", games.len(), xml_path.display());
            all_games.extend(games);
        }
        let index = Self::build_index(all_games);

        if let Some(parent) = cache_path.parent() {
            fs::create_dir_all(parent)?;
        }
        let encoded = bincode::serde::encode_to_vec(&index, bincode::config::standard())
            .map_err(|e| EisodosError::Index(format!("Failed to encode index: {}", e)))?;
        fs::write(cache_path, encoded)?;

        tracing::info!("Multi-source index cached to: {}", cache_path.display());
        Ok(index)
    }

    pub fn find_best_match(&self, query: &str) -> Option<&Game> {
        self.find_by_title(query)
            .or_else(|| self.search(query).into_iter().next().map(|r| r.game))
    }

    pub fn into_games(self) -> Vec<Game> {
        self.games
    }

    pub fn indexed_search(&self, query: &str) -> Vec<(usize, u32)> {
        let mut matcher = Matcher::new(Config::DEFAULT);
        self.indexed_search_with(&mut matcher, query)
    }

    /// Same as [`indexed_search`](Self::indexed_search), but reuses a
    /// caller-owned `Matcher` instead of allocating a fresh one per call —
    /// for hot paths (e.g. a TUI's per-keystroke search) where allocating a
    /// matcher on every search is wasteful.
    pub fn indexed_search_with(&self, matcher: &mut Matcher, query: &str) -> Vec<(usize, u32)> {
        if query.is_empty() {
            return (0..self.games.len()).map(|i| (i, 0)).collect();
        }

        let pattern = Pattern::parse(query, CaseMatching::Smart, Normalization::Smart);
        let mut buf = Vec::new();

        let mut results: Vec<(usize, u32)> = self
            .games
            .iter()
            .enumerate()
            .filter_map(|(idx, game)| {
                buf.clear();
                let haystack = Utf32Str::new(&game.title, &mut buf);
                pattern.score(haystack, matcher).map(|score| (idx, score))
            })
            .collect();

        results.sort_by_key(|b| std::cmp::Reverse(b.1));
        results
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::{NamedTempFile, TempDir};

    fn create_test_games() -> Vec<Game> {
        vec![
            Game {
                id: "doom-1".to_string(),
                title: "DOOM".to_string(),
                release_date: Some("1993-12-10".to_string()),
                developer: Some("id Software".to_string()),
                publisher: Some("id Software".to_string()),
                genre: Some("First-Person Shooter".to_string()),
                root_folder: None,
                application_path: None,
                notes: None,
                platform: Platform::Dos,
                sort_title: None,
                max_players: Some(4),
                rating: Some(4.5),
                completed: false,
            },
            Game {
                id: "wolf3d-1".to_string(),
                title: "Wolfenstein 3D".to_string(),
                release_date: Some("1992-05-05".to_string()),
                developer: Some("id Software".to_string()),
                publisher: None,
                genre: Some("First-Person Shooter".to_string()),
                root_folder: None,
                application_path: None,
                notes: None,
                platform: Platform::Dos,
                sort_title: None,
                max_players: None,
                rating: Some(4.2),
                completed: false,
            },
            Game {
                id: "keen-1".to_string(),
                title: "Commander Keen".to_string(),
                release_date: None,
                developer: Some("id Software".to_string()),
                publisher: Some("Apogee".to_string()),
                genre: Some("Platformer".to_string()),
                root_folder: None,
                application_path: None,
                notes: None,
                platform: Platform::Dos,
                sort_title: None,
                max_players: None,
                rating: None,
                completed: false,
            },
            Game {
                id: "prince-1".to_string(),
                title: "Prince of Persia".to_string(),
                release_date: Some("1989-10-03".to_string()),
                developer: Some("Broderbund".to_string()),
                publisher: None,
                genre: Some("Action-Adventure".to_string()),
                root_folder: None,
                application_path: None,
                notes: None,
                platform: Platform::Dos,
                sort_title: None,
                max_players: Some(1),
                rating: None,
                completed: false,
            },
            Game {
                id: "simcity-1".to_string(),
                title: "SimCity".to_string(),
                release_date: Some("1989-01-01".to_string()),
                developer: Some("Maxis".to_string()),
                publisher: Some("Maxis".to_string()),
                genre: Some("Simulation".to_string()),
                root_folder: None,
                application_path: None,
                notes: None,
                platform: Platform::Dos,
                sort_title: None,
                max_players: None,
                rating: Some(4.8),
                completed: true,
            },
        ]
    }

    fn create_test_xml() -> NamedTempFile {
        let xml = r#"<?xml version="1.0"?>
<LaunchBox>
  <Game>
    <ID>doom-1</ID>
    <Title>DOOM</Title>
    <ReleaseDate>1993-12-10</ReleaseDate>
    <Developer>id Software</Developer>
    <Publisher>id Software</Publisher>
    <Genre>First-Person Shooter</Genre>
    <Platform>MS-DOS</Platform>
    <MaxPlayers>4</MaxPlayers>
    <CommunityStarRating>4.5</CommunityStarRating>
  </Game>
  <Game>
    <ID>wolf3d-1</ID>
    <Title>Wolfenstein 3D</Title>
    <Developer>id Software</Developer>
    <Genre>First-Person Shooter</Genre>
    <Platform>MS-DOS</Platform>
    <CommunityStarRating>4.2</CommunityStarRating>
  </Game>
</LaunchBox>"#;

        let mut file = NamedTempFile::new().unwrap();
        file.write_all(xml.as_bytes()).unwrap();
        file.flush().unwrap();
        file
    }

    #[test]
    fn test_build_index() {
        let games = create_test_games();
        let index = GameIndex::build_index(games);

        assert_eq!(index.games().len(), 5);
        assert_eq!(index.games()[0].title, "DOOM");
    }

    #[test]
    fn test_index_round_trip() {
        let games = create_test_games();
        let index = GameIndex::build_index(games);

        let encoded = bincode::serde::encode_to_vec(&index, bincode::config::standard()).unwrap();
        let (decoded, _): (GameIndex, _) =
            bincode::serde::decode_from_slice(&encoded, bincode::config::standard()).unwrap();

        assert_eq!(decoded.games().len(), 5);
        assert_eq!(decoded.games()[0].id, "doom-1");
        assert_eq!(decoded.games()[0].title, "DOOM");
        assert_eq!(decoded.games()[4].title, "SimCity");
    }

    #[test]
    fn test_load_or_build_creates_cache() {
        let temp_dir = TempDir::new().unwrap();
        let xml_file = create_test_xml();
        let cache_path = temp_dir.path().join("index.bin");

        assert!(!cache_path.exists());

        let index = GameIndex::load_or_build(xml_file.path(), &cache_path).unwrap();

        assert!(cache_path.exists());
        assert_eq!(index.games().len(), 2);
    }

    #[test]
    fn test_load_or_build_uses_cache() {
        let temp_dir = TempDir::new().unwrap();
        let xml_file = create_test_xml();
        let cache_path = temp_dir.path().join("index.bin");

        let index1 = GameIndex::load_or_build(xml_file.path(), &cache_path).unwrap();
        let cache_mtime1 = fs::metadata(&cache_path).unwrap().modified().unwrap();

        std::thread::sleep(std::time::Duration::from_millis(10));

        let index2 = GameIndex::load_or_build(xml_file.path(), &cache_path).unwrap();
        let cache_mtime2 = fs::metadata(&cache_path).unwrap().modified().unwrap();

        assert_eq!(index1.games().len(), index2.games().len());
        assert_eq!(cache_mtime1, cache_mtime2);
    }

    #[test]
    fn test_search_basic() {
        let games = create_test_games();
        let index = GameIndex::build_index(games);

        let results = index.search("doom");
        assert!(!results.is_empty());
        assert_eq!(results[0].game.title, "DOOM");
    }

    #[test]
    fn test_search_fuzzy() {
        let games = create_test_games();
        let index = GameIndex::build_index(games);

        let results = index.search("wolfen");
        assert!(!results.is_empty());
        assert_eq!(results[0].game.title, "Wolfenstein 3D");
    }

    #[test]
    fn test_search_sorted_by_score() {
        let games = create_test_games();
        let index = GameIndex::build_index(games);

        let results = index.search("commander");
        assert!(!results.is_empty());
        assert_eq!(results[0].game.title, "Commander Keen");

        if results.len() > 1 {
            for i in 0..results.len() - 1 {
                assert!(results[i].score >= results[i + 1].score);
            }
        }
    }

    #[test]
    fn test_search_empty_query() {
        let games = create_test_games();
        let index = GameIndex::build_index(games);

        let results = index.search("");
        assert!(results.is_empty());
    }

    #[test]
    fn test_search_no_matches() {
        let games = create_test_games();
        let index = GameIndex::build_index(games);

        let results = index.search("xyz123notfound");
        assert!(results.is_empty());
    }

    #[test]
    fn test_find_by_id() {
        let games = create_test_games();
        let index = GameIndex::build_index(games);

        let game = index.find_by_id("doom-1");
        assert!(game.is_some());
        assert_eq!(game.unwrap().title, "DOOM");

        let not_found = index.find_by_id("nonexistent");
        assert!(not_found.is_none());
    }

    #[test]
    fn test_find_by_title_case_insensitive() {
        let games = create_test_games();
        let index = GameIndex::build_index(games);

        let game1 = index.find_by_title("DOOM");
        assert!(game1.is_some());
        assert_eq!(game1.unwrap().id, "doom-1");

        let game2 = index.find_by_title("doom");
        assert!(game2.is_some());
        assert_eq!(game2.unwrap().id, "doom-1");

        let game3 = index.find_by_title("DoOm");
        assert!(game3.is_some());
        assert_eq!(game3.unwrap().id, "doom-1");

        let not_found = index.find_by_title("Nonexistent Game");
        assert!(not_found.is_none());
    }

    #[test]
    fn test_games_accessor() {
        let games = create_test_games();
        let expected_len = games.len();
        let index = GameIndex::build_index(games);

        let all_games = index.games();
        assert_eq!(all_games.len(), expected_len);
        assert_eq!(all_games[0].title, "DOOM");
    }

    #[test]
    fn test_empty_index() {
        let index = GameIndex::build_index(vec![]);
        assert_eq!(index.games().len(), 0);
        assert!(index.search("anything").is_empty());
        assert!(index.find_by_id("any").is_none());
        assert!(index.find_by_title("any").is_none());
    }

    #[test]
    fn test_duplicate_id_last_wins_and_both_games_retained() {
        let mut games = create_test_games();
        // Give a second game the same ID as the first ("doom-1") — simulates
        // a GUID collision across merged collections (finding 5.2).
        games[1].id = games[0].id.clone();

        let index = GameIndex::build_index(games);

        // Both entries are still present in the flat list...
        assert_eq!(index.games().len(), 5);
        // ...but find_by_id resolves to whichever game was inserted last.
        let found = index.find_by_id("doom-1").unwrap();
        assert_eq!(found.title, "Wolfenstein 3D");
    }

    #[test]
    fn test_indexed_search_with_reuses_external_matcher() {
        let games = create_test_games();
        let index = GameIndex::build_index(games);
        let mut matcher = Matcher::new(Config::DEFAULT);

        let results = index.indexed_search_with(&mut matcher, "doom");
        assert!(!results.is_empty());
        assert_eq!(index.games()[results[0].0].title, "DOOM");

        // The same matcher instance can be reused across successive searches.
        let results2 = index.indexed_search_with(&mut matcher, "wolfen");
        assert!(!results2.is_empty());
        assert_eq!(index.games()[results2[0].0].title, "Wolfenstein 3D");
    }

    #[test]
    fn test_indexed_search_with_empty_query_matches_indexed_search() {
        let games = create_test_games();
        let index = GameIndex::build_index(games);
        let mut matcher = Matcher::new(Config::DEFAULT);

        assert_eq!(
            index.indexed_search(""),
            index.indexed_search_with(&mut matcher, "")
        );
    }

    #[test]
    fn test_indexed_search_matches_indexed_search_with() {
        let games = create_test_games();
        let index = GameIndex::build_index(games);
        let mut matcher = Matcher::new(Config::DEFAULT);

        assert_eq!(
            index.indexed_search("commander"),
            index.indexed_search_with(&mut matcher, "commander")
        );
    }

    #[test]
    fn test_load_or_build_multi_merges_sources() {
        let temp_dir = TempDir::new().unwrap();

        let dos_xml = r#"<?xml version="1.0"?>
<LaunchBox>
  <Game>
    <ID>dos-game-1</ID>
    <Title>DOOM</Title>
    <Platform>MS-DOS</Platform>
  </Game>
</LaunchBox>"#;

        let win3x_xml = r#"<?xml version="1.0"?>
<LaunchBox>
  <Game>
    <ID>win3x-game-1</ID>
    <Title>Minesweeper</Title>
    <Platform>Windows 3x</Platform>
  </Game>
</LaunchBox>"#;

        let dos_file = temp_dir.path().join("dos.xml");
        let win3x_file = temp_dir.path().join("win3x.xml");
        fs::write(&dos_file, dos_xml).unwrap();
        fs::write(&win3x_file, win3x_xml).unwrap();

        let cache_path = temp_dir.path().join("index.bin");

        let sources: Vec<(&Path, &Path)> = vec![
            (dos_file.as_path(), dos_file.as_path()),
            (win3x_file.as_path(), win3x_file.as_path()),
        ];

        let index = GameIndex::load_or_build_multi(&sources, &cache_path).unwrap();

        assert_eq!(index.games().len(), 2);
        assert!(index.find_by_id("dos-game-1").is_some());
        assert!(index.find_by_id("win3x-game-1").is_some());
        assert_eq!(
            index.find_by_id("dos-game-1").unwrap().platform,
            Platform::Dos
        );
        assert_eq!(
            index.find_by_id("win3x-game-1").unwrap().platform,
            Platform::Win3x
        );

        // Verify cache was created
        assert!(cache_path.exists());
    }

    #[test]
    fn test_load_or_build_multi_invalidates_on_any_source_change() {
        let temp_dir = TempDir::new().unwrap();

        let dos_xml = r#"<?xml version="1.0"?>
<LaunchBox>
  <Game><ID>dos-1</ID><Title>Game A</Title></Game>
</LaunchBox>"#;

        let win3x_xml = r#"<?xml version="1.0"?>
<LaunchBox>
  <Game><ID>win3x-1</ID><Title>Game B</Title></Game>
</LaunchBox>"#;

        let dos_file = temp_dir.path().join("dos.xml");
        let win3x_file = temp_dir.path().join("win3x.xml");
        fs::write(&dos_file, dos_xml).unwrap();
        fs::write(&win3x_file, win3x_xml).unwrap();

        let cache_path = temp_dir.path().join("index.bin");
        let sources: Vec<(&Path, &Path)> = vec![
            (dos_file.as_path(), dos_file.as_path()),
            (win3x_file.as_path(), win3x_file.as_path()),
        ];

        // Build initial
        let index1 = GameIndex::load_or_build_multi(&sources, &cache_path).unwrap();
        assert_eq!(index1.games().len(), 2);

        // Wait a bit and update one source
        std::thread::sleep(std::time::Duration::from_millis(50));
        let updated_win3x = r#"<?xml version="1.0"?>
<LaunchBox>
  <Game><ID>win3x-1</ID><Title>Game B</Title></Game>
  <Game><ID>win3x-2</ID><Title>Game C</Title></Game>
</LaunchBox>"#;
        fs::write(&win3x_file, updated_win3x).unwrap();

        // Should rebuild and have 3 games now
        let index2 = GameIndex::load_or_build_multi(&sources, &cache_path).unwrap();
        assert_eq!(index2.games().len(), 3);
    }

    #[test]
    fn test_load_or_build_recovers_from_corrupt_cache() {
        let temp_dir = TempDir::new().unwrap();
        let xml_file = create_test_xml();
        let cache_path = temp_dir.path().join("index.bin");

        // Step 1: build the index — this creates a valid cache on disk
        let index1 = GameIndex::load_or_build(xml_file.path(), &cache_path).unwrap();
        assert_eq!(index1.games().len(), 2);
        assert!(cache_path.exists());

        // Step 2: corrupt the cache by overwriting it with garbage bytes
        fs::write(&cache_path, b"this is not valid bincode garbage!!!").unwrap();

        // Step 3: load_or_build must succeed by falling back to the source XML
        let index2 = GameIndex::load_or_build(xml_file.path(), &cache_path).unwrap();

        // Step 4: the rebuilt index must contain the correct games
        assert_eq!(index2.games().len(), 2);
        assert!(index2.find_by_id("doom-1").is_some());
        assert_eq!(index2.find_by_id("doom-1").unwrap().title, "DOOM");
        assert!(index2.find_by_id("wolf3d-1").is_some());

        // Step 5: the cache must have been refreshed with a valid encoding
        let bytes = fs::read(&cache_path).unwrap();
        let decode_result =
            bincode::serde::decode_from_slice::<GameIndex, _>(&bytes, bincode::config::standard());
        assert!(decode_result.is_ok(), "Cache should be valid after rebuild");
    }
}
