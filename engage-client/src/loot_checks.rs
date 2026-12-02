use engage::app::{
    disposdata::{DisposData, IDisposDataMethods, IDisposData_ItemMethods},
    eventscript::EventScript,
    gameuserdata::{GameUserData, IGameUserDataMethods},
    gamevariable::{GameVariable, IGameVariableMethods},
    itemdata::{IItemDataMethods, ItemData, ItemData_Flags},
    mapsequencebattle::MapSequenceBattle,
    persondata::IPersonDataMethods,
    singletonclass_1::ISingletonClass_1Methods,
    unit::{IUnit, IUnitMethods, Unit},
    unititem::{IUnitItem, IUnitItemMethods, UnitItem},
    unititemlist::IUnitItemList,
    unitpool::UnitPool,
};
use engage::moon_sharp::interpreter::dynvalue::DynValue;
use engage_ap_campaign_core::{run::Binding, loot::{carried_check, catalogue, Check, Kind, PendingChecks}};
use engage_ap_runtime::{campaign as ui, general_network as net, worker};
use serde_json::json;
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use unity::{Array, Cast, OptionalMethod};

const GET_WINNER: usize = 0x23baf00;
const ENGAGE_ITEM_FLAG: ItemData_Flags = ItemData_Flags { value: 0x80 };
const PENDING: &str = "G_APPendingLootV1";
const CLEAR: &str = "clear";
static READY: AtomicBool = AtomicBool::new(false);
static BLOCKED: AtomicBool = AtomicBool::new(false);
static FILTERED_SCENE: AtomicU16 = AtomicU16::new(0);

pub fn ready() -> bool {
    READY.load(Ordering::Acquire)
}

pub(crate) fn check_enabled(binding: &Binding, check: &Check) -> bool {
    check.selected(&binding.contract.class_seed)
}

fn pending_body(vars: GameVariable) -> Result<Option<String>, String> {
    if vars.is_null() {
        return Err("AP loot save variables unavailable".into());
    }
    if !vars.is_exist(PENDING) {
        return Ok(None);
    }
    let value = vars.get_string(PENDING);
    if value.is_null() {
        return Err("AP loot recovery data is missing".into());
    }
    let body = value.to_string();
    Ok((body != CLEAR).then_some(body))
}

pub fn queued_codes(binding: &Binding) -> Result<std::collections::BTreeSet<i64>, String> {
    let vars = GameUserData::get_instance().get_variable();
    let body = pending_body(vars)?;
    let queue = PendingChecks::read(body.as_deref(), binding)?;
    queue.locations().map(|loc| loc.map(|loc| loc.code).map_err(str::to_owned)).collect()
}

fn write_pending(vars: GameVariable, body: &str) -> Result<(), String> {
    if vars.is_exist(PENDING) {
        vars.set_string(PENDING, body);
    } else if !vars.entry_2(PENDING, body) {
        return Err("AP loot recovery data could not be saved".into());
    }
    let stored = vars.get_string(PENDING);
    if stored.is_null() || stored.to_string() != body {
        return Err("AP loot recovery data failed readback".into());
    }
    Ok(())
}

fn stage(binding: &Binding, check: &Check) -> Result<(), String> {
    crate::missions::authorize_saved_check(check.location.mission, binding)?;
    let vars = GameUserData::get_instance().get_variable();
    let body = pending_body(vars)?;
    let mut pending = PendingChecks::read(body.as_deref(), binding)?;
    pending.add(check, binding)?;
    #[cfg(feature = "completion-loot-fixture")]
    crate::completion_loot_fixture::hit(crate::completion_loot_policy::Point::LootStage,&binding.key(),check.location.mission)?;
    write_pending(vars, &serde_json::to_string(&pending).map_err(|err| err.to_string())?)
}

pub fn flush_pending(binding: &Binding) -> Result<(), String> {
    let user = GameUserData::get_instance();
    if user.is_null() {
        return Err("AP loot save unavailable".into());
    }
    let vars = user.get_variable();
    let Some(body) = pending_body(vars)? else { return Ok(()); };
    let pending = PendingChecks::read(Some(&body), binding)?;
    for location in pending.locations() {
        let loc = location?;
        #[cfg(feature = "completion-loot-fixture")]
        crate::completion_loot_fixture::hit(crate::completion_loot_policy::Point::LootFlush,&binding.key(),loc.mission)?;
        let new = crate::missions::stage_check(binding, loc.mission, &loc.key)?;
        worker::log("ph13_pending_loot_recorded", json!({"code":loc.code,"key":loc.key,"new":new}));
    }
    // Leave the whole queue intact until all writes are known durable. A
    // retry after a partial flush replays only idempotent check inserts.
    write_pending(vars, CLEAR)
}

