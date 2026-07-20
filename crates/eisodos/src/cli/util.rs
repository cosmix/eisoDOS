use std::borrow::Cow;
use std::io::{self, Write};

use anyhow::{Context, Result};
use eisodos_core::catalog::{Game, GameIndex};
use eisodos_core::EisodosConfig;

use super::PlatformFilter;

pub const SEPARATOR: &str =
    "======================================================================";

/// Loads the game index, with a consistent error message across every
/// subcommand that needs it (`list`/`run`/`info`/`scan`) — avoids the
/// `config.load_index().context(...)` boilerplate drifting per call site.
pub fn load_index(config: &EisodosConfig) -> Result<GameIndex> {
    config.load_index().context("Failed to load game index")
}

/// Finds the best match for `query`, filtered by `platform`.
///
/// Unlike `GameIndex::find_best_match(query).filter(...)`, this filters
/// candidates by platform *before* ranking rather than after: DOS titles
/// (~7,600) vastly outnumber Win3x/Win9x (~1,140/~635), so ranking across the
/// whole index first and only then checking the single winner's platform
/// would report "not found" whenever the best cross-platform match happens to
/// be a DOS title, even when a good in-platform match exists further down.
/// Shared by `run` and `info` so both apply the same platform-first ordering.
pub fn find_best_match_for_platform<'a>(
    index: &'a GameIndex,
    query: &str,
    platform: PlatformFilter,
) -> Option<&'a Game> {
    if matches!(platform, PlatformFilter::All) {
        return index.find_best_match(query);
    }

    // Exact title match, only if it's on the requested platform. The title
    // index holds one entry per lowercase title, so an exact match on the
    // wrong platform doesn't rule out an in-platform fuzzy match below.
    if let Some(exact) = index.find_by_title(query) {
        if platform.matches(exact.platform) {
            return Some(exact);
        }
    }

    index
        .search(query)
        .into_iter()
        .find(|r| platform.matches(r.game.platform))
        .map(|r| r.game)
}

/// Prompts the user with `{prompt} [y/N]: ` and returns whether they answered
/// yes (case-insensitively, accepting `y` or `yes`).
pub fn confirm(prompt: &str) -> anyhow::Result<bool> {
    print!("{} [y/N]: ", prompt);
    io::stdout().flush()?;

    let mut input = String::new();
    io::stdin().read_line(&mut input)?;

    let answer = input.trim();
    Ok(answer.eq_ignore_ascii_case("y") || answer.eq_ignore_ascii_case("yes"))
}

pub fn truncate(s: &str, max_len: usize) -> Cow<'_, str> {
    if max_len < 4 {
        let truncated: String = s.chars().take(max_len).collect();
        return Cow::Owned(truncated);
    }
    if s.chars().count() <= max_len {
        Cow::Borrowed(s)
    } else {
        let truncated: String = s.chars().take(max_len - 3).collect();
        Cow::Owned(format!("{}...", truncated))
    }
}

pub fn format_bytes(bytes: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = KB * 1024;
    const GB: u64 = MB * 1024;

    if bytes >= GB {
        format!("{:.2} GB", bytes as f64 / GB as f64)
    } else if bytes >= MB {
        format!("{:.2} MB", bytes as f64 / MB as f64)
    } else if bytes >= KB {
        format!("{:.2} KB", bytes as f64 / KB as f64)
    } else {
        format!("{} B", bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eisodos_core::Platform;

    fn game(title: &str, platform: Platform) -> Game {
        Game {
            title: title.to_string(),
            platform,
            ..Default::default()
        }
    }

    /// Finding 3.3 regression: DOS titles vastly outnumber Win3x/Win9x, so a
    /// query whose single best cross-platform match is a DOS title must still
    /// find a good in-platform match further down the ranked results, rather
    /// than reporting "not found".
    #[test]
    fn test_find_best_match_for_platform_finds_lower_ranked_in_platform_match() {
        let index = GameIndex::build_index(vec![
            game("Zoo Tycoon", Platform::Dos),
            game("Zoo World", Platform::Win9x),
        ]);

        let win9x_match =
            find_best_match_for_platform(&index, "zoo", PlatformFilter::Win9x).unwrap();
        assert_eq!(win9x_match.title, "Zoo World");

        let dos_match = find_best_match_for_platform(&index, "zoo", PlatformFilter::Dos).unwrap();
        assert_eq!(dos_match.title, "Zoo Tycoon");
    }

    #[test]
    fn test_find_best_match_for_platform_all_matches_find_best_match() {
        let index = GameIndex::build_index(vec![
            game("Zoo Tycoon", Platform::Dos),
            game("Zoo World", Platform::Win9x),
        ]);

        let filtered = find_best_match_for_platform(&index, "zoo", PlatformFilter::All);
        let unfiltered = index.find_best_match("zoo");
        assert_eq!(filtered.map(|g| &g.title), unfiltered.map(|g| &g.title));
    }

    #[test]
    fn test_find_best_match_for_platform_wrong_platform_only_returns_none() {
        let index = GameIndex::build_index(vec![game("Zoo Tycoon", Platform::Dos)]);

        assert!(find_best_match_for_platform(&index, "zoo", PlatformFilter::Win9x).is_none());
    }

    /// An exact title match on the wrong platform must not shadow an
    /// in-platform fuzzy match: the title index holds only one entry per
    /// lowercase title, so a shared title across platforms means
    /// `find_by_title` can return the "wrong" platform's game even though a
    /// same-titled game exists on the requested platform.
    #[test]
    fn test_find_best_match_for_platform_falls_back_when_exact_title_is_wrong_platform() {
        let index = GameIndex::build_index(vec![
            game("SimCity", Platform::Dos),
            game("SimCity", Platform::Win3x),
        ]);

        let dos_match =
            find_best_match_for_platform(&index, "SimCity", PlatformFilter::Dos).unwrap();
        assert_eq!(dos_match.platform, Platform::Dos);
    }
}
