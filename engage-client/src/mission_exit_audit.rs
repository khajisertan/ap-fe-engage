//! Diagnostic captures and the current-attempt victory guard on Engage 2.0.0.
use engage::app::{
    basicmenu::BasicMenu_Result,
    chapterdata::IChapterDataMethods,
    gameuserdata::{GameUserData, IGameUserDataMethods},
    gamevariable::IGameVariableMethods,
    mapsequence::MapSequence,
    mapsituation::{IMapSituationMethods, MapSituation},
    mapsystemmenu::MapSystemMenu_SubSystemMenu_SurrenderItem_ConfirmDialogItemYes as SurrenderYes,
    persondata::IPersonDataMethods,
    singletonclass_1::ISingletonClass_1Methods,
    unit::IUnitMethods,
    unitpool::UnitPool,
};
use engage_ap_runtime::worker;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};
use unity::{Cast, OptionalMethod};

static SURRENDER_ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static PENDING_HUB: AtomicU8 = AtomicU8::new(0);
static VICTORIOUS_MISSION: AtomicU8 = AtomicU8::new(0);

pub fn reset() {
    PENDING_HUB.store(0, Ordering::Relaxed);
    clear_victory();
}

pub fn clear_victory() {
    VICTORIOUS_MISSION.store(0, Ordering::Relaxed);
}

pub fn witnessed_victory(mission: u8) -> bool {
    VICTORIOUS_MISSION.load(Ordering::Relaxed) == mission && mission != 0
}

fn capture(mission: u8, event: &str, trigger: Value) -> bool {
    if mission == 0 || !crate::missions::enabled() || !crate::general_grants::blocks_missions() {
        return false;
    }
    let user = GameUserData::get_instance();
    if user.is_null() || user.get_chapter().is_null() {
        return false;
    }
    let chapter = user.get_chapter();
    let cid = chapter.get_cid();
    let vars = user.get_variable();
    if cid.is_null() || vars.is_null() {
        return false;
    }
    let clear_key = chapter.get_cleared_flag_name();
    let prior_clear = !clear_key.is_null() && vars.is_exist(clear_key) && vars.get_bool(clear_key);
    let save_json = |key: &str| {
        if !vars.is_exist(key) {
            return Value::Null;
        }
        let body = vars.get_string(key);
        if body.is_null() {
            return json!({"read_error":true});
        }
        serde_json::from_str(&body.to_string()).unwrap_or_else(|_| json!({"read_error":true}))
    };
    let context = save_json("G_APMissionContext");
    let rewards = save_json("G_APMissionRewardsV1");
    let ap = match crate::general_grants::mission_snapshot(false) {
        Ok((run, state)) => json!({
            "binding_id": run.binding.id(),
            "local_checks": run.local_checks, "server_checks": run.server_checks,
            "received": run.items.len(), "applied": state.applied_indices(), "pending": state.pending,
            "owned": state.ownership(&run).ok().map(|owned| owned.characters),
        }),
        Err(error) => json!({"error":error}),
    };
    let situation = MapSituation::get_instance();
    let map = (!situation.is_null() && user.get_sequence().value == 3).then(|| json!({
        "complete": situation.is_complete(), "game_over": situation.is_game_over(),
        "result": situation.get_win_lose_result().value,
    }));
    worker::log("ph11_mission_exit_snapshot", json!({
        "event":event, "trigger":trigger, "mission":mission, "cid":cid.to_string(),
        "sequence":user.get_sequence().value, "gold":user.get_gold(), "clear_flag":prior_clear,
        "context_mission":context.get("mission"), "context_completed":context.get("completed"),
        "attempt":rewards.get("current"), "unpaid":rewards.get("unpaid"),
        "reward_pending":rewards.get("pending"), "map":map, "ap":ap,
        "inventory":crate::inventory::mission_exit_snapshot(),
    }));
    true
}

pub fn restart(mission: u8, event: &str, trigger: Value) {
    capture(mission, event, trigger);
}

pub fn root_transition(destination: i32) {
    let mission = crate::routing::active_mission();
    if matches!(destination, 0 | 6 | 8 | 12 | 14 | 15)
        && capture(mission, "root_transition", json!({"destination":destination}))
        && matches!(destination, 6 | 8)
    {
        PENDING_HUB.store(mission, Ordering::Relaxed);
    }
}

pub fn scene_changed() {
    let mission = PENDING_HUB.load(Ordering::Relaxed);
    if mission == 0 {
        return;
    }
    let user = GameUserData::get_instance();
    if !user.is_null() && matches!(user.get_sequence().value, 4 | 6) {
        PENDING_HUB.store(0, Ordering::Relaxed);
        capture(mission, "after_exit", Value::Null);
    }
}

