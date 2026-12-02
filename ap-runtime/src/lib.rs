#[cfg(all(feature="campaign",feature="switch",not(feature="aws-lc-provider")))]
compile_error!("The native campaign client requires the explicitly selected AWS-LC provider");

#[cfg(feature = "switch")]
mod menu_refresh;
#[cfg(feature = "switch")]
mod preferences;
#[cfg(feature = "switch")]
mod connection;
pub mod connection_status;
pub mod connection_banner;
pub mod receipt_policy;
pub mod setup_readiness;
#[cfg(feature = "switch")]
mod connection_menu;
#[cfg(feature = "switch")]
mod lifecycle;
#[cfg(feature = "switch")]
mod native_transport;
#[cfg(feature = "switch")]
mod native_entropy;
#[cfg(feature = "aws-lc-provider")]
mod aws_lc_qualification;
pub mod protocol;
pub mod io_budget;
pub mod resolver;
#[cfg(not(feature = "switch"))]
mod desktop_transport;
#[cfg(feature = "switch")]
mod transport_policy;
#[cfg(feature = "campaign")]
pub mod worker;
#[cfg(feature = "campaign")]
pub mod campaign;
#[cfg(feature = "campaign")]
pub mod campaign_feedback;
#[cfg(feature = "campaign")]
pub mod campaign_toasts;
#[cfg(feature="campaign")]
pub mod general_store;
#[cfg(feature="campaign")]
pub mod general_sessions;
#[cfg(feature="campaign")]
pub mod general_delivery;
#[cfg(feature="campaign")]
pub mod pending_delivery;
#[cfg(feature="campaign")]
pub mod tracker;
#[cfg(feature="campaign")]
pub mod ap_log;
#[cfg(feature="campaign")]
pub mod engagelink;
#[cfg(feature = "campaign")]
mod chat_transport;
#[cfg(feature="campaign")]
pub mod general_network;
#[cfg(feature="campaign")]
pub mod campaign_protocol;
#[cfg(feature = "death-link")]
pub mod death_link;
#[cfg(feature="campaign")]
pub use engage_ap_campaign_core as contract;

#[cfg(all(feature = "switch", feature = "embedded"))]
pub fn initialize_embedded() { switch::initialize(); }

#[cfg(feature = "switch")]
mod switch {
    const _: [(); 32] = [(); std::mem::size_of::<skyline::libc::pthread_cond_t>()];
    const _: [(); 8] = [(); std::mem::size_of::<skyline::libc::time_t>()];
    use cobapi::{Event, SystemEvent};
    use engage::app::{
        chapterdata::IChapterDataMethods,
        gameuserdata::{GameUserData, IGameUserDataMethods},
        singletonclass_1::ISingletonClass_1Methods,
    };
    use engage::prelude::Cast;
    use serde_json::json;
    use std::sync::atomic::{AtomicBool, Ordering};

    static READY: AtomicBool = AtomicBool::new(false);
    static OBSERVED: AtomicBool = AtomicBool::new(false);

    // Skyline's custom target does not have a getrandom OS backend.
    fn switch_random(out: &mut [u8]) -> Result<(), getrandom::Error> {
        crate::native_entropy::fill(out)
    }
    getrandom::register_custom_getrandom!(switch_random);

    extern "C" fn event(event: &Event<SystemEvent>) {
        match event {
            Event::Args(SystemEvent::GamedataLoaded) => {
                READY.store(true, Ordering::Relaxed);
                worker::log("gamedata_loaded", json!({}));
                crate::connection_menu::initialize();
            }
            Event::Args(SystemEvent::SaveLoaded { ty, slot_id }) => {
                worker::log("save_loaded", json!({"type":ty,"internal_slot":slot_id}));
                OBSERVED.store(false, Ordering::Relaxed);
            }
            Event::Args(SystemEvent::ProcInstJump { .. })
                if READY.load(Ordering::Relaxed) && !OBSERVED.load(Ordering::Relaxed) =>
            {
                let user = GameUserData::get_instance();
                if user.is_null() {
                    return;
                }
                let chapter = user.get_chapter();
                if chapter.is_null() {
                    return;
                }
                let cid = chapter.get_cid();
                if cid.is_null() {
                    return;
                }
                worker::log("chapter_read", json!({"cid":cid.to_string()}));
                OBSERVED.store(true, Ordering::Relaxed);
            }
            _ => {}
        }
    }

    pub fn initialize() {
        worker::log(
            "plugin_loaded",
            json!({"version":env!("CARGO_PKG_VERSION"),"game_version_required":"2.0.0",
                "pthread_cond_bytes":std::mem::size_of::<skyline::libc::pthread_cond_t>(),
                "time_t_bytes":std::mem::size_of::<skyline::libc::time_t>()}),
        );
        cobapi::register_system_event_handler(event);
    }

    use super::worker;
}

#[cfg(all(feature = "switch", feature = "ap-start"))]
pub fn create_setup_connection_menu(parent:engage::app::procinst::ProcInst,poll:extern "C" fn(engage::app::basicmenu::BasicMenu,unity::OptionalMethod)->engage::BasicMenuResult)->Option<engage::app::basicmenu::BasicMenu>{
    #[cfg(feature="campaign")]
    {connection::disconnect();connection_banner::begin(false);let _=general_network::allow_new_game();}
    connection_menu::create_setup_menu(parent,poll)
}

#[cfg(feature = "ap-start")]
pub fn setup_connection_ready()->bool{connection::setup_ready()}

#[cfg(all(feature="switch",feature="ap-start"))]
pub fn setup_connection_host()->String{connection_menu::setup_host()}
#[cfg(all(feature="switch",feature="ap-start"))]
pub fn setup_connection_refresh(menu:engage::app::basicmenu::BasicMenu){connection_menu::refresh_rows(menu);}
#[cfg(all(feature="switch",feature="ap-start"))]
pub fn setup_connection_cancel(){connection::disconnect();}

#[cfg(all(feature="switch",feature="campaign"))]
pub fn loaded_save_connection(binding:Option<&engage_ap_campaign_core::run::Binding>)->Result<(),String>{connection::loaded_save(binding)}
#[cfg(all(feature="switch",feature="campaign"))]
pub fn poll_saved_connection(){connection::poll_autoconnect();}

/// Public presentation fields of a previously authenticated run association.
/// Password and trust material never leave the connection-profile owner here.
#[cfg(all(feature="switch",feature="campaign"))]
pub fn save_summary_connection(binding:&engage_ap_campaign_core::run::Binding)->Option<(String,String)>{
 let p=preferences::associated(std::path::Path::new(&worker::directory()),&binding.id()).ok()?;
 Some((p.slot,p.server))
}
