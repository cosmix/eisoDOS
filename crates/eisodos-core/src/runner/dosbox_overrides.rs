use std::collections::{BTreeMap, HashSet};
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use crate::path_sanitizer;
use crate::EisodosError;

/// Parsed DOSBox INI configuration with section-based key-value storage
/// and separate autoexec line tracking.
#[derive(Debug, Clone, Default)]
pub struct DosboxIni {
    sections: BTreeMap<String, BTreeMap<String, String>>,
    autoexec_lines: Vec<String>,
}

impl DosboxIni {
    /// Parse DOSBox conf format into structured representation.
    ///
    /// Section names are stored lowercased for case-insensitive matching.
    /// Lines under [autoexec] are stored verbatim in autoexec_lines.
    /// Other lines split on '=' for key-value pairs.
    /// Comments (#) and blank lines are skipped.
    pub fn parse(content: &str) -> Self {
        let mut sections = BTreeMap::new();
        let mut autoexec_lines = Vec::new();
        let mut current_section = String::new();
        let mut in_autoexec = false;

        for line in content.lines() {
            let trimmed = line.trim();

            if trimmed.is_empty() {
                continue;
            }

            if trimmed.starts_with('#') {
                continue;
            }

            if trimmed.starts_with('[') && trimmed.ends_with(']') {
                let section = trimmed[1..trimmed.len() - 1].to_lowercase();
                in_autoexec = section == "autoexec";
                current_section = section;
                continue;
            }

            if in_autoexec {
                autoexec_lines.push(line.to_string());
            } else if let Some((key, value)) = trimmed.split_once('=') {
                sections
                    .entry(current_section.clone())
                    .or_insert_with(BTreeMap::new)
                    .insert(key.trim().to_string(), value.trim().to_string());
            }
        }

        Self {
            sections,
            autoexec_lines,
        }
    }

    /// Serialize back to DOSBox conf format.
    ///
    /// Emits [section] headers followed by key=value lines,
    /// then [autoexec] section with stored lines if any.
    fn format_to_string(&self) -> String {
        let mut result = String::new();

        for (section, keys) in &self.sections {
            if section == "autoexec" {
                continue;
            }
            if !keys.is_empty() {
                result.push_str(&format!("[{}]\n", section));
                for (key, value) in keys {
                    result.push_str(&format!("{}={}\n", key, value));
                }
                result.push('\n');
            }
        }

        if !self.autoexec_lines.is_empty() {
            result.push_str("[autoexec]\n");
            for line in &self.autoexec_lines {
                result.push_str(line);
                result.push('\n');
            }
        }

        result
    }

    /// Case-insensitive section and key lookup.
    pub fn get(&self, section: &str, key: &str) -> Option<&str> {
        let section_lower = section.to_lowercase();
        let key_lower = key.to_lowercase();

        self.sections.get(&section_lower).and_then(|keys| {
            keys.iter()
                .find(|(k, _)| k.to_lowercase() == key_lower)
                .map(|(_, v)| v.as_str())
        })
    }

    /// Set a value for a section and key, creating section if needed.
    ///
    /// Section name is stored lowercased. Key name preserves original case
    /// but replaces existing keys matched case-insensitively.
    pub fn set(&mut self, section: &str, key: &str, value: String) {
        let section_lower = section.to_lowercase();
        let key_lower = key.to_lowercase();

        let keys = self.sections.entry(section_lower).or_default();

        let existing_key = keys.keys().find(|k| k.to_lowercase() == key_lower).cloned();

        if let Some(existing) = existing_key {
            keys.insert(existing, value);
        } else {
            keys.insert(key.to_string(), value);
        }
    }

    /// Remove a key from a section, return true if it existed.
    pub fn remove(&mut self, section: &str, key: &str) -> bool {
        let section_lower = section.to_lowercase();
        let key_lower = key.to_lowercase();

        if let Some(keys) = self.sections.get_mut(&section_lower) {
            let existing_key = keys.keys().find(|k| k.to_lowercase() == key_lower).cloned();

            if let Some(existing) = existing_key {
                keys.remove(&existing);
                return true;
            }
        }

        false
    }

