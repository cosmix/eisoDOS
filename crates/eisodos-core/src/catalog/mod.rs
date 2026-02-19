pub mod game;
pub mod index;
pub mod parser;

pub use game::{CollectionSource, Game, Platform};
pub use index::{GameIndex, SearchResult};
pub use parser::parse_launchbox_xml;

use crate::EisodosError;
use std::path::{Path, PathBuf};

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
    let file = std::fs::File::open(zip_path)?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|e| EisodosError::Config(format!("Failed to open metadata zip: {}", e)))?;

    let mut xml_file = archive
        .by_name(entry_name)
        .map_err(|e| EisodosError::Config(format!("XML catalog not found in zip: {}", e)))?;

    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let mut out = std::fs::File::create(dest)?;
    std::io::copy(&mut xml_file, &mut out)?;

    tracing::info!("Extracted XML catalog to: {}", dest.display());
    Ok(())
}
