//! Process-level errors and their exit codes.
//!
//! 0 success · 1 invalid input or usage · 2 not found · 3 revision conflict ·
//! 4 unsupported checkpoint schema · 5 I/O or database failure.

#[derive(Debug)]
pub enum AppError {
    Usage(String),
    Validation(String),
    NotFound(String),
    Conflict(String),
    UnsupportedSchema(String),
    Io(String),
}

impl AppError {
    pub fn exit_code(&self) -> i32 {
        match self {
            AppError::Usage(_) | AppError::Validation(_) => 1,
            AppError::NotFound(_) => 2,
            AppError::Conflict(_) => 3,
            AppError::UnsupportedSchema(_) => 4,
            AppError::Io(_) => 5,
        }
    }

    pub fn message(&self) -> &str {
        match self {
            AppError::Usage(m)
            | AppError::Validation(m)
            | AppError::NotFound(m)
            | AppError::Conflict(m)
            | AppError::UnsupportedSchema(m)
            | AppError::Io(m) => m,
        }
    }
}

impl From<rusqlite::Error> for AppError {
    fn from(error: rusqlite::Error) -> Self {
        AppError::Io(error.to_string())
    }
}

impl From<std::io::Error> for AppError {
    fn from(error: std::io::Error) -> Self {
        AppError::Io(error.to_string())
    }
}
