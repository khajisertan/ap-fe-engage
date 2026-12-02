//! Chapter 4 recovery controls. Never edit a native save, clear flag or journal.
use crate::completion_loot_policy::{self as policy, Mode, Point};
use engage::app::{gameuserdata::{GameUserData, IGameUserDataMethods}, gamevariable::IGameVariableMethods,
    singletonclass_1::ISingletonClass_1Methods};
use engage_ap_campaign_core::run::Binding;
use engage_ap_runtime::{general_network as net, worker};
use serde_json::{json, Value};
use std::{fs, io::Write, sync::{Mutex, OnceLock}, time::{Duration, Instant}};
use unity::Cast;

const CONTROL: &str = "completion-loot-control.json";
const REQUEST: &str = "completion-loot-request.json";
const RESPONSE: &str = "completion-loot-response.json";
const LEDGER: &str = "G_APCampaignLedger";
struct Controls { seed: String, slot: u32, binding: String, mode: Mode, hold: bool, consumed: bool, hits: [u32; 10] }
static CONTROLS: OnceLock<Mutex<Controls>> = OnceLock::new();
static LAST: Mutex<Option<Instant>> = Mutex::new(None);
fn path(name: &str) -> String { format!("{}/{name}", crate::DIRECTORY) }
fn body(c: &Controls) -> Value { json!({"schema":1,"seed":c.seed,"slot":c.slot,"binding":c.binding,
    "mode":c.mode.name(),"hold_delivery":c.hold,"consumed":c.consumed,"hits":c.hits}) }
