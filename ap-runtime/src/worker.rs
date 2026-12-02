#[cfg(not(feature = "switch"))]
use crate::desktop_transport::DesktopStream as TcpStream;
use crate::io_budget::{Budget, Checked, Operation};
#[cfg(feature = "switch")]
use crate::native_transport::NativeStream as TcpStream;
use crate::protocol::{self, Decoder, Stream};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs,
    io::{self, Read, Write},
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const GAME: &str = engage_ap_campaign_core::GAME;
const CLIENT_UUID: &str = "engage-campaign-v1";
static LOG_LOCK: Mutex<()> = Mutex::new(());
static BOOT: OnceLock<(String, Instant)> = OnceLock::new();

pub fn directory() -> String {
    #[cfg(feature = "switch")]
    {
        "sd:/engage/archipelago/campaign".into()
    }
    #[cfg(not(feature = "switch"))]
    {
        std::env::var("ENGAGE_DIAGNOSTIC_DIR").unwrap_or_else(|_| "diagnostic-output".into())
    }
}
pub fn log(stage: &str, detail: Value) {
    #[cfg(feature = "switch")]
    crate::connection::observe(stage, &detail);
    let Ok(_lock) = LOG_LOCK.try_lock() else {
        return;
    };
    let root = directory();
    let boot = BOOT.get_or_init(|| {
        (
            format!(
                "{:x}",
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos()
            ),
            Instant::now(),
        )
    });
    let runtime = if cfg!(feature = "switch") {
        "native_plugin"
    } else {
        "desktop"
    };
    let record = json!({"schema":1,"runtime":runtime,"version":env!("CARGO_PKG_VERSION"),"boot_id":boot.0,"elapsed_ms":boot.1.elapsed().as_millis(),"unix_seconds":SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs(),"stage":stage,"detail":detail});
    let result = (|| -> io::Result<()> {
        fs::create_dir_all(&root)?;
        let path = format!("{root}/diagnostic.jsonl");
        if fs::metadata(&path)
            .map(|v| v.len() > 512 * 1024)
            .unwrap_or(false)
        {
            let previous = format!("{root}/diagnostic.previous.jsonl");
            if fs::metadata(&previous).is_ok() {
                fs::remove_file(&previous)?;
            }
            fs::rename(&path, previous)?;
        }
        fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)?
            .write_all((record.to_string() + "\n").as_bytes())
    })();
    if result.is_err() {
        println!("[Archipelago] Campaign log unavailable: {stage}");
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub enabled: bool,
    pub server: String,
    pub slot: String,
    pub password: Option<String>,
    pub trusted_ca_der: Option<String>,
}
pub struct Endpoint {
    pub tls: bool,
    pub automatic: bool,
    pub host: String,
    pub port: u16,
    pub authority: String,
    pub path: String,
}
impl Endpoint {
    pub fn parse(server: &str) -> io::Result<Self> {
        let automatic=!server.contains("://");
        let (tls, rest) = if let Some(v) = server.strip_prefix("wss://") {
            (true, v)
        } else if let Some(v) = server.strip_prefix("ws://") {
            (false, v)
        } else if server.contains("://") {
            return Err(fail("config_scheme"));
        } else {
            // Probe TLS first; only a recognizable plaintext HTTP reply permits
            // retrying the WebSocket upgrade without TLS.
            (true, server)
        };
        if !rest.is_ascii()
            || rest.bytes().any(|b| b <= 32 || b == 127)
            || rest.contains(['@', '#', '[', ']'])
        {
            return Err(fail("config_address"));
        }
        let (authority, tail) = rest.split_once('/').unwrap_or((rest, ""));
        let (host, port) = match authority.split_once(':') {
            Some((host, port)) => (host, port.parse::<u16>().map_err(|_| fail("config_port"))?),
            None => (authority, if tls && !automatic { 443 } else { 80 }),
        };
        if host.is_empty()
            || port == 0
            || host
                .bytes()
                .any(|b| !b.is_ascii_alphanumeric() && !b".-".contains(&b))
        {
            return Err(fail("config_host"));
        }
        Ok(Self {
            tls,
            automatic,
            host: host.into(),
            port,
            authority: authority.into(),
            path: format!("/{tail}"),
        })
    }
}
// Observe only the first five inbound bytes during TLS negotiation. Certificate
// failures, TLS alerts, EOF and timeouts are not evidence of plaintext support.
struct TlsProbe<S>{inner:S,prefix:Vec<u8>}
impl<S> TlsProbe<S>{fn new(inner:S)->Self{Self{inner,prefix:Vec::with_capacity(5)}}fn plaintext_http(&self)->bool{self.prefix==b"HTTP/"}}
impl<S:Read> Read for TlsProbe<S>{fn read(&mut self,bytes:&mut [u8])->io::Result<usize>{let n=self.inner.read(bytes)?;let take=(5-self.prefix.len()).min(n);self.prefix.extend_from_slice(&bytes[..take]);Ok(n)}}
impl<S:Write> Write for TlsProbe<S>{fn write(&mut self,bytes:&[u8])->io::Result<usize>{self.inner.write(bytes)}fn flush(&mut self)->io::Result<()>{self.inner.flush()}}

