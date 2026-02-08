# Concerns & Technical Debt

> Technical debt, warnings, issues, and improvements needed.
> This file is append-only - agents add discoveries, never delete.

(Add concerns as you discover them)

## source_path Config Inconsistency (HIGH PRIORITY)

The `source_path` config field is used inconsistently:

- catalog/parser.rs: Treats it as path to XML file (read_to_string)
- runner/copy.rs:12-13: Treats it as root dir, joins with "eXo/eXoDOS/!dos"
- runner/mod.rs:24-26: Same as copy.rs

These are mutually exclusive. MUST be resolved before v0.2.

### Recommended Fix

Split into two config fields: `xml_path` (LaunchBox XML) and `games_root` (eXoDOS root).
Or make source_path the root and derive XML path automatically.

## Hardcoded eXo/eXoDOS/!dos Path

runner/copy.rs and runner/mod.rs hardcode `source_path.join("eXo/eXoDOS/!dos")`.
But the XML's RootFolder field already contains the full relative path (e.g., `eXo\eXoDOS\!dos\captlsm`).
Should use game.root_folder from XML instead.

## eXoDOS Setup Not Automated

Users must manually:

1. Extract XODOSMetadata.zip to get the XML catalog
2. Extract !DOSmetadata.zip to get dosbox.conf files
3. Point config at extracted paths

eisodos should automate this setup or at least have a `setup` command.

## TUI Still Has Performance Issues for 7600+ Games

- GameIndex cloned into Vec (double memory)
- Matcher re-created on every keystroke
- No scrolling viewport in game list
