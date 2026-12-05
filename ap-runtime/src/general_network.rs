//! AP campaign authority bridge. One mutex owns the store; no SDK objects allowed.
use crate::{general_store::Store,campaign,worker};
use engage_ap_campaign_core::{run::{Binding,Contract,Run},NetworkItem};
use serde_json::{json,Value};
use std::{io,sync::{Mutex,OnceLock}};
#[path = "store_initialization.rs"]
mod store_initialization;
use store_initialization::Initialization;
thread_local!{static WORKER_EPOCH:std::cell::Cell<Option<u64>>=const{std::cell::Cell::new(None)};}
pub fn set_worker_epoch(epoch:u64){WORKER_EPOCH.with(|e|e.set(Some(epoch)));}
// Logging can run inside a store transaction: this predicate must never lock SESSIONS.
static CURRENT_EPOCH:std::sync::atomic::AtomicU64=std::sync::atomic::AtomicU64::new(0);
pub fn worker_is_current()->bool{
 WORKER_EPOCH.with(|e|e.get().is_none_or(|epoch|epoch==CURRENT_EPOCH.load(std::sync::atomic::Ordering::Acquire)))
}
static SESSIONS: Mutex<Initialization<crate::general_sessions::Sessions>> = Mutex::new(Initialization::new());
pub const MARKER:&str="engage-ap-campaign\n";
fn valid_marker(value: Option<&str>) -> bool {
    matches!(value, Some(MARKER) | Some("engage-ap-campaign\r\n"))
}
#[cfg(test)]
#[test]
fn campaign_marker_allows_both_line_endings_and_rejects_other_contents() {
    assert!(valid_marker(Some(MARKER)));
    assert!(valid_marker(Some("engage-ap-campaign\r\n")));
    for value in [None, Some(""), Some("incorrect\n"), Some("engage-ap-campaign\nextra")] {
        assert!(!valid_marker(value));
    }
}
pub fn enabled()->bool {
    static ENABLED:OnceLock<bool>=OnceLock::new();
    *ENABLED.get_or_init(||cfg!(feature="campaign")&&valid_marker(std::fs::read_to_string(format!("{}/runtime.enabled",worker::directory())).ok().as_deref()))
}
fn root()->String{format!("{}/network",worker::directory())}
fn sessions<T>(action:impl FnOnce(&mut crate::general_sessions::Sessions)->io::Result<T>)->io::Result<T>{
    if !enabled(){return Err(worker::fail("campaign_disabled"));}
    let mut guard=SESSIONS.lock().map_err(|_|worker::fail("campaign_lock_failed"))?;
    let sessions=guard.get(|| crate::general_sessions::Sessions::load(root()))?;
    if WORKER_EPOCH.with(|e|e.get().is_some_and(|epoch|!sessions.accepts_worker(epoch))){return Err(worker::fail("campaign_save_binding_mismatch"));}
    action(sessions)
}
pub fn with_store<T>(action:impl FnOnce(&mut Store)->io::Result<T>)->io::Result<T>{sessions(|s|action(s.current()?))}
pub fn retry_failed_initialization()->io::Result<()>{
    SESSIONS.lock().map_err(|_|worker::fail("campaign_lock_failed"))?.retry_failure();Ok(())
}
pub fn snapshot()->io::Result<Option<Run>> {sessions(|s|s.snapshot())}
fn checks(packet:&Value)->io::Result<Vec<i64>> {
    packet["checked_locations"].as_array().ok_or_else(||worker::fail("campaign_checks_invalid"))?.iter()
        .map(|v|v.as_i64().ok_or_else(||worker::fail("campaign_checks_invalid"))).collect()
}
pub fn connected(seed:&str,packet:&Value)->io::Result<()> {
    let data = &packet["slot_data"];
    let contract: Contract = serde_json::from_value(data.clone()).map_err(|error| {
        // Record the schema failure without logging any strings from the packet.
        let reason = error.to_string();
        let category = if packet.get("slot_data").is_none() {
            "missing_slot_data"
        } else if !data.is_object() {
            "slot_data_not_object"
        } else if reason.starts_with("unknown field") {
            "unknown_field"
        } else if reason.starts_with("missing field") {
            "missing_field"
        } else if reason.starts_with("invalid type") {
            "invalid_type"
        } else {
            "invalid_value"
        };
        worker::log("campaign_slot_data_rejected", json!({
            "category": category,
            "contract_version": data["contract_version"].as_u64(),
            "catalogue_version": data["catalogue_version"].as_u64(),
            "field_count": data.as_object().map(|fields| fields.len()),
            "class_options_count": data["class_options"].as_object().map(|fields| fields.len()),
            "has_unique_option": data["class_options"].get("include_uniques").is_some(),
            "has_goal": data.get("goal").is_some(),
        }));
        worker::fail("campaign_slot_data_invalid")
    })?;
    contract.validate().map_err(worker::fail)?;
    let binding=Binding{seed:seed.into(),team:packet["team"].as_u64().and_then(|n|u32::try_from(n).ok()).ok_or_else(||worker::fail("campaign_team_invalid"))?,
        slot:packet["slot"].as_u64().and_then(|n|u32::try_from(n).ok()).ok_or_else(||worker::fail("campaign_slot_invalid"))?,contract};
    binding.validate().map_err(worker::fail)?;
    let codes=checks(packet)?;
    // Validate the complete handshake before creating any on-disk identity.
    let mut candidate=Run::new(binding.clone()).map_err(worker::fail)?;candidate.server_checks.extend(codes);candidate.validate().map_err(worker::fail)?;
    sessions(|s|{
        s.select(&binding)?;
        let store=s.current()?;
        store.create(binding.clone())?;
        store.transact(|r|{r.server_checks.extend(candidate.server_checks);Ok(())})?;
        #[cfg(feature="death-link")]
        crate::death_link::select(Some(&binding));
        crate::engagelink::prefetch(Some(&binding));
        Ok(())
    })?;
    worker::log("campaign_session_selected",json!({"identity":candidate.binding.id(),"slot":candidate.binding.slot,"team":candidate.binding.team}));
    campaign::general_player_names(&packet["players"],candidate.binding.team);
    worker::log("campaign_authenticated",json!({"slot":candidate.binding.slot,"contract_version":candidate.binding.contract.contract_version,"scope":candidate.binding.contract.scope}));Ok(())
}
pub fn receive(index:usize,items:&[Value])->io::Result<usize> {
    let items=items.iter().map(|v|{let mut v=v.clone();if let Some(class)=v.as_object_mut().and_then(|o|o.remove("class")){if class!="NetworkItem"{return Err(worker::fail("campaign_receipt_invalid"));}}
        serde_json::from_value::<NetworkItem>(v).map_err(|_|worker::fail("campaign_receipt_invalid"))}).collect::<io::Result<Vec<_>>>()?;
    let (new, run) = with_store(|store| {
        let new = store.transact(|r| r.receive(index, &items))?;
        // Capture the committed indices before another worker can switch rooms.
        Ok((new, if new == 0 { None } else { store.snapshot()? }))
    })?;
    if let Some(run) = run {
        for i in run.items.len()-new..run.items.len() { campaign::general_receipt(&run,i); }
    }
    Ok(new)
}
pub fn confirm(packet:&Value)->io::Result<()> {
    if packet.get("checked_locations").is_none(){return Ok(());}let codes=checks(packet)?;
    with_store(|s|s.transact(|r|{r.server_checks.extend(codes);Ok(())}))
}
pub fn record_check(binding:&Binding,mission:u8,key:&str)->io::Result<bool> {
    if mission == 0 { return Err(worker::fail("campaign_location_requires_purchase")); }
    let code=binding.contract.locations().into_iter().find(|l|l.mission==mission&&l.key==key).ok_or_else(||worker::fail("campaign_location_unsupported"))?.code;
    with_store(|s|s.transact(|r|{if &r.binding!=binding{return Err("campaign_save_binding_mismatch");}Ok(r.local_checks.insert(code))}))
}
pub fn record_divine_intro(binding: &Binding) -> io::Result<bool> {
    use engage_ap_campaign_core::dlc_routes;
    let (_, location) = dlc_routes::bracelets().iter().find(|(_, location)| location.mission == 0)
        .ok_or_else(|| worker::fail("campaign_location_unsupported"))?;
    with_store(|store| store.transact(|run| {
        if &run.binding != binding {
            return Err("campaign_save_binding_mismatch");
        }
        if !dlc_routes::divine_intro_available(run) {
            return Ok(false);
        }
        Ok(run.local_checks.insert(location.code))
    }))
}
/// Commit an AP stock purchase only after the caller verifies the native debit.
pub fn record_shop_purchase(binding: &Binding, code: i64) -> io::Result<bool> {
    use engage_ap_campaign_core::shops::{self, Availability};
    let stock = shops::catalogue().iter().find(|stock| stock.location.code == code)
        .ok_or_else(|| worker::fail("campaign_shop_stock_unknown"))?;
    with_store(|store| store.transact(|run| {
        if &run.binding != binding {
            return Err("campaign_save_binding_mismatch");
        }
        match stock.availability(run) {
            Some(Availability::Available) => {
                run.local_checks.insert(code);
                run.shop_purchases.insert(code, stock.price);
                Ok(true)
            }
            Some(Availability::SoldOut) => Ok(false),
            _ => Err("campaign_shop_stock_unavailable"),
        }
    }))
}

