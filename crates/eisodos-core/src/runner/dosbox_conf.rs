use std::fs;
use std::path::{Path, PathBuf};

use crate::EisodosError;

/// Converts a Path to a string with forward slashes for DOSBox conf files.
/// DOSBox expects forward slashes even on Windows.
fn path_to_dosbox_string(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

pub fn adapt_conf(
    game_dir: &Path,
    cached_dir: &Path,
    mt32_rom_dir: Option<&Path>,
) -> Result<PathBuf, EisodosError> {
    adapt_conf_inner(game_dir, cached_dir, mt32_rom_dir, false)
}

/// Adapt a DOSBox-X conf for a Win9x game.
///
/// Win9x games need `vmemsize=8` so the S3 Trio64 driver in Windows 98 can
/// offer resolutions beyond 640x480 16 colors.
pub fn adapt_conf_win9x(
    game_dir: &Path,
    cached_dir: &Path,
    mt32_rom_dir: Option<&Path>,
) -> Result<PathBuf, EisodosError> {
    adapt_conf_inner(game_dir, cached_dir, mt32_rom_dir, true)
}

fn adapt_conf_inner(
    game_dir: &Path,
    cached_dir: &Path,
    mt32_rom_dir: Option<&Path>,
    win9x: bool,
) -> Result<PathBuf, EisodosError> {
    let conf_file = find_conf_file(cached_dir)?;

    let content = fs::read_to_string(&conf_file).map_err(EisodosError::Io)?;

    let adapted = rewrite_paths(&content, game_dir, cached_dir, mt32_rom_dir, win9x);

    let final_content = match super::dosbox_overrides::read_overrides(cached_dir)? {
        Some(overrides) if !overrides.is_empty() => {
            super::dosbox_overrides::merge_overrides(&adapted, &overrides)
        }
        _ => adapted,
    };

    let output_path = cached_dir.join("dosbox_adapted.conf");
    fs::write(&output_path, final_content).map_err(EisodosError::Io)?;

    Ok(output_path)
}

pub fn find_conf_file(dir: &Path) -> Result<PathBuf, EisodosError> {
    let mut conf_files = Vec::new();

    for entry in fs::read_dir(dir).map_err(EisodosError::Io)? {
        let entry = entry.map_err(EisodosError::Io)?;
        let path = entry.path();
        // Skip our own adapted conf and overrides file to always read the original
        if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
            if name == "dosbox_adapted.conf" || name == "dosbox_overrides.conf" {
                continue;
            }
        }
        if path
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| s.eq_ignore_ascii_case("conf"))
            .unwrap_or(false)
        {
            conf_files.push(path);
        }
    }

    conf_files.sort_by_key(|path| {
        path.file_name()
            .and_then(|name| name.to_str())
            .map(|name| name.to_ascii_lowercase())
            .unwrap_or_default()
    });

    if let Some(preferred) = conf_files.iter().find(|path| {
        path.file_name()
            .and_then(|name| name.to_str())
            .map(|name| name.eq_ignore_ascii_case("dosbox.conf"))
            .unwrap_or(false)
    }) {
        return Ok(preferred.clone());
    }

    if let Some(first) = conf_files.into_iter().next() {
        return Ok(first);
    }

    Err(EisodosError::Runner(
        "No .conf file found in directory".to_string(),
    ))
}

