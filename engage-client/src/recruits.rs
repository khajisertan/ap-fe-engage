//! Opening-chapter owned actor reuse; never repairs an existing save.
use engage::app::{
    aivalue::AIValue_Order,
    disposdata::{DisposData, IDisposDataMethods},
    godunit::IGodUnitMethods,
    jobdata::JobData,
    mapdispos::{IMapDispos_ActualDataMethods, MapDispos_ActualData, MapDispos_Flag},
    persondata::{IPersonDataMethods, PersonData},
    random_2::Random_2,
    unit::{IUnitMethods, Unit},
    unitai::IUnitAIMethods,
    unitpool::UnitPool,
};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::Mutex;
use unity::{Cast, IlNull, OptionalMethod};

struct State {
    baseline: BTreeMap<String, i32>,
    
}
static STATE: Mutex<State> = Mutex::new(State {
    baseline: BTreeMap::new(),
    
});

fn log(event: &str, details: Value) {
    if !crate::diagnostic_trace::enabled()
        && !matches!(event, "launch_rejected_duplicate_baseline" | "owned_spawn_missing_suppressed" | "synchronous_owned_missing")
    {
        return;
    }
    let body = json!({"version": env!("CARGO_PKG_VERSION"), "event": event,
        "active_mission": crate::routing::active_mission(), "details": details})
    .to_string()
        + "\n";
    let _ = crate::diagnostic_trace::append("recruits.jsonl", body.as_bytes());
}
fn pid(unit: Unit) -> Option<String> {
    if unit.is_null() || unit.get_person().is_null() {
        return None;
    }
    let id = unit.get_person().get_pid();
    (!id.is_null()).then(|| id.to_string())
}
fn snapshot(unit: Unit) -> Value {
    let god = unit.get_god_unit();
    json!({"index": unit.get_index(), "pid": pid(unit),
        "attached_emblem": if god.is_null() { String::new() } else { god.get_gid().to_string() },
        "force": unit.get_force_type().value, "level": unit.get_level(), "exp": unit.get_exp(),
        "on_map": unit.is_on_map(), "x": unit.get_x(), "z": unit.get_z(),
        "hp": unit.get_hp(), "max_hp": unit.get_capability(0, true),
        "ai_sequences": ai_sequences(unit)})
}

pub fn observe_script_marker(marker: &str) {
    if !crate::diagnostic_trace::enabled() || !matches!(crate::routing::active_mission(), 2 | 3) {
        return;
    }
    let units = UnitPool::s_units();
    if units.is_null() {
        return;
    }
    let roster: Vec<_> = units
        .iter()
        .filter(|u| !u.is_null())
        .filter(|u| {
            pid(*u).is_some_and(|p| {
                crate::ownership_policy::party_character(&p) || p == "PID_M002_ルミエル"
            })
        })
        .map(snapshot)
        .collect();
    log(
        "opening_script_snapshot",
        json!({"marker":marker,"units":roster}),
    );
}

// Store only scalar indices, never managed objects across callbacks or loads.
static ALLY_ACTIONS: Mutex<BTreeMap<String, i32>> = Mutex::new(BTreeMap::new());
fn ai_sequences(unit: Unit) -> Value {
    let ai = unit.get_ai();
    if ai.is_null() {
        return Value::Null;
    }
    json!((0..4)
        .map(|value| {
            let name = ai.get_sequence(AIValue_Order { value });
            if name.is_null() {
                String::new()
            } else {
                name.to_string()
            }
        })
        .collect::<Vec<_>>())
}
fn apply_ally_action(unit: Unit, data: DisposData, id: &str) {
    if crate::routing::active_mission() != 1
        || data.get_force_type().value != 2
        || !matches!(id, "PID_クラン" | "PID_フラン")
    {
        return;
    }
    let ai = unit.get_ai();
    let action = data.get_ai_action_name();
    if ai.is_null() || action.is_null() || action.to_string() != "AI_AC_Everytime" {
        log("ally_action_skipped", json!({"pid":id}));
        return;
    }
    let before = crate::diagnostic_trace::enabled().then(|| ai_sequences(unit));
    ALLY_ACTIONS
        .lock()
        .unwrap()
        .entry(id.to_string())
        .or_insert_with(|| ai.get_sequence_by_index(AIValue_Order { value: 0 }));
    // Restore the missing action gate only. Lua retains control of MOVE orders.
    ai.set_sequence(AIValue_Order { value: 0 }, action);
    if let Some(before) = before {
        log("ally_action_applied", json!({"pid":id,"before":before,"after":ai_sequences(unit)}));
    }
}
pub fn restore_ally_action(unit: Unit) {
    let Some(id) = pid(unit) else {
        return;
    };
    let saved = ALLY_ACTIONS.lock().unwrap().remove(&id);
    if let Some(saved) = saved {
        let ai = unit.get_ai();
        if !ai.is_null() {
            ai.set_sequence_2(AIValue_Order { value: 0 }, saved);
            if crate::diagnostic_trace::enabled() {
                log("ally_action_restored", json!({"pid":id,"index":saved,"after":ai_sequences(unit)}));
            }
        }
    }
}
pub fn restore_ally_actions() {
    let units = UnitPool::s_units();
    if !units.is_null() {
        for unit in units.iter().filter(|u| !u.is_null()) {
            restore_ally_action(unit);
        }
    }
}

