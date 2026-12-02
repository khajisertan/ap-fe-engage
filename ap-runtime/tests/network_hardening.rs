#[path = "../src/desktop_transport.rs"]
mod desktop_transport;
#[path = "../src/io_budget.rs"]
mod io_budget;
#[path = "../src/protocol.rs"]
mod protocol;
#[path = "../src/resolver.rs"]
mod resolver;
use io_budget::{Budget, Checked, Operation};
use std::{
    io::{self, Read, Write},
    net::SocketAddr,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc, Arc,
    },
    time::{Duration, Instant},
};

fn clock() -> (Budget, Arc<AtomicU64>) {
    let ticks = Arc::new(AtomicU64::new(0));
    let epoch = Instant::now();
    let shared = ticks.clone();
    (
        Budget::with_clock(Arc::new(move || {
            epoch + Duration::from_millis(shared.load(Ordering::SeqCst))
        })),
        ticks,
    )
}
struct Drip {
    ticks: Arc<AtomicU64>,
    input: io::Cursor<Vec<u8>>,
    output: Vec<u8>,
}
impl Read for Drip {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        self.ticks.fetch_add(1_000, Ordering::SeqCst);
        let n = out.len().min(1);
        self.input.read(&mut out[..n])
    }
}
impl Write for Drip {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.ticks.fetch_add(1_000, Ordering::SeqCst);
        if bytes.is_empty() {
            return Ok(0);
        }
        self.output.push(bytes[0]);
        Ok(1)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
fn drip(budget: &Budget, ticks: Arc<AtomicU64>, input: Vec<u8>) -> Checked<Drip> {
    Checked::new(
        Drip {
            ticks,
            input: io::Cursor::new(input),
            output: vec![],
        },
        budget.clone(),
    )
}

#[test]
fn nested_write_cannot_extend_an_authentication_deadline() {
    let (b, ticks) = clock();
    let auth = b.scope(Operation::Authenticate, Duration::from_secs(2));
    let write = b.scope(Operation::Write, Duration::from_secs(8));
    ticks.store(2_000, Ordering::SeqCst);
    let e = b.check().unwrap_err();
    assert_eq!(e.kind(), io::ErrorKind::TimedOut);
    assert_eq!(
        e.get_ref()
            .unwrap()
            .downcast_ref::<io_budget::Expired>()
            .unwrap()
            .0,
        Operation::Authenticate
    );
    drop(auth); // Non-LIFO cleanup still preserves the remaining operation.
    assert!(b.check().is_ok());
    drop(write);
    ticks.store(99_000, Ordering::SeqCst);
    assert!(b.check().is_ok());
}
#[test]
fn successful_one_byte_writes_do_not_renew_a_tls_deadline() {
    let (b, ticks) = clock();
    let _tls = b.scope(Operation::Tls, Duration::from_secs(4));
    let mut s = drip(&b, ticks.clone(), vec![]);
    assert_eq!(
        s.write_all(&[7; 100]).unwrap_err().kind(),
        io::ErrorKind::TimedOut
    );
    assert_eq!(ticks.load(Ordering::SeqCst), 4_000);
}
#[test]
fn buffered_one_byte_reads_do_not_renew_upgrade_deadline() {
    let (b, ticks) = clock();
    let _upgrade = b.scope(Operation::Upgrade, Duration::from_secs(3));
    let mut s = drip(&b, ticks.clone(), vec![0; 100]);
    assert_eq!(
        s.read_exact(&mut [0; 100]).unwrap_err().kind(),
        io::ErrorKind::TimedOut
    );
    assert_eq!(ticks.load(Ordering::SeqCst), 3_000);
}

#[test]
fn completed_read_at_deadline_keeps_consumed_bytes_and_next_call_times_out() {
    let (budget, ticks)=clock();
    let _scope=budget.scope(Operation::Message,Duration::from_secs(1));
    let mut stream=drip(&budget,ticks,vec![0x17,0x03]);
    let mut byte=[0];
    assert_eq!(stream.read(&mut byte).unwrap(),1);
    assert_eq!(byte,[0x17]);
    assert_eq!(stream.read(&mut byte).unwrap_err().kind(),io::ErrorKind::TimedOut);
    assert_eq!(stream.inner.input.position(),1);
}

#[test]
fn completed_write_at_deadline_is_not_reported_as_unwritten() {
    let (budget,ticks)=clock();
    let scope=budget.scope(Operation::Write,Duration::from_secs(1));
    let mut stream=drip(&budget,ticks,vec![]);
    assert_eq!(stream.write(&[0x17]).unwrap(),1);
    assert_eq!(stream.write(&[0x03]).unwrap_err().kind(),io::ErrorKind::TimedOut);
    drop(scope);
    assert_eq!(stream.write(&[0x03]).unwrap(),1);
    assert_eq!(stream.inner.output,vec![0x17,0x03]);
}

#[test]
fn raw_adapter_progress_survives_expiry_for_tls_record_buffering() {
    let (budget,ticks)=clock();
    let scope=budget.scope(Operation::Message,Duration::from_millis(250));
    ticks.store(251,Ordering::SeqCst);
    assert_eq!(io_budget::completed_transfer(Ok(17),&budget).unwrap(),17);
    assert_eq!(io_budget::completed_transfer(Err(io::Error::from(io::ErrorKind::WouldBlock)),&budget).unwrap_err().kind(),io::ErrorKind::TimedOut);
    drop(scope);
    assert_eq!(io_budget::completed_transfer(Ok(9),&budget).unwrap(),9);
}

#[test]
fn idle_frame_header_arriving_at_poll_deadline_is_not_discarded() {
    let (budget,ticks)=clock();
    // The first successful read advances the fake clock past the 250 ms idle
    // poll. That header byte must reach the decoder before the poll is retried.
    let mut stream=drip(&budget,ticks,vec![0x81,1,b'x']);
    let mut decoder=protocol::Decoder::new(false,false).with_budget(budget);
    assert_eq!(decoder.receive_with_idle(&mut stream, |_|Ok(())).unwrap(),"x");
    assert_eq!(stream.inner.input.position(),3);
}
#[test]
fn ping_flood_and_fragmented_messages_share_one_receive_budget() {
    for input in [vec![0x89, 0].repeat(100), {
        let mut v = vec![0x01, 1, b'a'];
        for _ in 0..100 {
            v.extend([0x00, 1, b'b']);
        }
        v
    }] {
        let (b, ticks) = clock();
        let mut s = drip(&b, ticks.clone(), input);
        let e = protocol::Decoder::new(false, false)
            .with_budget(b)
            .receive(&mut s)
            .unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::TimedOut);
        assert_eq!(ticks.load(Ordering::SeqCst), 45_000);
    }
}
#[test]
fn completed_message_releases_its_budget() {
    let (b, ticks) = clock();
    let mut s = drip(&b, ticks.clone(), vec![0x81, 1, b'x']);
    assert_eq!(
        protocol::Decoder::new(false, false)
            .with_budget(b.clone())
            .receive(&mut s)
            .unwrap(),
        "x"
    );
    ticks.store(90_000, Ordering::SeqCst);
    assert!(b.check().is_ok());
}

