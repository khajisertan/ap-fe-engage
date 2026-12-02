//! Bound, explicit controls for the disposable Chapter 4 qualification run.
//! Excluded from ordinary release builds. No gold, stats, save or rewind edits.
use engage::app::{
    gameuserdata::{GameUserData, IGameUserDataMethods},
    singletonclass_1::ISingletonClass_1Methods,
    maphistory::MapHistory,
};
use engage_ap_runtime::{general_network, worker};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{fs, sync::{Mutex, atomic::{AtomicU8, Ordering}}, time::{Duration, Instant}};
use unity::Cast;

#[derive(Default)]
struct Controls {
    hold: bool,
    held: Option<String>,
    partial: bool,
    serialization: Option<(&'static str, u8)>,
}
static CONTROLS: Mutex<Controls> = Mutex::new(Controls { hold:false, held:None, partial:false, serialization:None });
static CAPTURE: AtomicU8 = AtomicU8::new(0);
static LAST: Mutex<Option<Instant>> = Mutex::new(None);

pub fn digest(bytes: &[u8]) -> Value {
    json!({"bytes":bytes.len(),"sha256":format!("{:x}",Sha256::digest(bytes))})
}

pub fn reset() {
    if let Ok(mut controls)=CONTROLS.lock() { *controls=Controls::default(); }
    CAPTURE.store(0,Ordering::Release);
}

pub fn hold_marker(marker:&str)->bool {
    if marker!="M004.arrival.complete" { return false; }
    let Ok(mut controls)=CONTROLS.lock() else { return false; };
    if !controls.hold { return false; }
    controls.held=Some(marker.into());
    worker::log("battle_fixture_arrival_held",json!({"marker":marker}));
    true
}

pub fn guest_placed(count:usize)->Result<(),String> {
    let mut controls=CONTROLS.lock().map_err(|_|"Battle fixture lock unavailable")?;
    if controls.partial && count==1 {
        controls.partial=false;
        worker::log("battle_fixture_partial_arrival",json!({"placed":count}));
        return Err("Injected failure after first verified guest placement. Close without saving and reload.".into());
    }
    Ok(())
}

pub fn serialization_fault(kind:&str)->Result<(),String> {
    let stage=CAPTURE.load(Ordering::Acquire);
    if stage==0 { return Ok(()); }
    let mut controls=CONTROLS.lock().map_err(|_|"Battle fixture lock unavailable")?;
    if controls.serialization==Some((kind,stage)) {
        controls.serialization=None;
        worker::log("battle_fixture_serialization_failed",json!({"kind":kind,"stage":stage}));
        return Err(format!("Injected {kind} serialization failure during Retry capture"));
    }
    Ok(())
}

pub struct CaptureScope { before:Result<Value,String>, stage:&'static str }
pub fn capture_scope(stage:&'static str)->CaptureScope {
    let before=crate::guest_runtime::qualification_snapshot();
    CAPTURE.store(if stage=="menu"{1}else{2},Ordering::Release);
    CaptureScope{before,stage}
}
impl Drop for CaptureScope {
    fn drop(&mut self) {
        CAPTURE.store(0,Ordering::Release);
        let after=crate::guest_runtime::qualification_snapshot();
        let unchanged=matches!((&self.before,&after),(Ok(before),Ok(after)) if before==after);
        worker::log("battle_fixture_capture_readback",json!({"stage":self.stage,"unchanged":unchanged,"before":self.before,"after":after}));
    }
}

fn snapshot()->Value {
    let user=GameUserData::get_instance();
    let controls=CONTROLS.lock().ok();
    json!({"sequence":if user.is_null(){-1}else{user.get_sequence().value},"mission":crate::routing::active_mission(),
        "blocked":crate::guest_runtime::restore_blocked(),"rewind_held":crate::guest_rewind::held(),
        "history_created":MapHistory::rewind_is_created(),
        "arrival_hold":controls.as_ref().map(|c|c.hold),"held_marker":controls.as_ref().and_then(|c|c.held.clone()),
        "partial_armed":controls.as_ref().map(|c|c.partial),"serialization":controls.as_ref().and_then(|c|c.serialization),
        "state":crate::guest_runtime::qualification_snapshot()})
}

fn execute(value:&Value)->Result<Value,String> {
    let object=value.as_object().ok_or("Invalid battle fixture object")?;
    if object.len()!=5 { return Err("Invalid battle fixture fields".into()); }
    let nonce=value["nonce"].as_str().ok_or("Missing nonce")?;
    if nonce.is_empty()||nonce.len()>80 { return Err("Invalid nonce".into()); }
    let (run,_)=crate::general_grants::mission_snapshot(false)?;
    if value["binding"].as_str()!=Some(run.binding.id().as_str()) { return Err("Battle fixture campaign mismatch".into()); }
    let user=GameUserData::get_instance();
    if user.is_null() || value["sequence"].as_i64()!=Some(i64::from(user.get_sequence().value))
        || value["mission"].as_u64()!=Some(u64::from(crate::routing::active_mission())) {
        return Err("Battle fixture scene changed".into());
    }
    let operation=value["operation"].as_str().ok_or("Missing operation")?;
    if operation=="status" { return Ok(snapshot()); }
    if operation=="clear" { reset();return Ok(snapshot()); }
    if crate::routing::active_mission()!=4 || !matches!(user.get_sequence().value,2|3)
        || crate::guest_rewind::held() || (MapHistory::rewind_is_created() && MapHistory::rewind_is_previewing()) {
        return Err("Wait for Chapter 4 preparations or a settled battle".into());
    }
    match operation {
        "hold_arrival"|"partial_arrival"=>{
            if user.get_sequence().value!=2 || crate::guest_runtime::active() { return Err("Arm arrival controls at preparations before the wave".into()); }
            let mut c=CONTROLS.lock().map_err(|_|"Battle fixture lock unavailable")?;
            if operation=="hold_arrival" { c.hold=true; } else { c.partial=true; }
        }
        "release_arrival"|"replay_arrival"=>{
            if user.get_sequence().value!=3 || !MapHistory::rewind_is_created() || !MapHistory::rewind_is_enable()
                || crate::guest_runtime::restore_blocked() { return Err("Wait for a clean battle with native rewind enabled".into()); }
            let marker=if operation=="replay_arrival" {
                if !crate::guest_runtime::rewind_journal()?.is_some_and(|j|j.phase==engage_ap_campaign_core::guests::Phase::Planned) {
                    return Err("Arrival replay requires a rewound, planned wave".into());
                }
                "M004.arrival.complete".to_string()
            }else{
                let mut c=CONTROLS.lock().map_err(|_|"Battle fixture lock unavailable")?;
                let marker=c.held.take().ok_or("No held arrival marker")?;c.hold=false;marker
            };
            crate::guest_runtime::script_marker(&marker);
            if crate::guest_runtime::restore_blocked() { return Err("Arrival failed; close without saving and reload".into()); }
        }
        "inventory_menu"|"convoy_menu"|"inventory_loader"|"convoy_loader"=>{
            if user.get_sequence().value!=3 { return Err("Arm Retry capture faults in battle".into()); }
            let kind=if operation.starts_with("inventory"){"inventory"}else{"convoy"};
            let stage=if operation.ends_with("menu"){1}else{2};
            let mut c=CONTROLS.lock().map_err(|_|"Battle fixture lock unavailable")?;
            if c.serialization.is_some() { return Err("A Retry capture fault is already armed".into()); }
            c.serialization=Some((kind,stage));
        }
        _=>return Err("Unknown battle fixture operation".into()),
    }
    Ok(snapshot())
}

pub fn tick() {
    {let Ok(mut last)=LAST.try_lock() else {return;};
     if last.is_some_and(|t|t.elapsed()<Duration::from_millis(500)){return;}*last=Some(Instant::now());}
    if !crate::native_toasts::gamedata_ready() || !matches!(general_network::snapshot(),Ok(Some(_))){return;}
    let path=format!("{}/battle-fixture-request.json",crate::DIRECTORY);
    if !std::path::Path::new(&path).try_exists().unwrap_or(false){return;}
    let result=(||->Result<Value,String>{
        let body=fs::read(&path).map_err(|e|e.to_string())?;
        fs::remove_file(&path).map_err(|e|e.to_string())?;
        if body.len()>2048{return Err("Battle fixture request too large".into());}
        let value:Value=serde_json::from_slice(&body).map_err(|e|e.to_string())?;
        let result=execute(&value);
        Ok(json!({"nonce":value["nonce"],"result":result.as_ref().ok(),"error":result.as_ref().err()}))
    })();
    let response=result.unwrap_or_else(|error|json!({"error":error}));
    worker::log("battle_fixture_command",response.clone());
    let _=fs::write(format!("{}/battle-fixture-response.json",crate::DIRECTORY),response.to_string());
}