pub fn reset() {
    // SaveLoaded refers to NEW objects; never apply an old save's snapshots.
    ALLY_ACTIONS.lock().unwrap().clear();
    if let Ok(mut state) = STATE.try_lock() {
        state.baseline.clear();
        
    }
}
pub fn prepare()->bool{capture_baseline(false)}
pub fn prepare_loaded()->bool{capture_baseline(true)}
fn capture_baseline(loaded:bool) -> bool {
    let units = UnitPool::s_units();
    if units.is_null() {
        return false;
    }
    let baseline = crate::routing_policy::capture_party_slots(
        units
            .iter()
            .filter(|u| !u.is_null())
            .filter(|u|{
                
                {if loaded&&u.check_status(engage::app::unit::Unit_Status::dispos_guset())&&pid(*u).is_some_and(|p|!crate::ownership::owns_character(&p)){return false;}}
                true
            })
            .filter_map(|u| pid(u).map(|pid| {let force=u.get_force_type().value;let force=crate::routing_policy::baseline_force(force,crate::ownership::owns_character(&pid),loaded);(pid,u.get_index(),force)})),
    );
    let baseline = match baseline {
        Ok(baseline) => baseline,
        Err(pid) => {
            log("launch_rejected_duplicate_baseline", json!({"pid": pid}));
            return false;
        }
    };
    let Ok(mut state) = STATE.try_lock() else {
        return false;
    };
    state.baseline = baseline;
    
    log("baseline_captured", json!(state.baseline));
    true
}

pub fn original(pid: &str) -> Option<Unit> {
    let index = STATE
        .try_lock()
        .ok()
        .and_then(|s| s.baseline.get(pid).copied())?;
    let units = UnitPool::s_units();
    if units.is_null() {
        return None;
    }
    let pinned=units.iter().find(|u| {
        !u.is_null()
            && u.get_index() == index
            && self::pid(*u).as_deref() == Some(pid)
            && matches!(u.get_force_type().value, 0 | 2 | 3)
    });
    if pinned.is_some(){return pinned;}
    if !crate::ownership_policy::opening(crate::routing::active_mission()){return None;}
    let fresh=crate::routing_policy::refreshed_owned_index(Some(index),crate::ownership::owns_character(pid),
        units.iter().filter(|u|!u.is_null()&&self::pid(*u).as_deref()==Some(pid)).map(|u|(u.get_index(),u.get_force_type().value)))?;
    let unit=units.iter().find(|u|!u.is_null()&&u.get_index()==fresh&&self::pid(*u).as_deref()==Some(pid)&&matches!(u.get_force_type().value,0|3))?;
    {
        let mut state=STATE.try_lock().ok()?;
        if state.baseline.get(pid)!=Some(&index){return None;}
        state.baseline.insert(pid.to_owned(),fresh);
    }
    log("owned_baseline_index_refreshed",json!({"pid":pid,"previous_index":index,"restored_index":fresh,"force":unit.get_force_type().value}));
    Some(unit)
}