static QUEUE_RETRY:std::sync::Mutex<crate::queued_recovery_policy::Retry>=std::sync::Mutex::new(crate::queued_recovery_policy::Retry::new());
/// Durable staging has already suppressed the vanilla reward. Retrying only
/// monotonic check inserts is safe; exhausted staging/native grants stay blocked.
pub fn retry_staged(){
 if recovery_blocked(){return;}
 let user=GameUserData::get_instance();if user.is_null()||!matches!(user.get_sequence().value,2|3|4){return;}
 let vars=user.get_variable();let body=match pending_body(vars){Ok(Some(body))=>body,Ok(None)=>{if let Ok(mut r)=QUEUE_RETRY.try_lock(){r.clear();}return;},Err(_)=>return};
 static CLOCK:std::sync::OnceLock<std::time::Instant>=std::sync::OnceLock::new();
 let now=CLOCK.get_or_init(std::time::Instant::now).elapsed().as_millis().min(u64::MAX as u128) as u64;
 let due=QUEUE_RETRY.try_lock().is_ok_and(|mut r|r.due(&body,now));if !due{return;}
 let result=(||{
  net::with_store(|store|store.recover_journal()).map_err(|e|e.to_string())?;
  let run=crate::general_grants::bound_network()?;
  flush_pending(&run.binding)
 })();
 match result{
  Ok(())=>{ui::notice("Queued AP loot recovered; save when ready.");worker::log("queued_loot_recovered_in_place",json!({"native_reward_repeated":false}));},
  Err(error)=>worker::log("queued_loot_retry_deferred",json!({"error":error,"durable_queue_preserved":true})),
 }
}

pub fn save_loaded() {
    crate::collected_tiles::reset();
    FILTERED_SCENE.store(0, Ordering::Relaxed);
    BLOCKED.store(false, Ordering::Release);
    if let Ok(mut retry)=QUEUE_RETRY.lock(){retry.clear();}
}

pub fn staging_failed(reason:&str){
    BLOCKED.store(true,Ordering::Release);
    crate::recovery_notice::loot_failed();
    worker::log("mission_check_staging_failed",json!({"reason":reason}));
}

pub fn recovery_blocked() -> bool {
    BLOCKED.load(Ordering::Acquire)
}

pub fn before_transition(destination: i32) -> bool {
    if !BLOCKED.load(Ordering::Acquire) || crate::routing_policy::recovery_destination(destination) {
        return true;
    }
    ui::delivery_blocked("AP loot recovery could not be saved. Return to title without saving and load before collecting it.");
    false
}

fn record_or_stage(binding: &Binding, check: &Check) -> bool {
    let loc=&check.location;
    // Complete recovery before returning to the pickup caller: it has not yet
    // awarded vanilla fallback or consumed a drop based on this result.
    let result=engage_ap_campaign_core::recovery::pickup(|attempt|{
        if attempt>1 {net::with_store(|store|store.recover_journal()).map_err(|e|e.to_string())?;}
        crate::missions::authorize_check(loc.mission)?;
        #[cfg(feature="completion-loot-fixture")]
        crate::completion_loot_fixture::hit(crate::completion_loot_policy::Point::LootRecord,&binding.key(),loc.mission)?;
        let new=crate::missions::stage_check(binding,loc.mission,&loc.key)?;
        worker::log("ph13_loot_check",json!({"code":loc.code,"key":loc.key,"new":new,"attempt":attempt}));
        if attempt>1 {worker::log("loot_pickup_recovered_in_place",json!({"code":loc.code,"attempt":attempt,"vanilla_fallback":false}));}
        Ok::<_,String>(new)
    },||stage(binding,check));
    if result.is_ok() && matches!(check.kind, Kind::Chest | Kind::Village) {
        crate::collected_tiles::reset();
    }
    let failures=match result {
        Ok(Some(_))=>return true,
        Ok(None)=>{
            worker::log("ph13_loot_check_staged",json!({"code":loc.code}));
            ui::notice("AP loot is queued in this save. It will be sent after mission completion.");
            return true;
        },
        Err(errors)=>errors,
    };
    // No durable obligation exists. Preserve the qualified stop/reload path;
    // do not guess at consumed source/vanilla reward state on a later tick.
    BLOCKED.store(true,Ordering::Release);
    crate::recovery_notice::loot_failed();
    worker::log("ph13_loot_check_failed",json!({"code":loc.code,"attempts":failures}));
    ui::delivery_blocked("AP loot recovery could not be saved. Return to title without saving and load before collecting it.");
    false
}

extern "C" fn scripted_reward(args: Array<DynValue>, _: OptionalMethod) -> DynValue {
    let mission = crate::routing::active_mission();
    let key = crate::ownership::string(args, 0);
    DynValue::new_boolean(convert_scripted_reward(mission, &key))
}