pub fn pending_checks()->io::Result<Vec<i64>> {Ok(snapshot()?.map(|r|r.local_checks.difference(&r.server_checks).copied().collect()).unwrap_or_default())}

pub fn record_final_victory(binding: &Binding) -> io::Result<bool> {
    with_store(|store| store.transact(|run| {
        if &run.binding != binding {
            return Err("campaign_goal_contract_invalid");
        }
        Ok(!std::mem::replace(&mut run.final_victory, true))
    }))
}

pub fn final_victory_pending(binding: &Binding) -> io::Result<bool> {
    Ok(snapshot()?.is_some_and(|run| &run.binding == binding && run.final_victory))
}

/// Resume only an existing authority, selected from a validated native binding.
/// Caller must ensure no live worker owns another authenticated session.

pub fn worker_epoch()->io::Result<u64>{sessions(|s|Ok(s.epoch()))}
pub fn select_loaded_save(binding:Option<&Binding>)->io::Result<()>{sessions(|s|{let result=s.save_selected(binding);
crate::engagelink::prefetch(binding.filter(|_| result.is_ok()));
#[cfg(feature="death-link")]
crate::death_link::select(if result.is_ok(){binding}else{None});
CURRENT_EPOCH.store(s.epoch(),std::sync::atomic::Ordering::Release);result})}
pub fn pin_connected_save(binding:&Binding)->io::Result<()>{sessions(|s|{
    s.pin_connected_save(binding)?;
    crate::engagelink::prefetch(Some(binding));
    Ok(())
})}
pub fn allow_new_game()->io::Result<()>{sessions(|s|{s.new_game();
crate::engagelink::prefetch(None);
#[cfg(feature="death-link")]
crate::death_link::select(None);
CURRENT_EPOCH.store(s.epoch(),std::sync::atomic::Ordering::Release);Ok(())})}
