use thiserror::Error;

#[derive(Debug, Error)]
pub enum ElectrochemError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Format parse error ({format}): {message}")]
    Parse { format: String, message: String },

    #[error("Unsupported format: {0}")]
    UnsupportedFormat(String),

    #[error("Analysis error ({module}): {message}")]
    Analysis { module: String, message: String },

    #[error("Export error ({format}): {message}")]
    Export { format: String, message: String },

    #[error("Invalid parameter: {0}")]
    InvalidParameter(String),

    #[error("Serialization error: {0}")]
    Serialization(String),
}

pub type Result<T> = std::result::Result<T, ElectrochemError>;

impl From<ElectrochemError> for String {
    fn from(err: ElectrochemError) -> Self {
        err.to_string()
    }
}
