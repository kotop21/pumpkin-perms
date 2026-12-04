use std::fmt;

#[cfg(target_arch = "wasm32")]
use pumpkin_plugin_api::{command::CommandError, text::TextComponent};

/// Unified error type shared across storage, networking, validation, and command layers.
#[derive(Debug)]
pub enum AppError {
    Validation(String),
    NotFound(String),
    Conflict(String),
    State(String),
    Storage(String),
    Network(String),
}

impl AppError {
    /// Returns the HTTP status code appropriate for this error variant.
    pub fn http_status(&self) -> u16 {
        match self {
            Self::Validation(_) => 400,
            Self::NotFound(_) => 404,
            Self::Conflict(_) => 409,
            Self::State(_) => 409,
            Self::Storage(_) | Self::Network(_) => 500,
        }
    }

    /// Converts this domain error into a Pumpkin [`CommandError`].
    #[cfg(target_arch = "wasm32")]
    pub fn into_command_error(self) -> CommandError {
        CommandError::CommandFailed(TextComponent::text(&self.to_string()))
    }
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Validation(msg) => write!(f, "Validation error: {msg}"),
            Self::NotFound(msg) => write!(f, "Not found: {msg}"),
            Self::Conflict(msg) => write!(f, "Conflict: {msg}"),
            Self::State(msg) => write!(f, "Invalid state: {msg}"),
            Self::Storage(msg) => write!(f, "Storage error: {msg}"),
            Self::Network(msg) => write!(f, "Network error: {msg}"),
        }
    }
}

impl std::error::Error for AppError {}

impl From<AppError> for String {
    fn from(err: AppError) -> Self {
        err.to_string()
    }
}

#[cfg(target_arch = "wasm32")]
impl From<AppError> for CommandError {
    fn from(err: AppError) -> Self {
        err.into_command_error()
    }
}
