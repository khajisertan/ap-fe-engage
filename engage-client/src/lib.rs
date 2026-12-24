// Fixtures extend the production runtime; partial prototype builds are retired.
#[cfg(not(feature = "release-profile"))]
compile_error!("Partial prototype builds are retired; use release-profile or a retained fixture.");
#[cfg(any(
    all(feature = "shop-recovery-fixture", feature = "battle-recovery-fixture"),
    all(feature = "shop-recovery-fixture", feature = "admission-fixture"),
    all(feature = "battle-recovery-fixture", feature = "admission-fixture"),
    all(feature = "completion-loot-fixture", feature = "shop-recovery-fixture"),
    all(feature = "completion-loot-fixture", feature = "battle-recovery-fixture"),
    all(feature = "completion-loot-fixture", feature = "admission-fixture"),
    all(feature = "combat-assist", feature = "shop-recovery-fixture"),
    all(feature = "combat-assist", feature = "battle-recovery-fixture"),
    all(feature = "combat-assist", feature = "admission-fixture")
))]
compile_error!("Select only one diagnostic fixture; combined mutation controls are unsupported.");
mod hub_services;
mod dragonstone_stock;
mod dragon_form;
mod dragon_form_policy;
mod engagelink_preview;
mod engagelink_sync;
mod runtime_patch_bytes;
mod texture_source;
mod runtime_patches;
mod startup_policy;
#[cfg(feature = "shop-recovery-fixture")]
mod shop_recovery_fixture;
#[cfg(feature = "battle-recovery-fixture")]
mod battle_recovery_fixture;
#[cfg(any(feature = "admission-fixture", feature = "completion-loot-fixture"))]
mod admission_fixture;
#[cfg(feature = "completion-loot-fixture")]
mod completion_loot_fixture;
#[cfg(feature = "completion-loot-fixture")]
mod completion_loot_policy;

mod guest_save_guard;
mod menu_rows;

mod retry_capture_gate;

mod shopsanity;
mod hub_services_policy;
mod campaign;
mod time_crystal;
mod queued_recovery_policy;
mod completion_retry_policy;
mod creation_network;
mod fell_scion;
mod general_grants;
mod personal_skills;
mod pending_menu;
#[cfg(feature="loot-checks")]
mod ap_chat;
#[cfg(feature="loot-checks")]
mod chat_guide;
#[cfg(feature="loot-checks")]
mod unit_deliveries;
#[cfg(feature="loot-checks")]
mod result_presentation;
#[cfg(feature="loot-checks")]
mod log_overlay;
mod save_summary;
mod save_summary_policy;
mod depart_menu;
mod depart_policy;

#[cfg(feature = "release-profile")]
mod outfit_icon;
mod missions;
mod firene;

mod mission_rewards;

mod mission_exit_audit;

mod mission_exit;

mod death_link;

mod loot_checks;
mod collected_tiles;
mod tile_marker_policy;
mod combat_assist;


mod retry_retention;
mod guest_runtime;
mod guest_rewind;
mod guest_tutorial;
mod ap_item_visual;
mod guest_loot_policy;
mod guest_indicators;
mod linked_observer;

mod native_toasts;
mod connection_banner;
mod diagnostic_trace;

mod recovery_notice;

mod recovery_notice_policy;
// Diagnostic bridge with an explicitly armed, isolated routing experiment.
mod inventory;
mod lua_bridge;
mod lua_bridge_policy;
mod menu_teardown;
mod ownership;
mod ownership_data;
mod ownership_policy;
mod recruits;
mod routing;
mod plugin_settings;
mod cutscene_bypass;
mod emblem_prep;
mod native_inventory_snapshot;
mod routing_policy;
mod native_entry;
mod native_entry_policy;
use cobapi::{Event, SystemEvent};
use engage::app::{
    chapterdata::IChapterDataMethods,
    gameuserdata::{GameUserData, GameUserData_Sequences, IGameUserDataMethods},
    gamevariable::IGameVariableMethods,
    singletonclass_1::ISingletonClass_1Methods,
};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::Read;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use unity::Cast;

const DIRECTORY: &str = "sd:/engage/archipelago/probe";

pub(crate) fn delivery_snapshot(event: &str) {
    if !diagnostic_trace::enabled() {
        return;
    }
    let (sequence, slot) = {
        let state = STATE.lock().unwrap();
        (state.sequence, state.slot)
    };
    inventory::capture(event, sequence, slot);
}

