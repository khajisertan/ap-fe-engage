//! Bounded RFC6455 client framing; outgoing messages need not be compressed.
use crate::io_budget::{Budget, Operation};
use base64::{engine::general_purpose::STANDARD, Engine};
use flate2::{Decompress, FlushDecompress, Status};
use sha1::{Digest, Sha1};
use std::io::{self, Read, Write};
use std::time::{Duration, Instant};

// AP data packages for cross-game hint names can exceed the old 1 MiB cap.
// Keep decompressed and fragmented messages bounded as well as wire frames.
pub const MAX_MESSAGE: usize = 16 * 1024 * 1024;
pub trait Stream: Read + Write {}
impl<T: Read + Write> Stream for T {}
fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "invalid or oversized websocket data",
    )
}

pub fn upgrade(stream: &mut dyn Stream, host: &str, path: &str) -> io::Result<(bool, bool)> {
    let mut nonce = [0; 16];
    getrandom::getrandom(&mut nonce).map_err(|_| invalid())?;
    let key = STANDARD.encode(nonce);
    let request = format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Extensions: permessage-deflate; client_no_context_takeover; server_no_context_takeover; client_max_window_bits=15; server_max_window_bits=15\r\n\r\n");
    stream.write_all(request.as_bytes())?;
    stream.flush()?;
    let mut header = Vec::new();
    while !header.ends_with(b"\r\n\r\n") {
        if header.len() >= 16384 {
            return Err(invalid());
        }
        let mut byte = [0];
        stream.read_exact(&mut byte)?;
        header.push(byte[0]);
    }
    let response = std::str::from_utf8(&header).map_err(|_| invalid())?;
    let mut lines = response.split("\r\n");
    if lines.next().and_then(|s| s.split_whitespace().nth(1)) != Some("101") {
        return Err(invalid());
    }
    let mut accept = false;
    let mut upgrade = false;
    let mut connection = false;
    let mut compression = false;
    let mut reset = false;
    let expected = STANDARD.encode(Sha1::digest(format!(
        "{key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11"
    )));
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        match name.to_ascii_lowercase().as_str() {
            "sec-websocket-accept" => accept = value == expected,
            "upgrade" => upgrade = value.eq_ignore_ascii_case("websocket"),
            "connection" => {
                connection = value
                    .split(',')
                    .any(|v| v.trim().eq_ignore_ascii_case("upgrade"))
            }
            "sec-websocket-extensions" => {
                for extension in value.split(',') {
                    let mut tokens = extension.split(';').map(str::trim);
                    if tokens.next() != Some("permessage-deflate") {
                        return Err(invalid());
                    }
                    if compression {
                        return Err(invalid());
                    }
                    compression = true;
                    for token in tokens {
                        match token {
                            "server_no_context_takeover" => reset = true,
                            "client_no_context_takeover" => {}
                            t if t.starts_with("server_max_window_bits=")
                                || t.starts_with("client_max_window_bits=") =>
                            {
                                let bits = t
                                    .split_once('=')
                                    .and_then(|(_, v)| v.parse::<u8>().ok())
                                    .ok_or_else(invalid)?;
                                if !(8..=15).contains(&bits) {
                                    return Err(invalid());
                                }
                            }
                            _ => return Err(invalid()),
                        }
                    }
                }
            }
            _ => {}
        }
    }
    if !accept || !upgrade || !connection {
        return Err(invalid());
    }
    Ok((compression, reset))
}

pub fn send(stream: &mut dyn Stream, opcode: u8, body: &[u8]) -> io::Result<()> {
    if body.len() > MAX_MESSAGE || (opcode >= 8 && body.len() > 125) {
        return Err(invalid());
    }
    let mut frame = vec![0x80 | opcode];
    if body.len() < 126 {
        frame.push(0x80 | body.len() as u8);
    } else if body.len() <= 65535 {
        frame.push(0x80 | 126);
        frame.extend_from_slice(&(body.len() as u16).to_be_bytes());
    } else {
        frame.push(0x80 | 127);
        frame.extend_from_slice(&(body.len() as u64).to_be_bytes());
    }
    let mut mask = [0; 4];
    getrandom::getrandom(&mut mask).map_err(|_| invalid())?;
    frame.extend_from_slice(&mask);
    frame.extend(body.iter().enumerate().map(|(i, b)| b ^ mask[i % 4]));
    stream.write_all(&frame)?;
    stream.flush()
}

