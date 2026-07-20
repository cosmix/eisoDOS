pub mod game;
pub mod index;
pub mod parser;

pub use game::{CollectionSource, Game, Platform};
pub use index::{GameIndex, SearchResult};
pub use parser::parse_launchbox_xml;

use crate::EisodosError;
use std::io::Read;
use std::path::{Path, PathBuf};

/// Maximum allowed size for a catalog XML entry extracted from a collection
/// metadata zip. Real catalog XMLs run ~50-100 MB; this is a generous bound
/// against a zip-bomb entry exhausting disk space (finding 5.1).
const MAX_XML_SIZE: u64 = 512 * 1024 * 1024; // 512 MB

/// Resolve the path to the LaunchBox XML catalog for the eXoDOS collection.
///
/// If `source_path` is a file, returns it directly.
/// If it's a directory (eXoDOS root), auto-discovers the XML by:
/// 1. Checking `{root}/xml/all/MS-DOS.xml` (already extracted)
/// 2. Checking `{cache_dir}/xml/MS-DOS.xml` (previously extracted to cache)
/// 3. Extracting from `{root}/Content/XODOSMetadata.zip`
pub fn resolve_xml_path(source_path: &Path, cache_dir: &Path) -> Result<PathBuf, EisodosError> {
    let source = CollectionSource::exodos();
    resolve_xml_path_for(source_path, cache_dir, &source)
}

/// Resolve the path to the LaunchBox XML catalog for a given collection source.
///
/// If `source_path` is a file, returns it directly.
/// If it's a directory (collection root), auto-discovers the XML by:
/// 1. Checking `{root}/{source.xml_filename}` (already extracted)
/// 2. Checking `{cache_dir}/xml/{xml_basename}` (previously extracted to cache)
/// 3. Extracting from `{root}/{source.xml_zip_name}`
pub fn resolve_xml_path_for(
    source_path: &Path,
    cache_dir: &Path,
    source: &CollectionSource,
) -> Result<PathBuf, EisodosError> {
    if source_path.is_file() {
        return Ok(source_path.to_path_buf());
    }

    if !source_path.is_dir() {
        return Err(EisodosError::Config(format!(
            "source_path does not exist: {}",
            source_path.display()
        )));
    }

    // Check for already-extracted XML in place
    let extracted_in_place = source_path.join(source.xml_filename);
    if extracted_in_place.exists() {
        tracing::info!("Found XML catalog at: {}", extracted_in_place.display());
        return Ok(extracted_in_place);
    }

    // Derive a cache-friendly filename from the xml_filename
    // e.g. "xml/all/MS-DOS.xml" -> cache_dir/xml/MS-DOS.xml
    let xml_basename = Path::new(source.xml_filename)
        .file_name()
        .unwrap_or_default();
    let cached_xml = cache_dir.join("xml").join(xml_basename);
    if cached_xml.exists() {
        tracing::info!("Using cached XML catalog at: {}", cached_xml.display());
        return Ok(cached_xml);
    }

    // Try extracting from the metadata zip
    let zip_path = source_path.join(source.xml_zip_name);
    if zip_path.exists() {
        tracing::info!("Extracting XML catalog from: {}", zip_path.display());
        extract_xml_from_zip(&zip_path, source.xml_filename, &cached_xml)?;
        return Ok(cached_xml);
    }

    Err(EisodosError::Config(format!(
        "Could not find LaunchBox XML catalog. Looked for:\n  \
         - {}\n  \
         - {}\n  \
         - {}\n\
         Please set source_path to the collection root directory or directly to the XML file.",
        extracted_in_place.display(),
        cached_xml.display(),
        zip_path.display(),
    )))
}

fn extract_xml_from_zip(
    zip_path: &Path,
    entry_name: &str,
    dest: &Path,
) -> Result<(), EisodosError> {
    extract_xml_from_zip_with_limit(zip_path, entry_name, dest, MAX_XML_SIZE)
}

