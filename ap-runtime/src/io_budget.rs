//! Connection-local whole-operation deadlines, shared with the lowest I/O layer.
use std::{
    io,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    Connect,
    Tls,
    Upgrade,
    Authenticate,
    Message,
    Write,
    Keepalive,
}
impl Operation {
    pub fn code(self) -> &'static str {
        match self {
            Self::Connect => "tcp_operation_timeout",
            Self::Tls => "tls_operation_timeout",
            Self::Upgrade => "websocket_upgrade_timeout",
            Self::Authenticate => "ap_authentication_timeout",
            Self::Message => "websocket_message_timeout",
            Self::Write => "websocket_write_timeout",
            Self::Keepalive => "websocket_keepalive_timeout",
        }
    }
}
#[derive(Debug)]
pub struct Expired(pub Operation);
impl std::fmt::Display for Expired {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0.code())
    }
}
impl std::error::Error for Expired {}

struct Inner {
    scopes: Mutex<Vec<(u64, Operation, Instant)>>,
    next: AtomicU64,
    #[cfg(test)]
    clock: Option<Arc<dyn Fn() -> Instant + Send + Sync>>,
}
#[derive(Clone)]
pub struct Budget(Arc<Inner>);
pub struct Scope {
    budget: Budget,
    id: u64,
}
impl Drop for Scope {
    fn drop(&mut self) {
        self.budget
            .0
            .scopes
            .lock()
            .unwrap()
            .retain(|v| v.0 != self.id);
    }
}
impl Budget {
    pub fn new() -> Self {
        Self(Arc::new(Inner {
            scopes: Mutex::new(Vec::new()),
            next: AtomicU64::new(0),
            #[cfg(test)]
            clock: None,
        }))
    }
    #[cfg(test)]
    pub fn with_clock(clock: Arc<dyn Fn() -> Instant + Send + Sync>) -> Self {
        Self(Arc::new(Inner {
            scopes: Mutex::new(Vec::new()),
            next: AtomicU64::new(0),
            clock: Some(clock),
        }))
    }
    pub(crate) fn now(&self) -> Instant {
        #[cfg(test)]
        if let Some(clock) = &self.0.clock {
            return clock();
        }
        Instant::now()
    }
    pub fn scope(&self, operation: Operation, duration: Duration) -> Scope {
        let id = self.0.next.fetch_add(1, Ordering::Relaxed);
        self.0
            .scopes
            .lock()
            .unwrap()
            .push((id, operation, self.now() + duration));
        Scope {
            budget: self.clone(),
            id,
        }
    }
    pub fn check(&self) -> io::Result<()> {
        self.remaining(Duration::from_secs(60)).map(|_| ())
    }
    pub fn remaining(&self, per_call: Duration) -> io::Result<Duration> {
        #[cfg(feature = "switch")]
        crate::connection::check_cancelled()?;
        let now = self.now();
        let scopes = self.0.scopes.lock().unwrap();
        if let Some((_, operation, deadline)) = scopes.iter().min_by_key(|v| v.2) {
            if now >= *deadline {
                return Err(io::Error::new(io::ErrorKind::TimedOut, Expired(*operation)));
            }
            Ok(per_call.min(deadline.saturating_duration_since(now)))
        } else {
            Ok(per_call)
        }
    }
}

/// Also bounds buffered TLS progress: bytes may already be decrypted and avoid
/// the underlying socket entirely. Socket adapters enforce this budget in waits.
pub struct Checked<S> {
    pub inner: S,
    budget: Budget,
}
impl<S> Checked<S> {
    pub fn new(inner: S, budget: Budget) -> Self {
        Self { inner, budget }
    }
}
impl<S: io::Read> io::Read for Checked<S> {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        self.budget.check()?;
        completed_transfer(self.inner.read(bytes), &self.budget)
    }
}
impl<S: io::Write> io::Write for Checked<S> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.budget.check()?;
        completed_transfer(self.inner.write(bytes), &self.budget)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.budget.check()?;
        self.inner.flush()?;
        self.budget.check()
    }
}

/// A successful syscall has already consumed/emitted these bytes. Replacing its
/// count with a timeout loses stream position (or retries already-written TLS
/// ciphertext). Check before starting I/O; report progress even if the deadline
/// expires during it. The next operation still observes the same deadline.
pub fn completed_transfer(result: io::Result<usize>, budget: &Budget) -> io::Result<usize> {
    match result {
        Ok(count) => Ok(count),
        Err(error) => { budget.check()?; Err(error) }
    }
}