/// Optional connection-local presentation adapter. It observes complete messages;
/// the worker remains the sole authority for authentication and gameplay packets.
pub(crate) trait Presentation: Send {
    fn authenticated(&mut self);
    fn pump(&mut self, stream: &mut dyn Stream, budget: &Budget) -> io::Result<()>;
    fn observe(&mut self, text: &str);
}
type PresentationFactory = fn() -> Box<dyn Presentation>;
thread_local! { static PRESENTATION: std::cell::Cell<Option<PresentationFactory>> = const { std::cell::Cell::new(None) }; }
pub(crate) fn presentation_factory(factory: PresentationFactory) { PRESENTATION.with(|slot| slot.set(Some(factory))); }

pub struct Decoder {
    inflater: Decompress,
    pub compression: bool,
    reset: bool,
    pub compressed_messages: usize,
    budget: Option<Budget>,
    keepalive: Option<Keepalive>,
    presentation: Option<Box<dyn Presentation>>,
}

const QUIET_BEFORE_PING: Duration = Duration::from_secs(45);
const KEEPALIVE_RESPONSE: Duration = Duration::from_secs(20);

struct Keepalive {
    deadline: Instant,
    awaiting_response: bool,
}

impl Keepalive {
    fn active(now: Instant) -> Self {
        Self { deadline: now + QUIET_BEFORE_PING, awaiting_response: false }
    }

    fn poll(&mut self, stream: &mut dyn Stream, budget: &Budget) -> io::Result<()> {
        if budget.now() < self.deadline {
            return Ok(());
        }
        if self.awaiting_response {
            return Err(io::Error::new(io::ErrorKind::TimedOut, crate::io_budget::Expired(Operation::Keepalive)));
        }
        let _write = budget.scope(Operation::Write, Duration::from_secs(8));
        send(stream, 9, b"Engage AP")?;
        self.deadline = budget.now() + KEEPALIVE_RESPONSE;
        self.awaiting_response = true;
        Ok(())
    }
}

