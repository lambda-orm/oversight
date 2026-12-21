//! The use cases' errors; a transport maps them to its codes (§11).
use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AppError {
    /// No such node.
    NotFound(String),
    /// Not allowed (a protected service, a stage that isn't supervised…): 403.
    Forbidden(String),
    /// The platform or the scenario doesn't offer it: 501.
    Unsupported { op: String, reason: String },
    /// A bad request (replicas outside `scale`…): 400.
    Invalid(String),
    /// Another operation is in progress: 409.
    Conflict(String),
    /// The platform failed: 502.
    Platform(String),
    /// Storage failed: 500.
    Storage(String),
}

pub type AppResult<T> = Result<T, AppError>;

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AppError::NotFound(x) => write!(f, "not found: {x}"),
            AppError::Forbidden(x) => write!(f, "forbidden: {x}"),
            AppError::Unsupported { op, reason } => write!(f, "{op} unsupported: {reason}"),
            AppError::Invalid(x) => write!(f, "invalid: {x}"),
            AppError::Conflict(x) => write!(f, "conflict: {x}"),
            AppError::Platform(x) => write!(f, "platform: {x}"),
            AppError::Storage(x) => write!(f, "storage: {x}"),
        }
    }
}

impl std::error::Error for AppError {}
