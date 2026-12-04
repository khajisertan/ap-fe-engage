//! Explicit local fixture/check journal. This is not an AP receipt implementation.
use crate::{
    ownership_data::Fixture,
    ownership_policy as policy,
};
use engage::app::{
    bitfield32::IBitField32,
    disposdata::{DisposData, IDisposDataMethods},
    eventscript::EventScript,
    force::Force_Type,
    godpool::GodPool,
    persondata::IPersonDataMethods,
    structdataarray_1::IStructDataArray_1Methods,
    unit::IUnitMethods,
    unitpool::UnitPool,
};
use engage::moon_sharp::interpreter::dynvalue::{DynValue, IDynValueMethods};
use engage::List_1Ext;
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Write,
    sync::Mutex,
};
use unity::{Array, Cast, Il2CppString, OptionalMethod};

struct State {
    fixture: Option<Fixture>,
    checks: BTreeSet<String>,
    edited: BTreeMap<usize, (String, i32)>,
}
static STATE: Mutex<State> = Mutex::new(State {
    fixture: None,
    checks: BTreeSet::new(),
    edited: BTreeMap::new(),
});
pub fn log(event: &str, details: serde_json::Value) {
    if !crate::diagnostic_trace::enabled()
        && !matches!(event, "check_write_failed" | "campaign_launch_blocked" | "divine_intro_check_failed"
            | "owned_join_missing" | "owned_departure_missing" | "story_funds_blocked" | "fixture_load_failed")
    {
        return;
    }
    let line=serde_json::json!({"version":env!("CARGO_PKG_VERSION"),"event":event,"mission":crate::routing::active_mission(),"details":details}).to_string()+"\n";
    let _ = crate::diagnostic_trace::append("ownership.jsonl", line.as_bytes());
}
pub fn owns_character(pid: &str) -> bool {
    STATE.try_lock().ok().is_some_and(|s| {
        s.fixture
            .as_ref()
            .is_some_and(|f| f.characters.contains(pid))
    })
}

pub fn matches_fixture(expected: &Fixture) -> bool {
    STATE.try_lock().ok().is_some_and(|s| {
        s.fixture.as_ref().is_some_and(|f| {
            f.id == expected.id
                && f.characters == expected.characters
                && f.emblems == expected.emblems
        })
    })
}
fn owns_emblem(gid: &str) -> bool {
    STATE
        .try_lock()
        .ok()
        .is_some_and(|s| s.fixture.as_ref().is_some_and(|f| f.emblems.contains(gid)))
}
pub fn check(key: &str) {
    let mission = crate::routing::active_mission();
    check_for_mission(mission, key);
}
fn check_for_mission(mission:u8,key:&str){crate::campaign::record(mission,key);}

pub fn validate_party() -> bool {
    if crate::general_grants::blocks_missions()&&crate::missions::enabled(){return crate::missions::validate_party();}
    let Some(fixture) = STATE.try_lock().ok().and_then(|s| s.fixture.clone()) else {
        return false;
    };
    let units = UnitPool::s_units();
    if units.is_null() {
        return false;
    }
    let present: BTreeSet<_> = units
        .iter()
        .filter(|u| !u.is_null() && matches!(u.get_force_type().value, 0 | 3))
        .filter_map(|u| {
            let p = u.get_person();
            if p.is_null() {
                None
            } else {
                Some(p.get_pid().to_string())
            }
        })
        .collect();
    if present != fixture.characters {
        log(
            "fixture_party_mismatch",
            serde_json::json!({"present":present,"declared":fixture.characters}),
        );
        return false;
    }
    let marth_present = !GodPool::try_get(policy::MARTH, false).is_null();
    if marth_present != fixture.emblems.contains(policy::MARTH) {
        log(
            "fixture_emblem_mismatch",
            serde_json::json!({"marth_present":marth_present}),
        );
        return false;
    }
    log(
        "fixture_validated",
        serde_json::json!({"fixture_id":fixture.id}),
    );
    true
}