impl Decoder {
    pub fn new(compression: bool, reset: bool) -> Self {
        Self {
            inflater: Decompress::new(false),
            compression,
            reset,
            compressed_messages: 0,
            budget: None,
            keepalive: None,
            presentation: PRESENTATION.with(|factory| factory.get().map(|make| make())),
        }
    }
    pub fn with_budget(mut self, budget: Budget) -> Self {
        self.budget = Some(budget);
        self
    }
    pub fn receive(&mut self, stream: &mut dyn Stream) -> io::Result<String> {
        self.receive_inner(stream, None)
    }
    pub fn enable_keepalive(&mut self) {
        // Called by the unchanged worker only after its authentication checks pass.
        if let Some(presentation) = &mut self.presentation { presentation.authenticated(); }
        self.keepalive = self.budget.as_ref().map(|budget| Keepalive::active(budget.now()));
    }
    /// Invoke an outbound pump only between complete frames, before consuming any
    /// new header byte. Idle timeout cannot discard a partially read WS frame.
    pub fn receive_with_idle(&mut self, stream: &mut dyn Stream,
        mut idle: impl FnMut(&mut dyn Stream) -> io::Result<()>) -> io::Result<String> {
        self.receive_inner(stream, Some(&mut idle))
    }
    fn receive_inner(&mut self, stream: &mut dyn Stream,
        mut idle: Option<&mut dyn FnMut(&mut dyn Stream)->io::Result<()>>) -> io::Result<String> {
        let budget = self.budget.clone();
        // A quiet connected room is not a partially received message. Campaign
        // mode starts the message deadline at the first data-frame byte instead.
        let mut message = if idle.is_none() { budget.as_ref()
            .map(|b| b.scope(Operation::Message, Duration::from_secs(45))) } else { None };
        let mut body = Vec::new();
        let mut started = false;
        let mut compressed = false;
        loop {
            let mut header = [0; 2];
            let mut control_frame = None;
            if let (Some(pump), Some(budget)) = (idle.as_mut(), budget.as_ref()) {
                loop {
                    budget.check()?;
                    if let Some(keepalive) = &mut self.keepalive {
                        keepalive.poll(stream, budget)?;
                    }
                    pump(stream)?;
                    if let Some(presentation) = &mut self.presentation { presentation.pump(stream, budget)?; }
                    let result = {
                        let _idle=budget.scope(Operation::Message,Duration::from_millis(250));
                        stream.read(&mut header[..1])
                    };
                    match result {
                        Ok(0) => return Err(io::Error::new(io::ErrorKind::UnexpectedEof,"websocket EOF")),
                        Ok(_) => break,
                        Err(e) if e.kind()==io::ErrorKind::TimedOut => { budget.check()?; },
                        Err(e) => return Err(e),
                    }
                }
                if header[0] & 8 != 0 {
                    control_frame=Some(budget.scope(Operation::Message,Duration::from_secs(45)));
                } else if message.is_none() {
                    message=Some(budget.scope(Operation::Message,Duration::from_secs(45)));
                }
                stream.read_exact(&mut header[1..])?;
            } else { stream.read_exact(&mut header)?; }
            let opcode = header[0] & 15;
            let fin = header[0] & 0x80 != 0;
            let rsv1 = header[0] & 0x40 != 0;
            if header[0] & 0x30 != 0 || header[1] & 0x80 != 0 {
                return Err(invalid());
            }
            let mut len = (header[1] & 127) as u64;
            if len == 126 {
                let mut b = [0; 2];
                stream.read_exact(&mut b)?;
                len = u16::from_be_bytes(b) as u64;
                if len < 126 {
                    return Err(invalid());
                }
            } else if len == 127 {
                let mut b = [0; 8];
                stream.read_exact(&mut b)?;
                len = u64::from_be_bytes(b);
                if len < 65536 {
                    return Err(invalid());
                }
            }
            if len > MAX_MESSAGE as u64 || body.len() + len as usize > MAX_MESSAGE {
                return Err(invalid());
            }
            let mut payload = vec![0; len as usize];
            stream.read_exact(&mut payload)?;
            // A complete frame from this connection proves the peer is active.
            // Server Ping/Pong counts even if no AP application packets arrive.
            if let (Some(keepalive), Some(budget)) = (&mut self.keepalive, &budget) {
                *keepalive = Keepalive::active(budget.now());
            }
            if opcode >= 8 {
                if !fin || rsv1 || len > 125 {
                    return Err(invalid());
                }
                match opcode {
                    8 => {
                        return Err(io::Error::new(
                            io::ErrorKind::ConnectionAborted,
                            "websocket closed",
                        ))
                    }
                    9 => {
                        let _write = budget
                            .as_ref()
                            .map(|b| b.scope(Operation::Write, Duration::from_secs(8)));
                        send(stream, 10, &payload)?;
                    }
                    10 => {}
                    _ => return Err(invalid()),
                }
                drop(control_frame);
                continue;
            }
            match opcode {
                1 if !started => {
                    started = true;
                    compressed = rsv1;
                    if compressed && !self.compression {
                        return Err(invalid());
                    }
                }
                0 if started && !rsv1 => {}
                _ => return Err(invalid()),
            }
            body.extend(payload);
            if !fin {
                continue;
            }
            if compressed {
                if self.reset {
                    self.inflater.reset(false);
                }
                body.extend_from_slice(&[0, 0, 255, 255]);
                let mut result = Vec::new();
                let mut position = 0;
                loop {
                    if let Some(budget) = &budget {
                        budget.check()?;
                    }
                    let mut chunk = [0; 4096];
                    let before_in = self.inflater.total_in();
                    let before_out = self.inflater.total_out();
                    let status = self
                        .inflater
                        .decompress(&body[position..], &mut chunk, FlushDecompress::Sync)
                        .map_err(|_| invalid())?;
                    position += (self.inflater.total_in() - before_in) as usize;
                    let written = (self.inflater.total_out() - before_out) as usize;
                    if result.len() + written > MAX_MESSAGE {
                        return Err(invalid());
                    }
                    result.extend_from_slice(&chunk[..written]);
                    if status == Status::StreamEnd {
                        return Err(invalid());
                    }
                    if position == body.len() && written < chunk.len() {
                        break;
                    }
                    if self.inflater.total_in() == before_in && written == 0 {
                        return Err(invalid());
                    }
                }
                self.compressed_messages += 1;
                body = result;
            }
            if let Some(budget) = &budget {
                budget.check()?;
            }
            let text = String::from_utf8(body).map_err(|_| invalid())?;
            if let Some(presentation) = &mut self.presentation { presentation.observe(&text); }
            return Ok(text);
        }
    }
}
