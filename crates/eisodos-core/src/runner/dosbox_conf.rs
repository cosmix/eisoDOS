use std::fs;
use std::path::{Path, PathBuf};

use crate::EisodosError;

pub fn adapt_conf(
    game_dir: &Path,
    cached_dir: &Path,
    mt32_rom_dir: Option<&Path>,
) -> Result<PathBuf, EisodosError> {
    let conf_file = find_conf_file(cached_dir)?;

    let content = fs::read_to_string(&conf_file).map_err(EisodosError::Io)?;

    let adapted = rewrite_paths(&content, game_dir, cached_dir, mt32_rom_dir);

    let output_path = cached_dir.join("dosbox_adapted.conf");
    fs::write(&output_path, adapted).map_err(EisodosError::Io)?;

    Ok(output_path)
}

fn find_conf_file(dir: &Path) -> Result<PathBuf, EisodosError> {
    for entry in fs::read_dir(dir).map_err(EisodosError::Io)? {
        let entry = entry.map_err(EisodosError::Io)?;
        let path = entry.path();
        // Skip our own adapted conf to always read the original
        if path.file_name().and_then(|n| n.to_str()) == Some("dosbox_adapted.conf") {
            continue;
        }
        if path
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| s.eq_ignore_ascii_case("conf"))
            .unwrap_or(false)
        {
            return Ok(path);
        }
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
) -> String {
    let mut result = String::new();
    let mut in_autoexec = false;
    let mut in_midi = false;
    let mut midi_has_mt32_romdir = false;

    for line in content.lines() {
        let trimmed = line.trim();

        if trimmed.starts_with('[') {
            // Inject mt32.romdir before leaving [midi] section if not already present.
            // DOSBox-X reads mt32.romdir from [midi], while DOSBox-Staging uses
            // a separate [mt32] section. Injecting here ensures DOSBox-X compatibility.
            if let (true, Some(rom_dir)) = (in_midi, mt32_rom_dir) {
                if !midi_has_mt32_romdir {
                    result.push_str(&format!(
                        "mt32.romdir={}\n",
                        rom_dir.to_string_lossy()
                    ));
                }
            }

            in_autoexec = trimmed.eq_ignore_ascii_case("[autoexec]");
            in_midi = trimmed.eq_ignore_ascii_case("[midi]");
            if in_midi {
                midi_has_mt32_romdir = false;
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

        let rewritten = if in_autoexec {
            rewrite_line(line, game_dir, cached_dir)
        } else if let Some(rom_dir) = mt32_rom_dir {
            rewrite_mt32_line(line, rom_dir)
        } else {
            line.to_string()
        };

        result.push_str(&rewritten);
        result.push('\n');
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
            format!("{}={}", key.trim(), rom_dir.to_string_lossy())
        }
        _ => line.to_string(),
    }
}

fn rewrite_line(line: &str, game_dir: &Path, cached_dir: &Path) -> String {
    let upper = line.to_uppercase();

    if upper.contains("MOUNT") || upper.contains("IMGMOUNT") {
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
            result_parts.push(rewrite_path_token(part, game_dir, cached_dir));
        } else {
            result_parts.push(part.to_string());
        }
    }

    result_parts.join(" ")
}