#[derive(Debug)]
struct StageError(&'static str);
impl std::fmt::Display for StageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}
impl std::error::Error for StageError {}
pub(crate) fn fail(stage: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::Other, StageError(stage))
}
fn preserve_timeout_or_cancel(error: io::Error, stage: &'static str) -> io::Error {
    match error.kind() {
        io::ErrorKind::TimedOut | io::ErrorKind::ConnectionAborted => error,
        _ => fail(stage),
    }
}
pub(crate) fn error_code(error: &io::Error) -> Option<&'static str> {
    let inner = error.get_ref()?;
    inner.downcast_ref::<StageError>().map(|e| e.0).or_else(|| {
        inner
            .downcast_ref::<crate::io_budget::Expired>()
            .map(|e| e.0.code())
    })
}

/// Authority/contract failures cannot heal by opening the same connection again.
/// Only fixed local codes are classified; socket failures retain normal retry.
pub fn should_retry(error: &io::Error) -> bool {
    match error_code(error) {
        Some(code) if code.starts_with("campaign_") => false,
        Some(code) if code.starts_with("ap_refused_") => false,
        Some("ap_authentication_refused") => false,
        _ => true,
    }
}

fn refusal_error(packet: &Value) -> io::Error {
    if let Some(errors) = packet["errors"].as_array() {
        for (reason, code) in [
            ("InvalidPassword", "ap_refused_password"),
            ("InvalidSlot", "ap_refused_slot"),
            ("InvalidGame", "ap_refused_game"),
            ("IncompatibleVersion", "ap_refused_version"),
            ("InvalidItemsHandling", "ap_refused_items_handling"),
            ("SlotAlreadyTaken", "ap_refused_slot_taken"),
        ] {
            if errors.iter().any(|value| value.as_str() == Some(reason)) {
                return fail(code);
            }
        }
    }
    fail("ap_authentication_refused")
}

const MAX_CONNECTION_ATTEMPTS: usize = 12;

#[derive(Default)]
struct ConnectionAttempts {
    attempted: usize,
}

impl ConnectionAttempts {
    fn next(&mut self) -> Option<usize> {
        if self.exhausted() {
            return None;
        }
        self.attempted += 1;
        Some(self.attempted)
    }

    fn authenticated(&mut self) {
        self.attempted = 0;
    }

    fn exhausted(&self) -> bool {
        self.attempted == MAX_CONNECTION_ATTEMPTS
    }
}
fn send(stream: &mut dyn Stream, packet: Value, budget: &Budget) -> io::Result<()> {
    let _write = budget.scope(Operation::Write, Duration::from_secs(8));
    protocol::send(stream, 1, packet.to_string().as_bytes())
}

