//! Shared, host-tested decisions for the native nonblocking adapter.
use std::{io, time::Duration};
pub fn pending(errno: Option<i32>) -> bool {
    matches!(errno, Some(4 | 11 | 114 | 115))
}
pub fn retry_io(errno: Option<i32>) -> bool {
    matches!(errno, Some(4 | 11))
}
pub fn poll_timeout(remaining: Duration) -> io::Result<i32> {
    if remaining.is_zero() {
        return Err(io::Error::new(io::ErrorKind::TimedOut, "native_io_timeout"));
    }
    Ok(remaining.as_millis().max(1).min(i32::MAX as u128) as i32)
}
pub fn ready(revents: i16, requested: i16) -> io::Result<bool> {
    if revents & 32 != 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "poll_invalid_fd",
        ));
    }
    // Let connect inspect SO_ERROR, and read inspect EOF, on error/hangup.
    Ok(revents & (requested | 8 | 16) != 0)
}