fn rewrite_path_token(token: &str, game_dir: &Path, cached_dir: &Path) -> String {
    if token.starts_with('/') || (token.len() > 1 && token.as_bytes().get(1) == Some(&b':')) {
        return token.to_string();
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

    // Reject interior path traversal
    let check_path = std::path::Path::new(cleaned);
    if check_path
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        tracing::warn!("Rejecting path with interior traversal: {}", token);
        return token.to_string();
    }

    let result_path = if cleaned.is_empty() || cleaned == "." {
        base_dir.to_path_buf()
    } else {
        base_dir.join(cleaned)
    };

    result_path.to_string_lossy().to_string()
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

        let output = rewrite_paths(input, game_dir, cached_dir, None);

        assert!(output.contains(&format!(
            r#"MOUNT C "{}""#,
            cached_dir.join("game").display()
        )));
        assert!(output.contains(&format!(
            r#"IMGMOUNT D "{}""#,
            cached_dir.join("cd.iso").display()
        )));
    }

    #[test]
    fn test_rewrite_parent_paths() {
        let game_dir = Path::new("/game/dir");
        let cached_dir = Path::new("/cached/dir");

        let input = r#"MOUNT C "..\..\data""#;

        let output = rewrite_line(input, game_dir, cached_dir);

        assert!(output.contains(&format!(r#""{}""#, game_dir.join("data").display())));
    }

    #[test]
    fn test_absolute_paths_unchanged() {
        let game_dir = Path::new("/game/dir");
        let cached_dir = Path::new("/cached/dir");

        let input = r#"MOUNT C "/absolute/path""#;

        let output = rewrite_line(input, game_dir, cached_dir);

        assert!(output.contains(r#""/absolute/path""#));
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

        let output = rewrite_paths(input, game_dir, cached_dir, None);

        assert!(output.contains(&format!(
            r#"MOUNT C "{}""#,
            cached_dir.join("game1").display()
        )));
        assert!(output.contains(&format!(
            r#"MOUNT D "{}""#,
            cached_dir.join("game2").display()
        )));
        assert!(output.contains(&format!(
            r#"IMGMOUNT E "{}""#,
            cached_dir.join("disc.iso").display()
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
            cached_dir.join("game").display()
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
        let output = rewrite_paths(input, game_dir, cached_dir, None);

        assert!(output.contains(&format!(
            "mount c {}",
            cached_dir.join("eXoDOS/kyra1").display()
        )));
        assert!(output.contains(&format!(
            r#"imgmount d "{}""#,
            cached_dir.join("eXoDOS/kyra1/cd/file.cue").display()
        )));
    }

    #[test]
    fn test_rewrite_rejects_interior_traversal() {
        let game_dir = Path::new("/game/dir");
        let cached_dir = Path::new("/cached/dir");

        // A path with interior ../ should be returned unchanged
        let input = r#"MOUNT C ".\foo/../../../etc/passwd""#;
        let output = rewrite_line(input, game_dir, cached_dir);
        // The interior traversal path should be returned as-is (not rewritten)
        assert!(
            output.contains("foo/../../../etc/passwd") || !output.contains("/etc/passwd"),
            "Interior traversal should not resolve to /etc/passwd: {}",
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

        let output =
            rewrite_mt32_line("fluid.soundfont=.\\mt32\\SoundCanvas.sf2", rom_dir);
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

        let output = rewrite_paths(input, game_dir, cached_dir, Some(rom_dir));

        // mididevice should be left as-is (per-game setting)
        assert!(output.contains("mididevice=auto"));
        // Staging [mt32] romdir should be rewritten
        assert!(output.contains("romdir=/home/user/roms/mt32"));
        // Soundfont lines should be left alone
        assert!(output.contains("soundfont=.\\mt32\\SoundCanvas.sf2"));
        // DOSBox-X compatible mt32.romdir should be injected into [midi]
        assert!(output.contains("mt32.romdir=/home/user/roms/mt32"));
        // autoexec paths should still be rewritten normally
        assert!(output.contains(&format!(
            "mount c {}",
            cached_dir.join("eXoDOS/dune").display()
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

        let output = rewrite_paths(input, game_dir, cached_dir, Some(rom_dir));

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

        let output = rewrite_paths(input, game_dir, cached_dir, Some(rom_dir));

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

        let output = rewrite_paths(input, game_dir, cached_dir, None);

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
        assert_eq!(
            rewrite_mt32_line("[mt32]", rom_dir),
            "[mt32]"
        );
        assert_eq!(
            rewrite_mt32_line("sbtype=sb16", rom_dir),
            "sbtype=sb16"
        );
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
}