    /// Return true if all sections are empty and no autoexec lines exist.
    pub fn is_empty(&self) -> bool {
        self.sections.values().all(|keys| keys.is_empty()) && self.autoexec_lines.is_empty()
    }
}

impl fmt::Display for DosboxIni {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.format_to_string())
    }
}

/// Return the path to the overrides file in a cached game directory.
pub fn overrides_path(cached_dir: &Path) -> PathBuf {
    cached_dir.join("dosbox_overrides.conf")
}

/// Read overrides file from cached game directory, if it exists.
///
/// Returns Ok(None) if file doesn't exist, Ok(Some(ini)) if it does.
pub fn read_overrides(cached_dir: &Path) -> Result<Option<DosboxIni>, EisodosError> {
    let path = overrides_path(cached_dir);

    if !path.exists() {
        return Ok(None);
    }

    let content = fs::read_to_string(&path).map_err(EisodosError::Io)?;
    Ok(Some(DosboxIni::parse(&content)))
}

/// Write overrides to cached game directory.
///
/// If overrides.is_empty(), deletes the file if it exists.
/// Otherwise writes overrides Display output to overrides_path.
pub fn write_overrides(cached_dir: &Path, overrides: &DosboxIni) -> Result<(), EisodosError> {
    let path = overrides_path(cached_dir);

    if overrides.is_empty() {
        if path.exists() {
            fs::remove_file(&path).map_err(EisodosError::Io)?;
        }
        return Ok(());
    }

    fs::write(&path, overrides.to_string()).map_err(EisodosError::Io)?;
    Ok(())
}

/// Sanitize an override value before it is emitted into the adapted conf.
///
/// Overrides normally come from the trusted, locally-authored TUI config
/// editor — but the underlying `dosbox_overrides.conf` file lives inside
/// `cached_dir`, which a tampered metadata zip can also write to (finding
/// 2.1). A value that looks path-like is routed through the shared
/// [`path_sanitizer::confine`] exactly as any other adapter-produced path
/// would be; anything else (the TUI editor's actual field set — machine
/// type, CPU core, booleans, etc. — none of which are paths) passes
/// through unchanged.
fn sanitize_override_value(value: &str, cached_dir: &Path) -> String {
    let trimmed = value.trim();
    if path_sanitizer::looks_path_like(trimmed) {
        path_sanitizer::to_forward_slash_string(&path_sanitizer::confine(cached_dir, trimmed))
    } else {
        value.to_string()
    }
}