fn extract_xml_from_zip_with_limit(
    zip_path: &Path,
    entry_name: &str,
    dest: &Path,
    max_size: u64,
) -> Result<(), EisodosError> {
    let file = std::fs::File::open(zip_path)?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|e| EisodosError::Config(format!("Failed to open metadata zip: {}", e)))?;

    let mut xml_file = archive
        .by_name(entry_name)
        .map_err(|e| EisodosError::Config(format!("XML catalog not found in zip: {}", e)))?;

    // Reject on the declared size first (cheap, avoids touching disk at all).
    if xml_file.size() > max_size {
        return Err(EisodosError::Config(format!(
            "XML catalog entry '{}' declares {} bytes, exceeding the {} byte limit",
            entry_name,
            xml_file.size(),
            max_size
        )));
    }

    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let mut out = std::fs::File::create(dest)?;
    // The declared size above can lie about the zip's actual uncompressed
    // bytes; bound the copy independently so a corrupt/malicious header can't
    // bypass the check.
    let mut limited = (&mut xml_file).take(max_size + 1);
    let copied = std::io::copy(&mut limited, &mut out)?;
    if copied > max_size {
        drop(out);
        let _ = std::fs::remove_file(dest);
        return Err(EisodosError::Config(format!(
            "XML catalog entry '{}' exceeded the {} byte limit during extraction",
            entry_name, max_size
        )));
    }

    tracing::info!("Extracted XML catalog to: {}", dest.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::TempDir;

    fn write_test_zip(zip_path: &Path, entry_name: &str, content: &[u8]) {
        let file = std::fs::File::create(zip_path).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file(entry_name, options).unwrap();
        zip.write_all(content).unwrap();
        zip.finish().unwrap();
    }

    #[test]
    fn test_extract_xml_from_zip_within_limit_succeeds() {
        let temp_dir = TempDir::new().unwrap();
        let zip_path = temp_dir.path().join("meta.zip");
        write_test_zip(&zip_path, "catalog.xml", b"<LaunchBox></LaunchBox>");

        let dest = temp_dir.path().join("out.xml");
        extract_xml_from_zip_with_limit(&zip_path, "catalog.xml", &dest, 1024).unwrap();

        assert!(dest.exists());
        assert_eq!(
            std::fs::read_to_string(&dest).unwrap(),
            "<LaunchBox></LaunchBox>"
        );
    }

    #[test]
    fn test_extract_xml_from_zip_rejects_entry_exceeding_declared_size_limit() {
        let temp_dir = TempDir::new().unwrap();
        let zip_path = temp_dir.path().join("meta.zip");
        write_test_zip(&zip_path, "catalog.xml", b"<LaunchBox></LaunchBox>");

        let dest = temp_dir.path().join("out.xml");
        let result = extract_xml_from_zip_with_limit(&zip_path, "catalog.xml", &dest, 5);

        assert!(result.is_err());
        assert!(!dest.exists());
    }

    #[test]
    fn test_extract_xml_from_zip_missing_entry_errors() {
        let temp_dir = TempDir::new().unwrap();
        let zip_path = temp_dir.path().join("meta.zip");
        write_test_zip(&zip_path, "other.xml", b"data");

        let dest = temp_dir.path().join("out.xml");
        let result = extract_xml_from_zip_with_limit(&zip_path, "catalog.xml", &dest, MAX_XML_SIZE);

        assert!(result.is_err());
        assert!(!dest.exists());
    }

    #[test]
    fn test_resolve_xml_path_for_extracts_and_caches() {
        let temp_dir = TempDir::new().unwrap();
        let source_root = temp_dir.path().join("collection");
        std::fs::create_dir_all(&source_root).unwrap();
        let cache_dir = temp_dir.path().join("cache");

        let source = CollectionSource {
            xml_filename: "xml/all/MS-DOS.xml",
            xml_zip_name: "Content/XODOSMetadata.zip",
            metadata_zip_name: "Content/!DOSmetadata.zip",
            game_data_prefix: "eXo/eXoDOS",
            data_extraction_subdir: "eXoDOS",
        };

        let zip_dir = source_root.join("Content");
        std::fs::create_dir_all(&zip_dir).unwrap();
        write_test_zip(
            &zip_dir.join("XODOSMetadata.zip"),
            "xml/all/MS-DOS.xml",
            b"<LaunchBox></LaunchBox>",
        );

        let resolved = resolve_xml_path_for(&source_root, &cache_dir, &source).unwrap();
        assert!(resolved.exists());
        assert_eq!(
            std::fs::read_to_string(&resolved).unwrap(),
            "<LaunchBox></LaunchBox>"
        );

        // Second call should hit the cache path, not re-extract.
        let resolved_again = resolve_xml_path_for(&source_root, &cache_dir, &source).unwrap();
        assert_eq!(resolved, resolved_again);
    }
}