pub(crate) fn deployment_rows() -> Vec<DisposData> {
    let list = DisposData::get_list();
    if list.is_null() {
        return Vec::new();
    }
    list.base()
        .iter()
        .filter(|g| !g.is_null())
        .flat_map(|g| g.base().base().iter())
        .collect()
}
pub fn restore_deployments() {
    crate::production_deployment::restore_async();
    crate::firene::restore_chapter5();
    let edits = STATE
        .try_lock()
        .ok()
        .map(|mut s| std::mem::take(&mut s.edited))
        .unwrap_or_default();
    if edits.is_empty() {
        return;
    }
    for (index, row) in deployment_rows().into_iter().enumerate() {
        if row.is_null() || row.get_pid().is_null() {
            continue;
        }
        if let Some((pid, bits)) = edits.get(&index) {
            if row.get_pid().to_string() == *pid && !row.get_flag().is_null() {
                row.get_flag().set_m_value(*bits);
            }
        }
    }
    log(
        "deployment_flags_restored",
        serde_json::json!({"count":edits.len()}),
    );
}
fn adjust_deployments() {
    let mission = crate::routing::active_mission();
    if !policy::opening(mission) {
        return;
    }
    for (index, row) in deployment_rows().into_iter().enumerate() {
        if row.is_null() || row.get_pid().is_null() || row.get_flag().is_null() {
            continue;
        }
        let pid = row.get_pid().to_string();
        if !policy::party_character(&pid) || row.get_force_type() != Force_Type::player() {
            continue;
        }
        let bits = row.get_flag().m_value();
        if bits & 8 == 0 {
            continue;
        }
        if let Some(key) = policy::initial_check(mission, &pid) {
            check(key);
        }
        if let Ok(mut state) = STATE.try_lock() {
            state.edited.entry(index).or_insert((pid.clone(), bits));
        }
        row.get_flag().set_m_value(bits & !8);
        log(
            "initial_create_suppressed",
            serde_json::json!({"pid":pid,"old_flags":bits,"new_flags":bits&!8}),
        );
    }
}
#[skyline::hook(offset = 0x1cfa150)]
fn load_dispos(name: Il2CppString, method: OptionalMethod) {
    restore_deployments();
    call_original!(name, method);
    crate::firene::stage_chapter5();
    adjust_deployments();
}
#[skyline::hook(offset = 0x29c5a90)]
fn player_team(group: Il2CppString, method: OptionalMethod) {
    crate::firene::stage_chapter5();
    adjust_deployments();
    if !group.is_null() && group.to_string()=="Player" && crate::routing::active_mission() != 0 {
        if let Err(error)=crate::guest_runtime::fabrication_prep() {
            engage_ap_runtime::worker::log("fabrication_prep_failed", serde_json::json!({"reason":error}));
            engage_ap_runtime::campaign::delivery_blocked(&error);
        }
    }
    crate::production_deployment::stage_async(group);
    let _production=crate::production_deployment::prepare(group);
    // Native CreatePlayerTeam honors the PID only for Must/Fix rows. A row
    // with difficulty bits alone consumes the next roster member instead.
    // Substitute only within this synchronous call, after checking every row.
    // Never change PersonData or teach acquisition events about deployment.

    log(
        "player_team_begin",
        serde_json::json!({"group":if group.is_null() { String::new() } else { group.to_string() }}),
    );
    call_original!(group, method);
    
    log("player_team_end", serde_json::json!({}));
}

#[skyline::hook(offset = 0x29c9660)]
fn dispos_team(group: Il2CppString, position: Il2CppString, method: OptionalMethod) {
    let trace = crate::diagnostic_trace::enabled() && policy::opening(crate::routing::active_mission());
    if trace {
        log(
            "dispos_team_begin",
            serde_json::json!({"group":if group.is_null() { String::new() } else { group.to_string() }}),
        );
    }
    let _production=crate::production_deployment::prepare(group);
    crate::recruits::synchronous_scope(true);
    call_original!(group, position, method);
    crate::recruits::synchronous_scope(false);
    if trace {
        log("dispos_team_end", serde_json::json!({}));
    }
}

pub(crate) fn string(args: Array<DynValue>, n: i32) -> String {
    if args.is_null() {
        return String::new();
    }
    let Some(value) = args.iter().nth(n as usize) else {
        return String::new();
    };
    if value.is_null() || value.get_type().value != 4 {
        return String::new();
    }
    let s = value.get_string();
    if s.is_null() {
        String::new()
    } else {
        s.to_string()
    }
}
extern "C" fn active(args: Array<DynValue>, _: OptionalMethod) -> DynValue {
    let expected = string(args, 0);
    let result = expected == crate::routing::active_mission().to_string()
        && policy::opening(crate::routing::active_mission());
    let types: Vec<_> = if args.is_null() {
        Vec::new()
    } else {
        args.iter()
            .map(|v| if v.is_null() { -1 } else { v.get_type().value })
            .collect()
    };
    log(
        "lua_active_condition",
        serde_json::json!({"argument":expected,"argument_types":types,"result":result}),
    );
    DynValue::new_boolean(result)
}
extern "C" fn has_character(args: Array<DynValue>, _: OptionalMethod) -> DynValue {
    DynValue::new_boolean(owns_character(&string(args, 0)))
}

