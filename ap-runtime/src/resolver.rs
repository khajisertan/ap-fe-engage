//! One reusable resolver helper per process, with at most one in-flight lookup.
//! Abandoned results are discarded; its slot stays busy until the call returns.
use std::{
    io,
    net::{IpAddr, SocketAddr, ToSocketAddrs},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Mutex, OnceLock,
    },
    time::{Duration, Instant},
};

pub struct Resolver {
    busy: Arc<AtomicBool>,
    sender: Mutex<Option<mpsc::SyncSender<Job>>>,
}
struct Job {
    lookup: Box<dyn FnOnce() -> io::Result<Vec<SocketAddr>> + Send>,
    result: mpsc::SyncSender<io::Result<Vec<SocketAddr>>>,
    lease: Lease,
}
struct Lease(Arc<AtomicBool>);

fn connectable_addresses(
    addresses: impl IntoIterator<Item = SocketAddr>,
    ipv6_supported: bool,
) -> Vec<SocketAddr> {
    addresses.into_iter()
        .filter(|address| ipv6_supported || address.is_ipv4())
        .take(4)
        .collect()
}

impl Drop for Lease {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}
impl Resolver {
    pub fn new() -> Self {
        Self {
            busy: Arc::new(AtomicBool::new(false)),
            sender: Mutex::new(None),
        }
    }
    fn sender(&self) -> io::Result<mpsc::SyncSender<Job>> {
        let mut slot = self.sender.lock().unwrap();
        if let Some(sender) = &*slot {
            return Ok(sender.clone());
        }
        let (sender, receiver) = mpsc::sync_channel::<Job>(1);
        std::thread::Builder::new()
            .name("ap-dns-lookup".into())
            .stack_size(2 * 1024 * 1024)
            .spawn(move || {
                while let Ok(job) = receiver.recv() {
                    let Job {
                        lookup,
                        result,
                        lease,
                    } = job;
                    let addresses = lookup();
                    drop(lease);
                    // One send into an empty single-result channel never waits for
                    // an abandoned receiver. The same helper serves the next job.
                    let _ = result.send(addresses);
                }
            })?;
        *slot = Some(sender.clone());
        Ok(sender)
    }
    pub fn resolve(
        &self,
        host: &str,
        port: u16,
        cancelled: impl Fn() -> bool,
    ) -> io::Result<Vec<SocketAddr>> {
        if cancelled() {
            return Err(io::Error::new(
                io::ErrorKind::ConnectionAborted,
                "dns_cancelled",
            ));
        }
        if let Ok(ip) = host.parse::<IpAddr>() {
            return Ok(vec![SocketAddr::new(ip, port)]);
        }
        let host = host.to_owned();
        self.resolve_with(Duration::from_secs(10), cancelled, move || {
            (host.as_str(), port)
                .to_socket_addrs()
                .map(|addresses| connectable_addresses(addresses, !cfg!(feature = "switch")))
        })
    }
    pub fn resolve_with<F, C>(
        &self,
        timeout: Duration,
        cancelled: C,
        lookup: F,
    ) -> io::Result<Vec<SocketAddr>>
    where
        F: FnOnce() -> io::Result<Vec<SocketAddr>> + Send + 'static,
        C: Fn() -> bool,
    {
        let cancelled_error = || io::Error::new(io::ErrorKind::ConnectionAborted, "dns_cancelled");
        if cancelled() {
            return Err(cancelled_error());
        }
        if self
            .busy
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return Err(io::Error::new(io::ErrorKind::WouldBlock, "dns_busy"));
        }
        let lease = Lease(self.busy.clone());
        let (sender, receiver) = mpsc::sync_channel(1);
        let deadline = Instant::now() + timeout;
        // The lease also drops on helper-start/send failure. Never respawn a
        // failed helper automatically or queue behind a stuck platform call.
        self.sender()?
            .try_send(Job {
                lookup: Box::new(lookup),
                result: sender,
                lease,
            })
            .map_err(|_| io::Error::new(io::ErrorKind::Other, "dns_worker_failed"))?;
        loop {
            if cancelled() {
                return Err(cancelled_error());
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(io::Error::new(io::ErrorKind::TimedOut, "dns_timeout"));
            }
            match receiver.recv_timeout(remaining.min(Duration::from_millis(50))) {
                Ok(result) => {
                    if cancelled() {
                        return Err(cancelled_error());
                    }
                    if Instant::now() >= deadline {
                        return Err(io::Error::new(io::ErrorKind::TimedOut, "dns_timeout"));
                    }
                    return result;
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    return Err(io::Error::new(io::ErrorKind::Other, "dns_worker_failed"))
                }
            }
        }
    }
}

pub fn resolve(host: &str, port: u16, cancelled: impl Fn() -> bool) -> io::Result<Vec<SocketAddr>> {
    static RESOLVER: OnceLock<Resolver> = OnceLock::new();
    // Use the platform resolver, not a third-party DNS endpoint.
    RESOLVER
        .get_or_init(Resolver::new)
        .resolve(host, port, cancelled)
}

#[cfg(test)]
mod tests {
    use super::connectable_addresses;
    use std::net::SocketAddr;

    #[test]
    fn unsupported_ipv6_does_not_consume_the_ipv4_attempt_budget() {
        let ipv6: SocketAddr = "[::1]:38281".parse().unwrap();
        let ipv4: SocketAddr = "127.0.0.1:38281".parse().unwrap();
        let addresses = [ipv6, ipv6, ipv6, ipv6, ipv4];
        assert_eq!(connectable_addresses(addresses, false), vec![ipv4]);
        assert_eq!(connectable_addresses(addresses, true), vec![ipv6; 4]);
    }
}
