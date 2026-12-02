#[path="../src/protocol.rs"] mod protocol;
#[path="../src/io_budget.rs"] mod io_budget;
use std::io::{self,Read,Write};
use io_budget::Budget;

struct IdleThenBytes { idle:bool, input:io::Cursor<Vec<u8>>, output:Vec<u8>, reads:usize }
impl Read for IdleThenBytes {
    fn read(&mut self,b:&mut[u8])->io::Result<usize> {
        self.reads+=1;
        if self.idle { self.idle=false; return Err(io::Error::from(io::ErrorKind::TimedOut)); }
        let length=b.len().min(1); self.input.read(&mut b[..length])
    }
}
impl Write for IdleThenBytes {
    fn write(&mut self,b:&[u8])->io::Result<usize>{self.output.extend_from_slice(b);Ok(b.len())}
    fn flush(&mut self)->io::Result<()>{Ok(())}
}
#[test]
fn outbound_pump_runs_while_idle_and_preserves_partial_headers_fragments_and_ping() {
    // Ping, fragmented text and continuation arrive one byte at a time.
    let mut stream=IdleThenBytes{idle:true,input:io::Cursor::new(vec![0x89,1,b'p',0x01,1,b'a',0x80,1,b'b']),output:vec![],reads:0};
    let mut decoder=protocol::Decoder::new(false,false).with_budget(Budget::new());
    let mut pumps=0;
    assert_eq!(decoder.receive_with_idle(&mut stream,|_|{pumps+=1;Ok(())}).unwrap(),"ab");
    assert_eq!(pumps,4); // Retry + ping + text + continuation; never mid-header/payload.
    assert_eq!(stream.output[0],0x8a); // Pong is still emitted.
    assert_eq!(stream.reads,10);
}
#[test]
fn outbound_failure_is_propagated_before_reading_inbound_frame() {
    let mut stream=IdleThenBytes{idle:false,input:io::Cursor::new(vec![0x81,0]),output:vec![],reads:0};
    let mut decoder=protocol::Decoder::new(false,false).with_budget(Budget::new());
    let err=decoder.receive_with_idle(&mut stream,|_|Err(io::Error::from(io::ErrorKind::ConnectionAborted))).unwrap_err();
    assert_eq!(err.kind(),io::ErrorKind::ConnectionAborted); assert_eq!(stream.reads,0);
}

use std::sync::{Arc, atomic::{AtomicU64, Ordering}};
use std::time::{Duration, Instant};

struct Quiet {
    ticks: Arc<AtomicU64>,
    resume_at_ms: u64,
    data_at_ms: u64,
    bytes: io::Cursor<Vec<u8>>,
    writes: Vec<u8>,
}
impl Read for Quiet {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let resume_at = if self.bytes.position() < 2 { self.resume_at_ms } else { self.data_at_ms };
        if self.ticks.load(Ordering::Relaxed) < resume_at {
            self.ticks.fetch_add(250, Ordering::Relaxed);
            return Err(io::Error::from(io::ErrorKind::TimedOut));
        }
        self.bytes.read(out)
    }
}
impl Write for Quiet {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.writes.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn quiet_stream(resume_at_ms: u64) -> (Quiet, protocol::Decoder) {
    let ticks = Arc::new(AtomicU64::new(0));
    let copy = ticks.clone();
    let epoch = Instant::now();
    let budget = Budget::with_clock(Arc::new(move || epoch + Duration::from_millis(copy.load(Ordering::Relaxed))));
    let stream = Quiet {
        ticks,
        resume_at_ms,
        data_at_ms: resume_at_ms,
        bytes: io::Cursor::new(vec![0x8a, 0, 0x81, 2, b'o', b'k']),
        writes: Vec::new(),
    };
    (stream, protocol::Decoder::new(false, false).with_budget(budget))
}

#[test]
fn quiet_room_can_wait_beyond_message_deadline_before_first_data_frame() {
    let (mut stream, mut decoder) = quiet_stream(60_000);
    assert_eq!(decoder.receive_with_idle(&mut stream, |_| Ok(())).unwrap(), "ok");
    assert!(stream.writes.is_empty());
}

#[test]
fn authenticated_keepalive_times_out_when_the_peer_stays_silent() {
    let (mut stream, mut decoder) = quiet_stream(u64::MAX);
    decoder.enable_keepalive();
    let error = decoder.receive_with_idle(&mut stream, |_| Ok(())).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::TimedOut);
    assert_eq!(error.to_string(), "websocket_keepalive_timeout");
    assert_eq!(stream.ticks.load(Ordering::Relaxed), 65_000);
    assert_eq!(stream.writes[0], 0x89); // Client sent a Ping.
}

#[test]
fn pong_rearms_keepalive_before_an_application_packet_arrives() {
    let (mut stream, mut decoder) = quiet_stream(60_000);
    stream.data_at_ms = 90_000;
    decoder.enable_keepalive();
    assert_eq!(decoder.receive_with_idle(&mut stream, |_| Ok(())).unwrap(), "ok");
    assert_eq!(stream.ticks.load(Ordering::Relaxed), 90_000);
    assert_eq!(stream.writes.len(), 15); // One masked Ping, with nine payload bytes.
}