struct State {
    sequence: u64,
    save_type: Option<i32>,
    slot: Option<i32>,
    last_write: Option<Instant>,
    gamedata_ready: bool,
    save_load_count: u64,
    // Store only native strings, never managed objects across callbacks.
    chapter_flags: BTreeMap<String, String>,
    last_chapter_observation: Option<Value>,
}

static STATE: Mutex<State> = Mutex::new(State {
    sequence: 0,
    save_type: None,
    slot: None,
    last_write: None,
    gamedata_ready: false,
    save_load_count: 0,
    chapter_flags: BTreeMap::new(),
    last_chapter_observation: None,
});

fn chapter_snapshot(state: &mut State) -> Value {
    if !state.gamedata_ready {
        return json!({"status": "waiting_for_gamedata"});
    }
    let user = GameUserData::get_instance();
    if user.is_null() {
        return json!({"status": "no_game_data"});
    }
    let sequence = user.get_sequence();
    if sequence == GameUserData_Sequences::none() {
        return json!({"status": "outside_gameplay", "game_sequence": sequence.value});
    }
    let chapter = user.get_chapter();
    if chapter.is_null() {
        return json!({"status": "chapter_unavailable", "game_sequence": sequence.value});
    }
    let cid = chapter.get_cid();
    let flag = chapter.get_cleared_flag_name();
    if cid.is_null() || flag.is_null() {
        return json!({"status": "chapter_identifiers_unavailable", "game_sequence": sequence.value});
    }
    let cid = cid.to_string();
    let flag = flag.to_string();
    // Retain visited chapter keys so a clear remains observable after a transition.
    // All values are re-read from the CURRENT save; no sticky completion cache.
    if !cid.is_empty() && !flag.is_empty() && state.chapter_flags.len() < 256 {
        state.chapter_flags.insert(cid.clone(), flag.clone());
    }
    let variables = user.get_variable();
    let read_flag = |key: &str| -> (Option<bool>, Option<bool>) {
        if variables.is_null() || key.is_empty() {
            return (None, None);
        }
        let exists = variables.is_exist(key);
        (Some(exists), exists.then(|| variables.get_bool(key)))
    };
    let (exists, cleared) = read_flag(&flag);
    let observed: Vec<Value> = state
        .chapter_flags
        .iter()
        .map(|(cid, flag)| {
            let (exists, cleared) = read_flag(flag);
            json!({"cid": cid, "clear_flag": flag, "clear_flag_exists": exists, "cleared": cleared})
        })
        .collect();
    json!({
        "status": "available", "game_sequence": sequence.value,
        "cid": cid, "clear_flag": flag, "clear_flag_exists": exists,
        "cleared": cleared, "observed_chapters": observed
    })
}

fn nonce() -> String {
    let mut bytes = Vec::new();
    let result = std::fs::File::open(format!("{DIRECTORY}/challenge.txt"))
        .and_then(|file| file.take(129).read_to_end(&mut bytes));
    if result.is_err() || bytes.is_empty() || bytes.len() > 128 {
        return String::new();
    }
    // Restrict the alphabet so it can be embedded in JSON without escaping.
    if !bytes
        .iter()
        .all(|b| b.is_ascii_alphanumeric() || *b == b'-')
    {
        return String::new();
    }
    String::from_utf8(bytes).unwrap_or_default()
}

fn emit(event: &str, loaded_save: Option<(i32, i32)>, throttle: bool) {
    // A reentrant callback must never block the game waiting on this mutex.
    let Ok(mut state) = STATE.try_lock() else {
        return;
    };
    if throttle
        && state
            .last_write
            .is_some_and(|t| t.elapsed() < Duration::from_secs(1))
    {
        return;
    }
    if let Some((ty, slot)) = loaded_save {
        state.save_type = Some(ty);
        state.slot = Some(slot);
        state.save_load_count += 1;
    }
    if event == "gamedata_loaded" {
        state.gamedata_ready = true;
    }
    state.sequence += 1;
    state.last_write = Some(Instant::now());
    let chapter = chapter_snapshot(&mut state);
    let changed = state.last_chapter_observation.as_ref() != Some(&chapter);
    if changed && chapter["status"] == "available" {
        routing::observe();
    }
    if !diagnostic_trace::enabled() {
        // Route observation is part of gameplay even with the SD probe disabled.
        state.last_chapter_observation = Some(chapter);
        return;
    }
    if (changed || loaded_save.is_some()) && chapter["status"] == "available" {
        inventory::capture(event, state.sequence, state.slot);
    }
    if loaded_save.is_some() && chapter["status"] == "available" {
        recruits::observe_loaded_pool(state.sequence, state.slot);
    }
    let observation = json!({
        "schema": 1, "probe_version": env!("CARGO_PKG_VERSION"),
        "event": event, "sequence": state.sequence,
        "save_type": state.save_type, "slot": state.slot,
        "save_load_count": state.save_load_count, "nonce": nonce(), "chapter": chapter
    });
    let body = observation.to_string() + "\n";
    // Host readers tolerate partial snapshots. No panic on unavailable SD storage.
    if let Err(error) = std::fs::create_dir_all(DIRECTORY)
        .and_then(|_| std::fs::write(format!("{DIRECTORY}/status.json"), &body))
    {
        println!("[AP probe] filesystem write failed: {error}");
    }
    // Preserve transitions and load observations even when later events replace status.json.
    if changed || loaded_save.is_some() {
        let result = diagnostic_trace::append("chapter-observations.jsonl", body.as_bytes());
        if let Err(error) = result {
            println!("[AP probe] observation append failed: {error}");
        } else {
            state.last_chapter_observation = Some(chapter);
        }
    }
}

