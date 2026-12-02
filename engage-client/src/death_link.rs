//! Bridge DeathLink into the verified native game-over sequence.
use engage::app::{
    chapterdata::IChapterDataMethods,
    gameuserdata::{GameUserData, IGameUserDataMethods},
    gameuserrestartdata::{GameUserRestartData, GameUserRestartData_Targtes},
    mapsequence::MapSequence,
    mapsequencehuman::{IMapSequenceHumanMethods, MapSequenceHuman},
    mapsituation::{IMapSituationMethods, MapSituation},
    procinst::{IProcInstMethods, ProcInst},
    singletonclass_1::ISingletonClass_1Methods,
    winloserule::WinLoseRule,
};
use engage_ap_runtime::{campaign as ui, death_link as link, worker};
use serde_json::json;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use unity::{Cast, OptionalMethod, SystemObject};

static READY: AtomicBool = AtomicBool::new(false);
static BATTLE: AtomicUsize = AtomicUsize::new(0);

pub fn end_battle() {
    crate::engagelink_preview::end_battle();
    crate::collected_tiles::reset();
    BATTLE.store(0, Ordering::Relaxed);
    link::end_battle();
}

pub fn rewind_confirmed() {
    let situation = MapSituation::get_instance();
    if BATTLE.load(Ordering::Relaxed) != 0
        && !situation.is_null() && !situation.is_game_over() && !situation.is_complete()
        && link::local_defeat_rewound()
    {
        worker::log("death_link_local_rewind_rearmed", json!({"mission":crate::routing::active_mission()}));
    }
}

pub fn toggle() -> bool {
    if !READY.load(Ordering::Relaxed) {
        return false;
    }
    if let Err(error) = link::cycle_setting() {
        worker::log("death_link_setting_refused", json!({"error":error.to_string()}));
        ui::notice("Could not save the DeathLink setting for this slot.");
        return false;
    }
    let enabled = link::enabled();
    ui::notice(if enabled { "DeathLink enabled" } else { "DeathLink disabled" });
    worker::log("death_link_opt_in_changed", json!({"enabled":enabled}));
    true
}

pub fn native_game_over(map: MapSequence) {
    report_defeat(map, "game_over");
}

fn report_defeat(map: MapSequence, phase: &str) {
    if BATTLE.load(Ordering::Relaxed) != map.as_instance().as_ptr() as usize {
        return;
    }
    let situation = MapSituation::get_instance();
    if !situation.is_null() && situation.is_game_over() {
        let mission = crate::routing::active_mission();
        let disposition = link::local_game_over(mission);
        worker::log("death_link_native_defeat", json!({"mission":mission,"disposition":disposition,"phase":phase}));
    }
}

fn resolve_at_cursor(human: MapSequenceHuman) -> bool {
    let mission = crate::routing::active_mission();
    if !crate::routing_policy::supported_battle(mission) {
        return false;
    }
    let proc: ProcInst = human.into();
    if !proc.get_child().is_null() {
        return false;
    }
    let user = GameUserData::get_instance();
    let situation = MapSituation::get_instance();
    if user.is_null() || user.get_sequence().value != 3
        || !crate::creation_network::supports_start_mode(user.get_game_mode())
        || situation.is_null() || !situation.is_human_player_2()
        || situation.is_game_over() || situation.is_complete()
        || GameUserRestartData::get_target() != GameUserRestartData_Targtes::none()
    {
        return false;
    }
    let Some(map) = crate::mission_exit::map_ancestor(proc) else { return false; };
    let identity = map.as_instance().as_ptr() as usize;
    if BATTLE.load(Ordering::Relaxed) != identity {
        let chapter = user.get_chapter();
        if chapter.is_null() || chapter.get_cid().to_string() != engage_ap_campaign_core::mission::chapter_id(mission)
            || !crate::missions::enabled() || !crate::general_grants::blocks_missions()
        {
            return false;
        }
        let Ok((run, _)) = crate::general_grants::mission_snapshot(false) else { return false; };
        if crate::missions::exit_attempt(mission).is_err() {
            return false;
        }
        link::begin_battle(run.binding.id());
        BATTLE.store(identity, Ordering::Relaxed);
        worker::log("death_link_battle_armed", json!({"mission":mission}));
    }
    let Some(source) = link::take_pending() else { return false; };
    situation.set_game_over(WinLoseRule::custom());
    if !situation.is_game_over() {
        worker::log("death_link_native_defeat_rejected", json!({"mission":mission}));
        end_battle();
        return false;
    }
    worker::log("death_link_native_defeat_requested", json!({"mission":mission,"source":source}));
    human.game_end_branch();
    true
}

#[skyline::hook(offset = 0x265e4f0)]
fn free_cursor_tick(this: MapSequenceHuman, method: OptionalMethod) {
    if !resolve_at_cursor(this) {
        #[cfg(feature="loot-checks")]
        {let situation=MapSituation::get_instance();
         if !situation.is_null()&&situation.is_human_player_2()&&!situation.is_complete()&&!situation.is_game_over()
          &&GameUserRestartData::get_target()==GameUserRestartData_Targtes::none(){
                crate::collected_tiles::cursor_tick();
                if crate::ap_chat::shortcut(this.into()){return;}
            }}
        call_original!(this, method);
    }
}

#[skyline::hook(offset = 0x23716e0)]
fn try_game_over_rewind(this: MapSequence, method: OptionalMethod) {
    if BATTLE.load(Ordering::Relaxed) == this.as_instance().as_ptr() as usize
        && link::resolving_remote_defeat()
    {
        worker::log("death_link_automatic_rewind_skipped", json!({"mission":crate::routing::active_mission()}));
        return;
    }
    // A local loss offers Time Crystal before the final GameOver callback.
    // Publish the defeat now even if the player rewinds. local_game_over's
    // sent_locally guard deduplicates the later GameOver callback; remote
    // defeats retain the no-echo early return above.
    report_defeat(this, "before_time_crystal");
    call_original!(this, method);
}

pub fn install() {
    let base = unity::module_base();
    if MapSequenceHuman::free_cursor_tick_method_info().method_ptr as usize != base + 0x265e4f0
        || MapSequenceHuman::game_end_branch_method_info().method_ptr as usize != base + 0x2672f90
        || MapSituation::set_game_over_method_info().method_ptr as usize != base + 0x1f4a290
        || MapSequence::game_over_method_info().method_ptr as usize != base + 0x236ebb0
        || MapSequence::try_game_over_rewind_method_info().method_ptr as usize != base + 0x23716e0
    {
        worker::log("death_link_native_unavailable", json!({}));
        return;
    }
    skyline::install_hooks!(free_cursor_tick, try_game_over_rewind);
    READY.store(true, Ordering::Relaxed);
}
