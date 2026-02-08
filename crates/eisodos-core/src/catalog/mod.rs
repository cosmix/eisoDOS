pub mod game;
pub mod index;
pub mod parser;

pub use game::Game;
pub use index::{GameIndex, SearchResult};
pub use parser::parse_launchbox_xml;

use crate::EisodosError;
use std::path::{Path, PathBuf};

/// Resolve the path to the LaunchBox XML catalog.
///
/// If `source_path` is a file, returns it directly.
/// If it's a directory (eXoDOS root), auto-discovers the XML by:
/// 1. Checking `{root}/xml/all/MS-DOS.xml` (already extracted)
/// 2. Checking `{cache_dir}/xml/MS-DOS.xml` (previously extracted to cache)
/// 3. Extracting from `{root}/Content/XODOSMetadata.zip`
pub fn resolve_xml_path(source_path: &Path, cache_dir: &Path) -> Result<PathBuf, EisodosError> {
    if source_path.is_file() {
        return Ok(source_path.to_path_buf());
    }

    if !source_path.is_dir() {
        return Err(EisodosError::Config(format!(
            "source_path does not exist: {}",
            source_path.display()
        )));
    }

    let extracted_in_place = source_path.join("xml/all/MS-DOS.xml");
    if extracted_in_place.exists() {
        tracing::info!("Found XML catalog at: {}", extracted_in_place.display());
        return Ok(extracted_in_place);
    }

    let cached_xml = cache_dir.join("xml").join("MS-DOS.xml");
    if cached_xml.exists() {
        tracing::info!("Using cached XML catalog at: {}", cached_xml.display());
        return Ok(cached_xml);
    }

    let zip_path = source_path.join("Content/XODOSMetadata.zip");
    if zip_path.exists() {
        tracing::info!("Extracting XML catalog from: {}", zip_path.display());
        extract_xml_from_zip(&zip_path, &cached_xml)?;
        return Ok(cached_xml);
    }

    Err(EisodosError::Config(format!(
        "Could not find LaunchBox XML catalog. Looked for:\n  \
         - {}\n  \
         - {}\n  \
         - {}\n\
         Please set source_path to the eXoDOS root directory or directly to the XML file.",
        extracted_in_place.display(),
        cached_xml.display(),
        zip_path.display(),
    )))
}

fn extract_xml_from_zip(zip_path: &Path, dest: &Path) -> Result<(), EisodosError> {
    let file = std::fs::File::open(zip_path)?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|e| EisodosError::Config(format!("Failed to open metadata zip: {}", e)))?;

    let mut xml_file = archive
        .by_name("xml/all/MS-DOS.xml")
        .map_err(|e| EisodosError::Config(format!("XML catalog not found in zip: {}", e)))?;

    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let mut out = std::fs::File::create(dest)?;
    std::io::copy(&mut xml_file, &mut out)?;

    tracing::info!("Extracted XML catalog to: {}", dest.display());
    Ok(())
}
