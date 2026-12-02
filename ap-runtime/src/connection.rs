//! One worker owns all native networking. Menu callbacks pass owned Rust data only.
use crate::worker::{self, Config, Endpoint};
use serde_json::Value;
use std::{
    io,
    sync::OnceLock,
};

static LIFE: crate::lifecycle::Lifecycle = crate::lifecycle::Lifecycle::new();
static SYNCED:std::sync::atomic::AtomicBool=std::sync::atomic::AtomicBool::new(false);
pub fn setup_ready()->bool{active()&&!LIFE.cancelled()&&SYNCED.load(std::sync::atomic::Ordering::Acquire)}
static SOCKET: OnceLock<Result<(), i32>> = OnceLock::new();

pub fn set_status(text: &str) {
    crate::connection_status::set_transport(text);
}
pub fn status() -> String {
    crate::connection_status::current()
}
pub fn active() -> bool {
    LIFE.active()
}
pub fn check_cancelled() -> io::Result<()> {
    if LIFE.cancelled() {
        Err(crate::lifecycle::cancellation_error())
    } else {
        Ok(())
    }
}
pub fn disconnect() {
    *AUTO.lock().unwrap()=Auto::default();
    SYNCED.store(false,std::sync::atomic::Ordering::Release);
    worker::log("disconnect_requested", serde_json::json!({}));
    if active() {
        LIFE.cancel();
        set_status("Disconnecting...");
    } else {
        set_status("Disconnected");
    }
}
pub fn connect(mut config: Config) -> bool {
    if active() {
        return false;
    }
    if Endpoint::parse(&config.server).is_err() {
        worker::log(
            "connection_validation_failed",
            serde_json::json!({"code":"config_scheme_or_address"}),
        );
        set_status("Invalid host: enter a hostname or IP and port");
        return false;
    }
    if config.slot.is_empty() || config.slot.len() > 128 {
        set_status("Enter a slot name (up to 128 bytes)");
        return false;
    }
    if !LIFE.begin() {
        return false;
    }
    #[cfg(feature="campaign")]
    let epoch=match crate::general_network::worker_epoch(){Ok(epoch)=>epoch,Err(_)=>{LIFE.finish();return false;}};
    *LAST_CONFIG.lock().unwrap()=Some(config.clone());
    SYNCED.store(false,std::sync::atomic::Ordering::Release);
    config.enabled = true;
    set_status("Connecting...");
    worker::log("connect_requested", serde_json::json!({}));
    if std::thread::Builder::new()
        .name("ap-menu-client".into())
        .stack_size(2 * 1024 * 1024)
        .spawn(move || {
            #[cfg(feature="campaign")]
            crate::general_network::set_worker_epoch(epoch);
            worker::run_config(config);
            if LIFE.cancelled() {
                set_status("Disconnected");
            }
            SYNCED.store(false,std::sync::atomic::Ordering::Release);
            LIFE.finish();
        })
        .is_err()
    {
        LIFE.finish();
        set_status("Unable to start network worker");
        return false;
    }
    true
}
pub fn initialize_socket() -> io::Result<()> {
    match SOCKET.get_or_init(|| unsafe {
        let pool = skyline::libc::memalign(0x1000, 0x100000) as *mut u8;
        if pool.is_null() {
            return Err(-1);
        }
        let result = skyline::nn::socket::Initialize(pool, 0x100000, 0x20000, 14);
        worker::log("socket_initialize", serde_json::json!({"result":result}));
        if result == 0 {
            Ok(())
        } else {
            Err(result as i32)
        }
    }) {
        Ok(()) => Ok(()),
        Err(_) => Err(io::Error::new(
            io::ErrorKind::Other,
            "socket_initialization_failed",
        )),
    }
}
pub fn observe(stage: &str, detail: &Value) {
    if LIFE.cancelled() {
        return;
    }
    #[cfg(feature="campaign")]
    if crate::general_network::enabled()&&!crate::general_network::worker_is_current(){return;}
    if stage=="campaign_authenticated"{remember_authenticated();crate::connection_banner::report(crate::connection_banner::Result::Connected);}
    if stage=="campaign_receipts" && detail["verified_full_history"].as_bool()==Some(true){crate::connection_banner::history_verified();}
    let current=SYNCED.load(std::sync::atomic::Ordering::Acquire);
    let synced=crate::setup_readiness::after(current,stage,detail["cached_items"].as_u64());
    if synced!=current{SYNCED.store(synced,std::sync::atomic::Ordering::Release);}
    match stage {
        "connection_attempt" => set_status("Connecting..."),
        "tls_verified" => set_status("TLS verified; authenticating..."),
        "ap_authenticated" => set_status("Connected to AP"),
        "campaign_receipts" => set_status("Connected; campaign receipts synced"),
        "campaign_empty_history_ready" => set_status("Connected; no cached receipts to synchronize"),
        "connection_ended" | "diagnostic_stopped" => {
            let conflict=detail["code"]=="campaign_receipt_conflict";
            crate::connection_banner::report(if conflict{crate::connection_banner::Result::ReceiptConflict}else{crate::connection_banner::Result::Failed});
            #[cfg(feature="campaign")]
            {let mut auto=AUTO.lock().unwrap();if auto.monitor{auto.monitor=false;if !conflict{crate::campaign::notice("AP connection failed. You can keep playing offline; retry in connection settings.");}}}

            let text = match detail["code"].as_str() {
                #[cfg(feature="campaign")]
                Some("campaign_receipt_conflict") => {set_status(&crate::campaign::friendly_error("campaign_receipt_conflict"));return;},
                #[cfg(feature="campaign")]
                Some("campaign_save_journal_missing") => crate::campaign::MISSING_SAVE_JOURNAL,
                Some(code) if code.starts_with("campaign_journal_") => "Campaign receipt history needs recovery; restore a verified backup",
                Some("campaign_version_unsupported" | "campaign_production_starters_conflict" | "campaign_start_contract_invalid" | "campaign_fixture_unsupported") => "APWorld/client compatibility mismatch; use matching builds",
                Some("campaign_slot_data_invalid") => "AP room sent invalid campaign data; check the campaign log",
                Some("tls_handshake_or_certificate_failed") => {
                    "TLS failed: check hostname and certificate trust"
                }
                Some("ap_authentication_refused") => "AP refused login: check slot and password",
                Some("ap_refused_password") => "AP refused the room password",
                Some("ap_refused_slot") => "AP could not find that slot name",
                Some("ap_refused_game") => "The AP slot belongs to a different game",
                Some("ap_refused_version") => "AP refused this client version",
                Some("ap_refused_items_handling") => "AP refused this client's item settings",
                Some("ap_refused_slot_taken") => "The AP slot is already connected",
                Some("websocket_keepalive_timeout") => "AP connection stopped responding; reconnecting",
                Some("campaign_identity_mismatch" | "campaign_save_binding_mismatch") => {
                    "Different room: existing receipt journal protected"
                }
                Some("tcp_failed" | "dns_failed") => "Server unreachable: check address/network",
                Some("dns_timeout") => "DNS lookup timed out; Disconnect is available",
                Some("dns_busy") => "DNS is still finishing; retry shortly",
                Some("tcp_operation_timeout" | "tls_operation_timeout" | "websocket_upgrade_timeout" |
                     "ap_authentication_timeout" | "websocket_message_timeout" | "websocket_write_timeout") =>
                    "Connection timed out; choose Disconnect or retry",
                _ => {
                    if stage == "diagnostic_stopped" || detail["retrying"]==false {
                        "Connection stopped; check settings and retry"
                    } else {
                        "Connection ended; retrying if attempts remain"
                    }
                }
            };
            set_status(text);
        }
        "attempt_limit_reached" => set_status("Retry limit reached; choose Connect to retry"),
        _ => {}
    }
}

