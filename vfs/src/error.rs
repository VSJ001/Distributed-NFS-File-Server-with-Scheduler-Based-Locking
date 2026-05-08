//! Custom error types for VFS operations.
//! Uses `thiserror` for ergonomic error derives so each variant can carry
//! context (e.g., which inode was out of bounds, which file was not found).

use thiserror::Error;

/// Convenience alias used throughout the vfs crate.
pub type Result<T> = std::result::Result<T, VsfsError>;

/// All possible errors the VFS can produce.
#[derive(Debug, Error)]
pub enum VsfsError {
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Block {0} is out of bounds")]
    OutOfBounds(u32),

    #[error("No space left on device")]
    NoSpace,

    #[error("File not found: {0}")]
    NotFound(String),

    #[error("Corrupt filesystem")]
    Corrupt,

    #[error("File name too long")]
    NameTooLong,

    #[error("Directory/File already exists: {0}")]
    AlreadyExists(String),
}
