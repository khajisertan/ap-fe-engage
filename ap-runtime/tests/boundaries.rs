#![cfg(feature = "campaign")]

use engage_ap_runtime::{protocol::{self, Decoder}, worker::Endpoint};
use std::io::{self, Cursor, Read, Write};

struct Duplex {
    input: Cursor<Vec<u8>>,
    output: Vec<u8>,
}
impl Duplex {
    fn new(input: Vec<u8>) -> Self {
        Self {
            input: Cursor::new(input),
            output: vec![],
        }
    }
}
impl Read for Duplex {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        self.input.read(b)
    }
}
impl Write for Duplex {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        self.output.extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
fn frame(flags: u8, body: &[u8]) -> Vec<u8> {
    let mut v = vec![flags];
    if body.len() < 126 {
        v.push(body.len() as u8);
    } else {
        v.push(126);
        v.extend_from_slice(&(body.len() as u16).to_be_bytes());
    }
    v.extend_from_slice(body);
    v
}

#[test]
fn fragmented_text_survives_interleaved_ping() {
    let mut bytes = frame(1, b"hel");
    bytes.extend(frame(0x89, b"ping"));
    bytes.extend(frame(0x80, b"lo"));
    let mut stream = Duplex::new(bytes);
    assert_eq!(
        Decoder::new(false, false).receive(&mut stream).unwrap(),
        "hello"
    );
    assert_eq!(stream.output[0], 0x8a);
    assert_ne!(stream.output[1] & 0x80, 0);
}
#[test]
fn rejects_masked_server_frames_invalid_utf8_and_oversize() {
    for bytes in [
        vec![0x81, 0x80, 0, 0, 0, 0],
        frame(0x81, &[255]),
        vec![0x81, 127, 0, 0, 0, 0, 0, 32, 0, 0],
        frame(0x80, b"orphan"),
        frame(0xc1, b"unnegotiated"),
    ] {
        assert!(Decoder::new(false, false)
            .receive(&mut Duplex::new(bytes))
            .is_err());
    }
}
#[test]
fn receives_context_takeover_compressed_messages() {
    use flate2::{Compress, Compression, FlushCompress};
    let mut compressor = Compress::new(Compression::fast(), false);
    let mut wire = vec![];
    let expected =
        "[abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyz]";
    for _ in 0..2 {
        let mut compressed = Vec::with_capacity(1024);
        compressor
            .compress_vec(expected.as_bytes(), &mut compressed, FlushCompress::Sync)
            .unwrap();
        assert!(compressed.ends_with(&[0, 0, 255, 255]));
        compressed.truncate(compressed.len() - 4);
        wire.extend(frame(0xc1, &compressed));
    }
    let mut decoder = Decoder::new(true, false);
    let mut stream = Duplex::new(wire);
    assert_eq!(decoder.receive(&mut stream).unwrap(), expected);
    assert_eq!(decoder.receive(&mut stream).unwrap(), expected);
    assert_eq!(decoder.compressed_messages, 2);
}
#[test]
fn decompression_bomb_is_bounded() {
    use flate2::{Compress, Compression, FlushCompress};
    let mut compressor = Compress::new(Compression::best(), false);
    let mut compressed = Vec::with_capacity(protocol::MAX_MESSAGE * 2);
    compressor
        .compress_vec(
            &vec![b'x'; protocol::MAX_MESSAGE + 1],
            &mut compressed,
            FlushCompress::Sync,
        )
        .unwrap();
    compressed.truncate(compressed.len() - 4);
    assert!(Decoder::new(true, true)
        .receive(&mut Duplex::new(frame(0xc1, &compressed)))
        .is_err());
}
#[test]
fn address_validation_rejects_header_injection_and_credentials() {
    for address in [
        "http://localhost",
        "ws://user:pass@host/",
        "ws://host/\r\nInjected: x",
        "ws://host:0/",
        "ws://host:70000/",
        "ws://[::1]/",
    ] {
        assert!(Endpoint::parse(address).is_err());
    }
    let endpoint = Endpoint::parse("wss://example.com:443/ap").unwrap();
    assert!(endpoint.tls);
    assert_eq!(endpoint.path, "/ap");
}
#[path = "../src/lifecycle.rs"] mod lifecycle;
#[test]
fn websocket_cancellation_is_terminal_instead_of_read_exact_retry_loop() {
    struct Cancelled { reads: usize }
    impl Read for Cancelled {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            self.reads += 1;
            assert!(self.reads <= 2, "read_exact retried terminal cancellation");
            Err(lifecycle::cancellation_error())
        }
    }
    impl Write for Cancelled {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> { unreachable!() }
        fn flush(&mut self) -> io::Result<()> { Ok(()) }
    }
    let mut socket=Cancelled { reads:0 };
    let error=Decoder::new(false,false).receive(&mut socket).unwrap_err();
    assert_eq!(error.kind(),io::ErrorKind::ConnectionAborted);
    assert_eq!(socket.reads,1);
}

#[test]
fn scheme_less_hosts_preserve_explicit_transport_and_validation() {
    let e=Endpoint::parse("127.0.0.1:63191").unwrap();
    assert!(e.tls&&e.automatic);assert_eq!(e.host,"127.0.0.1");assert_eq!(e.port,63191);assert_eq!(e.path,"/");
    let e=Endpoint::parse("example.com:38281/ap").unwrap();assert_eq!(e.path,"/ap");assert!(e.tls&&e.automatic);
    assert!(Endpoint::parse("wss://example.com:38281/ap").unwrap().tls);
    for bad in ["", "host:0", "host:70000", "user@host:38281", "host:38281/\r\nInjected: x", "https://host"] {assert!(Endpoint::parse(bad).is_err(),"{bad}");}
}
