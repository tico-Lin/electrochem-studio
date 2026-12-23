use std::sync::{Mutex, MutexGuard};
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

/// Poison-safe mutex acquisition helper — guarantees no thread panic ever cascades
/// into a `panic = "abort"` crash across IPC commands, Watch Folder, or live streaming.
pub fn lock_unpoisoned<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Safe little-endian / big-endian binary slice readers (zero `.try_into().unwrap()` panics).
#[inline]
pub fn read_u32_le(buf: &[u8], off: usize) -> Option<u32> {
    let slice = buf.get(off..off.checked_add(4)?)?;
    let arr: [u8; 4] = slice.try_into().ok()?;
    Some(u32::from_le_bytes(arr))
}

#[inline]
pub fn read_u64_le(buf: &[u8], off: usize) -> Option<u64> {
    let slice = buf.get(off..off.checked_add(8)?)?;
    let arr: [u8; 8] = slice.try_into().ok()?;
    Some(u64::from_le_bytes(arr))
}

#[inline]
pub fn read_i32_le(buf: &[u8], off: usize) -> Option<i32> {
    let slice = buf.get(off..off.checked_add(4)?)?;
    let arr: [u8; 4] = slice.try_into().ok()?;
    Some(i32::from_le_bytes(arr))
}

#[inline]
pub fn read_i64_le(buf: &[u8], off: usize) -> Option<i64> {
    let slice = buf.get(off..off.checked_add(8)?)?;
    let arr: [u8; 8] = slice.try_into().ok()?;
    Some(i64::from_le_bytes(arr))
}

#[inline]
pub fn read_f32_le(buf: &[u8], off: usize) -> Option<f32> {
    let slice = buf.get(off..off.checked_add(4)?)?;
    let arr: [u8; 4] = slice.try_into().ok()?;
    Some(f32::from_le_bytes(arr))
}

#[inline]
pub fn read_f64_le(buf: &[u8], off: usize) -> Option<f64> {
    let slice = buf.get(off..off.checked_add(8)?)?;
    let arr: [u8; 8] = slice.try_into().ok()?;
    Some(f64::from_le_bytes(arr))
}

#[inline]
pub fn read_f64_be(buf: &[u8], off: usize) -> Option<f64> {
    let slice = buf.get(off..off.checked_add(8)?)?;
    let arr: [u8; 8] = slice.try_into().ok()?;
    Some(f64::from_be_bytes(arr))
}
