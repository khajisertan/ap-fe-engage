//! Plugin-owned IPv4 transport; sockets remain nonblocking for their lifetime.
use serde_json::json;
use std::{
    io::{self, Read, Write},
    net::SocketAddr,
    time::{Duration, Instant},
};

#[repr(C)]
struct PollFd {
    fd: i32,
    events: i16,
    revents: i16,
}
#[repr(C, align(8))]
struct PeerStorage([u8; 256]);
extern "C" {
    #[link_name = "_ZN2nn6socket5FcntlEiiz"]
    fn fcntl(fd: i32, cmd: i32, ...) -> i32;
    #[link_name = "_ZN2nn6socket4PollEPNS0_6PollFdEmi"]
    fn poll(fds: *mut PollFd, count: u64, timeout: i32) -> i32;
    #[link_name = "_ZN2nn6socket10GetSockOptEiiiPvPj"]
    fn getsockopt(fd: i32, level: i32, option: i32, value: *mut i32, length: *mut u32) -> i32;
    #[link_name = "_ZN2nn6socket11GetPeerNameEiP8sockaddrPj"]
    fn getpeername(fd: i32, value: *mut u8, length: *mut u32) -> i32;
    #[link_name = "_ZN2nn6socket4RecvEiPvmi"]
    fn recv(fd: i32, buffer: *mut u8, length: u64, flags: i32) -> i64;
    #[link_name = "_ZN2nn6socket4SendEiPKvmi"]
    fn send(fd: i32, buffer: *const u8, length: u64, flags: i32) -> i64;
    #[link_name = "_ZN2nn6socket5CloseEi"]
    fn close(fd: i32) -> i32;
}

fn error(operation: &str) -> io::Error {
    let error = io::Error::last_os_error();
    crate::worker::log(
        "native_transport_error",
        json!({"operation":operation,"raw_errno":error.raw_os_error()}),
    );
    error
}

pub struct NativeStream {
    fd: i32,
    budget: crate::io_budget::Budget,
}
impl Drop for NativeStream {
    fn drop(&mut self) {
        let result = unsafe { close(self.fd) };
        if result < 0 {
            let _ = error("close");
        }
        crate::worker::log("native_transport_closed", json!({"result":result}));
    }
}

impl NativeStream {
    pub fn connect_timeout(
        address: &SocketAddr,
        timeout: Duration,
        budget: crate::io_budget::Budget,
    ) -> io::Result<Self> {
        let SocketAddr::V4(address) = address else {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "native_ipv4_only",
            ));
        };
        let deadline = Instant::now() + budget.remaining(timeout)?;
        let fd = unsafe { skyline::nn::socket::Socket(2, 1, 6) };
        if fd < 0 {
            return Err(error("socket"));
        }
        let stream = Self { fd, budget }; // Every subsequent failure closes the handle.
        let flags = unsafe { fcntl(fd, 3, 0i32) };
        if flags < 0 {
            return Err(error("get_flags"));
        }
        if unsafe { fcntl(fd, 4, flags | 0x800) } < 0 {
            return Err(error("set_nonblocking"));
        }
        let address = skyline::nn::socket::SockAddrIn {
            sin_len: 16,
            sin_family: 2,
            sin_port: address.port().to_be(),
            sin_addr: address.ip().octets(),
            padding: 0,
        };
        let result = unsafe { skyline::nn::socket::Connect(fd, &address, 16) };
        if result < 0 {
            let error = error("connect_pending_or_failed");
            if !crate::transport_policy::pending(error.raw_os_error()) {
                return Err(error);
            }
            stream.wait(4, deadline)?;
        }
        let mut pending = 0i32;
        let mut length = 4u32;
        if unsafe { getsockopt(fd, 0xffff, 0x1007, &mut pending, &mut length) } < 0 {
            return Err(error("get_socket_error"));
        }
        crate::worker::log(
            "native_transport_completion",
            json!({"socket_error":pending,"length":length}),
        );
        if length != 4 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "socket_error_length",
            ));
        }
        if pending != 0 {
            return Err(io::Error::from_raw_os_error(pending));
        }
        // Writable/SO_ERROR alone can be ambiguous; require a connected peer too.
        // Eden's service marshals a wider sockaddr_storage than its IPv4
        // address. Reserve enough output space without trusting a returned size.
        let mut peer = PeerStorage([0u8; 256]);
        let mut length = peer.0.len() as u32;
        if unsafe { getpeername(fd, peer.0.as_mut_ptr(), &mut length) } < 0 {
            return Err(error("get_peer"));
        }
        if length < 16 || length as usize > peer.0.len() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "native_peer_length",
            ));
        }
        stream.budget.check()?;
        crate::worker::log(
            "native_transport_connected",
            json!({"peer_verified":true,"length":length}),
        );
        Ok(stream)
    }

    fn wait(&self, events: i16, deadline: Instant) -> io::Result<()> {
        loop {
            crate::connection::check_cancelled()?;
            self.budget.check()?;
            let remaining = deadline.saturating_duration_since(Instant::now());
            let timeout = crate::transport_policy::poll_timeout(remaining)?.min(100);
            let mut descriptor = PollFd {
                fd: self.fd,
                events,
                revents: 0,
            };
            let result = unsafe { poll(&mut descriptor, 1, timeout) };
            if result < 0 {
                let e = error("poll");
                if e.raw_os_error() == Some(4) {
                    continue;
                }
                return Err(e);
            }
            if result == 0 {
                continue;
            }
            if crate::transport_policy::ready(descriptor.revents, events)? {
                return Ok(());
            }
        }
    }

    fn transfer(&self, buffer: *mut u8, length: usize, writing: bool) -> io::Result<usize> {
        if length == 0 {
            return Ok(0);
        }
        let deadline = Instant::now()
            + self
                .budget
                .remaining(Duration::from_secs(if writing { 8 } else { 45 }))?;
        loop {
            self.wait(if writing { 4 } else { 1 }, deadline)?;
            let result = unsafe {
                if writing {
                    send(self.fd, buffer, length as u64, 0)
                } else {
                    recv(self.fd, buffer, length as u64, 0)
                }
            };
            if result >= 0 {
                if result as u64 > length as u64 {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "native_io_length",
                    ));
                }
                return Ok(result as usize);
            }
            let e = io::Error::last_os_error();
            if crate::transport_policy::retry_io(e.raw_os_error()) {
                continue;
            }
            crate::worker::log(
                "native_transport_error",
                json!({"operation":if writing {"send"} else {"recv"},"raw_errno":e.raw_os_error()}),
            );
            return Err(e);
        }
    }
}
impl Read for NativeStream {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.transfer(buffer.as_mut_ptr(), buffer.len(), false)
    }
}
impl Write for NativeStream {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        self.transfer(buffer.as_ptr() as *mut u8, buffer.len(), true)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