fn address(port: u16) -> Vec<SocketAddr> {
    vec![SocketAddr::from(([127, 0, 0, 1], port))]
}
fn await_fresh(r: &resolver::Resolver) {
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        match r.resolve_with(Duration::from_secs(1), || false, || Ok(address(200))) {
            Ok(v) => {
                assert_eq!(v, address(200));
                return;
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                assert!(Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(1));
            }
            Err(e) => panic!("fresh resolver request failed: {e}"),
        }
    }
}
#[test]
fn cancelled_lookup_retains_single_slot_and_discards_late_results() {
    let resolver = Arc::new(resolver::Resolver::new());
    let cancelled = Arc::new(AtomicBool::new(false));
    let (started_tx, started_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let r = resolver.clone();
    let c = cancelled.clone();
    let client = std::thread::spawn(move || {
        r.resolve_with(
            Duration::from_secs(10),
            || c.load(Ordering::Acquire),
            move || {
                started_tx.send(()).unwrap();
                release_rx.recv().unwrap();
                Ok(address(100))
            },
        )
    });
    started_rx.recv_timeout(Duration::from_secs(2)).unwrap();
    let before = Instant::now();
    cancelled.store(true, Ordering::Release);
    assert_eq!(
        client.join().unwrap().unwrap_err().kind(),
        io::ErrorKind::ConnectionAborted
    );
    assert!(before.elapsed() < Duration::from_secs(1));
    for _ in 0..8 {
        assert_eq!(
            resolver
                .resolve_with(
                    Duration::from_secs(1),
                    || false,
                    || panic!("overlapping lookup")
                )
                .unwrap_err()
                .kind(),
            io::ErrorKind::WouldBlock
        );
    }
    // A numeric address bypasses the occupied hostname slot.
    assert_eq!(
        resolver.resolve("127.0.0.1", 300, || false).unwrap(),
        address(300)
    );
    release_tx.send(()).unwrap();
    await_fresh(&resolver);
}
#[test]
fn timed_out_lookup_does_not_release_slot_until_platform_call_returns() {
    let resolver = resolver::Resolver::new();
    let (release_tx, release_rx) = mpsc::channel();
    let e = resolver
        .resolve_with(
            Duration::from_millis(20),
            || false,
            move || {
                release_rx.recv().unwrap();
                Ok(address(100))
            },
        )
        .unwrap_err();
    assert_eq!(e.kind(), io::ErrorKind::TimedOut);
    assert_eq!(
        resolver
            .resolve_with(
                Duration::from_secs(1),
                || false,
                || panic!("overlapping lookup")
            )
            .unwrap_err()
            .kind(),
        io::ErrorKind::WouldBlock
    );
    release_tx.send(()).unwrap();
    await_fresh(&resolver);
}
#[test]
fn cancellation_before_start_does_not_consume_resolver_slot() {
    let r = resolver::Resolver::new();
    assert_eq!(
        r.resolve_with(Duration::from_secs(1), || true, || panic!("must not start"))
            .unwrap_err()
            .kind(),
        io::ErrorKind::ConnectionAborted
    );
    await_fresh(&r);
}

#[test]
fn completed_lookups_reuse_one_helper_thread() {
    let resolver = resolver::Resolver::new();
    let ids = Arc::new(std::sync::Mutex::new(Vec::new()));
    for _ in 0..8 {
        let ids = ids.clone();
        resolver
            .resolve_with(
                Duration::from_secs(1),
                || false,
                move || {
                    ids.lock().unwrap().push(std::thread::current().id());
                    Ok(address(200))
                },
            )
            .unwrap();
    }
    let ids = ids.lock().unwrap();
    assert_eq!(ids.len(), 8);
    assert!(ids.iter().all(|id| *id == ids[0]));
    assert_ne!(ids[0], std::thread::current().id());
}

#[test]
fn real_tcp_slow_drip_expires_across_successful_reads() {
    use std::net::TcpListener;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let done = stop.clone();
    let server = std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        socket
            .set_write_timeout(Some(Duration::from_millis(100)))
            .unwrap();
        for _ in 0..100 {
            if done.load(Ordering::Acquire) || socket.write_all(&[1]).is_err() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    });
    let budget = Budget::new();
    let mut socket = desktop_transport::DesktopStream::connect_timeout(
        &address,
        Duration::from_secs(1),
        budget.clone(),
    )
    .unwrap();
    let _scope = budget.scope(Operation::Message, Duration::from_millis(80));
    let start = Instant::now();
    let result = socket.read_exact(&mut [0; 100]);
    stop.store(true, Ordering::Release);
    drop(socket);
    server.join().unwrap();
    let error = result.unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::TimedOut);
    assert!(start.elapsed() < Duration::from_secs(1));
    assert_eq!(
        error
            .get_ref()
            .unwrap()
            .downcast_ref::<io_budget::Expired>()
            .unwrap()
            .0,
        Operation::Message
    );
}
#[cfg(feature = "campaign")]
#[test]
fn stalled_tls_handshake_uses_socket_shared_operation_budget() {
    use std::net::TcpListener;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let (tx, rx) = mpsc::channel();
    let server = std::thread::spawn(move || {
        let (_socket, _) = listener.accept().unwrap();
        let _ = rx.recv_timeout(Duration::from_secs(2));
    });
    let budget = Budget::new();
    let mut socket = desktop_transport::DesktopStream::connect_timeout(
        &address,
        Duration::from_secs(1),
        budget.clone(),
    )
    .unwrap();
    let config =
        rustls::ClientConfig::builder_with_provider(Arc::new(rustls::crypto::aws_lc_rs::default_provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(rustls::RootCertStore::empty())
            .with_no_client_auth();
    let mut tls = rustls::ClientConnection::new(
        Arc::new(config),
        rustls::pki_types::ServerName::try_from("localhost").unwrap(),
    )
    .unwrap();
    let _scope = budget.scope(Operation::Tls, Duration::from_millis(80));
    let start = Instant::now();
    let result = tls.complete_io(&mut socket);
    let _ = tx.send(());
    server.join().unwrap();
    let error = result.unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::TimedOut);
    assert!(start.elapsed() < Duration::from_secs(1));
    assert_eq!(
        error
            .get_ref()
            .unwrap()
            .downcast_ref::<io_budget::Expired>()
            .unwrap()
            .0,
        Operation::Tls
    );
}