pub fn convert_scripted_reward(mission: u8, key: &str) -> bool {
    let check = catalogue().iter().find(|row| {
        row.location.mission == mission && row.location.key == key && row.kind != Kind::Drop
    });
    check.is_some_and(|check| {
        crate::general_grants::loot_save_binding().is_some_and(|binding| {
            check_enabled(&binding, check) && record_or_stage(&binding, check)
        })
    })
}

pub fn register(script: EventScript) {
    crate::lua_bridge::register(script, "AP_ConvertLoot", scripted_reward);
}

// Unit::SetDispos calls DisposData::AddUnitItem directly. Hook the shared
// implementation so initial units and reinforcements both pass through it.
#[skyline::hook(offset = 0x1cfadb0)]
fn authored_items(data: DisposData, unit: Unit, method: OptionalMethod) -> bool {
    let result = call_original!(data, unit, method);
    filter_authored_drops(unit, data);
    result
}

fn curated_drops(mission: u8, binding: &Binding) -> bool {
    match mission {
        101..=115 => true,
        116..=121 => binding.contract.divine_paralogues(),
        _ => false,
    }
}

fn preserved_native_drop(mission: u8, iid: &str) -> bool {
    mission == 115 && iid == "IID_約束の指輪"
}

fn suppress_unsampled_drop(binding: &Binding, check: &Check, item: UnitItem) -> bool {
    if check.selected(&binding.contract.class_seed) {
        return false;
    }
    item.set_is_drop(false);
    worker::log("unselected_carrier_drop_suppressed", json!({"mission":check.location.mission,"code":check.location.code}));
    true
}

/// Apply the paralogue drop policy to a native deployment row's populated kit.
fn filter_authored_drops(unit: Unit, data: DisposData) {
    let mission = crate::routing::active_mission();
    if !(101..=121).contains(&mission) || unit.is_null() || data.is_null()
        || data.get_force_type().value != 1 || data.get_pid().is_null() {
        return;
    }
    let spawn = (i32::from(data.get_dispos_x()), i32::from(data.get_dispos_y()));
    let mut engage_slots = 0;
    let mut context = None;
    for slot in 0..8 {
        let item = unit.get_item(slot);
        if item.is_null() { continue; }
        let def = item.m_item();
        if def.is_null() || def.get_iid().is_null() { continue; }
        if def.is_flag(ENGAGE_ITEM_FLAG) {
            engage_slots += 1;
            continue;
        }
        if !item.get_is_drop() { continue; }
        let iid = def.get_iid().to_string();
        if preserved_native_drop(mission, &iid) { continue; }
        let Some((binding, pid)) = context.get_or_insert_with(|| {
            let binding = crate::general_grants::loot_save_binding()?;
            curated_drops(mission, &binding).then(|| (binding, data.get_pid().to_string()))
        }).as_ref() else { return; };
        if !carried_check(catalogue(), mission, pid, &iid, slot - engage_slots, spawn)
            .is_some_and(|row| row.kind == Kind::Drop && check_enabled(binding, row)) {
            item.set_is_drop(false);
            worker::log("authored_enemy_drop_suppressed", json!({"mission":mission,"pid":pid,"iid":iid,"spawn":spawn}));
        }
    }
}

fn flagged_drops(unit: Unit) -> impl Iterator<Item = (i32, UnitItem, ItemData)> {
    let list = unit.m_item_list();
    let ready = !list.is_null() && !list.m_unit_items().is_null();
    let mut engage_slots = 0;
    (0..if ready { 8 } else { 0 }).filter_map(move |slot| {
        let item = unit.get_item(slot);
        if item.is_null() { return None; }
        let data = item.m_item();
        if data.is_null() { return None; }
        // Engage placeholders and weapons occupy no authored inventory slot.
        if data.is_flag(ENGAGE_ITEM_FLAG) {
            engage_slots += 1;
            return None;
        }
        if !item.get_is_drop() || data.get_iid().is_null() || data.is_flag(ItemData_Flags { value: 0x10 }) {
            return None;
        }
        Some((slot - engage_slots, item, data))
    })
}