extern "C" fn recruitment_paralogue_active(args: Array<DynValue>, _: OptionalMethod) -> DynValue {
    let mission = string(args, 0).parse::<u8>().ok();
    DynValue::new_boolean(mission.is_some_and(|mission| {
        matches!(mission, 101..=121) && crate::missions::authorize_check(mission).is_ok()
    }))
}

extern "C" fn divine_intro_available(_: Array<DynValue>, _: OptionalMethod) -> DynValue {
    DynValue::new_boolean(crate::general_grants::bound_network()
        .is_ok_and(|run| engage_ap_campaign_core::dlc_routes::divine_intro_available(&run)))
}

extern "C" fn fell_finale_cleared(_: Array<DynValue>, _: OptionalMethod) -> DynValue {
    let cleared = crate::general_grants::shop_snapshot().is_ok_and(|run| {
        engage_ap_campaign_core::mission::completion_location(&run.binding.contract, 127)
            .is_some_and(|location| run.local_checks.contains(&location.code)
                || run.server_checks.contains(&location.code))
    });
    DynValue::new_boolean(cleared)
}

extern "C" fn divine_intro_check(_: Array<DynValue>, _: OptionalMethod) -> DynValue {
    let result = crate::general_grants::bound_network().and_then(|run| {
        engage_ap_runtime::general_network::record_divine_intro(&run.binding)
            .map_err(|error| error.to_string())
    });
    match result {
        Ok(recorded) => {
            log("divine_intro_check", serde_json::json!({"recorded":recorded}));
            DynValue::new_boolean(recorded)
        }
        Err(error) => {
            log("divine_intro_check_failed", serde_json::json!({"error":error}));
            engage_ap_runtime::campaign::delivery_blocked(&error);
            DynValue::new_boolean(false)
        }
    }
}
extern "C" fn has_emblem(args: Array<DynValue>, _: OptionalMethod) -> DynValue {
    DynValue::new_boolean(owns_emblem(&string(args, 0)))
}
extern "C" fn event_check(args: Array<DynValue>, _: OptionalMethod) {
    let key=string(args,0);
    
    if let Ok(run)=crate::general_grants::bound_network(){
        if let Some(loc)=run.binding.contract.locations().into_iter().find(|l|l.key==key){check_for_mission(loc.mission,&key);return;}
    }
    check(&key);
}

extern "C" fn authenticated_campaign(_: Array<DynValue>, _: OptionalMethod) -> DynValue {
    DynValue::new_boolean(crate::general_grants::bound_network().is_ok())
}

extern "C" fn gradlon_hazard_assist(_:Array<DynValue>,_:OptionalMethod)->DynValue {
    DynValue::new_boolean(crate::combat_assist::gradlon_hazard_active())
}
// Registered only in the explicitly armed isolated routing profile. The post-
// battle script can reload with ACTIVE=0; that must never restore vanilla loot.
extern "C" fn post_battle_reward(args: Array<DynValue>, _: OptionalMethod) {
    let key = string(args, 0);
    if key != "opening.chapter2.item.liberation" {
        log(
            "post_battle_reward_rejected",
            serde_json::json!({"key":key}),
        );
        return;
    }
    log(
        "post_battle_reward_intercepted",
        serde_json::json!({"key":key,"source_mission":2}),
    );
    check_for_mission(2, &key);
}
extern "C" fn script_ready(args: Array<DynValue>, _: OptionalMethod) {
    let marker = string(args, 0);
    log("patched_script_enter",serde_json::json!({"script":marker}));
    crate::recruits::observe_script_marker(&marker);
    crate::guest_runtime::script_marker(&marker);
    #[cfg(not(feature = "engagelink-preview-fixture"))]
    if marker == "M002.phase2.placed" {
        crate::engagelink_preview::end_lumera_round_one();
    }
    log(
        "patched_script_ready",
        serde_json::json!({"script":marker}),
    );
}
extern "C" fn join_owned(args: Array<DynValue>, _: OptionalMethod) {
    let pid = string(args, 0);
    if !policy::opening(crate::routing::active_mission()) || !owns_character(&pid) {
        return;
    }
    if let Some(unit) = crate::recruits::original(&pid) {
        if unit.get_force_type() == Force_Type::ally() {
            unit.transfer(Force_Type::player(), true);
        }
        log(
            "owned_join_retained",
            serde_json::json!({"pid":pid,"index":unit.get_index(),"force":unit.get_force_type().value}),
        );
    } else {
        log("owned_join_missing", serde_json::json!({"pid":pid}));
    }
}
// Match the script deletion's actor removal but retain the owned roster unit.
extern "C" fn depart_owned(args: Array<DynValue>, _: OptionalMethod) {
    let pid = string(args, 0);
    if crate::routing::active_mission() != 1
        || !matches!(pid.as_str(), "PID_クラン" | "PID_フラン")
        || !owns_character(&pid)
    {
        return;
    }
    let Some(unit) = crate::recruits::original(&pid) else {
        log("owned_departure_missing", serde_json::json!({"pid":pid}));
        return;
    };
    let index = unit.get_index();
    let level = unit.get_level();
    let exp = unit.get_exp();
    crate::recruits::restore_ally_action(unit);
    unit.delete_actor();
    unit.transfer(Force_Type { value: 3 }, true);
    log(
        "owned_departure_preserved",
        serde_json::json!({"pid":pid,"index":index,"force":unit.get_force_type().value,
        "level_before":level,"level_after":unit.get_level(),"exp_before":exp,"exp_after":unit.get_exp(),"on_map":unit.is_on_map()}),
    );
}
extern "C" fn chapter6_partner_fallen(_:Array<DynValue>,_:OptionalMethod)->DynValue{
    DynValue::new_boolean(crate::guest_runtime::chapter6_partner_fallen())
}