// Asynchronous reinforcement placement uses ActualData.GetUnit, not the
// immediate CreateDisposTeam or JoinUnit entry points. Return the existing
// recruit before allocation; native Calc/placement caches its actual index.
#[skyline::hook(offset = 0x24bf350)]
fn spawn_lookup(data: MapDispos_ActualData, flag: MapDispos_Flag, method: OptionalMethod) -> Unit {
    if crate::ownership_policy::opening(crate::routing::active_mission())
        && !data.is_null()
        && !data.get_data().is_null()
    {
        let id = data.get_data().get_pid();
        if !id.is_null() {
            let pid = id.to_string();
            if crate::ownership_policy::party_character(&pid) || crate::production_deployment::owns_baseline(&pid) || (crate::firene::active()&&matches!(pid.as_str(),"PID_セリーヌ"|"PID_ルイ"|"PID_クロエ")) || crate::firene::suppress_ally(&pid,data.get_data_force_type().value) {
                let force = data.get_data_force_type().value;
                log(
                    "spawn_lookup_requested",
                    json!({"pid": pid, "target_force": force, "flag": flag.value}),
                );
                if crate::ownership_policy::native_temporary_ally(
                    crate::routing::active_mission(),
                    &pid,
                    force,
                    crate::ownership::owns_character(&pid),
                ) {
                    log(
                        "temporary_ally_native",
                        json!({"pid":pid,"target_force":force}),
                    );
                    return call_original!(data, flag, method);
                }
                if crate::firene::suppress_ally(&pid,force){log("firene_authored_ally_suppressed",json!({"pid":pid,"target_force":force}));return Unit::null();}
                if matches!(force, 0 | 2) && !crate::ownership::owns_character(&pid) {
                    log("unowned_spawn_suppressed", serde_json::json!({"pid":pid}));
                    return Unit::null();
                }
                if let Some(original) = original(&pid) {
                    // Chapter 3's Filene rows request an allied placement. Returning
                    // a player already on the map lets native Dispos move that unit.
                    if crate::routing::active_mission() == 3 && force == 2
                        && matches!(pid.as_str(), "PID_アルフレッド" | "PID_エーティエ" | "PID_ブシュロン")
                        && original.get_force_type().value == 0 && original.is_on_map()
                        && crate::ownership::owns_character(&pid)
                    {
                        engage_ap_runtime::worker::log("chapter3_arrival_kept_deployed", snapshot(original));
                        return Unit::null();
                    }
                        if crate::ownership_policy::reuse(
                            crate::routing::active_mission(),crate::ownership::owns_character(&pid),
                            original.get_index(),original.get_index(),original.get_force_type().value,force) {
                            if crate::diagnostic_trace::enabled() {
                                log("spawn_existing_returned", snapshot(original));
                            }
                            observe_pool(true);
                            return original;
                        }
                }
                if matches!(force, 0 | 2) {
                    log(
                        "owned_spawn_missing_suppressed",
                        json!({"pid":pid,"target_force":force}),
                    );
                    return Unit::null();
                }
                log("spawn_lookup_native_fallback", json!({"pid": pid}));
            }
        }
    }
    call_original!(data, flag, method)
}

// Diagnostic only: distinguish allocation through native JoinUnit from map
// placement and sample duplicates during battle, not just at sequence changes.
#[skyline::hook(offset = 0x1a08740)]
fn create(
    unit: Unit,
    person: PersonData,
    job: JobData,
    level: i32,
    random: Random_2,
    method: OptionalMethod,
) {
    call_original!(unit, person, job, level, random, method);
    if crate::diagnostic_trace::enabled()
        && crate::ownership_policy::opening(crate::routing::active_mission())
        && !person.is_null()
        && !person.get_pid().is_null()
        && crate::ownership_policy::party_character(&person.get_pid().to_string())
    {
        log("target_unit_created", snapshot(unit));
    }
}

static LAST_POOL: Mutex<Option<std::time::Instant>> = Mutex::new(None);
pub fn observe_pool(force: bool) {
    if !crate::diagnostic_trace::enabled() || !crate::ownership_policy::opening(crate::routing::active_mission()) {
        return;
    }
    {
        let Ok(mut last) = LAST_POOL.try_lock() else {
            return;
        };
        if !force && last.is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(1)) {
            return;
        }
        *last = Some(std::time::Instant::now());
    }
    let units = UnitPool::s_units();
    if units.is_null() {
        return;
    }
    let targets: Vec<_> = units
        .iter()
        .filter(|u| !u.is_null())
        .filter(|u| self::pid(*u).is_some_and(|p| crate::ownership_policy::party_character(&p)))
        .map(snapshot)
        .collect();
    log("target_pool_snapshot", json!(targets));
}

// A fresh snapshot tied to the load observation, including idle Somniel where
// battle-only polling deliberately does not run. No AI is changed here.
pub fn observe_loaded_pool(sequence: u64, slot: Option<i32>) {
    if !crate::diagnostic_trace::enabled() {
        return;
    }
    let units = UnitPool::s_units();
    if units.is_null() {
        return;
    }
    let targets: Vec<_> = units
        .iter()
        .filter(|u| !u.is_null())
        .filter(|u| matches!(u.get_force_type().value, 0 | 2 | 3))
        .filter(|u| pid(*u).is_some_and(|p| crate::ownership_policy::party_character(&p)))
        .map(snapshot)
        .collect();
    log(
        "loaded_party_snapshot",
        json!({"observation_sequence":sequence,
        "internal_save_slot":slot,"units":targets}),
    );
}

// Only synchronous DisposTeam allocates a free slot then passes it to SetupUnit.
static SYNC_SCOPE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static REPLACEMENTS: Mutex<BTreeMap<i32, (String, crate::ownership_policy::Placement)>> =
    Mutex::new(BTreeMap::new());