pub fn expect_hub(mission: u8) {
    PENDING_HUB.store(mission, Ordering::Relaxed);
}

#[skyline::hook(offset = 0x236ebb0)]
fn game_over(this: MapSequence, method: OptionalMethod) {
    clear_victory();
    
    crate::death_link::native_game_over(this);
    capture(crate::routing::active_mission(), "native_game_over", Value::Null);
    call_original!(this, method);
}

#[skyline::hook(offset = 0x236d880)]
fn battle_complete(this: MapSequence, method: OptionalMethod) {
    
    crate::death_link::end_battle();
    let mission = crate::routing::active_mission();
    clear_victory();
    if mission != 0 && crate::general_grants::blocks_missions() {
        let user = GameUserData::get_instance();
        let map = MapSituation::get_instance();
        if !user.is_null() && !user.get_chapter().is_null() && !map.is_null()
            && user.get_chapter().get_cid().to_string() == engage_ap_campaign_core::mission::chapter_id(mission)
            && map.is_complete() && !map.is_game_over()
        {
            if mission != 26 || final_boss_defeated() {
                VICTORIOUS_MISSION.store(mission, Ordering::Relaxed);
                if let Some(b)=crate::general_grants::loot_save_binding(){crate::engagelink_sync::publish(&b);}
            }
        }
    }
    capture(mission, "native_complete", json!({"victory_witnessed":witnessed_victory(mission)}));
    if mission!=0 && witnessed_victory(mission) && crate::guest_runtime::active() {
        if let Err(error)=crate::guest_runtime::finish_fabrication_victory(){
            worker::log("fabrication_victory_cleanup_failed",json!({"reason":error}));
            engage_ap_runtime::campaign::delivery_blocked(&error);
            return;
        }
    }
    if mission == 26 {
        finish_final_if_witnessed();
    }
    call_original!(this, method);
}

fn final_boss_defeated() -> bool {
    let pool = UnitPool::s_units();
    let dragon = if pool.is_null() { None } else {
        pool.iter().find(|unit| {
            !unit.is_null() && !unit.get_person().is_null()
                && unit.get_person().get_pid().to_string() == "PID_M026_ソンブル_竜型"
        })
    };
    let evidence = dragon.map(|unit| (unit.is_dead(), unit.get_hp(), unit.get_hp_stock_count()));
    worker::log("campaign_final_dragon_witness", json!({"dead_hp_stocks":evidence}));
    evidence == Some((true, 0, 0))
}

pub fn finish_final_if_witnessed() {
    if !witnessed_victory(26) { return; }
    match crate::missions::complete_final() {
        Ok(()) => clear_victory(),
        Err(error) => {
            worker::log("campaign_final_victory_write_failed", json!({"error":error}));
            crate::campaign::status(&error);
        }
    }
}

type SurrenderCall = extern "C" fn(SurrenderYes, OptionalMethod) -> BasicMenu_Result;

extern "C" fn surrender(this: SurrenderYes, method: OptionalMethod) -> BasicMenu_Result {
    clear_victory();
    let mission = crate::routing::active_mission();
    capture(mission, "surrender_confirmed", Value::Null);
    let original: SurrenderCall = unsafe { std::mem::transmute(SURRENDER_ORIGINAL.load(Ordering::Acquire)) };
    let result = original(this, method);
    capture(mission, "surrender_callback_returned", json!({"result":result.value}));
    result
}

pub fn install() {
    let base = unity::module_base();
    if MapSequence::game_over_method_info().method_ptr as usize != base + 0x236ebb0
        || MapSequence::complete_method_info().method_ptr as usize != base + 0x236d880
    {
        worker::log("ph11_mission_exit_audit_unavailable", json!({"reason":"MapSequence bindings differ from Engage 2.0.0"}));
        return;
    }
    skyline::install_hooks!(game_over, battle_complete);

    // Surrender is virtual. Match the typed entry against the pointer captured
    // on the first diagnostic boot and verified in the 2.0.0 disassembly.
    let target = SurrenderYes::a_call_method_info().method_ptr as usize;
    let offset = target.saturating_sub(base);
    let mut original = std::ptr::null_mut();
    if offset == 0x2307720 {
        unsafe { skyline::hooks::A64HookFunction(target as *const _, surrender as *const _, &mut original) };
        SURRENDER_ORIGINAL.store(original as usize, Ordering::Release);
    }
    worker::log("ph11_mission_exit_audit_ready", json!({
        "surrender_offset":offset, "surrender_hook":!original.is_null(),
    }));
}
