use std::sync::atomic::{AtomicU8, Ordering};
// Disconnect never makes the owner idle: only worker completion may do that.
pub struct Lifecycle(AtomicU8);
impl Lifecycle {
    pub const fn new() -> Self {
        Self(AtomicU8::new(0))
    }
    pub fn begin(&self) -> bool {
        self.0
            .compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }
    pub fn active(&self) -> bool {
        self.0.load(Ordering::Acquire) != 0
    }
    pub fn cancel(&self) {
        let _ = self
            .0
            .compare_exchange(1, 2, Ordering::AcqRel, Ordering::Acquire);
    }
    pub fn cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire) == 2
    }
    pub fn finish(&self) {
        self.0.store(0, Ordering::Release);
    }
}

// Interrupted is retried automatically by Read::read_exact; cancellation is terminal.
pub fn cancellation_error() -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::ConnectionAborted, "user_disconnect")
}
