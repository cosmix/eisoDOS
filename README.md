# eisoDOS

A lightning fast game launcher for [eXoDOS](https://www.retro-exo.com) and [eXoWin3x](https://www.retro-exo.com) collections mounted locally. Runs on Linux, macOS, and Windows. Browse, search, and launch 7,600+ DOS games and 1,100+ Windows 3.x games with DOSBox integration within a couple of seconds. Sub-second filtering/searching, local game caching with on-the-fly ZIP extraction, and automatic DOSBox config adaptation for cached game copies.

## Features

- **CLI interface** with 7 subcommands: `list`, `run`, `info`, `cache`, `config`, `scan`, `resolve`
- **TUI interface** (default) with fuzzy search, game details panel, scrollable game list
- **DOSBox auto-detection** across native installs, Flatpak, and Snap (Linux), Homebrew/.app (macOS), or Program Files/PATH (Windows)
- **Multi-collection support** for eXoDOS (DOS) and eXoWin3x (Windows 3.x) with per-platform filtering
- **Auto-extraction** of XML catalog, game metadata, and game data from eXoDOS/eXoWin3x zips
- **Binary index caching** for fast startup with large catalogs (bincode serialization)
- **Game file caching** with zip extraction and recursive copy support
- **Win3.1 base sharing** via hardlinks — a shared Windows 3.1 base is extracted once and hardlinked into each Win3x game cache, saving significant disk space
- **DOSBox config adaptation** rewrites relative paths for cached game copies

## Prerequisites

- A DOSBox variant: [DOSBox-X](https://dosbox-x.com) (recommended), [DOSBox Staging](https://dosbox-staging.github.io), or classic [DOSBox](https://www.dosbox.com)
- An eXoDOS v6 collection (mounted locally or, if you prefer, extracted)
- Optionally, an eXoWin3x collection for Windows 3.x games

## Quick Start

1. Install a DOSBox variant (DOSBox-X recommended)
2. Mount (preferred) or extract (why?!) your eXoDOS v6 collection
3. Install eisoDOS: `make install` (Linux/macOS) or `cargo install --path crates/eisodos` (all platforms)
4. Configure: set `source_path` in your config file to your eXoDOS directory (and optionally `win3x_source_path` for eXoWin3x)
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
win3x_source_path = "/mnt/exowin3x"   # optional

# Windows (mapped network drive or local path)
source_path = "Z:\\eXoDOS"
win3x_source_path = "Z:\\eXoWin3x"    # optional
```

eisodos will automatically:

- Extract the XML catalog from `Content/XODOSMetadata.zip` (and `Content/XOWin3xMetadata.zip` for Win3x)
- Extract game metadata from `Content/!DOSmetadata.zip` (and `Content/!Win3Xmetadata.zip`) on demand
- Extract game data from `eXo/eXoDOS/*.zip` (and `eXo/eXoWin3x/*.zip`) when launching games
- For Win3x games, create a shared Windows 3.1 base and hardlink common files to save disk space

### 2. Mount your eXoDOS collection

If your eXoDOS collection lives on a NAS or network share, mount it first.

**Linux (SMB)**

```bash
sudo mount -t cifs //nas/exodos /mnt/exodos -o username=USER,uid=$(id -u),gid=$(id -g)
```

To mount at boot, add to `/etc/fstab`:

```
//nas/exodos /mnt/exodos cifs username=USER,password=PASS,uid=1000,gid=1000 0 0
```

**Linux (NFS)**

```bash
sudo mount -t nfs nas:/volume1/exodos /mnt/exodos
```

To mount at boot, add to `/etc/fstab`:

```
nas:/volume1/exodos /mnt/exodos nfs defaults 0 0
```

**macOS**

Open Finder, press Cmd+K, and enter `smb://nas/exodos` or `nfs://nas:/volume1/exodos`. The share appears under `/Volumes/exodos`.

Or via terminal:

```bash
# SMB
mount_smbfs //USER@nas/exodos /Volumes/exodos

# NFS
sudo mount -t nfs nas:/volume1/exodos /Volumes/exodos
```

**Windows**

Map a network drive in File Explorer (right-click "This PC" > "Map network drive") to `\\nas\exodos`, or via command line:

```cmd
net use Z: \\nas\exodos /persistent:yes
```

Then set `source_path` in your config to the mount point (`/mnt/exodos`, `/Volumes/exodos`, or `Z:\eXoDOS`).

### 3. Build the index

```bash
eisodos scan
```

This parses the LaunchBox XML and creates a binary index for fast lookups.

### 4. Verify DOSBox detection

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
- **Platform filter**: Ctrl+P to cycle between All / DOS / Win3x
- **Delete cache**: Delete key or Ctrl+D to remove cached game files
- **Clear search**: Esc
- **Quit**: Ctrl+Q or Ctrl+C

### CLI commands

```bash
eisodos list                    # List all games (DOS + Win3x)
eisodos list "doom"             # Fuzzy search for games
eisodos list --platform dos     # List DOS games only
eisodos list --platform win3x   # List Win3x games only
eisodos info "DOOM"             # Show game details
eisodos run "DOOM"              # Launch a game
eisodos run "Minesweeper" --platform win3x  # Launch a Win3x game
eisodos scan                    # Rebuild the game index
eisodos resolve                 # Show DOSBox installations
eisodos config show             # Show configuration
eisodos config path             # Print config file path
eisodos cache list              # List cached games
eisodos cache remove <game-id>  # Remove a game from cache
eisodos cache clear             # Clear entire cache
```

## Collection Directory Structures

### eXoDOS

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

### eXoWin3x

```text
<exowin3x_root>/
  xml/Windows 3x.xml             <- Game catalog (auto-extracted from XOWin3xMetadata.zip)
  eXo/eXoWin3x/
    !win3x/<game_folder>/        <- Game metadata (auto-extracted on demand)
      dosbox.conf
      *.bat
    <game>.zip                   <- Game data (each contains a full Windows 3.1 install)
  Content/
    XOWin3xMetadata.zip          <- Source for catalog XML
    !Win3Xmetadata.zip           <- Source for game metadata
```

Win3x games run Windows 3.1 inside DOSBox. Each game zip includes a full Windows 3.1 installation (~243 files), but eisodos optimizes this by extracting a shared base once and hardlinking common files into each game's cache directory.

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

## Releasing

```bash
scripts/release.sh 0.3.0    # accepts v0.3.0 too
```

This bumps the version in both `Cargo.toml` files, commits, creates an annotated git tag, and pushes everything. The binary's `--version` output is derived from the git tag at build time via `build.rs`, so it always stays in sync.

## Architecture

Two-crate workspace:

- **eisodos-core** - Library with game catalog parsing (eXoDOS + eXoWin3x), DOSBox resolver, game runner, cache management, and configuration
- **eisodos** - Binary with CLI (clap) and TUI (ratatui/crossterm), supporting per-platform filtering

## Known Limitations

- The TUI clones the full game list into memory. For 7,600+ games this is acceptable but could be optimized.
- MT-32/SoundFont paths (.\mt32\) in some DOSBox configs may not resolve if the shared MT-32 files are not in the game cache.

## License

MIT License. See [LICENSE](LICENSE) for details.
