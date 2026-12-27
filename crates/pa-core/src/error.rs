use std::path::PathBuf;

use thiserror::Error;

/// Domain-level errors returned by `pa-core`.
#[derive(Debug, Error)]
pub enum CoreError {
    #[error("invalid SKILL.md frontmatter: {0}")]
    InvalidFrontmatter(String),

    #[error("missing required frontmatter field `{0}`")]
    MissingFrontmatterField(&'static str),

    #[error("dependency cycle detected involving skill `{0}`")]
    DependencyCycle(String),

    #[error("unknown skill `{0}` in dependency graph")]
    UnknownSkill(String),

    #[error("manifest serialization/deserialization failed: {0}")]
    ManifestToml(#[from] toml::de::Error),

    #[error("lockfile serialization/deserialization failed: {0}")]
    LockfileJson(#[from] serde_json::Error),

    #[error("invalid config key path `{0}`")]
    InvalidKeyPath(String),

    #[error("config merge failed at `{path}`: {message}")]
    ConfigMerge { path: PathBuf, message: String },

    #[error("unsafe path `{path}`: {message}")]
    PathGuard { path: PathBuf, message: String },

    #[error("rollback incomplete: {failures}. Original failure: {cause}")]
    Rollback {
        #[source]
        cause: Box<CoreError>,
        failures: String,
    },

    #[error("I/O error at `{path}`: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

pub type CoreResult<T> = Result<T, CoreError>;