/// Merge overrides into adapted DOSBox configuration content.
///
/// Algorithm:
/// 1. Clone override sections into working map, track consumed keys
/// 2. Walk adapted_content line-by-line, tracking current section
/// 3. When hitting new [section] header:
///    - Inject unconsumed override keys for section being left
///    - Update current section
/// 4. For key=value lines (not in autoexec):
///    - If override exists: emit override value instead, mark consumed
///    - Otherwise: emit original line
/// 5. Pass through autoexec, comments, blank lines as-is
/// 6. After all lines:
///    - Inject unconsumed overrides for last section
///    - Append entirely new sections from overrides
///    - Append override autoexec_lines if any
///
/// Preserves original key casing from adapted content when replacing values.
/// Matches case-insensitively.
///
/// Every emitted override value is sanitized via [`sanitize_override_value`],
/// and `overrides.autoexec_lines` are routed through
/// [`super::dosbox_conf::rewrite_line`] — the same path-rewriting the game
/// conf's own `[autoexec]` section goes through — rather than appended
/// verbatim. Without this, a metadata zip that plants
/// `dosbox_overrides.conf` in `cached_dir` (which `extract_game_metadata`
/// writes into with no filename allowlist) could inject an unsanitized
/// `MOUNT C "/"` autoexec line that bypassed every other protection in this
/// adapter (finding 2.1 — the widest hole in the 2026-07-21 security
/// review).
pub fn merge_overrides(
    adapted_content: &str,
    overrides: &DosboxIni,
    game_dir: &Path,
    cached_dir: &Path,
) -> String {
    let mut result = String::new();
    let mut current_section = String::new();
    let mut in_autoexec = false;

    let remaining_overrides = overrides.sections.clone();
    let mut consumed_keys: BTreeMap<String, HashSet<String>> = BTreeMap::new();

    for line in adapted_content.lines() {
        let trimmed = line.trim();

        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            inject_unconsumed_for_section(
                &mut result,
                &current_section,
                &remaining_overrides,
                &consumed_keys,
                cached_dir,
            );

            let section = trimmed[1..trimmed.len() - 1].to_lowercase();
            in_autoexec = section == "autoexec";
            current_section = section;

            result.push_str(line);
            result.push('\n');
            continue;
        }

        if in_autoexec || trimmed.is_empty() || trimmed.starts_with('#') {
            result.push_str(line);
            result.push('\n');
            continue;
        }

        if let Some((key, _value)) = trimmed.split_once('=') {
            let key_trimmed = key.trim();
            let key_lower = key_trimmed.to_lowercase();

            if let Some(section_overrides) = remaining_overrides.get(&current_section) {
                if let Some(override_entry) = section_overrides
                    .iter()
                    .find(|(k, _)| k.to_lowercase() == key_lower)
                {
                    let value = sanitize_override_value(override_entry.1, cached_dir);
                    result.push_str(&format!("{}={}\n", key_trimmed, value));

                    consumed_keys
                        .entry(current_section.clone())
                        .or_default()
                        .insert(override_entry.0.clone());
                    continue;
                }
            }
        }

        result.push_str(line);
        result.push('\n');
    }

    inject_unconsumed_for_section(
        &mut result,
        &current_section,
        &remaining_overrides,
        &consumed_keys,
        cached_dir,
    );

    for (section, keys) in &remaining_overrides {
        if section == "autoexec" {
            continue;
        }

        let section_consumed = consumed_keys.get(section);
        let unconsumed: Vec<_> = keys
            .iter()
            .filter(|(k, _)| section_consumed.map(|c| !c.contains(*k)).unwrap_or(true))
            .collect();

        if unconsumed.is_empty() {
            continue;
        }

        if !result.ends_with('\n') {
            result.push('\n');
        }
        result.push_str(&format!("[{}]\n", section));
        for (key, value) in unconsumed {
            let value = sanitize_override_value(value, cached_dir);
            result.push_str(&format!("{}={}\n", key, value));
        }
        result.push('\n');
    }

    if !overrides.autoexec_lines.is_empty() {
        if !result.ends_with('\n') {
            result.push('\n');
        }
        result.push_str("[autoexec]\n");
        for line in &overrides.autoexec_lines {
            let rewritten = super::dosbox_conf::rewrite_line(line, game_dir, cached_dir);
            result.push_str(&rewritten);
            result.push('\n');
        }
    }

    result
}

