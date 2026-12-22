use thiserror::Error;

#[derive(Debug, Error)]
pub enum AutoEqError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Serialization error: {0}")]
    Serialization(String),

    #[error("Database error: {0}")]
    Database(String),

    #[error("Audio backend error: {0}")]
    AudioBackend(String),

    #[error("Access denied writing audio configuration at {path}: {detail}")]
    PermissionDenied { path: String, detail: String },

    #[error("Media detection error: {0}")]
    MediaDetection(String),

    #[error("Metadata provider error: {0}")]
    Metadata(String),

    #[error("Invalid preset or EQ curve: {0}")]
    InvalidPreset(String),
}

pub type Result<T> = std::result::Result<T, AutoEqError>;
