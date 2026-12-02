//! Engage 2.0.0 NoticeManager overlay: no input binding or reward APIs.
use engage::app::noticemanager::{NoticeManager};
use engage_ap_runtime::{campaign as network,worker};
use std::{sync::{atomic::{AtomicBool,Ordering}}};
use unity::OptionalMethod;
static GAMEDATA_READY:AtomicBool=AtomicBool::new(false);
pub fn gamedata_loaded() {GAMEDATA_READY.store(true,Ordering::Release);}
pub fn gamedata_ready()->bool {GAMEDATA_READY.load(Ordering::Acquire)}

// Original Update processes vanilla notices first. AP waits for no active popup,
// no queued vanilla notice, native CanShow, idle Somniel and a matching bound save.
#[skyline::hook(offset=0x1f1c980)]
fn update(this:NoticeManager,method:OptionalMethod) {
    call_original!(this,method);
    if !GAMEDATA_READY.load(Ordering::Acquire) {return;}
    // Native frame source, independent of ConfigMenu.CustomCall. The campaign
    // adapter retains its safe-scene checks and shared 250-ms delivery throttle.
    static TICK_READY:AtomicBool=AtomicBool::new(false);
    if !TICK_READY.swap(true,Ordering::Relaxed){worker::log("campaign_native_tick_ready",serde_json::json!({"source":"NoticeManager.Update"}));}
    crate::campaign::poll();
    // Stop/reload failures need a modal in battle/hub or at title. They must
    // not depend on idle-Somniel toast eligibility or opening a menu below.
    
    crate::recovery_notice::poll();
    crate::connection_banner::poll(this);
    crate::log_overlay::poll(this);
    // Read-only observer runs before toast's idle-hub guard. Delivery and
    // popup eligibility remain under their existing, separate guards.
    crate::linked_observer::poll();
    crate::engagelink_sync::poll();
    #[cfg(not(feature = "engagelink-preview-fixture"))]
    crate::engagelink_preview::refresh_appearance();
    crate::ap_item_visual::poll();
    crate::collected_tiles::after_frame();
    crate::chat_guide::after_frame();
    // Delivery events now use the compact AP log overlay; the legacy achievement
    // notice must not display a duplicate of each event.
}

// The title loop can start while GameUserData still describes the previous map.
#[skyline::hook(offset = 0x2296e50)]
fn ap_title_loop_bind(parent: engage::app::procinst::ProcInst, method: OptionalMethod) {
    crate::chat_guide::leave_gameplay();
    crate::connection_banner::leave_gameplay();
    call_original!(parent, method);
}

pub fn install() {
    if NoticeManager::update_method_info().method_ptr as usize != unity::module_base() + 0x1f1c980 {
        worker::log("campaign_tick_hook_unavailable", serde_json::json!({}));
        network::delivery_blocked("AP runtime update hook is unavailable. Use the supported Engage version.");
        return;
    }
    skyline::install_hooks!(update, ap_title_loop_bind);
}