fn persist(c: &Controls) -> Result<(), String> {
    let bytes = serde_json::to_vec(&body(c)).map_err(|e|e.to_string())?;
    let mut file = fs::File::create(path(CONTROL)).map_err(|e|e.to_string())?;
    file.write_all(&bytes).and_then(|_|file.sync_all()).map_err(|e|e.to_string())
}
pub fn initialize() {
    let result = (|| -> Result<Controls, String> {
        let bytes = fs::read(path(CONTROL)).map_err(|e|e.to_string())?;
        if bytes.len()>4096 { return Err("Recovery control too large".into()); }
        let v:Value=serde_json::from_slice(&bytes).map_err(|e|e.to_string())?;
        if v["schema"]!=1 { return Err("Recovery control schema differs".into()); }
        let seed=v["seed"].as_str().filter(|s|!s.is_empty()&&s.len()<=80).ok_or("Missing fixture seed")?.into();
        let slot=u32::try_from(v["slot"].as_u64().ok_or("Missing fixture slot number")?).map_err(|_|"Invalid slot number")?;
        let binding:String=v["binding"].as_str().filter(|s|s.len()<=2048).ok_or("Missing fixture binding")?.into();
        let mode=Mode::parse(v["mode"].as_str().ok_or("Missing fixture mode")?).ok_or("Unknown fixture mode")?;
        let hold=v["hold_delivery"].as_bool().ok_or("Missing delivery hold")?;
        if binding.is_empty()&&(mode!=Mode::Normal||hold){return Err("Armed recovery controls require a captured binding".into());}
        let mut hits=[0;10];
        let rows=v["hits"].as_array().ok_or("Missing fault counters")?;
        if rows.len()!=10{return Err("Invalid fault counters".into());}
        for (i,n) in rows.iter().enumerate(){hits[i]=u32::try_from(n.as_u64().ok_or("Invalid counter")?).map_err(|_|"Counter too large")?;}
        Ok(Controls{seed,slot,binding,mode,hold,consumed:v["consumed"].as_bool().ok_or("Missing delivery fault status")?,hits})
    })();
    match result {
        Ok(c)=>{let _=CONTROLS.set(Mutex::new(c));worker::log("recovery_fixture_ready",json!({"controls":true,"combat_assist":true}));},
        Err(error)=>worker::log("recovery_fixture_unavailable",json!({"error":error})),
    }
}
/// Called with the store mutex held by delivery. Do not take a store snapshot here.
pub fn hit(point: Point, binding: &str, mission: u8) -> Result<(), String> {
    let Some(lock)=CONTROLS.get() else{return Ok(());};
    let mut c=lock.lock().map_err(|_|"Recovery controls unavailable")?;
    if !policy::in_scope(&c.binding,binding,mission,point)||!c.mode.rejects(point,c.consumed){return Ok(());}
    let index=point as usize;c.hits[index]=c.hits[index].saturating_add(1);
    if matches!(point,Point::DeliveryAfterMutation|Point::DeliveryAck|Point::ResourceSet|Point::FundingAck|Point::ShopAck) || (c.mode==Mode::LootExhaustedOnce&&point==Point::LootStage) || (c.mode==Mode::CompletionCheckOnce&&point==Point::CompletionCheck)||(c.mode==Mode::LootRecordOnce&&point==Point::LootRecord){c.consumed=true;}
    if c.hits[index]==1 {
        let persisted=persist(&c);
        worker::log("recovery_fixture_fault",json!({"point":format!("{point:?}"),"mode":c.mode.name(),"persist_error":persisted.err()}));
    }
    if c.mode==Mode::CompletionCheckOnce{return Err("campaign_journal_write_uncertain".into());}
    Err(format!("Injected recovery fixture fault: {point:?}"))
}
pub fn delivery_preflight(binding: &str) -> Result<(), String> {
    if let Some(lock)=CONTROLS.get() {
        let c=lock.lock().map_err(|_|"Recovery controls unavailable")?;
        if !c.binding.is_empty()&&c.binding==binding&&c.hold {return Err("campaign_capacity_deferred".into());}
    }
    Ok(())
}
fn variables() -> Result<Value,String> {
    let user=GameUserData::get_instance();if user.is_null(){return Err("No native save".into());}
    let vars=user.get_variable();if vars.is_null(){return Err("No native variables".into());}
    let mut values=serde_json::Map::new();
    for key in [LEDGER,"G_APFreshStartV1","G_APMissionContext","G_APPendingLootV1","G_APMissionRewardsV1"] {
        let value=if vars.is_exist(key){let value=vars.get_string(key);if value.is_null(){return Err(format!("Unreadable {key}"));}json!(value.to_string())}else{Value::Null};
        values.insert(key.into(),value);
    }
    Ok(json!({"sequence":user.get_sequence().value,"active_mission":crate::routing::active_mission(),"gold":user.get_gold(),"variables":values,"loot_blocked":crate::loot_checks::recovery_blocked()}))
}
fn saved_binding(v: &Value) -> Result<Binding,String> {
    let ledger:Value=serde_json::from_str(v["variables"][LEDGER].as_str().ok_or("Load a fresh bound fixture save")?).map_err(|e|e.to_string())?;
    let binding:Binding=serde_json::from_str(ledger["binding"].as_str().ok_or("Missing saved binding")?).map_err(|e|e.to_string())?;
    binding.validate().map_err(str::to_owned)?;Ok(binding)
}
fn snapshot() -> Value {
    let native=variables();
    let controls=CONTROLS.get().and_then(|m|m.lock().ok()).map(|c|body(&c));
    let run=net::snapshot();
    json!({"native":native.as_ref().ok(),"native_error":native.as_ref().err(),"controls":controls,
        "run":run.as_ref().ok().and_then(|r|r.as_ref()).map(|r|json!({"binding":r.binding.id(),"items":r.items,"local_checks":r.local_checks,"server_checks":r.server_checks,"cache_plans":r.cache_plans})),
        "store_error":run.as_ref().err().map(|e|e.to_string()),"audit":crate::admission_fixture::snapshot().ok()})
}
pub fn save_loaded_observation() {
    // Observe serialized variables before ordinary loaded() can flush the queue.
    worker::log("recovery_fixture_before_load_recovery",json!({"native":variables().ok()}));
}
fn execute(v: &Value) -> Result<Value,String> {
    if v.as_object().is_none_or(|o|o.len()!=6){return Err("Invalid recovery command fields".into());}
    let nonce=v["nonce"].as_str().filter(|s|!s.is_empty()&&s.len()<=80).ok_or("Missing nonce")?;let _=nonce;
    let native=variables()?;let binding=saved_binding(&native)?;
    let lock=CONTROLS.get().ok_or("Recovery fixture control file unavailable")?;
    {
        let c=lock.lock().map_err(|_|"Recovery controls unavailable")?;
        if c.seed!=binding.seed||c.slot!=binding.slot||v["seed"].as_str()!=Some(c.seed.as_str())||v["slot"].as_u64()!=Some(u64::from(c.slot))||binding.team!=0{return Err("Recovery fixture room/save mismatch".into());}
    }
    if v["sequence"]!=native["sequence"]||v["mission"]!=native["active_mission"] {return Err("Recovery scene changed; refresh the request".into());}
    let operation=v["operation"].as_str().ok_or("Missing operation")?;
    if operation=="snapshot" {return Ok(snapshot());}
    let mode=operation.strip_prefix("arm_").map(|s|Mode::parse(s).ok_or("Unknown recovery mode")).transpose()?;
    let sequence=native["sequence"].as_i64().unwrap_or(-1);let mission=native["active_mission"].as_u64().unwrap_or(0);
    if !matches!(operation,"normal"|"all_normal") {
        let run=net::snapshot().map_err(|e|e.to_string())?.ok_or("Connect to RecoveryAudit first")?;
        if run.binding!=binding {return Err("Connected room differs from the loaded fixture save".into());}
    }
    // Presentation-only qualification: reuse the real dialog queue without
    // inducing another failed battle, grant, save, or authority transaction.
    if matches!(operation,"preview_loot_warning"|"preview_delivery_warning") {
        if !((sequence==3&&mission==4)||(sequence==4&&mission==0&&crate::campaign::idle())) {
            return Err("Preview recovery UI in Chapter 4 battle or idle Somniel".into());
        }
        if operation=="preview_loot_warning" {crate::recovery_notice::loot_failed();}
        else {crate::recovery_notice::delivery_failed();}
        worker::log("recovery_notice_fixture_preview",json!({"operation":operation,"presentation_only":true,"authority_and_recovery_latches_unchanged":true}));
        return Ok(snapshot());
    }
    if let Some(mode)=mode {
        if matches!(mode,Mode::DeliveryAfterMutation|Mode::DeliveryAckOnce|Mode::ResourceSetOnce|Mode::ShopAckOnce) {
            if sequence!=4||mission!=0||!crate::campaign::idle(){return Err("Arm delivery in idle Somniel after saving a clean checkpoint".into());}
        } else if !matches!(sequence,2|3)||mission!=4 {return Err("Arm collection/completion faults in Chapter 4 preparations or battle".into());}
        let ledger:Value=serde_json::from_str(native["variables"][LEDGER].as_str().unwrap()).map_err(|e|e.to_string())?;
        if !ledger["pending"].is_null(){return Err("A native pending delivery cannot be reset by the fixture".into());}
        if matches!(mode,Mode::DeliveryAfterMutation|Mode::DeliveryAckOnce) {
            let run=net::snapshot().map_err(|e|e.to_string())?.ok_or("Connect first")?;
            let state=engage_ap_runtime::general_delivery::SaveState::reconcile(&run,native["variables"][LEDGER].as_str())?;
            let applied=state.applied_indices();
            if !run.items.iter().enumerate().any(|(i,item)|!applied.contains(&i)&&run.binding.contract.reward(item.item).is_ok_and(|reward|!matches!(reward,engage_ap_campaign_core::run::Reward::RegionalKey{..}))) {
                return Err("No unapplied native reward; keep delivery held until a real check supplies one".into());
            }
        }
        if matches!(mode,Mode::CompletionContext|Mode::CompletionCheck|Mode::CompletionCheckOnce) {
            let run=net::snapshot().map_err(|e|e.to_string())?.ok_or("Connect first")?;
            if run.local_checks.contains(&6310104)||run.server_checks.contains(&6310104){return Err("Chapter 4 clear is already checked; use the fresh fixture run".into());}
        }
    } else if !matches!(operation,"normal"|"hold_delivery"|"release_delivery"|"all_normal") {return Err("Unknown recovery operation".into());}
    {
        let mut c=lock.lock().map_err(|_|"Recovery controls unavailable")?;c.binding=binding.key();
        if let Some(mode)=mode {c.mode=mode;c.consumed=false;c.hits=[0;10];if matches!(mode,Mode::DeliveryAfterMutation|Mode::DeliveryAckOnce|Mode::ResourceSetOnce|Mode::CompletionCheckOnce){c.hold=false;}}
        match operation {"normal"=>c.mode=Mode::Normal,"hold_delivery"=>c.hold=true,"release_delivery"=>c.hold=false,"all_normal"=>{c.mode=Mode::Normal;c.hold=false;},_=>{}}
        persist(&c)?;
    }
    Ok(snapshot())
}
pub fn tick() {
    {let Ok(mut last)=LAST.try_lock()else{return;};if last.is_some_and(|t|t.elapsed()<Duration::from_millis(500)){return;}*last=Some(Instant::now());}
    if !crate::native_toasts::gamedata_ready(){return;}
    let request=path(REQUEST);if !std::path::Path::new(&request).try_exists().unwrap_or(false){return;}
    let result=(||->Result<Value,String>{
        let bytes=fs::read(&request).map_err(|e|e.to_string())?;fs::remove_file(&request).map_err(|e|e.to_string())?;
        if bytes.len()>2048{return Err("Recovery command too large".into());}
        let v:Value=serde_json::from_slice(&bytes).map_err(|e|e.to_string())?;let result=execute(&v);
        Ok(json!({"nonce":v["nonce"],"result":result.as_ref().ok(),"error":result.as_ref().err()}))
    })();
    let response=result.unwrap_or_else(|error|json!({"error":error}));worker::log("recovery_fixture_command",response.clone());
    let _=fs::write(path(RESPONSE),response.to_string());
}