fn filter_live_enemy(mission: u8, binding: &Binding, unit: Unit, rows: &[DisposData]) {
    let person = unit.get_person();
    if person.is_null() || person.get_pid().is_null() { return; }
    let pid = person.get_pid().to_string();
    let spawn = (unit.get_dispos_x(), unit.get_dispos_z());
    let mut sources = None;
    for (slot, item, data) in flagged_drops(unit) {
        let iid = data.get_iid().to_string();
        if preserved_native_drop(mission, &iid) { continue; }
        if let Some(check) = carried_check(catalogue(), mission, &pid, &iid, slot, spawn) {
            suppress_unsampled_drop(binding, check, item);
            continue;
        }
        // Require an exact stock carrier and inventory slot. A stolen chest
        // item or another drop created during battle can have the same IID.
        let sources = sources.get_or_insert_with(|| rows.iter().copied().filter(|row| {
            !row.is_null() && row.get_force_type().value == 1
                && (i32::from(row.get_dispos_x()), i32::from(row.get_dispos_y())) == spawn
                && !row.get_pid().is_null() && row.get_pid().to_string() == pid
        }).collect::<Vec<_>>());
        if sources.iter().any(|row| {
            let items = row.get_items();
            if items.is_null() { return false; }
            let Some(source) = items.iter().nth(slot as usize) else { return false; };
            !source.is_null() && source.get_drop() != 0 && !source.get_iid().is_null()
                && source.get_iid().to_string() == iid
        }) {
            item.set_is_drop(false);
            worker::log("late_authored_enemy_drop_suppressed", json!({"mission":mission,"pid":pid,"iid":iid,"spawn":spawn}));
        }
    }
}

pub(crate) fn filter_loaded_enemy_drops() {
    let mission = crate::routing::active_mission();
    if !(101..=121).contains(&mission) {
        FILTERED_SCENE.store(0, Ordering::Relaxed);
        return;
    }
    let user = GameUserData::get_instance();
    let sequence = if user.is_null() { 0 } else { user.get_sequence().value };
    if !matches!(sequence, 2 | 3) {
        FILTERED_SCENE.store(0, Ordering::Relaxed);
        return;
    }
    let scene = u16::from(mission) * 4 + sequence as u16;
    if FILTERED_SCENE.load(Ordering::Relaxed) == scene { return; }
    let units = UnitPool::s_units();
    if units.is_null() { return; }
    let Some(binding) = crate::general_grants::loot_save_binding() else { return; };
    if !curated_drops(mission, &binding) { return; }
    let rows = crate::ownership::deployment_rows();
    if rows.is_empty() { return; }
    let mut enemies = units.iter().filter(|unit| !unit.is_null() && unit.get_force_type().value == 1).peekable();
    if enemies.peek().is_none() { return; }
    FILTERED_SCENE.store(scene, Ordering::Relaxed);
    for unit in enemies {
        filter_live_enemy(mission, &binding, unit, &rows);
    }
}

/// Match native items to authored rows before applying the current seed's eligibility.
pub(crate) fn carried_candidates(mission: u8, unit: Unit) -> impl Iterator<Item = (UnitItem, &'static Check)> {
    let identity = (|| {
        if !crate::routing_policy::carried_loot_supported(mission) || unit.is_null() || unit.get_force_type().value != 1 {
            return None;
        }
        let person = unit.get_person();
        if person.is_null() || person.get_pid().is_null() {
            return None;
        }
        Some(person.get_pid().to_string())
    })();
    identity.into_iter().flat_map(move |pid| {
        flagged_drops(unit).filter_map(move |(slot, item, data)| {
            let iid = data.get_iid().to_string();
            carried_check(catalogue(), mission, &pid, &iid, slot, (unit.get_dispos_x(), unit.get_dispos_z()))
                .map(|check| (item, check))
        })
    })
}

// The native drop iterator calls GetWinner after finding a dead unit and
// immediately before scanning its eight inventory slots for the Drop flag.
#[skyline::hook(offset = 0x23baf00)]
fn fixed_drop(this: MapSequenceBattle, dead: Unit, method: OptionalMethod) -> Unit {
    let winner = call_original!(this, dead, method);
    let mission = crate::routing::active_mission();
    if mission == 0 || dead.is_null() || dead.get_force_type().value != 1 {
        return winner;
    }
    let Some(binding) = crate::general_grants::loot_save_binding() else { return winner; };
    if curated_drops(mission, &binding) && flagged_drops(dead).next().is_some() {
        filter_live_enemy(mission, &binding, dead, &crate::ownership::deployment_rows());
    }
    for (item, check) in carried_candidates(mission, dead) {
        if suppress_unsampled_drop(&binding, check, item) { continue; }
        if record_or_stage(&binding, check) {
            item.set_is_drop(false);
        }
    }
    if !winner.is_null() && winner.get_force_type().value == 0 {
        crate::retry_retention::enemy_rewards(mission, dead);
    }
    winner
}

pub fn install() {
    if DisposData::add_unit_item_method_info().method_ptr as usize != unity::module_base() + 0x1cfadb0
        || MapSequenceBattle::get_winner_method_info().method_ptr as usize != unity::module_base() + GET_WINNER {
        worker::log("ph13_loot_hook_unavailable", json!({}));
        return;
    }
    skyline::install_hooks!(fixed_drop, authored_items);
    READY.store(true, Ordering::Release);
    worker::log("ph13_loot_hook_ready", json!({}));
}
