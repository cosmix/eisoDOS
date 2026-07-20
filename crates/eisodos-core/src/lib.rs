pub mod cache;
pub mod catalog;
pub mod config;
pub(crate) mod path_sanitizer;
pub mod resolver;
pub mod runner;

pub use catalog::game::{CollectionSource, Platform};
pub use catalog::Game;
pub use config::EisodosConfig;

use std::io;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum EisodosError {
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),

    #[error("XML parsing error: {0}")]
    Xml(#[from] quick_xml::DeError),

    #[error("configuration error: {0}")]
    Config(String),

    #[error("cache error: {0}")]
    Cache(String),

    #[error("DOSBox resolver error: {0}")]
    Resolver(String),

    #[error("runner error: {0}")]
    Runner(String),

    #[error("index error: {0}")]
    Index(String),
}