extern "C" fn register(script: EventScript) {
    
    {
        crate::loot_checks::register(script);
        crate::retry_retention::register(script);
    }
    crate::lua_bridge::register(script,"AP_Chapter6PartnerFallen",chapter6_partner_fallen);
    
    crate::hub_services::register(script);
    crate::lua_bridge::register(script, "AP_OpeningActive", active);
    
    crate::lua_bridge::register(script, "AP_RecruitmentParalogueActive", recruitment_paralogue_active);
    
    crate::lua_bridge::register(script, "AP_ParalogueActive", recruitment_paralogue_active);
    
    crate::lua_bridge::register(script, "AP_DivineIntroAvailable", divine_intro_available);
    
    crate::lua_bridge::register(script, "AP_DivineIntroCheck", divine_intro_check);
    crate::lua_bridge::register(script,"AP_AuthenticatedCampaign",authenticated_campaign);

    crate::lua_bridge::register(script,"AP_GradlonHazardAssist",gradlon_hazard_assist);
    crate::lua_bridge::register(script, "AP_HasCharacter", has_character);
    crate::lua_bridge::register(script, "AP_HasEmblem", has_emblem);
    crate::lua_bridge::register_action(script, "AP_Check", event_check);
    crate::lua_bridge::register_action(script, "AP_PostBattleReward", post_battle_reward);
    crate::lua_bridge::register_action(script, "AP_DepartOwned", depart_owned);
    crate::lua_bridge::register_action(script, "AP_ScriptReady", script_ready);
    
    crate::lua_bridge::register(script, "AP_ShowGuestTutorial", crate::guest_tutorial::show_from_script);
    crate::lua_bridge::register_action(script, "AP_JoinOwned", join_owned);
    crate::lua_bridge::register(script,"AP_CampaignBound",campaign_bound);
    crate::lua_bridge::register(script,"AP_StoryFundsActive",campaign_bound);
    crate::lua_bridge::register(script,"AP_FellFinaleActive",campaign_bound);
    crate::lua_bridge::register(script, "AP_FellFinaleCleared", fell_finale_cleared);
    crate::lua_bridge::register_action(script, "AP_StoryFunds", story_funds);
    crate::lua_bridge::registered();
    log("lua_registered", serde_json::json!({"ready":crate::lua_bridge::available()}));
}
extern "C" fn campaign_bound(_:Array<DynValue>,_:OptionalMethod)->DynValue{
    // Marker-based, not ACTIVE: post-battle saves can reload with ACTIVE=0.
    DynValue::new_boolean(crate::general_grants::blocks_missions())
}
extern "C" fn story_funds(args:Array<DynValue>,_:OptionalMethod){
    let result=string(args,0).parse::<u8>().map_err(|_|"Invalid story funding mission".to_owned()).and_then(crate::mission_rewards::story_funds);
    if let Err(e)=result{log("story_funds_blocked",serde_json::json!({"error":e}));
        engage_ap_runtime::campaign::delivery_blocked(&e);
    }
}
// Installed Cobalt v1.31.0 exports a by-value pointer wrapper callback. The
// pinned cobapi Rust declaration still uses &EventScript; match the exporter.
extern "C" {
    fn cobapi_register_eventscript_cb(callback: extern "C" fn(EventScript));
}
pub fn set_campaign_fixture(fixture:Option<Fixture>) {
    if let Ok(mut state)=STATE.try_lock() { state.fixture=fixture; }
}
pub fn install() {
    set_campaign_fixture(None);
    unsafe {
        cobapi_register_eventscript_cb(register);
    }
    skyline::install_hooks!(load_dispos, player_team, dispos_team);
}
