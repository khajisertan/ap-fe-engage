//! In-process, pointer-free bridge. All native mutation stays in the game plugin.
use engage_ap_campaign_core::NetworkItem;
use serde_json::{json, Value};
use std::sync::{Mutex, OnceLock};
static SCENE:Mutex<(i32,u8)>=Mutex::new((-1,0));
pub fn observe_scene(sequence:i32,mission:u8) {
    let changed=SCENE.lock().map(|mut s|{let changed=*s!=(sequence,mission);*s=(sequence,mission);changed}).unwrap_or(false);
    if changed {crate::worker::log("campaign_scene_observed",json!({"sequence":sequence,"mission":mission}));}
}
pub fn scene_hint()->(i32,u8) {SCENE.lock().map(|s|*s).unwrap_or((-1,0))}

static FEEDBACK:OnceLock<Mutex<crate::campaign_feedback::Feedback>>=OnceLock::new();
static TOASTS:OnceLock<Mutex<crate::campaign_toasts::Toasts>>=OnceLock::new();
fn toasts()->&'static Mutex<crate::campaign_toasts::Toasts> {
    TOASTS.get_or_init(||Mutex::new(crate::campaign_toasts::Toasts::default()))
}
pub fn reset_save_toasts() { if let Ok(mut t)=toasts().lock() {t.begin_save();} }
pub fn toast_candidate(now_ms:u64,safe:bool)->Option<crate::campaign_toasts::Toast> {
    toasts().try_lock().ok()?.candidate(now_ms,safe)
}
pub fn pending_toasts()->usize {toasts().lock().map(|t|t.pending()).unwrap_or(0)}
pub(crate) fn general_player_names(players:&Value,team:u32){if let Ok(mut t)=toasts().lock(){t.names(players,team);}}
pub fn general_item_name(code:i64)->String {
    if let Some(name)=engage_ap_campaign_core::catalogue::item_name(code){return name.to_owned();}
    if let Some(name)=match code{6304001=>Some("Gold Cache"),6304002=>Some("Bond Fragment Cache"),6304003=>Some("Refinement Cache"),6304004=>Some("Supply Cache"),_=>None}{return name.into();}
    static NAMES:OnceLock<std::collections::BTreeMap<i64,String>>=OnceLock::new();
    NAMES.get_or_init(||{
        let c:Value=serde_json::from_str(engage_ap_campaign_core::catalogue::JSON).unwrap();let mut names=std::collections::BTreeMap::new();
        for family in ["characters","emblems","equipment","resources","regional_keys"] {
            for row in c[family].as_array().unwrap(){if let Some(code)=row["code"].as_i64(){let name=row["name"].as_str().or_else(||row["id"].as_str()).unwrap();names.insert(code,name.replace('_'," "));}}
        }
        names.extend(engage_ap_campaign_core::dlc_routes::bracelets().iter()
            .map(|(emblem, _)| (emblem.code, emblem.name.clone())));
        names
    }).get(&code).cloned().unwrap_or_else(||format!("item {code}"))
}
pub fn general_receipt_token(binding:&str,index:usize,item:&NetworkItem,applied:bool,already_owned:bool){
    let name=general_item_name(item.item);
    crate::ap_log::receipt(binding,index,applied,&format!("{} {}{}",if applied{"Delivered:"}else{"Received:"},name,if already_owned{" (already owned)"}else{""}));
    let stage=if applied{crate::campaign_toasts::Stage::Applied}else{crate::campaign_toasts::Stage::Queued};
    if let Ok(mut t)=toasts().lock(){t.enqueue(binding,index,stage,&name,item.player,already_owned);}
    notice(&format!("{} {name}{}",if applied{"Applied"}else{"Received"},if already_owned{" (already owned)"}else{""}));
}
pub(crate) fn general_receipt(run:&engage_ap_campaign_core::run::Run,index:usize){
    let Some(item) = run.items.get(index) else { return };
    if let Some(reason) = run.rejected.get(&index) {
        let name = general_item_name(item.item);
        let message = format!("Rejected {name} ({}).", reason.description());
        let binding = run.binding.key();
        crate::ap_log::receipt(&binding,index,false,&message);
        notice(&message);
        if let Ok(mut t) = toasts().lock() {
            t.enqueue(&binding,index,crate::campaign_toasts::Stage::Rejected,&name,item.player,false);
        }
        crate::worker::log("campaign_receipt_rejected",json!({"binding":run.binding.id(),"index":index,"receipt":item,"reason":reason}));
    } else {
        general_receipt_token(&run.binding.key(),index,item,false,false);
    }
    if let Ok(mut f)=feedback().lock(){f.received=run.items.len();f.rejected=run.rejected.len();}
}
fn feedback()->&'static Mutex<crate::campaign_feedback::Feedback> {
    FEEDBACK.get_or_init(||Mutex::new(crate::campaign_feedback::Feedback::default()))
}
pub fn notice(text:&str) { if let Ok(mut f)=feedback().lock() {f.notice(text);} }
pub fn progress(received:usize,applied:Option<usize>,rejected:usize) {
    if let Ok(mut f)=feedback().lock() {f.received=received;f.applied=applied;f.rejected=rejected;}
}
pub fn items_text()->String { feedback().lock().unwrap().items() }
pub fn latest_text()->String { feedback().lock().unwrap().latest() }
pub fn history_text()->String { feedback().lock().unwrap().history() }
pub const MISSING_SAVE_JOURNAL: &str = "This save's AP journal is missing. Close the game and restore its matching network backup.";
pub fn friendly_error(text:&str)->String {
    if text=="campaign_save_journal_missing" { MISSING_SAVE_JOURNAL.into() }
    else if text.starts_with("campaign_journal_") {"Campaign receipt history needs recovery; restore a verified backup".into()}
    else if text=="campaign_native_pending_recovery_required" {"Delivery uncertain. Quit without saving. Back up saves + AP data, restart the game, and load a verified pre-delivery save. Keep receipt history.".into()}
    else if text=="campaign_receipt_conflict" {"Item history mismatch. Check the original room page for this seed.".into()}
    else if text=="campaign_receipt_limit" {"Campaign receipt limit reached. Keep your save and AP data and contact the host.".into()}
    else if text=="campaign_save_identity_mismatch" {"Save belongs to another AP campaign; load the matching save or reconnect to its room".into()}
    else if text=="campaign_production_starters_conflict" {"Generated starting party mismatch; use matching APWorld and plugin".into()}
    else if text=="campaign_version_unsupported" {"Campaign version mismatch; use matching APWorld and plugin".into()}
    else {text.into()}
}
pub fn delivery_blocked(text:&str)->bool {
    let display=friendly_error(text);
    let changed=feedback().lock().map(|mut f|f.error(&display)).unwrap_or(false);
    crate::connection_status::set_campaign(&display);
    if changed {crate::worker::log("campaign_delivery_blocked",json!({"reason":text}));}
    changed
}
pub fn clear_delivery_error() {
    if let Ok(mut f)=feedback().lock() {f.clear_error();}
    if crate::connection_status::clear_campaign(){crate::worker::log("campaign_delivery_status_cleared",json!({}));}
}
#[cfg(feature="switch")]
static GAME_TICK: OnceLock<fn()> = OnceLock::new();
#[cfg(feature="switch")]
pub fn register_game_tick(tick:fn()) { let _=GAME_TICK.set(tick); }
#[cfg(feature="switch")]
pub(crate) fn game_tick() { if let Some(tick)=GAME_TICK.get() { tick(); } }
pub fn delivery_status(text:&str) { crate::connection_status::set_campaign(text); }

#[cfg(test)]
pub(crate) static TEST_DIRECTORY: std::sync::Mutex<()> = std::sync::Mutex::new(());