fn session(config: &Config, endpoint: &Endpoint, attempts: &mut ConnectionAttempts) -> io::Result<()> {
    log("dns_begin", json!({"tls":endpoint.tls}));
    let addresses = crate::resolver::resolve(&endpoint.host, endpoint.port, || {
        #[cfg(feature = "switch")]
        {
            crate::connection::check_cancelled().is_err()
        }
        #[cfg(not(feature = "switch"))]
        {
            false
        }
    })
    .map_err(|e| match e.kind() {
        io::ErrorKind::ConnectionAborted => e,
        io::ErrorKind::TimedOut => {
            io::Error::new(io::ErrorKind::TimedOut, StageError("dns_timeout"))
        }
        io::ErrorKind::WouldBlock => {
            io::Error::new(io::ErrorKind::WouldBlock, StageError("dns_busy"))
        }
        _ => fail("dns_failed"),
    })?;
    #[cfg(feature = "switch")]
    crate::connection::check_cancelled()?;
    log("dns_resolved", json!({"total":addresses.len()}));
    let budget = Budget::new();
    let connect_scope = budget.scope(Operation::Connect, Duration::from_secs(10));
    let mut socket = None;
    for (index, address) in addresses.into_iter().take(4).enumerate() {
        budget.check()?;
        #[cfg(feature = "switch")]
        crate::connection::check_cancelled()?;
        log(
            "tcp_attempt",
            json!({"address_index":index,"ipv6":address.is_ipv6()}),
        );
        match TcpStream::connect_timeout(&address, Duration::from_secs(5), budget.clone()) {
            Ok(stream) => {
                socket = Some(stream);
                break;
            }
            Err(error) => {
                log(
                    "tcp_attempt_failed",
                    json!({"address_index":index,"kind":format!("{:?}",error.kind()),"raw_errno":error.raw_os_error()}),
                );
            }
        }
    }
    budget.check()?;
    let socket = socket.ok_or_else(|| fail("tcp_failed"))?;
    drop(connect_scope);
    log("tcp_connected", json!({}));
    let mut stream: Box<dyn Stream> = if endpoint.tls {
        let tls_scope = budget.scope(Operation::Tls, Duration::from_secs(15));
        let mut roots = rustls::RootCertStore::empty();
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        if let Some(name) = &config.trusted_ca_der {
            // Accept only a filename inside the campaign directory.
            if name.is_empty() || name.contains(['/', '\\', ':']) || name == "." || name == ".."
            {
                return Err(fail("ca_filename"));
            }
            let cert =
                fs::read(format!("{}/{name}", directory())).map_err(|_| fail("ca_read"))?;
            roots
                .add(rustls::pki_types::CertificateDer::from(cert))
                .map_err(|_| fail("ca_invalid"))?;
        }
        #[cfg(feature = "aws-lc-provider")]
        let (provider, provider_name) = {
            crate::aws_lc_qualification::check()?;
            log(
                "crypto_provider_self_test",
                json!({"result":"passed","provider":"aws-lc-rs-1.19.0"}),
            );
            (
                rustls::crypto::aws_lc_rs::default_provider(),
                "aws-lc-rs-1.19.0",
            )
        };
        #[cfg(not(feature = "aws-lc-provider"))]
        let (provider, provider_name) = (
            rustls_rustcrypto::provider(),
            "rustls-rustcrypto-0.0.2-alpha",
        );
        let tls_config = rustls::ClientConfig::builder_with_provider(Arc::new(provider))
            .with_safe_default_protocol_versions()
            .map_err(|_| fail("tls_versions"))?
            .with_root_certificates(roots)
            .with_no_client_auth();
        let name = rustls::pki_types::ServerName::try_from(endpoint.host.clone())
            .map_err(|_| fail("tls_hostname"))?;
        let mut connection = rustls::ClientConnection::new(Arc::new(tls_config), name)
            .map_err(|_| fail("tls_create"))?;
        let mut socket = TlsProbe::new(socket);
        while connection.is_handshaking() {
            connection.complete_io(&mut socket).map_err(|e| {
                if endpoint.automatic&&socket.plaintext_http(){fail("tls_plaintext_http")}else{
                    preserve_timeout_or_cancel(e, "tls_handshake_or_certificate_failed")
                }
            })?;
        }
        budget.check()?;
        drop(tls_scope);
        log(
            "tls_verified",
            json!({"certificate_verification":true,"provider":provider_name}),
        );
        Box::new(rustls::StreamOwned::new(connection, socket))
    } else {
        Box::new(socket)
    };
    // The outer guard checks buffered TLS reads too. The raw socket shares
    // the same budget, so blocking/nonblocking waits cannot renew its deadline.
    stream = Box::new(Checked::new(stream, budget.clone()));
    let (compression, reset) = {
        let _upgrade = budget.scope(Operation::Upgrade, Duration::from_secs(10));
        protocol::upgrade(&mut *stream, &endpoint.authority, &endpoint.path)
            .map_err(|e| preserve_timeout_or_cancel(e, "websocket_upgrade_failed"))?
    };
    log(
        "websocket_connected",
        json!({"compression_negotiated":compression,"server_no_context_takeover":reset}),
    );
    let mut decoder = Decoder::new(compression, reset).with_budget(budget.clone());
    let mut authentication_scope =
        Some(budget.scope(Operation::Authenticate, Duration::from_secs(20)));
    let mut connected = false;
    let mut tracker_binding = None;
    let mut room_seed = None;
    let mut last_check_send:Option<Instant>=None;
    let mut goal_binding = None;
    #[cfg(feature = "death-link")]
    let mut death_link = None;
    #[cfg(feature = "death-link")]
    let mut death_link_tag = false;
    loop {
        let text = decoder.receive_with_idle(&mut *stream, |stream| {
            if let Some(binding) = goal_binding.as_ref() {
                if crate::general_network::final_victory_pending(binding)? {
                    send(stream, json!([{"cmd":"StatusUpdate","status":30}]), &budget)?;
                    log("campaign_final_goal_sent", json!({"slot":binding.slot}));
                    goal_binding = None;
                }
            }
            #[cfg(feature = "death-link")]
            if let Some(peer) = &death_link {
                let peer: &crate::death_link::Connection = peer;
                let enabled = crate::death_link::enabled();
                if enabled != death_link_tag {
                    send(stream, json!([{"cmd":"ConnectUpdate","tags":crate::death_link::tags(enabled)}]), &budget)?;
                    death_link_tag = enabled;
                    log("death_link_tag_updated", json!({"enabled":enabled}));
                }
                if let Some(packet) = peer.outgoing() {
                    send(stream, packet, &budget)?;
                    log("death_link_sent", json!({}));
                }
            }
            if connected && last_check_send.map_or(true,|t|t.elapsed()>=Duration::from_secs(1)) {
                let pending = crate::campaign_protocol::pending_checks()?;
                if !pending.is_empty() {
                    send(stream,json!([{"cmd":"LocationChecks","locations":pending}]),&budget)?;
                    last_check_send=Some(Instant::now());
                }
            }
            Ok(())
        })?;
        let packets: Vec<Value> =
            serde_json::from_str(&text).map_err(|_| fail("ap_json_invalid"))?;
        for packet in packets {
            budget.check()?;
            if connected && crate::general_network::enabled() && matches!(packet["cmd"].as_str(),Some("Retrieved"|"SetReply"|"DataPackage"|"RoomUpdate"|"LocationInfo")){
                if let Some(binding)=tracker_binding.as_ref(){crate::tracker::observe(binding,&packet);}
            }
            match packet["cmd"].as_str().unwrap_or("") {
                "RoomInfo" if !connected => {
                    let seed = packet["seed_name"]
                        .as_str()
                        .ok_or_else(|| fail("room_seed_missing"))?;
                    if !packet["games"]
                        .as_array()
                        .is_some_and(|a| a.iter().any(|v| v == GAME))
                    {
                        return Err(fail("ap_refused_game"));
                    }
                    room_seed = Some(seed.to_owned());
                    log(
                        "room_info",
                        json!({"compression_observed":decoder.compressed_messages > 0}),
                    );
                    #[cfg(feature = "death-link")]
                    let tags = {
                        death_link_tag = false; // Advertise only after this slot has authenticated.
                        crate::death_link::tags(death_link_tag)
                    };
                    #[cfg(not(feature = "death-link"))]
                    let tags = json!(["AP"]);
                    send(
                        &mut *stream,
                        json!([{"cmd":"Connect","game":GAME,"name":config.slot,"password":config.password,"uuid":CLIENT_UUID,"version":{"major":0,"minor":6,"build":0,"class":"Version"},"items_handling":7,"tags":tags,"slot_data":true}]),
                        &budget,
                    )?;
                }
                "ConnectionRefused" => return Err(refusal_error(&packet)),
                "Connected" if !connected => {
                    let seed=room_seed.as_deref().ok_or_else(||fail("connected_before_room"))?;
                    crate::campaign_protocol::connected(seed,&packet)?;
                    if crate::general_network::enabled(){if let Some(run)=crate::general_network::snapshot()?{send(&mut *stream,crate::tracker::connected(&run.binding,&packet),&budget)?;tracker_binding=Some(run.binding);}}
                    if crate::general_network::enabled() {
                        goal_binding = crate::general_network::snapshot()?
                            .map(|run| run.binding);
                    }
                    #[cfg(feature = "death-link")]
                    if crate::general_network::enabled() {
                        if let Some(run) = crate::general_network::snapshot()? {
                            death_link = Some(crate::death_link::Connection::open(run.binding.id(), config.slot.clone()));
                        }
                    }
                    connected=true;
                    attempts.authenticated();
                    decoder.enable_keepalive();
                    drop(authentication_scope.take());
                    log("ap_authenticated",json!({"campaign":true}));
                    send(&mut *stream,json!([{"cmd":"Sync"}]),&budget)?;
                    // AP omits ReceivedItems when its queue is empty. A locally
                    // empty validated prefix has no cached receipts to compare;
                    // later arrivals still use the normal ordered receive path.
                    // Nonempty cached histories must wait for a server prefix.
                    if crate::campaign_protocol::received_count()?==0{
                        log("campaign_empty_history_ready",json!({"cached_items":0}));
                    }
                    // Cached acknowledgements describe a prior session. A same-
                    // seed server may have restored an older save: resubmit local
                    // facts once per authentication and let AP deduplicate them.
                    let checks=crate::campaign_protocol::local_checks()?;
                    if !checks.is_empty() {
                        send(&mut *stream,json!([{"cmd":"LocationChecks","locations":checks}]),&budget)?;
                        log("campaign_checks_reconciled",json!({"count":checks.len()}));
                    }
                }
                "RoomUpdate" if connected => { crate::campaign_protocol::confirm(&packet)?; }
                #[cfg(feature = "death-link")]
                "Bounced" if connected => {
                    if let Some(peer) = &death_link {
                        let disposition = peer.receive(&packet);
                        if disposition != "untagged" {
                            log("death_link_received", json!({"disposition":disposition}));
                        }
                    }
                }
                "ReceivedItems" if connected => {
                    let index=packet["index"].as_u64().and_then(|n|usize::try_from(n).ok()).ok_or_else(||fail("receipt_index"))?;
                    let items=packet["items"].as_array().ok_or_else(||fail("receipt_items"))?;
                    let prior=crate::campaign_protocol::received_count()?;
                    if index>prior {
                        send(&mut *stream,json!([{"cmd":"Sync"}]),&budget)?;
                        log("receipt_sync_requested",json!({}));
                        continue;
                    }
                    let new=crate::campaign_protocol::receive(index,items)?;
                    let hint=crate::campaign::scene_hint();
                    log("campaign_receipts",json!({"new":new,"total":prior+new,"verified_full_history":index==0 && items.len()>=prior,"scene_sequence_hint":hint.0,"mission_hint":hint.1}));
                }
                "InvalidPacket" => return Err(fail("ap_invalid_packet")),
                _ => {}
            }
        }
    }
}