extern "C" fn on_event(event: &Event<SystemEvent>) {
    match event {
        Event::Args(SystemEvent::SaveLoaded { ty, slot_id }) => {
            
            recovery_notice::save_loaded();
            #[cfg(feature = "completion-loot-fixture")]
            completion_loot_fixture::save_loaded_observation();
            #[cfg(feature = "battle-recovery-fixture")]
            battle_recovery_fixture::reset();
            
            
            general_grants::restore_personal_weapons();
            guest_tutorial::reset();
            general_grants::reconcile_personal_skills_on_load();
            campaign::loaded();
            
            loot_checks::save_loaded();
            routing::save_loaded();
            
            shopsanity::save_loaded();
            guest_runtime::save_loaded();
            guest_runtime::loot_save_loaded();
            retry_retention::reset();
            emit("save_loaded", Some((*ty, *slot_id)), false)
        }
        Event::Args(SystemEvent::GamedataLoaded) => {
            campaign::gamedata_loaded();
            
            native_toasts::gamedata_loaded();
            emit("gamedata_loaded", None, false)
        },
        Event::Args(SystemEvent::CatalogLoaded) => emit("catalog_loaded", None, false),
        Event::Args(SystemEvent::ProcInstJump { proc, label }) => {
            
            campaign::observe_scene();
            // Already-observed game-thread action/scene events complement the
            // native UI Update source; neither requires the AP menu open.
            linked_observer::poll();
            routing::trace_jump(*proc, *label);
            emit("proc_jump", None, true);
        }
        _ => {}
    }
}

#[skyline::main(name = "engage_ap")]
pub fn main() {
    // Query Horizon before touching any generated IL2CPP binding or installing a hook.
    let mut version = skyline::nn::oe::DisplayVersion { name: [0; 16] };
    unsafe { skyline::nn::oe::GetDisplayVersion(&mut version) };
    if !startup_policy::supported_version(&version.name) {
        println!("[Engage AP] Hooks disabled: Engage 2.0.0 required, found {:?}", version.name);
        return;
    }
    if !engage_ap_runtime::general_network::enabled() {
        println!("[Engage AP] Disabled: campaign runtime marker missing or invalid");
        return;
    }
    if !runtime_patches::compatible() ||
        engage::app::mainsequence::MainSequence::jump_to_label_impl_method_info().method_ptr as usize
            != unity::module_base() + 0x1edd130 {
        println!("[Engage AP] Hooks disabled: native methods do not match Engage 2.0.0");
        return;
    }
    engagelink_preview::install();
    engagelink_sync::install();
    runtime_patches::install();
    diagnostic_trace::initialize();
    #[cfg(feature = "completion-loot-fixture")]
    completion_loot_fixture::initialize();
    #[cfg(feature = "release-profile")]
    outfit_icon::install();
    dragon_form::install();
    campaign::initialize();
    
    recovery_notice::initialize();
    routing::install();
    
    time_crystal::install();
    creation_network::install();
    hub_services::install();
    save_summary::install();
    #[cfg(feature = "release-profile")]
    credits::install();
    emit("plugin_loaded", None, false);
    cobapi::register_system_event_handler(on_event);
    println!("[Engage AP] client loaded; campaign runtime marker required");
}

mod production_deployment;
#[cfg(feature = "release-profile")]
mod credits;
mod deployment_lifecycle_policy;
mod opening_formation_policy;