#[derive(Default)]
struct Auto{pending:Option<Config>,monitor:bool}
static AUTO:std::sync::Mutex<Auto>=std::sync::Mutex::new(Auto{pending:None,monitor:false});
static LAST_CONFIG:std::sync::Mutex<Option<Config>>=std::sync::Mutex::new(None);
fn remember_authenticated(){
 #[cfg(feature="campaign")]
 if let (Ok(Some(run)),Some(config))=(crate::general_network::snapshot(),LAST_CONFIG.lock().unwrap().clone()){
  let result=crate::preferences::remember(std::path::Path::new(&worker::directory()),&run.binding.id(),&crate::preferences::Preferences{server:config.server,slot:config.slot,password:config.password,trusted_ca_der:config.trusted_ca_der});
  if result.is_err(){crate::campaign::notice("AP connected; automatic connection settings could not be saved.");}
  else{worker::log("save_connection_profile_remembered",serde_json::json!({"identity":run.binding.id()}));}
 }
}
#[cfg(feature="campaign")]
pub fn loaded_save(binding:Option<&engage_ap_campaign_core::run::Binding>)->Result<(),String>{
 crate::connection_banner::begin(binding.is_some());
 // Reusing a synchronized connection to this exact identity is safe for older saves.
 if let Some(binding)=binding{
  if setup_ready()&&crate::general_network::snapshot().ok().flatten().is_some_and(|r|r.binding==*binding){
   crate::general_network::pin_connected_save(binding).map_err(|e|e.to_string())?;remember_authenticated();crate::connection_banner::report(crate::connection_banner::Result::Connected);return Ok(());
  }
 }
 disconnect();
 crate::general_network::select_loaded_save(binding).map_err(|e|e.to_string())?;
 let Some(binding)=binding else{return Ok(());};
 let profile=crate::preferences::associated(std::path::Path::new(&worker::directory()),&binding.id());
 match profile{
  Ok(p)=>{
   let config=Config{enabled:false,server:p.server,slot:p.slot,password:p.password,trusted_ca_der:p.trusted_ca_der};
   crate::connection_menu::select_profile(config.clone());
   *AUTO.lock().unwrap()=Auto{pending:Some(config),monitor:false};
   worker::log("save_autoconnect_queued",serde_json::json!({"identity":binding.id(),"offline_journal_selected":true}));
   crate::campaign::notice("AP save loaded. Connecting in the background...");
  },
  Err(_)=>{crate::connection_banner::report(crate::connection_banner::Result::Failed);crate::campaign::notice("AP save loaded offline. Connect once to remember this run's server.");},
 }
 Ok(())
}
#[cfg(feature="campaign")]
pub fn poll_autoconnect(){
 let mut auto=AUTO.lock().unwrap();
 if active(){return;}
 if let Some(config)=auto.pending.take(){
  // connect does not acquire AUTO. One bounded worker; no per-frame retries.
  auto.monitor=connect(config);
  if !auto.monitor{crate::connection_banner::report(crate::connection_banner::Result::Failed);crate::campaign::notice("AP connection unavailable. You can keep playing offline; retry in connection settings.");}
 }else if auto.monitor{
  auto.monitor=false;
  crate::campaign::notice("AP connection ended. You can keep playing offline; retry in connection settings.");
 }
}