fn rewrite_paths(
    content: &str,
    game_dir: &Path,
    cached_dir: &Path,
    mt32_rom_dir: Option<&Path>,
    win9x: bool,
) -> String {
    let mut result = String::new();
    let mut in_autoexec = false;
    let mut in_midi = false;
    let mut midi_has_mt32_romdir = false;
    let mut in_sdl = false;
    let mut sdl_has_gl_scaling = false;
    let mut sdl_has_fullscreen = false;
    let mut sdl_has_output = false;
    let force_output_auto = cfg!(target_os = "windows");
    let mut saw_sdl = false;
    let mut in_dos = false;
    let mut in_video = false;

    for line in content.lines() {
        let trimmed = line.trim();

        if trimmed.starts_with('[') {
            // Inject mt32.romdir before leaving [midi] section if not already present.
            // DOSBox-X reads mt32.romdir from [midi], while DOSBox-Staging uses
            // a separate [mt32] section. Injecting here ensures DOSBox-X compatibility.
            if let (true, Some(rom_dir)) = (in_midi, mt32_rom_dir) {
                if !midi_has_mt32_romdir {
                    result.push_str(&format!("mt32.romdir={}\n", path_to_dosbox_string(rom_dir)));
                }
            }

            // Inject defaults before leaving [sdl] if not already present.
            if in_sdl && !sdl_has_fullscreen {
                result.push_str("fullscreen=false\n");
            }
            if in_sdl && !sdl_has_gl_scaling {
                result.push_str("using_gl_scaling=true\n");
            }
            if in_sdl && force_output_auto && !sdl_has_output {
                result.push_str("output=auto\n");
            }

            in_autoexec = trimmed.eq_ignore_ascii_case("[autoexec]");
            in_midi = trimmed.eq_ignore_ascii_case("[midi]");
            in_sdl = trimmed.eq_ignore_ascii_case("[sdl]");
            in_dos = trimmed.eq_ignore_ascii_case("[dos]");
            in_video = trimmed.eq_ignore_ascii_case("[video]");
            if in_midi {
                midi_has_mt32_romdir = false;
            }
            if in_sdl {
                sdl_has_gl_scaling = false;
                sdl_has_fullscreen = false;
                sdl_has_output = false;
                saw_sdl = true;
            }
        }

        // Track whether mt32.romdir already exists in [midi]
        if in_midi && !trimmed.starts_with('[') && !trimmed.starts_with('#') && !trimmed.is_empty()
        {
            if let Some((key, _)) = trimmed.split_once('=') {
                if key.trim().eq_ignore_ascii_case("mt32.romdir") {
                    midi_has_mt32_romdir = true;
                }
            }
        }

        // Track whether fullscreen / using_gl_scaling already exist in [sdl]
        if in_sdl && !trimmed.starts_with('[') && !trimmed.starts_with('#') && !trimmed.is_empty() {
            if let Some((key, _)) = trimmed.split_once('=') {
                let k = key.trim();
                if k.eq_ignore_ascii_case("using_gl_scaling") {
                    sdl_has_gl_scaling = true;
                }
                if k.eq_ignore_ascii_case("fullscreen") {
                    sdl_has_fullscreen = true;
                }
                if k.eq_ignore_ascii_case("output") {
                    sdl_has_output = true;
                }
            }
        }

        let rewritten = if in_autoexec {
            rewrite_line(line, game_dir, cached_dir)
        } else if let Some(rom_dir) = mt32_rom_dir {
            rewrite_mt32_line(line, rom_dir)
        } else {
            line.to_string()
        };

        // Force safe defaults in [sdl] section: fullscreen=false (windowed mode),
        // using_gl_scaling=true, and output=auto on Windows (lets DOSBox-X pick
        // Direct3D instead of OpenGL which causes black screens on some GPUs).
        let rewritten = if in_sdl {
            if let Some((k, _)) = trimmed.split_once('=') {
                let k = k.trim();
                if k.eq_ignore_ascii_case("fullscreen") {
                    "fullscreen=false".to_string()
                } else if k.eq_ignore_ascii_case("using_gl_scaling") {
                    "using_gl_scaling=true".to_string()
                } else if force_output_auto && k.eq_ignore_ascii_case("output") {
                    "output=auto".to_string()
                } else {
                    rewritten
                }
            } else {
                rewritten
            }
        } else {
            rewritten
        };

        // DOSBox-X disables VCPI (needed by DOS extenders like DOS/4GW) when XMS
        // is off: "EMS changed to board mode and VCPI disabled, because XMS is not
        // enabled."  Many eXoDOS configs ship xms=false because DOSBox-ECE provides
        // VCPI regardless. Force xms=true so protected-mode games work everywhere.
        let rewritten = if in_dos {
            if let Some((k, v)) = trimmed.split_once('=') {
                if k.trim().eq_ignore_ascii_case("xms") && v.trim().eq_ignore_ascii_case("false") {
                    tracing::info!("Overriding xms=false → xms=true (DOSBox-X VCPI compatibility)");
                    format!("{}= true", k)
                } else {
                    rewritten
                }
            } else {
                rewritten
            }
        } else {
            rewritten
        };

        // Force automount=false for Win9x games to prevent DOSBox-X from
        // exposing the host filesystem to the emulated Windows 98 environment.
        // Without this, games running inside Win98 could write to the host
        // desktop or other directories.
        let rewritten = if win9x && in_dos {
            if let Some((k, _)) = trimmed.split_once('=') {
                let key = k.trim();
                if key.eq_ignore_ascii_case("automount") || key.eq_ignore_ascii_case("automountall")
                {
                    format!("{}= false", k)
                } else {
                    rewritten
                }
            } else {
                rewritten
            }
        } else {
            rewritten
        };

        // Win9x games need adequate video memory so the S3 Trio64 driver in
        // Windows 98 can offer resolutions beyond 640x480 16 colors.  The
        // eXoWin9x confs ship vmemsize=-1 (auto) which may resolve too low
        // on Linux.  Only override auto; respect explicit values.
        let rewritten = if win9x && in_video {
            if let Some((k, v)) = trimmed.split_once('=') {
                if k.trim().eq_ignore_ascii_case("vmemsize") && v.trim() == "-1" {
                    "vmemsize                = 8".to_string()
                } else {
                    rewritten
                }
            } else {
                rewritten
            }
        } else {
            rewritten
        };

        result.push_str(&rewritten);
        result.push('\n');

        // Inject MIXER MIDI boost after [autoexec] header when MT-32 is configured.
        // MT-32 emulation output is significantly quieter than wave/digital audio,
        // so we boost MIDI to compensate. Placed at the start of [autoexec] so
        // game-specific MIXER commands can still override if needed.
        if trimmed.eq_ignore_ascii_case("[autoexec]") && mt32_rom_dir.is_some() {
            result.push_str("@MIXER MIDI 200:200\n");
        }
    }

    // Handle end-of-file: inject settings for last section if needed
    if let (true, Some(rom_dir)) = (in_midi, mt32_rom_dir) {
        if !midi_has_mt32_romdir {
            result.push_str(&format!("mt32.romdir={}\n", path_to_dosbox_string(rom_dir)));
        }
    }
    if in_sdl && !sdl_has_fullscreen {
        result.push_str("fullscreen=false\n");
    }
    if in_sdl && !sdl_has_gl_scaling {
        result.push_str("using_gl_scaling=true\n");
    }
    if in_sdl && force_output_auto && !sdl_has_output {
        result.push_str("output=auto\n");
    }

    // If [sdl] section never appeared, add one with safe defaults
    if !saw_sdl {
        if force_output_auto {
            result.push_str("\n[sdl]\nfullscreen=false\nusing_gl_scaling=true\noutput=auto\n");
        } else {
            result.push_str("\n[sdl]\nfullscreen=false\nusing_gl_scaling=true\n");
        }
    }

    result
}

/// Rewrite MT-32 romdir lines to point at the user's ROM directory.
///
/// Only rewrites romdir keys. Soundfont and mididevice are left untouched —
/// soundfont is for FluidSynth (not MT-32 ROMs), and mididevice is a per-game
/// setting that should not be overridden globally.
///
/// Handles these keys across DOSBox variants:
///   DOSBox-X / ECE: mt32.romdir= (under [midi])
///   DOSBox Staging:  romdir=      (under [mt32])
fn rewrite_mt32_line(line: &str, rom_dir: &Path) -> String {
    let trimmed = line.trim();

    if trimmed.starts_with('#') || trimmed.starts_with('[') || trimmed.is_empty() {
        return line.to_string();
    }

    let Some((key, _value)) = trimmed.split_once('=') else {
        return line.to_string();
    };

    let key_lower = key.trim().to_lowercase();

    match key_lower.as_str() {
        "mt32.romdir" | "romdir" => {
            format!("{}={}", key.trim(), path_to_dosbox_string(rom_dir))
        }
        _ => line.to_string(),
    }
}

/// Parse `BOOT -l <letter>` (vanilla DOSBox syntax) and return the drive
/// letter in uppercase.  Returns `None` if the line isn't a `BOOT -l` command.
fn parse_boot_dash_l(upper: &str) -> Option<char> {
    let trimmed = upper.trim();
    let parts: Vec<&str> = trimmed.split_whitespace().collect();
    if parts.len() >= 3 && parts[0] == "BOOT" && parts[1] == "-L" {
        let letter = parts[2].trim_end_matches(':');
        if letter.len() == 1 {
            return letter.chars().next();
        }
    }
    None
}