pub fn run() {
    execute(None);
}

#[cfg(feature = "switch")]
pub fn run_config(config: Config) {
    execute(Some(config));
}

fn execute(provided: Option<Config>) {
    log("worker_started", json!({}));
    let root = directory();
    let result = (|| -> io::Result<()> {
        let config = if let Some(config) = provided {
            config
        } else {
            let path = format!("{root}/config.json");
            let file = fs::File::open(path).map_err(|_| fail("config_missing"))?;
            let mut body = Vec::new();
            file.take(16385).read_to_end(&mut body)?;
            if body.len() > 16384 {
                return Err(fail("config_too_large"));
            }
            let config: Config =
                serde_json::from_slice(&body).map_err(|_| fail("config_invalid"))?;
            config
        };
        if !config.enabled {
            log("network_disabled", json!({}));
            return Ok(());
        }
        if config.slot.is_empty() || config.slot.len() > 128 {
            return Err(fail("config_slot"));
        }
        let mut endpoint = Endpoint::parse(&config.server)?;
        crate::campaign_protocol::preload()?;
        #[cfg(feature = "switch")]
        crate::connection::initialize_socket()?;
        let mut attempts = ConnectionAttempts::default();
        while let Some(attempt) = attempts.next() {
            #[cfg(feature = "switch")]
            crate::connection::check_cancelled()?;
            log("connection_attempt", json!({"attempt":attempt}));
            if let Err(error) = session(&config, &endpoint, &mut attempts) {
                // Only our fixed error codes or io::ErrorKind are logged, never server payloads/config.
                let code = error_code(&error);
                if endpoint.automatic&&endpoint.tls&&code==Some("tls_plaintext_http"){
                    endpoint.tls=false;
                    log("transport_detected",json!({"tls":false,"evidence":"plaintext_http_reply"}));
                    continue;
                }
                let retrying=should_retry(&error);
                log(
                    "connection_ended",
                    json!({"code":code,"kind":format!("{:?}",error.kind()),"retrying":retrying}),
                );
                if !retrying {return Err(error);}
            }
            if !attempts.exhausted() {
                #[cfg(feature = "switch")]
                for _ in 0..100 {
                    crate::connection::check_cancelled()?;
                    std::thread::sleep(Duration::from_millis(100));
                }
                #[cfg(not(feature = "switch"))]
                std::thread::sleep(Duration::from_secs(10));
            }
        }
        log("attempt_limit_reached", json!({"restart_to_retry":true}));
        Ok(())
    })();
    if let Err(error) = result {
        let code = error_code(&error);
        #[cfg(feature = "switch")]
        if let Some(reason @ ("campaign_receipt_conflict" | "campaign_receipt_limit")) = code {
            crate::connection::set_status(&crate::campaign::friendly_error(reason));
        }
        log(
            "diagnostic_stopped",
            json!({"code":code,"kind":format!("{:?}",error.kind())}),
        );
    }
    log("worker_exited", json!({}));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authentication_resets_the_budget_across_repeated_disconnects() {
        let mut attempts = ConnectionAttempts::default();
        for _ in 0..MAX_CONNECTION_ATTEMPTS * 2 {
            for attempt in 1..=MAX_CONNECTION_ATTEMPTS {
                assert_eq!(attempts.next(), Some(attempt));
            }
            attempts.authenticated();
        }
        for attempt in 1..=MAX_CONNECTION_ATTEMPTS {
            assert_eq!(attempts.next(), Some(attempt));
        }
        assert!(attempts.exhausted());
        assert_eq!(attempts.next(), None);
    }

    #[test]
    fn authority_errors_stop_retrying_and_transport_errors_can_recover() {
        for code in [
            "campaign_identity_mismatch",
            "campaign_version_unsupported",
            "campaign_journal_checksum",
            "campaign_journal_write_uncertain",
            "campaign_receipt_conflict",
            "campaign_start_contract_invalid",
            "ap_refused_game",
        ] {
            assert!(!should_retry(&fail(code)), "{code}");
        }
        for code in ["tcp_failed", "dns_failed", "dns_timeout", "tls_operation_timeout"] {
            assert!(should_retry(&fail(code)), "{code}");
        }
        assert!(should_retry(&io::Error::from(io::ErrorKind::ConnectionReset)));
    }

    #[test]
    fn known_refusal_reasons_are_terminal_and_unknown_payloads_stay_private() {
        let known = refusal_error(&json!({"errors": ["IncompatibleVersion"]}));
        assert_eq!(error_code(&known), Some("ap_refused_version"));
        assert!(!should_retry(&known));
        let unknown = refusal_error(&json!({"errors": ["private server text"]}));
        assert_eq!(error_code(&unknown), Some("ap_authentication_refused"));
        assert!(!should_retry(&unknown));
    }
}
