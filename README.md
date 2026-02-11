# eisodos

A lightning fast DOS game launcher for [eXoDOS](https://www.retro-exo.com) collections mounted locally. Runs on Linux, macOS, and Windows. Browse, search, and launch 7,600+ DOS games with DOSBox integration within a couple of seconds. Sub-second filtering/searching, local game caching with on-the-fly ZIP extraction, and automatic DOSBox config adaptation for cached game copies.

## Features

- **CLI interface** with 7 subcommands: `list`, `run`, `info`, `cache`, `config`, `scan`, `resolve`
- **TUI interface** (default) with fuzzy search, game details panel, scrollable game list
- **DOSBox auto-detection** across native installs, Flatpak, and Snap (Linux), Homebrew/.app (macOS), or Program Files/PATH (Windows)
- **Auto-extraction** of XML catalog, game metadata, and game data from eXoDOS zips
- **Binary index caching** for fast startup with large catalogs (bincode serialization)
- **Game file caching** with zip extraction and recursive copy support
- **DOSBox config adaptation** rewrites relative paths for cached game copies

## Prerequisites

- A DOSBox variant: [DOSBox-X](https://dosbox-x.com) (recommended), [DOSBox Staging](https://dosbox-staging.github.io), or classic [DOSBox](https://www.dosbox.com)
- An eXoDOS v6 collection (mounted locally or, if you prefer, extracted)

## Quick Start

1. Install a DOSBox variant (DOSBox-X recommended)
2. Mount (preferred) or extract (why?!) your eXoDOS v6 collection
3. Install eisodos: `make install` (Linux/macOS) or `cargo install --path crates/eisodos` (all platforms)
4. Configure: set `source_path` in your config file to your eXoDOS directory
   - Linux/macOS: `~/.config/eisodos/config.toml`
   - Windows: `%APPDATA%\eisodos\config.toml`
5. Run: `eisodos`

## Setup

### 1. Configure eisodos

```bash
# Show config file location and current settings
eisodos config show

# Edit the config file
# Set source_path to your eXoDOS root directory
$EDITOR ~/.config/eisodos/config.toml        # Linux/macOS
notepad %APPDATA%\eisodos\config.toml        # Windows
```

Example `config.toml`:

```toml
# Linux/macOS
source_path = "/mnt/exodos"

# Windows (mapped network drive or local path)
source_path = "Z:\\eXoDOS"
```

Optional: If your games root differs from `source_path` (e.g., a separate partition or mount point):

```toml
source_path = "/mnt/exodos"
games_root = "/mnt/games/exodos"
```

eisodos will automatically:

- Extract the XML catalog from `Content/XODOSMetadata.zip`
- Extract game metadata from `Content/!DOSmetadata.zip` on demand
- Extract game data from `eXo/eXoDOS/*.zip` when launching games

### 2. Build the index

```bash
eisodos scan
```

This parses the LaunchBox XML and creates a binary index for fast lookups.

### 3. Verify DOSBox detection

```bash
eisodos resolve
```

Shows all detected DOSBox installations and which one is selected.

## Usage

### TUI mode (default)

```bash
eisodos
```

Opens a terminal UI with:

- **Search**: Type to fuzzy-search game titles (always active)
- **Navigate**: Up/Down arrow keys, PageUp/PageDown (jump 20), Home/End
- **Launch**: Enter to run selected game
- **Delete cache**: Delete key or Ctrl+D to remove cached game files
- **Clear search**: Esc
- **Quit**: Ctrl+Q or Ctrl+C

### CLI commands

```bash
eisodos list                    # List all games
eisodos list "doom"             # Fuzzy search for games
eisodos info "DOOM"             # Show game details
eisodos run "DOOM"              # Launch a game
eisodos scan                    # Rebuild the game index
eisodos resolve                 # Show DOSBox installations
eisodos config show             # Show configuration
eisodos config path             # Print config file path
eisodos cache list              # List cached games
eisodos cache remove <game-id>  # Remove a game from cache
eisodos cache clear             # Clear entire cache
```

## eXoDOS Directory Structure

eisodos expects the following structure relative to your eXoDOS root:

```text
<exodos_root>/
  xml/all/MS-DOS.xml              <- Game catalog (auto-extracted from XODOSMetadata.zip)
  eXo/eXoDOS/
    !dos/<game_folder>/           <- Game metadata (auto-extracted on demand)
      dosbox.conf
      *.bat
    <game>.zip                    <- Game data (auto-extracted on launch)
  Content/
    XODOSMetadata.zip             <- Source for catalog XML
    !DOSmetadata.zip              <- Source for game metadata
```

## Building and Installation

### Building from source

```bash
cargo build --release
```

The binary is at `target/release/eisodos`.

### Installation

```bash
# Linux/macOS
make install                          # Installs to ~/.local/bin/eisodos
sudo make install PREFIX=/usr/local   # System-wide install

# All platforms (via cargo)
cargo install --path crates/eisodos
```

## Architecture

Two-crate workspace:

- **eisodos-core** - Library with game catalog parsing, DOSBox resolver, game runner, cache management, and configuration
- **eisodos** - Binary with CLI (clap) and TUI (ratatui/crossterm)

## Known Limitations

- The TUI clones the full game list into memory. For 7,600+ games this is acceptable but could be optimized.
- MT-32/SoundFont paths (.\mt32\) in some DOSBox configs may not resolve if the shared MT-32 files are not in the game cache.

## License

MIT License. See [LICENSE](LICENSE) for details.