fn rewrite_line(line: &str, game_dir: &Path, cached_dir: &Path) -> String {
    let upper = line.to_uppercase();

    // DOSBox-X ignores the vanilla-DOSBox `BOOT -l <letter>` syntax.
    // Rewrite to `BOOT <LETTER>:` which DOSBox-X supports.
    if let Some(letter) = parse_boot_dash_l(&upper) {
        return format!("BOOT {}:", letter);
    }

    if upper.contains("MOUNT") || upper.contains("IMGMOUNT") || upper.contains("VHDMAKE") {
        let mut result = String::new();
        let mut in_quote = false;
        let mut current_token = String::new();

        for ch in line.chars() {
            if ch == '"' {
                if in_quote {
                    let rewritten = rewrite_path_token(&current_token, game_dir, cached_dir);
                    result.push_str(&rewritten);
                    result.push('"');
                    current_token.clear();
                } else {
                    result.push('"');
                }
                in_quote = !in_quote;
            } else if in_quote {
                current_token.push(ch);
            } else {
                result.push(ch);
            }
        }

        if !current_token.is_empty() {
            result.push_str(&current_token);
        }

        // Handle unquoted paths if no quoted paths were found in this line
        if !line.contains('"') {
            result = rewrite_unquoted_mount(&result, game_dir, cached_dir);
        }

        result
    } else {
        line.to_string()
    }
}

fn rewrite_unquoted_mount(line: &str, game_dir: &Path, cached_dir: &Path) -> String {
    let parts: Vec<&str> = line.split_whitespace().collect();
    if parts.len() < 3 {
        return line.to_string();
    }

    let mut result_parts: Vec<String> = Vec::new();
    for (i, part) in parts.iter().enumerate() {
        if i >= 2
            && (part.starts_with(".\\")
                || part.starts_with("./")
                || part.starts_with("..\\")
                || part.starts_with("../"))
            && !part.starts_with('-')
        {
            let rewritten = rewrite_path_token(part, game_dir, cached_dir);
            // Absolute Linux paths start with '/' which DOS interprets as a
            // switch character.  Quoting prevents IMGMOUNT/MOUNT/VHDMAKE from
            // misreading the path as command-line options.
            if rewritten.starts_with('/') {
                result_parts.push(format!("\"{}\"", rewritten));
            } else {
                result_parts.push(rewritten);
            }
        } else {
            result_parts.push(part.to_string());
        }
    }

    result_parts.join(" ")
}

/// Normalizes a path component for fuzzy matching by standardizing common
/// character variations found in eXoDOS collection paths.
fn normalize_path_component(s: &str) -> String {
    s.to_ascii_lowercase()
        .replace(" & ", " and ")
        .replace("&", " and ")
}

/// Resolves a relative path against a base directory, matching each component
/// case-insensitively against the actual filesystem. This handles the common
/// case where DOSBox .conf files use Windows-style casing that differs from
/// the actual extracted filenames on a case-sensitive Linux filesystem.
/// Falls back to the literal component when no match is found (e.g. when the
/// base directory doesn't exist or is on an unmounted drive).
fn resolve_path_case_insensitive(base: &Path, relative: &str) -> PathBuf {
    let mut current = base.to_path_buf();
    for component in relative.split('/') {
        if component.is_empty() {
            continue;
        }
        let exact = current.join(component);
        if exact.exists() {
            current = exact;
        } else if let Ok(entries) = fs::read_dir(&current) {
            let entries: Vec<_> = entries.filter_map(|e| e.ok()).collect();
            // Try case-insensitive match first.
            let found = entries.iter().find(|e| {
                e.file_name()
                    .to_string_lossy()
                    .eq_ignore_ascii_case(component)
            });
            if let Some(entry) = found {
                current = entry.path();
            } else {
                // Fallback: normalize "&" vs "And" variations.
                let needle = normalize_path_component(component);
                let found = entries
                    .iter()
                    .find(|e| normalize_path_component(&e.file_name().to_string_lossy()) == needle);
                current = match found {
                    Some(entry) => entry.path(),
                    None => exact,
                };
            }
        } else {
            current = exact;
        }
    }
    current
}