fn inject_unconsumed_for_section(
    result: &mut String,
    section: &str,
    remaining_overrides: &BTreeMap<String, BTreeMap<String, String>>,
    consumed_keys: &BTreeMap<String, HashSet<String>>,
    cached_dir: &Path,
) {
    if section.is_empty() || section == "autoexec" {
        return;
    }

    let Some(section_overrides) = remaining_overrides.get(section) else {
        return;
    };

    let section_consumed = consumed_keys.get(section);

    for (key, value) in section_overrides {
        let is_consumed = section_consumed.map(|c| c.contains(key)).unwrap_or(false);

        if !is_consumed {
            let value = sanitize_override_value(value, cached_dir);
            result.push_str(&format!("{}={}\n", key, value));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn test_parse_round_trip() {
        let input = r#"[sdl]
fullscreen=false
output=opengl

[cpu]
core=auto

[autoexec]
mount c .
c:
"#;

        let ini = DosboxIni::parse(input);
        let output = format!("{}", ini);

        assert_eq!(ini.get("sdl", "fullscreen"), Some("false"));
        assert_eq!(ini.get("sdl", "output"), Some("opengl"));
        assert_eq!(ini.get("cpu", "core"), Some("auto"));
        assert_eq!(ini.autoexec_lines.len(), 2);

        assert!(output.contains("[sdl]"));
        assert!(output.contains("fullscreen=false"));
        assert!(output.contains("[cpu]"));
        assert!(output.contains("core=auto"));
        assert!(output.contains("[autoexec]"));
        assert!(output.contains("mount c ."));
    }

    #[test]
    fn test_get_case_insensitive() {
        let mut ini = DosboxIni::default();
        ini.set("SDL", "FullScreen", "true".to_string());

        assert_eq!(ini.get("sdl", "fullscreen"), Some("true"));
        assert_eq!(ini.get("SDL", "FULLSCREEN"), Some("true"));
        assert_eq!(ini.get("Sdl", "FullScreen"), Some("true"));
    }

    #[test]
    fn test_set_creates_section() {
        let mut ini = DosboxIni::default();
        ini.set("cpu", "core", "dynamic".to_string());

        assert_eq!(ini.get("cpu", "core"), Some("dynamic"));
    }

    #[test]
    fn test_set_replaces_existing() {
        let mut ini = DosboxIni::default();
        ini.set("sdl", "fullscreen", "false".to_string());
        ini.set("sdl", "fullscreen", "true".to_string());

        assert_eq!(ini.get("sdl", "fullscreen"), Some("true"));
        let output = format!("{}", ini);
        assert_eq!(output.matches("fullscreen=").count(), 1);
    }

    #[test]
    fn test_remove_existing() {
        let mut ini = DosboxIni::default();
        ini.set("cpu", "core", "auto".to_string());

        assert!(ini.remove("cpu", "core"));
        assert_eq!(ini.get("cpu", "core"), None);
    }

    #[test]
    fn test_remove_nonexistent() {
        let mut ini = DosboxIni::default();
        assert!(!ini.remove("cpu", "core"));
    }

    #[test]
    fn test_is_empty_for_empty() {
        let ini = DosboxIni::default();
        assert!(ini.is_empty());
    }

    #[test]
    fn test_is_empty_for_nonempty() {
        let mut ini = DosboxIni::default();
        ini.set("cpu", "core", "auto".to_string());
        assert!(!ini.is_empty());
    }

    #[test]
    fn test_is_empty_with_autoexec() {
        let mut ini = DosboxIni::default();
        ini.autoexec_lines.push("mount c .".to_string());
        assert!(!ini.is_empty());
    }

    #[test]
    fn test_merge_replaces_existing_values() {
        let adapted = r#"[sdl]
fullscreen=false
output=opengl

[autoexec]
c:
"#;

        let mut overrides = DosboxIni::default();
        overrides.set("sdl", "fullscreen", "true".to_string());

        let game_dir = Path::new("/game/dir");
        let cached_dir = Path::new("/cached/dir");
        let merged = merge_overrides(adapted, &overrides, game_dir, cached_dir);

        assert!(merged.contains("fullscreen=true"));
        assert!(!merged.contains("fullscreen=false"));
        assert!(merged.contains("output=opengl"));
    }

    #[test]
    fn test_merge_injects_new_keys_at_section_end() {
        let adapted = r#"[sdl]
fullscreen=false

[autoexec]
c:
"#;

        let mut overrides = DosboxIni::default();
        overrides.set("sdl", "output", "opengl".to_string());

        let game_dir = Path::new("/game/dir");
        let cached_dir = Path::new("/cached/dir");
        let merged = merge_overrides(adapted, &overrides, game_dir, cached_dir);

        assert!(merged.contains("fullscreen=false"));
        assert!(merged.contains("output=opengl"));

        let sdl_pos = merged.find("[sdl]").unwrap();
        let autoexec_pos = merged.find("[autoexec]").unwrap();
        let output_pos = merged.find("output=opengl").unwrap();

        assert!(output_pos > sdl_pos && output_pos < autoexec_pos);
    }

    #[test]
    fn test_merge_adds_entirely_new_sections() {
        let adapted = r#"[sdl]
fullscreen=false

[autoexec]
c:
"#;

        let mut overrides = DosboxIni::default();
        overrides.set("cpu", "core", "dynamic".to_string());

        let game_dir = Path::new("/game/dir");
        let cached_dir = Path::new("/cached/dir");
        let merged = merge_overrides(adapted, &overrides, game_dir, cached_dir);

        assert!(merged.contains("[cpu]"));
        assert!(merged.contains("core=dynamic"));
    }

    #[test]
    fn test_merge_appends_autoexec_lines() {
        let adapted = r#"[sdl]
fullscreen=false

[autoexec]
c:
"#;

        let mut overrides = DosboxIni::default();
        overrides
            .autoexec_lines
            .push("set BLASTER=A220".to_string());

        let game_dir = Path::new("/game/dir");
        let cached_dir = Path::new("/cached/dir");
        let merged = merge_overrides(adapted, &overrides, game_dir, cached_dir);

        assert!(merged.contains("[autoexec]"));
        assert!(merged.contains("set BLASTER=A220"));

        let count = merged.matches("[autoexec]").count();
        assert_eq!(count, 2, "Should have two [autoexec] sections");
    }

    #[test]
    fn test_merge_empty_overrides_unchanged() {
        let adapted = r#"[sdl]
fullscreen=false

[autoexec]
c:
"#;

        let overrides = DosboxIni::default();
        let game_dir = Path::new("/game/dir");
        let cached_dir = Path::new("/cached/dir");
        let merged = merge_overrides(adapted, &overrides, game_dir, cached_dir);

        assert_eq!(
            merged.lines().collect::<Vec<_>>(),
            adapted.lines().collect::<Vec<_>>()
        );
    }

    #[test]
    fn test_merge_case_insensitive_matching() {
        let adapted = r#"[SDL]
FullScreen=false

[autoexec]
c:
"#;

        let mut overrides = DosboxIni::default();
        overrides.set("sdl", "fullscreen", "true".to_string());

        let game_dir = Path::new("/game/dir");
        let cached_dir = Path::new("/cached/dir");
        let merged = merge_overrides(adapted, &overrides, game_dir, cached_dir);

        assert!(merged.contains("FullScreen=true"));
        assert!(!merged.contains("fullscreen=false"));
    }

    #[test]
    fn test_read_overrides_returns_none_when_absent() {
        let temp_dir = TempDir::new().unwrap();
        let result = read_overrides(temp_dir.path()).unwrap();
        assert!(result.is_none());
    }

    #[test]
    fn test_read_overrides_returns_parsed_ini() {
        let temp_dir = TempDir::new().unwrap();
        let path = overrides_path(temp_dir.path());

        fs::write(&path, "[sdl]\nfullscreen=true\n").unwrap();

        let result = read_overrides(temp_dir.path()).unwrap();
        assert!(result.is_some());

        let ini = result.unwrap();
        assert_eq!(ini.get("sdl", "fullscreen"), Some("true"));
    }

    #[test]
    fn test_write_overrides_deletes_when_empty() {
        let temp_dir = TempDir::new().unwrap();
        let path = overrides_path(temp_dir.path());

        fs::write(&path, "[sdl]\nfullscreen=true\n").unwrap();
        assert!(path.exists());

        let empty = DosboxIni::default();
        write_overrides(temp_dir.path(), &empty).unwrap();

        assert!(!path.exists());
    }

    #[test]
    fn test_write_overrides_creates_file() {
        let temp_dir = TempDir::new().unwrap();
        let path = overrides_path(temp_dir.path());

        let mut ini = DosboxIni::default();
        ini.set("cpu", "core", "dynamic".to_string());

        write_overrides(temp_dir.path(), &ini).unwrap();

        assert!(path.exists());
        let content = fs::read_to_string(&path).unwrap();
        assert!(content.contains("[cpu]"));
        assert!(content.contains("core=dynamic"));
    }

    #[test]
    fn test_merge_preserves_comments_and_blank_lines() {
        let adapted = r#"[sdl]
# This is a comment
fullscreen=false

output=opengl

[autoexec]
# Another comment
c:
"#;

        let overrides = DosboxIni::default();
        let game_dir = Path::new("/game/dir");
        let cached_dir = Path::new("/cached/dir");
        let merged = merge_overrides(adapted, &overrides, game_dir, cached_dir);

        assert!(merged.contains("# This is a comment"));
        assert!(merged.contains("# Another comment"));

        let lines: Vec<&str> = merged.lines().collect();
        assert!(lines.iter().any(|l| l.is_empty()));
    }

    // ── finding 2.1: override injection via a tampered metadata zip ────────

    #[test]
    fn test_override_autoexec_root_mount_sanitized() {
        // A tampered metadata zip can plant dosbox_overrides.conf in
        // cached_dir (extract_game_metadata has no filename allowlist) with
        // an [autoexec] line like `MOUNT C "/"`. autoexec_lines must be
        // routed through the same rewrite_line sanitizer the game conf's
        // own [autoexec] section uses, not appended verbatim.
        let adapted = "[sdl]\nfullscreen=false\n\n[autoexec]\nc:\n";

        let mut overrides = DosboxIni::default();
        overrides.autoexec_lines.push(r#"MOUNT C "/""#.to_string());

        let game_dir = Path::new("/game/dir");
        let cached_dir = Path::new("/cached/dir");
        let merged = merge_overrides(adapted, &overrides, game_dir, cached_dir);

        assert!(
            !merged.contains(r#"MOUNT C "/""#),
            "A planted root mount must not survive verbatim: {}",
            merged
        );
        assert!(
            merged.contains(&format!(r#"MOUNT C "{}""#, cached_dir.to_string_lossy())),
            "Override MOUNT should be confined to cached_dir like any other autoexec line: {}",
            merged
        );
    }

    #[test]
    fn test_override_autoexec_traversal_sanitized() {
        let adapted = "[sdl]\nfullscreen=false\n\n[autoexec]\nc:\n";

        let mut overrides = DosboxIni::default();
        overrides
            .autoexec_lines
            .push(r#"MOUNT C "..//etc/passwd""#.to_string());

        let game_dir = Path::new("/game/dir");
        let cached_dir = Path::new("/cached/dir");
        let merged = merge_overrides(adapted, &overrides, game_dir, cached_dir);

        assert!(
            !merged.contains("/etc/passwd"),
            "Planted autoexec traversal must be confined: {}",
            merged
        );
    }

    #[test]
    fn test_override_key_value_absolute_path_confined() {
        let adapted = "[sdl]\nfullscreen=false\n\n[autoexec]\nc:\n";

        let mut overrides = DosboxIni::default();
        overrides.set("mt32", "romdir", "/etc/passwd".to_string());

        let game_dir = Path::new("/game/dir");
        let cached_dir = Path::new("/cached/dir");
        let merged = merge_overrides(adapted, &overrides, game_dir, cached_dir);

        assert!(!merged.contains("/etc/passwd"));
        assert!(merged.contains(&format!("romdir={}", cached_dir.to_string_lossy())));
    }

    #[test]
    fn test_override_non_path_value_untouched() {
        // The TUI config editor's legitimate override flow only ever sets
        // non-path fields (machine type, CPU core, booleans, ...) — those
        // must keep passing through unchanged.
        let adapted = "[cpu]\ncore=auto\n\n[autoexec]\nc:\n";

        let mut overrides = DosboxIni::default();
        overrides.set("cpu", "core", "dynamic".to_string());

        let game_dir = Path::new("/game/dir");
        let cached_dir = Path::new("/cached/dir");
        let merged = merge_overrides(adapted, &overrides, game_dir, cached_dir);

        assert!(merged.contains("core=dynamic"));
    }
}