pub fn synchronous_scope(active: bool) {
    SYNC_SCOPE.store(active, std::sync::atomic::Ordering::Relaxed);
    if !active {
        REPLACEMENTS.lock().unwrap().clear();
    }
}
#[skyline::hook(offset = 0x29c82b0)]
fn setup_unit(
    unit: Unit,
    x: i32,
    z: i32,
    force: engage::app::force::Force_Type,
    direction: engage::app::disposdata::DisposData_Directions,
    method: OptionalMethod,
) {
    let replacement = if SYNC_SCOPE.load(std::sync::atomic::Ordering::Relaxed) {
        REPLACEMENTS.lock().unwrap().remove(&unit.get_index())
    } else {
        None
    };
    if let Some((pid, decision)) = replacement {
        if decision == crate::ownership_policy::Placement::Suppress {
            log(
                "synchronous_placement_suppressed",
                json!({"pid":pid,"unused_slot":unit.get_index()}),
            );
            return;
        }
        if let Some(owned) = original(&pid) {
            log(
                "synchronous_owned_placement",
                json!({"pid":pid,"index":owned.get_index(),"unused_slot":unit.get_index(),"force":force.value}),
            );
            call_original!(owned, x, z, force, direction, method);
            return;
        }
        log("synchronous_owned_missing", json!({"pid":pid}));
        return; // Never place an uninitialized free slot.
    }
    call_original!(unit, x, z, force, direction, method);
}

// Synchronous map initialization bypasses ActualData.GetUnit. This hook also
// enforces AP placement and must stay installed when tracing is disabled.
#[skyline::hook(offset = 0x1a08de0)]
fn create_from_dispos(unit: Unit, data: DisposData, method: OptionalMethod) {
    use engage::app::bitfield32::IBitField32;
    let trace = crate::ownership_policy::opening(crate::routing::active_mission())
        && !data.is_null()
        && !data.get_pid().is_null()
        && (crate::ownership_policy::party_character(&data.get_pid().to_string())
            || crate::production_deployment::owns_baseline(&data.get_pid().to_string())
            || crate::firene::suppress_ally(&data.get_pid().to_string(),data.get_force_type().value));
    if trace {
        log(
            "synchronous_create_before",
            json!({"unit_index":unit.get_index(),"pid":data.get_pid().to_string(),
            "target_force":data.get_force_type().value,
            "flags":if data.get_flag().is_null() { -1 } else { data.get_flag().m_value() }}),
        );
    }
    if trace
        && SYNC_SCOPE.load(std::sync::atomic::Ordering::Relaxed)
        && matches!(data.get_force_type().value, 0 | 2)
    {
        let id = data.get_pid().to_string();
        // Production formation rows can name any owned starter, beyond the
        // seven authored opening recruits. Reuse its pinned native record in
        // this scoped synchronous path, just as the async lookup does.
        let decision = if crate::firene::suppress_ally(&id,data.get_force_type().value){crate::ownership_policy::Placement::Suppress} else if crate::production_deployment::owns_baseline(&id) {
            crate::ownership_policy::Placement::Reuse
        } else {
            crate::ownership_policy::placement(
                crate::routing::active_mission(),
                &id,
                data.get_force_type().value,
                crate::ownership::owns_character(&id),
                original(&id).is_some(),
            )
        };
        if let Some(key) =
            crate::ownership_policy::initial_check(crate::routing::active_mission(), &id)
        {
            crate::ownership::check(key);
        }
        if decision == crate::ownership_policy::Placement::Reuse {
            if let Some(owned) = original(&id) {
                apply_ally_action(owned, data, &id);
            }
            REPLACEMENTS
                .lock()
                .unwrap()
                .insert(unit.get_index(), (id.clone(), decision));
            log(
                "synchronous_allocation_bypassed",
                json!({"pid":id,"unused_slot":unit.get_index()}),
            );
            return;
        }
        if decision == crate::ownership_policy::Placement::Suppress {
            REPLACEMENTS
                .lock()
                .unwrap()
                .insert(unit.get_index(), (id.clone(), decision));
            log(
                "synchronous_allocation_suppressed",
                json!({"pid":id,
                "owned":crate::ownership::owns_character(&id),"unused_slot":unit.get_index()}),
            );
            return;
        }
        log(
            "temporary_ally_native",
            json!({"pid":id,"target_force":data.get_force_type().value}),
        );
    }
    call_original!(unit, data, method);
    if trace && crate::diagnostic_trace::enabled() {
        log("synchronous_create_after", snapshot(unit));
    }
}

pub fn install() {
    skyline::install_hooks!(spawn_lookup, create_from_dispos, setup_unit);
    if crate::diagnostic_trace::enabled() {
        skyline::install_hooks!(create);
    }
}