fn rewrite_path_token(token: &str, game_dir: &Path, cached_dir: &Path) -> String {
    // Neutralize absolute (leading '/') and drive-letter (e.g. "C:...") tokens by
    // redirecting them into the cached game dir. Passing them through verbatim would
    // let a tampered conf from an untrusted collection MOUNT an arbitrary host path
    // (e.g. `MOUNT C "/etc"`) and manipulate it via attacker-controlled autoexec DOS
    // commands, escaping the cached-dir confinement the interior-traversal check below
    // enforces. Redirecting (rather than dropping) keeps the MOUNT command
    // syntactically valid while confining it to the cached dir.
    if token.starts_with('/') || (token.len() > 1 && token.as_bytes().get(1) == Some(&b':')) {
        tracing::warn!("Neutralizing absolute/drive-letter path: {}", token);
        return path_to_dosbox_string(cached_dir);
    }

    let normalized = token.replace('\\', "/");

    let base_dir = if normalized.contains("../") {
        game_dir
    } else {
        cached_dir
    };

    let mut cleaned = normalized
        .trim_start_matches("./")
        .trim_start_matches(".\\");
    while cleaned.starts_with("../") || cleaned.starts_with("..\\") {
        cleaned = cleaned.trim_start_matches("../").trim_start_matches("..\\");
    }

    // Neutralize interior path traversal by replacing the dangerous token with
    // the safe cached_dir path. Returning the original token would allow the
    // malicious path to survive into the rewritten conf and be executed by DOSBox.
    let check_path = std::path::Path::new(cleaned);
    if check_path
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        tracing::warn!("Neutralizing path with interior traversal: {}", token);
        return path_to_dosbox_string(cached_dir);
    }

    let result_path = if cleaned.is_empty() || cleaned == "." {
        base_dir.to_path_buf()
    } else {
        resolve_path_case_insensitive(base_dir, cleaned)
    };

    path_to_dosbox_string(&result_path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn test_rewrite_mount_paths() {
        let game_dir = Path::new("/game/dir");
        let cached_dir = Path::new("/cached/dir");

        let input = r#"
[sdl]
fullscreen=false

[autoexec]
@echo off
MOUNT C ".\game"
IMGMOUNT D ".\cd.iso" -t iso
C:
game.exe
exit
"#;

        let output = rewrite_paths(input, game_dir, cached_dir, None, false);

        assert!(output.contains(&format!(
            r#"MOUNT C "{}""#,
            path_to_dosbox_string(&cached_dir.join("game"))
        )));
        assert!(output.contains(&format!(
            r#"IMGMOUNT D "{}""#,
            path_to_dosbox_string(&cached_dir.join("cd.iso"))
        )));
    }

    #[test]
    fn test_rewrite_parent_paths() {
        let game_dir = Path::new("/game/dir");
        let cached_dir = Path::new("/cached/dir");

        let input = r#"MOUNT C "..\..\data""#;

        let output = rewrite_line(input, game_dir, cached_dir);

        assert!(output.contains(&format!(
            r#""{}""#,
            path_to_dosbox_string(&game_dir.join("data"))
        )));
    }

    #[test]
    fn test_absolute_paths_neutralized() {
        let game_dir = Path::new("/game/dir");
        let cached_dir = Path::new("/cached/dir");

        let input = r#"MOUNT C "/absolute/path""#;

        let output = rewrite_line(input, game_dir, cached_dir);

        // The original absolute path must not survive, and the token must be
        // confined to the cached game dir.
        assert!(!output.contains("/absolute/path"));
        assert!(output.contains(&format!(
            r#"MOUNT C "{}""#,
            path_to_dosbox_string(cached_dir)
        )));
    }

    #[test]
    fn test_drive_letter_paths_neutralized() {
        let game_dir = Path::new("/game/dir");
        let cached_dir = Path::new("/cached/dir");

        let input = r#"MOUNT C "D:\games""#;

        let output = rewrite_line(input, game_dir, cached_dir);

        // A Windows drive-letter path must not reference the original host
        // location; it is redirected into the cached game dir.
        assert!(!output.contains("D:"));
        assert!(!output.contains("games"));
        assert!(output.contains(&format!(
            r#"MOUNT C "{}""#,
            path_to_dosbox_string(cached_dir)
        )));
    }

    #[test]
    fn test_multiple_mounts() {
        let game_dir = Path::new("/game/dir");
        let cached_dir = Path::new("/cached/dir");

        let input = r#"
[autoexec]
MOUNT C ".\game1"
MOUNT D ".\game2"
IMGMOUNT E ".\disc.iso" -t iso
"#;

        let output = rewrite_paths(input, game_dir, cached_dir, None, false);

        assert!(output.contains(&format!(
            r#"MOUNT C "{}""#,
            path_to_dosbox_string(&cached_dir.join("game1"))
        )));
        assert!(output.contains(&format!(
            r#"MOUNT D "{}""#,
            path_to_dosbox_string(&cached_dir.join("game2"))
        )));
        assert!(output.contains(&format!(
            r#"IMGMOUNT E "{}""#,
            path_to_dosbox_string(&cached_dir.join("disc.iso"))
        )));
    }

    #[test]
    fn test_find_conf_file() {
        let temp_dir = TempDir::new().unwrap();
        let conf_path = temp_dir.path().join("dosbox.conf");

        fs::write(&conf_path, "[autoexec]\n").unwrap();

        let found = find_conf_file(temp_dir.path()).unwrap();
        assert_eq!(found, conf_path);
    }

    #[test]
    fn test_find_conf_file_skips_overrides() {
        let temp_dir = TempDir::new().unwrap();
        let original_conf = temp_dir.path().join("dosbox.conf");
        let adapted_conf = temp_dir.path().join("dosbox_adapted.conf");
        let overrides_conf = temp_dir.path().join("dosbox_overrides.conf");

        fs::write(&original_conf, "[autoexec]\n").unwrap();
        fs::write(&adapted_conf, "[autoexec]\n").unwrap();
        fs::write(&overrides_conf, "[sdl]\nfullscreen=true\n").unwrap();

        let found = find_conf_file(temp_dir.path()).unwrap();
        assert_eq!(found, original_conf);
    }

    #[test]
    fn test_find_conf_file_prefers_dosbox_conf_when_multiple_exist() {
        let temp_dir = TempDir::new().unwrap();
        let preferred = temp_dir.path().join("dosbox.conf");
        let other = temp_dir.path().join("extra.conf");

        fs::write(&preferred, "[autoexec]\n").unwrap();
        fs::write(&other, "[autoexec]\n").unwrap();

        let found = find_conf_file(temp_dir.path()).unwrap();
        assert_eq!(found, preferred);
    }

    #[test]
    fn test_find_conf_file_fallback_is_sorted_for_determinism() {
        let temp_dir = TempDir::new().unwrap();
        let a = temp_dir.path().join("a.conf");
        let z = temp_dir.path().join("z.conf");

        fs::write(&z, "[autoexec]\n").unwrap();
        fs::write(&a, "[autoexec]\n").unwrap();

        let found = find_conf_file(temp_dir.path()).unwrap();
        assert_eq!(found, a);
    }

    #[test]
    fn test_missing_conf_file() {
        let temp_dir = TempDir::new().unwrap();

        let result = find_conf_file(temp_dir.path());
        assert!(result.is_err());
    }

    #[test]
    fn test_adapt_conf_end_to_end() {
        let temp_game = TempDir::new().unwrap();
        let temp_cache = TempDir::new().unwrap();

        let game_dir = temp_game.path();
        let cached_dir = temp_cache.path();

        let conf_content = r#"
[sdl]
fullscreen=false

[autoexec]
@echo off
MOUNT C ".\game"
C:
game.exe
exit
"#;

        fs::write(cached_dir.join("dosbox.conf"), conf_content).unwrap();

        let result = adapt_conf(game_dir, cached_dir, None).unwrap();

        assert_eq!(result, cached_dir.join("dosbox_adapted.conf"));
        assert!(result.exists());

        let adapted = fs::read_to_string(&result).unwrap();
        assert!(adapted.contains(&format!(
            r#"MOUNT C "{}""#,
            path_to_dosbox_string(&cached_dir.join("game"))
        )));
    }

    #[test]
    fn test_rewrite_unquoted_mount_paths() {
        let game_dir = Path::new("/game/dir");
        let cached_dir = Path::new("/cached/dir");

        let input = r#"
[autoexec]
mount c .\eXoDOS\kyra1
imgmount d ".\eXoDOS\kyra1\cd\file.cue" -t cdrom
c:
cd kyracd
"#;
        let output = rewrite_paths(input, game_dir, cached_dir, None, false);

        assert!(output.contains(&format!(
            r#"mount c "{}""#,
            path_to_dosbox_string(&cached_dir.join("eXoDOS/kyra1"))
        )));
        assert!(output.contains(&format!(
            r#"imgmount d "{}""#,
            path_to_dosbox_string(&cached_dir.join("eXoDOS/kyra1/cd/file.cue"))
        )));
    }

    #[test]
    fn test_rewrite_rejects_interior_traversal() {
        let game_dir = Path::new("/game/dir");
        let cached_dir = Path::new("/cached/dir");

        // A path with interior ../ must be neutralized: the dangerous token is
        // replaced with cached_dir so it never reaches /etc/passwd in DOSBox.
        let input = r#"MOUNT C ".\foo/../../../etc/passwd""#;
        let output = rewrite_line(input, game_dir, cached_dir);
        assert!(
            !output.contains("/etc/passwd"),
            "Interior traversal must not resolve to /etc/passwd: {}",
            output
        );
        assert!(
            output.contains(path_to_dosbox_string(cached_dir).as_str()),
            "Interior traversal token must be replaced with cached_dir: {}",
            output
        );
    }

    #[test]
    fn test_mt32_romdir_rewrite_dosbox_x() {
        let rom_dir = Path::new("/home/user/roms/mt32");
        let output = rewrite_mt32_line("mt32.romdir=.\\mt32", rom_dir);
        assert_eq!(output, "mt32.romdir=/home/user/roms/mt32");
    }

    #[test]
    fn test_mt32_romdir_rewrite_staging() {
        let rom_dir = Path::new("/home/user/roms/mt32");
        let output = rewrite_mt32_line("romdir=.\\mt32", rom_dir);
        assert_eq!(output, "romdir=/home/user/roms/mt32");
    }

    #[test]
    fn test_mt32_soundfont_lines_left_alone() {
        let rom_dir = Path::new("/home/user/roms/mt32");

        // Soundfont lines should NOT be rewritten — mt32_rom_dir is for ROMs, not soundfonts
        let output = rewrite_mt32_line("soundfont=.\\mt32\\SoundCanvas.sf2", rom_dir);
        assert_eq!(output, "soundfont=.\\mt32\\SoundCanvas.sf2");

        let output = rewrite_mt32_line("fluid.soundfont=.\\mt32\\SoundCanvas.sf2", rom_dir);
        assert_eq!(output, "fluid.soundfont=.\\mt32\\SoundCanvas.sf2");
    }

    #[test]
    fn test_mt32_mididevice_left_alone() {
        let rom_dir = Path::new("/home/user/roms/mt32");

        // mididevice is a per-game setting, should not be overridden
        let output = rewrite_mt32_line("mididevice=auto", rom_dir);
        assert_eq!(output, "mididevice=auto");

        let output = rewrite_mt32_line("mididevice=mt32", rom_dir);
        assert_eq!(output, "mididevice=mt32");
    }

    #[test]
    fn test_mt32_full_conf_rewrite() {
        let game_dir = Path::new("/game/dir");
        let cached_dir = Path::new("/cached/dir");
        let rom_dir = Path::new("/home/user/roms/mt32");

        // DOSBox Staging style conf — [midi] has no mt32 keys,
        // they live in separate [fluidsynth] and [mt32] sections.
        let input = r#"[midi]
mididevice=auto

[fluidsynth]
soundfont=.\mt32\SoundCanvas.sf2

[mt32]
romdir=.\mt32

[autoexec]
@mount c .\eXoDOS\dune
c:
"#;

        let output = rewrite_paths(input, game_dir, cached_dir, Some(rom_dir), false);

        // mididevice should be left as-is (per-game setting)
        assert!(output.contains("mididevice=auto"));
        // Staging [mt32] romdir should be rewritten
        assert!(output.contains("romdir=/home/user/roms/mt32"));
        // Soundfont lines should be left alone
        assert!(output.contains("soundfont=.\\mt32\\SoundCanvas.sf2"));
        // DOSBox-X compatible mt32.romdir should be injected into [midi]
        assert!(output.contains("mt32.romdir=/home/user/roms/mt32"));
        // autoexec paths should still be rewritten normally (quoted for Linux `/` prefix)
        assert!(output.contains(&format!(
            r#"mount c "{}""#,
            path_to_dosbox_string(&cached_dir.join("eXoDOS/dune"))
        )));
    }

    #[test]
    fn test_mt32_injection_skipped_when_key_exists_in_midi() {
        let game_dir = Path::new("/game/dir");
        let cached_dir = Path::new("/cached/dir");
        let rom_dir = Path::new("/home/user/roms/mt32");

        // DOSBox-ECE style: mt32.romdir already in [midi]
        let input = r#"[midi]
mididevice=mt32
fluid.soundfont=.\mt32\SoundCanvas.sf2
mt32.romdir=.\mt32

[autoexec]
@mount c .\eXoDOS\game
c:
"#;

        let output = rewrite_paths(input, game_dir, cached_dir, Some(rom_dir), false);

        // mt32.romdir should be rewritten in place, not duplicated
        let romdir_count = output.matches("mt32.romdir=").count();
        assert_eq!(romdir_count, 1, "mt32.romdir should appear exactly once");
        assert!(output.contains("mt32.romdir=/home/user/roms/mt32"));
        // mididevice should be left as-is
        assert!(output.contains("mididevice=mt32"));
        // soundfont should be left untouched
        assert!(output.contains("fluid.soundfont=.\\mt32\\SoundCanvas.sf2"));
    }

    #[test]
    fn test_mt32_ece_style_conf_rewrite() {
        let game_dir = Path::new("/game/dir");
        let cached_dir = Path::new("/cached/dir");
        let rom_dir = Path::new("/home/user/roms/mt32");

        // DOSBox ECE style conf (keys under [midi])
        let input = r#"[midi]
fluid.soundfont=.\mt32\SoundCanvas.sf2
mt32.romdir=.\mt32

[autoexec]
@mount c .\eXoDOS\game
c:
"#;

        let output = rewrite_paths(input, game_dir, cached_dir, Some(rom_dir), false);

        // soundfont left alone, romdir rewritten
        assert!(output.contains("fluid.soundfont=.\\mt32\\SoundCanvas.sf2"));
        assert!(output.contains("mt32.romdir=/home/user/roms/mt32"));
    }

    #[test]
    fn test_mt32_no_rewrite_without_rom_dir() {
        let game_dir = Path::new("/game/dir");
        let cached_dir = Path::new("/cached/dir");

        let input = r#"[midi]
mt32.romdir=.\mt32

[autoexec]
@mount c .\eXoDOS\dune
"#;

        let output = rewrite_paths(input, game_dir, cached_dir, None, false);

        // Without mt32_rom_dir, the mt32 line should stay unchanged
        assert!(output.contains("mt32.romdir=.\\mt32"));
    }

    #[test]
    fn test_mt32_comments_and_sections_preserved() {
        let rom_dir = Path::new("/home/user/roms/mt32");

        assert_eq!(
            rewrite_mt32_line("# mt32.romdir=something", rom_dir),
            "# mt32.romdir=something"
        );
        assert_eq!(rewrite_mt32_line("[mt32]", rom_dir), "[mt32]");
        assert_eq!(rewrite_mt32_line("sbtype=sb16", rom_dir), "sbtype=sb16");
    }

    #[test]
    fn test_adapt_conf_with_mt32() {
        let temp_game = TempDir::new().unwrap();
        let temp_cache = TempDir::new().unwrap();
        let rom_dir = Path::new("/home/user/roms/mt32");

        let cached_dir = temp_cache.path();

        let conf_content = r#"[midi]
mt32.romdir=.\mt32

[autoexec]
MOUNT C ".\game"
"#;

        fs::write(cached_dir.join("dosbox.conf"), conf_content).unwrap();

        let result = adapt_conf(temp_game.path(), cached_dir, Some(rom_dir)).unwrap();
        let adapted = fs::read_to_string(&result).unwrap();

        assert!(adapted.contains("mt32.romdir=/home/user/roms/mt32"));
    }

    #[test]
    fn test_gl_scaling_forced_true() {
        let game_dir = Path::new("/game/dir");
        let cached_dir = Path::new("/cached/dir");

        let input = r#"[sdl]
fullscreen=false
using_gl_scaling=false
output=opengl

[autoexec]
c:
"#;

        let output = rewrite_paths(input, game_dir, cached_dir, None, false);

        assert!(output.contains("using_gl_scaling=true"));
        assert!(!output.contains("using_gl_scaling=false"));
        // Other [sdl] settings preserved
        assert!(output.contains("fullscreen=false"));
        if cfg!(target_os = "windows") {
            assert!(output.contains("output=auto"));
        } else {
            assert!(output.contains("output=opengl"));
        }
    }

    #[test]
    fn test_gl_scaling_already_true() {
        let game_dir = Path::new("/game/dir");
        let cached_dir = Path::new("/cached/dir");

        let input = r#"[sdl]
using_gl_scaling=true

[autoexec]
c:
"#;

        let output = rewrite_paths(input, game_dir, cached_dir, None, false);

        let count = output.matches("using_gl_scaling=true").count();
        assert_eq!(count, 1, "using_gl_scaling should appear exactly once");
    }

    #[test]
    fn test_gl_scaling_injected_when_missing() {
        let game_dir = Path::new("/game/dir");
        let cached_dir = Path::new("/cached/dir");

        let input = r#"[sdl]
fullscreen=false
output=opengl

[autoexec]
c:
"#;

        let output = rewrite_paths(input, game_dir, cached_dir, None, false);

        assert!(output.contains("using_gl_scaling=true"));
        assert!(output.contains("fullscreen=false"));
    }

    #[test]
    fn test_gl_scaling_added_when_no_sdl_section() {
        let game_dir = Path::new("/game/dir");
        let cached_dir = Path::new("/cached/dir");

        let input = r#"[autoexec]
c:
game.exe
"#;

        let output = rewrite_paths(input, game_dir, cached_dir, None, false);

        assert!(output.contains("[sdl]"));
        assert!(output.contains("using_gl_scaling=true"));
    }

    #[test]
    fn test_mixer_midi_boost_with_mt32() {
        let game_dir = Path::new("/game/dir");
        let cached_dir = Path::new("/cached/dir");
        let rom_dir = Path::new("/home/user/roms/mt32");

        let input = r#"[sdl]
fullscreen=false

[midi]
mt32.romdir=.\mt32

[autoexec]
@echo off
MOUNT C ".\game"
c:
game.exe
"#;

        let output = rewrite_paths(input, game_dir, cached_dir, Some(rom_dir), false);

        // MIXER boost should appear right after [autoexec]
        let autoexec_pos = output.find("[autoexec]").unwrap();
        let mixer_pos = output.find("@MIXER MIDI 200:200").unwrap();
        assert!(
            mixer_pos > autoexec_pos,
            "MIXER should come after [autoexec]"
        );
        // Game commands should come after the MIXER boost
        let echo_pos = output.find("@echo off").unwrap();
        assert!(echo_pos > mixer_pos, "@echo off should come after MIXER");
    }

    #[test]
    fn test_no_mixer_boost_without_mt32() {
        let game_dir = Path::new("/game/dir");
        let cached_dir = Path::new("/cached/dir");

        let input = r#"[sdl]
fullscreen=false

[autoexec]
@echo off
c:
"#;

        let output = rewrite_paths(input, game_dir, cached_dir, None, false);

        assert!(
            !output.contains("@MIXER"),
            "No MIXER injection without mt32_rom_dir"
        );
    }

    #[test]
    fn test_full_conf_gl_scaling_and_mixer() {
        let game_dir = Path::new("/game/dir");
        let cached_dir = Path::new("/cached/dir");
        let rom_dir = Path::new("/home/user/roms/mt32");

        let input = r#"[sdl]
fullscreen=false
using_gl_scaling=false
output=opengl

[midi]
mididevice=auto

[mt32]
romdir=.\mt32

[autoexec]
@echo off
MOUNT C ".\game"
c:
game.exe
exit
"#;

        let output = rewrite_paths(input, game_dir, cached_dir, Some(rom_dir), false);

        // GL scaling forced true
        assert!(output.contains("using_gl_scaling=true"));
        assert!(!output.contains("using_gl_scaling=false"));
        // MT-32 romdir rewritten
        assert!(output.contains("romdir=/home/user/roms/mt32"));
        // DOSBox-X mt32.romdir injected into [midi]
        assert!(output.contains("mt32.romdir=/home/user/roms/mt32"));
        // MIXER boost present
        assert!(output.contains("@MIXER MIDI 200:200"));
        // Other settings preserved
        assert!(output.contains("fullscreen=false"));
        if cfg!(target_os = "windows") {
            assert!(output.contains("output=auto"));
        } else {
            assert!(output.contains("output=opengl"));
        }
        assert!(output.contains("mididevice=auto"));
    }

    #[test]
    fn test_resolve_path_case_insensitive() {
        let temp = TempDir::new().unwrap();
        let base = temp.path();

        // Create directory with uppercase name (as extracted from zip)
        fs::create_dir_all(base.join("eXoWin3x/MSEncart/CD")).unwrap();
        fs::write(base.join("eXoWin3x/MSEncart/CD/cd.iso"), "fake-iso").unwrap();

        // Resolve with lowercase 'cd' (as referenced in dosbox.conf)
        let resolved = resolve_path_case_insensitive(base, "eXoWin3x/MSEncart/cd/cd.iso");
        assert!(
            resolved.exists(),
            "Case-insensitive resolution should find CD/cd.iso via cd/cd.iso: {:?}",
            resolved
        );
        // On case-sensitive filesystems (Linux), verify the actual disk case is resolved.
        // macOS/Windows filesystems are already case-insensitive, so exact.exists()
        // returns true for any casing and the function keeps the literal component.
        #[cfg(target_os = "linux")]
        assert!(
            resolved.to_string_lossy().contains("/CD/"),
            "Should resolve to actual case 'CD': {:?}",
            resolved
        );
    }

    #[test]
    fn test_resolve_path_case_insensitive_fallback() {
        let temp = TempDir::new().unwrap();
        let base = temp.path();

        // Path that doesn't exist — should return the literal join
        let resolved = resolve_path_case_insensitive(base, "nonexistent/path/file.txt");
        assert_eq!(resolved, base.join("nonexistent/path/file.txt"));
    }

    #[test]
    fn test_rewrite_unquoted_mount_case_insensitive() {
        let temp = TempDir::new().unwrap();
        let game_dir = Path::new("/game/dir");
        let cached_dir = temp.path();

        // Simulate extracted game data with uppercase CD directory
        fs::create_dir_all(cached_dir.join("eXoWin3x/MSEncart/CD")).unwrap();
        fs::write(cached_dir.join("eXoWin3x/MSEncart/CD/cd.iso"), "fake-iso").unwrap();

        // dosbox.conf references lowercase 'cd'
        let input = r#"
[autoexec]
mount c .\eXoWin3x\MSEncart
imgmount d .\eXoWin3x\MSEncart\cd\cd.iso -t cdrom
c:
exit
"#;

        let output = rewrite_paths(input, game_dir, cached_dir, None, false);

        // On Linux (case-sensitive FS), the path should resolve to actual case on disk.
        // On macOS/Windows (case-insensitive FS), the filesystem handles it natively
        // so the literal component is kept — just verify the path is present.
        #[cfg(target_os = "linux")]
        assert!(
            output.contains("/CD/cd.iso"),
            "Should resolve lowercase 'cd' to uppercase 'CD': {}",
            output
        );
        #[cfg(not(target_os = "linux"))]
        assert!(
            output.to_lowercase().contains("/cd/cd.iso"),
            "Rewritten path should contain cd.iso: {}",
            output
        );
    }

    #[test]
    fn test_xms_false_overridden_to_true() {
        let game_dir = Path::new("/game/dir");
        let cached_dir = Path::new("/cached/dir");

        let input = r#"[dos]
xms            = false
ems            = true
umb            = false

[autoexec]
c:
"#;

        let output = rewrite_paths(input, game_dir, cached_dir, None, false);

        assert!(
            output.contains("xms            = true"),
            "xms=false should be overridden to true: {}",
            output
        );
        // ems and umb should be untouched
        assert!(output.contains("ems            = true"));
        assert!(output.contains("umb            = false"));
    }

    #[test]
    fn test_xms_true_left_alone() {
        let game_dir = Path::new("/game/dir");
        let cached_dir = Path::new("/cached/dir");

        let input = r#"[dos]
xms = true
ems = true

[autoexec]
c:
"#;

        let output = rewrite_paths(input, game_dir, cached_dir, None, false);

        assert!(output.contains("xms = true"));
        let xms_count = output.matches("xms").count();
        assert_eq!(xms_count, 1, "xms should appear exactly once");
    }

    #[test]
    fn test_xms_override_preserves_key_format() {
        let game_dir = Path::new("/game/dir");
        let cached_dir = Path::new("/cached/dir");

        // Test with different whitespace styles
        let input = "[dos]\nXMS=false\n[autoexec]\nc:\n";
        let output = rewrite_paths(input, game_dir, cached_dir, None, false);
        assert!(
            output.contains("XMS= true"),
            "Should preserve original key casing: {}",
            output
        );
    }

    #[test]
    fn test_vhdmake_path_rewriting() {
        let game_dir = Path::new("/game/dir");
        let cached_dir = Path::new("/cached/dir");

        let input =
            r#"VHDMAKE ".\emulators\dosbox\x98\install.vhd" ".\emulators\dosbox\x98\child.vhd" /q"#;
        let output = rewrite_line(input, game_dir, cached_dir);

        assert!(
            output.contains(&format!(
                r#""{}""#,
                path_to_dosbox_string(&cached_dir.join("emulators/dosbox/x98/install.vhd"))
            )),
            "VHDMAKE install.vhd path should be rewritten: {}",
            output
        );
        assert!(
            output.contains(&format!(
                r#""{}""#,
                path_to_dosbox_string(&cached_dir.join("emulators/dosbox/x98/child.vhd"))
            )),
            "VHDMAKE child.vhd path should be rewritten: {}",
            output
        );
    }

    #[test]
    fn test_win9x_autoexec_section_rewriting() {
        let game_dir = Path::new("/game/dir");
        let cached_dir = Path::new("/cached/dir");

        let input = r#"[sdl]
fullscreen=false

[autoexec]
@echo off
VHDMAKE ".\emulators\dosbox\x98\install.vhd" ".\emulators\dosbox\x98\child.vhd" /q
IMGMOUNT C ".\emulators\dosbox\x98\child.vhd" -size 512,63,16,520 -fs none
IMGMOUNT D ".\cd\cd.iso" -t iso
BOOT C:
"#;

        let output = rewrite_paths(input, game_dir, cached_dir, None, false);

        // VHDMAKE paths should be rewritten
        assert!(
            output.contains("/cached/dir/emulators/dosbox/x98/install.vhd"),
            "VHDMAKE install path should be rewritten: {}",
            output
        );
        assert!(
            output.contains("/cached/dir/emulators/dosbox/x98/child.vhd"),
            "VHDMAKE child path should be rewritten: {}",
            output
        );
        // IMGMOUNT paths should also be rewritten
        assert!(
            output.contains("/cached/dir/emulators/dosbox/x98/child.vhd"),
            "IMGMOUNT path should be rewritten: {}",
            output
        );
        assert!(
            output.contains("/cached/dir/cd/cd.iso"),
            "IMGMOUNT iso path should be rewritten: {}",
            output
        );
    }

    #[test]
    fn test_boot_dash_l_rewritten_to_boot_colon() {
        let game_dir = Path::new("/game/dir");
        let cached_dir = Path::new("/cached/dir");

        let input = "[autoexec]\nBOOT -l c\n";
        let output = rewrite_paths(input, game_dir, cached_dir, None, false);
        assert!(
            output.contains("BOOT C:"),
            "BOOT -l c should become BOOT C:: {}",
            output
        );
        assert!(
            !output.contains("-l"),
            "Original -l should be removed: {}",
            output
        );
    }

    #[test]
    fn test_boot_dash_l_case_insensitive() {
        let game_dir = Path::new("/game/dir");
        let cached_dir = Path::new("/cached/dir");

        let input = "[autoexec]\nboot -l C\n";
        let output = rewrite_paths(input, game_dir, cached_dir, None, false);
        assert!(
            output.contains("BOOT C:"),
            "boot -l C should become BOOT C:: {}",
            output
        );
    }

    #[test]
    fn test_boot_colon_syntax_unchanged() {
        let game_dir = Path::new("/game/dir");
        let cached_dir = Path::new("/cached/dir");

        let input = "[autoexec]\nBOOT C:\n";
        let output = rewrite_paths(input, game_dir, cached_dir, None, false);
        assert!(
            output.contains("BOOT C:"),
            "BOOT C: should remain unchanged: {}",
            output
        );
    }

    #[test]
    fn test_win9x_vmemsize_auto_forced_to_8() {
        let game_dir = Path::new("/game/dir");
        let cached_dir = Path::new("/cached/dir");

        let input = "[video]\nvmemsize                = -1\nvmemsizekb              = 0\n";
        let output = rewrite_paths(input, game_dir, cached_dir, None, true);
        assert!(
            output.contains("vmemsize                = 8"),
            "vmemsize=-1 should be forced to 8 for Win9x: {}",
            output
        );
        assert!(
            output.contains("vmemsizekb              = 0"),
            "vmemsizekb should be unchanged: {}",
            output
        );
    }

    #[test]
    fn test_win9x_vmemsize_explicit_preserved() {
        let game_dir = Path::new("/game/dir");
        let cached_dir = Path::new("/cached/dir");

        let input = "[video]\nvmemsize                = 4\n";
        let output = rewrite_paths(input, game_dir, cached_dir, None, true);
        assert!(
            output.contains("vmemsize                = 4"),
            "explicit vmemsize should be preserved: {}",
            output
        );
    }

    #[test]
    fn test_non_win9x_vmemsize_unchanged() {
        let game_dir = Path::new("/game/dir");
        let cached_dir = Path::new("/cached/dir");

        let input = "[video]\nvmemsize                = -1\n";
        let output = rewrite_paths(input, game_dir, cached_dir, None, false);
        assert!(
            output.contains("vmemsize                = -1"),
            "vmemsize should be unchanged for non-Win9x: {}",
            output
        );
    }

    #[test]
    fn test_win9x_forces_automount_false() {
        let game_dir = Path::new("/game");
        let cached_dir = Path::new("/cache");
        let input = "[dos]\nautomount=true\nautomountall=true\n[autoexec]\n";
        let output = rewrite_paths(input, game_dir, cached_dir, None, true);
        assert!(
            output.contains("automount= false"),
            "automount not forced: {}",
            output
        );
        assert!(
            output.contains("automountall= false"),
            "automountall not forced: {}",
            output
        );
    }

    #[test]
    fn test_non_win9x_keeps_automount() {
        let game_dir = Path::new("/game");
        let cached_dir = Path::new("/cache");
        let input = "[dos]\nautomount=true\n[autoexec]\n";
        let output = rewrite_paths(input, game_dir, cached_dir, None, false);
        assert!(
            output.contains("automount=true"),
            "automount should not change for non-win9x: {}",
            output
        );
    }

    #[test]
    fn test_resolve_path_ampersand_vs_and() {
        let temp_dir = TempDir::new().unwrap();
        let game_dir = temp_dir
            .path()
            .join("Command And Conquer - Red Alert (1996)");
        fs::create_dir_all(&game_dir).unwrap();
        let cue_file = game_dir.join("cd2.cue");
        fs::write(&cue_file, "dummy").unwrap();

        let result = resolve_path_case_insensitive(
            temp_dir.path(),
            "Command & Conquer - Red Alert (1996)/cd2.cue",
        );
        assert!(result.exists(), "Should resolve & to And: {:?}", result);
        assert_eq!(result, cue_file);
    }

    #[test]
    fn test_resolve_path_and_vs_ampersand() {
        let temp_dir = TempDir::new().unwrap();
        let game_dir = temp_dir.path().join("Tom & Jerry");
        fs::create_dir_all(&game_dir).unwrap();
        let file = game_dir.join("game.exe");
        fs::write(&file, "dummy").unwrap();

        let result = resolve_path_case_insensitive(temp_dir.path(), "Tom And Jerry/game.exe");
        assert!(result.exists(), "Should resolve And to &: {:?}", result);
        assert_eq!(result, file);
    }
}
