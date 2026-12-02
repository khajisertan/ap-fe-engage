//! One disposable socket after the first standard-library connection failure.
//! No hooks, game sockets, AP packets, or changes to the shared Rust toolchain.
use serde_json::json;
use std::{
    net::SocketAddr,
    sync::atomic::{AtomicBool, Ordering},
};

static TRACED: AtomicBool = AtomicBool::new(false);
#[repr(C)]
struct PollFd {
    fd: i32,
    events: i16,
    revents: i16,
}
extern "C" {
    #[link_name = "_ZN2nn6socket5FcntlEiiz"]
    fn fcntl(fd: i32, cmd: i32, ...) -> i32;
    #[link_name = "_ZN2nn6socket4PollEPNS0_6PollFdEmi"]
    fn poll(fds: *mut PollFd, count: u64, timeout: i32) -> i32;
    #[link_name = "_ZN2nn6socket10GetSockOptEiiiPvPj"]
    fn getsockopt(fd: i32, level: i32, option: i32, value: *mut i32, length: *mut u32) -> i32;
    #[link_name = "_ZN2nn6socket5CloseEi"]
    fn close(fd: i32) -> i32;
}

fn record(operation: &str, result: i32) {
    // Capture before logging performs filesystem operations. Errno is meaningful
    // only on failure; never report stale errno on a successful operation.
    let raw_errno = if result < 0 {
        std::io::Error::last_os_error().raw_os_error()
    } else {
        None
    };
    crate::worker::log(
        "native_socket_step",
        json!({"operation":operation,"result":result,"raw_errno":raw_errno}),
    );
}

struct OwnedSocket(i32);
impl Drop for OwnedSocket {
    fn drop(&mut self) {
        record("close", unsafe { close(self.0) });
    }
}

pub fn once(address: &SocketAddr) {
    let SocketAddr::V4(address) = address else {
        return;
    };
    if TRACED.swap(true, Ordering::AcqRel) {
        return;
    }
    unsafe {
        let fd = skyline::nn::socket::Socket(2, 1, 0);
        record("socket_ipv4_stream_default", fd);
        if fd < 0 {
            return;
        }
        let socket = OwnedSocket(fd);
        let flags = fcntl(socket.0, 3, 0i32);
        record("get_flags", flags);
        if flags < 0 {
            return;
        }
        let result = fcntl(socket.0, 4, flags | 0x800);
        record("set_nonblocking", result);
        if result < 0 {
            return;
        }
        let addr = skyline::nn::socket::SockAddrIn {
            sin_len: 0, // Match the current Rust backend for this experiment.
            sin_family: 2,
            sin_port: address.port().to_be(),
            sin_addr: address.ip().octets(),
            padding: 0,
        };
        let result =
            skyline::nn::socket::Connect(socket.0, &addr as *const _ as *const _, 16) as i32;
        record("connect", result);
        // Keep this disposable socket nonblocking throughout the bounded poll.
        let mut descriptor = PollFd {
            fd: socket.0,
            events: 4,
            revents: 0,
        };
        let result = poll(&mut descriptor, 1, 5000);
        record("poll", result);
        crate::worker::log("native_socket_poll", json!({"revents":descriptor.revents}));
        let mut error = 0i32;
        let mut length = 4u32;
        let result = getsockopt(socket.0, 0xffff, 0x1007, &mut error, &mut length);
        record("get_socket_error", result);
        if result == 0 {
            crate::worker::log(
                "native_socket_error",
                json!({"socket_error":error,"length":length}),
            );
        }
        record("restore_flags", fcntl(socket.0, 4, flags));
    }
}
