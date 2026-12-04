//! Game 2.0.0 only. This experiment never writes story-clear flags.
use engage::app::{
    chapterdata::IChapterDataMethods,
    gameuserdata::{GameUserData, GameUserData_Sequences, IGameUserDataMethods},
    gamevariable::IGameVariableMethods,
    godunit::IGodUnitMethods,
    hubsequence::HubSequence,
    jobdata::IJobDataMethods,
    mainsequence::{MainSequence, MainSequence_Label},
    persondata::IPersonDataMethods,
    singletonclass_1::ISingletonClass_1Methods,
    unit::IUnitMethods,
    unitpool::UnitPool,
};
use engage::BasicMenuResult;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use unity::{Cast, OptionalMethod};

static ENABLED: AtomicBool = AtomicBool::new(false);
static ACTIVE: AtomicU8 = AtomicU8::new(0);
static COMPLETED_SAVE_SEEN: AtomicBool = AtomicBool::new(false);

fn record(event: &str, destination: i32) {
    if !crate::diagnostic_trace::enabled() {
        return;
    }
    let user = GameUserData::get_instance();
    if user.is_null() {
        return;
    }
    let chapter = user.get_chapter();
    let cid = if chapter.is_null() {
        String::new()
    } else {
        chapter.get_cid().to_string()
    };
    let variables = user.get_variable();
    let flags: Vec<_> = (0..=26)
        .map(|n| {
            let key = format!("G_Cleared_M{n:03}");
            let value = if !variables.is_null() && variables.is_exist(key.as_str()) {
                Some(variables.get_bool(key.as_str()))
            } else {
                None
            };
            serde_json::json!({"key": key, "value": value})
        })
        .collect();
    // Raw force categories are retained: pool presence alone does not establish
    // permanent ownership, and attached Emblems do not cover the unused pool.
    let units = UnitPool::s_units();
    let roster: Vec<_> = if units.is_null() {
        Vec::new()
    } else {
        units.iter().filter(|u| !u.is_null()).filter_map(|u| {
            let person = u.get_person();
            if person.is_null() { return None; }
            let job = u.get_job();
            let god = u.get_god_unit();
            Some(serde_json::json!({"pid": person.get_pid().to_string(),
                "jid": if job.is_null() { String::new() } else { job.get_jid().to_string() },
                "level": u.get_level(), "force": u.get_force_type().value,
                "attached_emblem": if god.is_null() { String::new() } else { god.get_gid().to_string() }}))
        }).collect()
    };
    let body = serde_json::json!({"version": env!("CARGO_PKG_VERSION"), "event": event,
        "destination": destination, "cid": cid, "active_mission": ACTIVE.load(Ordering::Relaxed),
        "game_sequence": user.get_sequence().value, "clear_flags": flags, "unit_pool": roster})
    .to_string()
        + "\n";
    let _ = crate::diagnostic_trace::append("routing.jsonl", body.as_bytes());
}

pub(crate) fn active_mission() -> u8 {
    ACTIVE.load(Ordering::Relaxed)
}


pub fn fresh_game_reset(){
    crate::recovery_notice::save_loaded();
    crate::guest_rewind::reset();
    
    crate::retry_retention::reset();
    
    crate::loot_checks::save_loaded();
    
    crate::death_link::end_battle();
    
    {
        crate::mission_exit_audit::reset();
        crate::mission_exit::reset();
    }
    crate::guest_tutorial::reset();
    crate::guest_runtime::reset_runtime();
    ACTIVE.store(0,Ordering::Relaxed);
    COMPLETED_SAVE_SEEN.store(false,Ordering::Relaxed);
    crate::recruits::reset();crate::linked_observer::reset();
    crate::ownership::restore_deployments();
}

pub fn save_loaded() {
    
    crate::death_link::end_battle();
    
    {
        crate::mission_exit_audit::reset();
        crate::mission_exit::reset();
    }
    crate::linked_observer::reset();
    if !ENABLED.load(Ordering::Relaxed) {
        return;
    }
    crate::ownership::restore_deployments();
    crate::recruits::reset();
    ACTIVE.store(0, Ordering::Relaxed);
    COMPLETED_SAVE_SEEN.store(false, Ordering::Relaxed);
    if crate::general_grants::blocks_missions(){
        if crate::missions::enabled(){match crate::missions::loaded(){
            Ok((active,completed))=>{ACTIVE.store(active,Ordering::Relaxed);COMPLETED_SAVE_SEEN.store(completed,Ordering::Relaxed);
                if active!=0&&!crate::recruits::prepare_loaded(){crate::campaign::status("AP mission baseline failed; stop without saving");ACTIVE.store(0,Ordering::Relaxed);}},
            Err(e)=>crate::campaign::status(&e),
        }}else{let u=GameUserData::get_instance();if !u.is_null()&&u.get_sequence().value!=4{crate::campaign::status("Battle save requires the AP campaign runtime");}}
        record("campaign_save_loaded",-1);return;
    }
    record("save_loaded", -1);
}

pub fn observe() {
    if ENABLED.load(Ordering::Relaxed) {
        let active = ACTIVE.load(Ordering::Relaxed);
        if matches!(active, 10 | 11 | 21 | 22 | 101..=121) && COMPLETED_SAVE_SEEN.load(Ordering::Relaxed) {
            let user = GameUserData::get_instance();
            if !user.is_null() && !user.get_chapter().is_null()
                && crate::routing_policy::direct_completed_hub(
                    active, &user.get_chapter().get_cid().to_string(), true, user.get_sequence().value,
                )
            {
                retire_completed_attempt();
                record("direct_completed_hub_observed", 8);
            }
        }
        record("chapter_or_sequence_changed", -1);
        
        crate::mission_exit_audit::scene_changed();
    }
}

fn retire_completed_attempt() {
    crate::recruits::restore_ally_actions();
    COMPLETED_SAVE_SEEN.store(false, Ordering::Relaxed);
    crate::ownership::restore_deployments();
    ACTIVE.store(0, Ordering::Relaxed);
}

pub fn trace_jump(proc: engage::app::procinst::ProcInst, label: i32) {
    if !crate::diagnostic_trace::enabled() {
        return;
    }
    crate::recruits::observe_pool(false);
    if !ENABLED.load(Ordering::Relaxed) || proc.is_null() {
        return;
    }
    let class = proc.get_class().raw().get_name();
    let body = serde_json::json!({"version": env!("CARGO_PKG_VERSION"),
        "event": "proc_jump_trace", "class": class, "label": label})
    .to_string()
        + "\n";
    let _ = crate::diagnostic_trace::append("process-trace.jsonl", body.as_bytes());
}


pub fn completed_native_exploration()->bool{
    let user=GameUserData::get_instance();if user.is_null()||user.get_chapter().is_null(){return false;}
    crate::routing_policy::completed_exploration(ACTIVE.load(Ordering::Relaxed),&user.get_chapter().get_cid().to_string(),COMPLETED_SAVE_SEEN.load(Ordering::Relaxed),user.get_sequence().value)
}

// Consume the pending destination at the native root transition, never from a
// ProcInstJump event (Cobalt emits that event before the original jump).
#[skyline::hook(offset = 0x1edd130)]
fn root_transition(this: MainSequence, collect: bool, method: OptionalMethod) {
    let destination = MainSequence::s_jump_label().value;
    // AP New Game owns its explicit hub handoff. Native saves own every other transition.
    if !crate::general_grants::blocks_missions() {
        call_original!(this, collect, method);
        return;
    }
    if !crate::lua_bridge::before_transition(true, destination) { return; }
    
    if !crate::guest_runtime::prepare_retry_transition(destination) { return; }
    
    crate::death_link::end_battle();
    if crate::guest_runtime::attempt_blocked() && !matches!(destination, 2 | 17..=23) {
        
        engage_ap_runtime::campaign::delivery_blocked(
            "Guest recovery is required. Close without saving and reload the saved attempt.",
        );
        return;
    }
    
    if !crate::loot_checks::before_transition(destination) { return; }
    
    match crate::mission_exit::take_hub_exit(destination) {
        Ok(Some(mission)) => {
            COMPLETED_SAVE_SEEN.store(false, Ordering::Relaxed);
            ACTIVE.store(0, Ordering::Relaxed);
            crate::ownership::restore_deployments();
            crate::guest_runtime::reset_runtime();
            GameUserData::get_instance().set_sequence(GameUserData_Sequences::hub());
            MainSequence::set_s_jump_label(MainSequence_Label::hub());
            crate::mission_exit_audit::expect_hub(mission);
            record("ap_unfinished_attempt_return_to_hub", 8);
            call_original!(this, collect, method);
            return;
        }
        Ok(None) => {}
        Err(error) => {
            engage_ap_runtime::worker::log("ph11_hub_exit_blocked", serde_json::json!({"error":error,"destination":destination}));
            engage_ap_runtime::campaign::delivery_blocked(&format!("AP return stopped. Close without saving. {error}"));
            return;
        }
    }
    
    crate::mission_exit_audit::root_transition(destination);
    if !crate::guest_runtime::before_transition(destination){return;}
    let active = ACTIVE.load(Ordering::Relaxed);
    let user = GameUserData::get_instance();
    if active != 0 && !user.is_null() && !user.get_chapter().is_null() {
        let chapter = user.get_chapter();
        let cid = chapter.get_cid().to_string();
        let key = chapter.get_cleared_flag_name();
        let variables = user.get_variable();
        
        if active == 26 { crate::mission_exit_audit::finish_final_if_witnessed(); }
        
        if engage_ap_campaign_core::dlc_routes::is_xenologue(active)
            && cid == crate::routing_policy::chapter_id(active)
        {
            let witnessed = crate::mission_exit_audit::witnessed_victory(active);
            if witnessed && !COMPLETED_SAVE_SEEN.load(Ordering::Relaxed) {
                match crate::missions::complete(active) {
                    Ok(()) => COMPLETED_SAVE_SEEN.store(true, Ordering::Relaxed),
                    Err(error) => {
                        engage_ap_runtime::worker::log("xenologue_clear_write_failed", serde_json::json!({"error":error}));
                        
                        crate::recovery_notice::chapter_clear_failed();
                        crate::campaign::status(&error);
                    }
                }
            }
            let restored = !user.is_evil_map() && !user.is_recollection_map();
            let completed = COMPLETED_SAVE_SEEN.load(Ordering::Relaxed);
            engage_ap_runtime::worker::log("xenologue_ap_root_transition", serde_json::json!({
                "mission":active,"destination":destination,"sequence":user.get_sequence().value,
                "victory":witnessed,"completed":completed,"recollection_ended":restored
            }));
            if crate::routing_policy::xenologue_return_allowed(active, &cid, completed, !restored, destination, user.get_sequence().value) {
                retire_completed_attempt();
                crate::mission_exit_audit::clear_victory();
                user.set_sequence(GameUserData_Sequences::hub());
                MainSequence::set_s_jump_label(MainSequence_Label::hub());
                crate::mission_exit_audit::expect_hub(active);
                record("xenologue_clear_return_to_hub", 8);
                call_original!(this, collect, method);
                return;
            }
        }
        
        if engage_ap_campaign_core::dlc_routes::is_divine(active)
            && cid == crate::routing_policy::chapter_id(active)
            && crate::mission_exit_audit::witnessed_victory(active)
            && !COMPLETED_SAVE_SEEN.load(Ordering::Relaxed)
        {
            match crate::missions::complete(active) {
                Ok(()) => COMPLETED_SAVE_SEEN.store(true, Ordering::Relaxed),
                Err(error) => {
                    engage_ap_runtime::worker::log("divine_clear_write_failed", serde_json::json!({"error":error}));
                    
                    crate::recovery_notice::chapter_clear_failed();
                    crate::campaign::status(&error);
                }
            }
        }
        if !matches!(active, 26 | 116..=127) && destination == 15
            && cid == crate::routing_policy::chapter_id(active)
            && !variables.is_null()
            && !key.is_null()
            && variables.is_exist(key)
            && variables.get_bool(key)
        {
            let ap_campaign = crate::missions::enabled() && crate::general_grants::blocks_missions();
            
            let verified = !ap_campaign || COMPLETED_SAVE_SEEN.load(Ordering::Relaxed)
                || crate::mission_exit_audit::witnessed_victory(active);
            
            if verified {
                if ap_campaign {
                    if let Err(error) = crate::missions::complete(active) {
                        
                        {
                            engage_ap_runtime::worker::log("completed_save_prompt_blocked", serde_json::json!({"mission":active,"error":error}));
                            engage_ap_runtime::campaign::delivery_blocked(
                                "AP clear could not be committed. Close without saving and load an earlier checkpoint.",
                            );
                            
                            crate::recovery_notice::chapter_clear_failed();
                        }
                        
                        record("completed_save_prompt_blocked", destination);
                        return;
                    }
                } else {
                    crate::campaign::record(active, &format!("opening.chapter{active}.clear"));
                }
                COMPLETED_SAVE_SEEN.store(true, Ordering::Relaxed);
                record("completed_save_prompt_seen", destination);
            } else {
                crate::campaign::status("AP clear could not be verified for this attempt");
                record("save_prompt_without_current_victory", destination);
            }
        }
        // Retain the native post-battle party-chat/exploration (sequence 5).
        // Finish at its root exit (including an already-native hub destination),
        // not the preceding save-prompt exit.
        let completed=COMPLETED_SAVE_SEEN.load(Ordering::Relaxed);let sequence=user.get_sequence().value;
        let direct=crate::routing_policy::direct_clear_exit(active,&cid,completed,destination);
        let chained_continue=crate::routing_policy::chained_continue_exit(active,&cid,completed,destination,sequence);
        let divine_return = matches!(active, 116..=121) && completed
            && cid == crate::routing_policy::chapter_id(active)
            && (matches!(destination, 6 | 8) || (destination == 0 && sequence == 1));
        let return_hub=divine_return||chained_continue||(direct&&destination==8)||crate::routing_policy::post_save_return_allowed(active,&cid,completed,destination,sequence);
        let browse_map=(direct&&destination==6)||crate::routing_policy::post_save_map_exit_allowed(active,&cid,completed,destination,sequence);
        if return_hub||browse_map {
            record("post_exploration_return_before", destination);
            retire_completed_attempt();
            if return_hub{
                user.set_sequence(GameUserData_Sequences::hub());
                MainSequence::set_s_jump_label(MainSequence_Label::hub());
                let event=if chained_continue{"chained_continue_redirected_to_hub"}else{"post_exploration_return_to_hub"};
                record(event, 8);
            }else{
                // Other authored direct exits retain their native destination.
                record("post_exploration_return_to_world_map",6);
            }
        }
    }

    record("root_transition", MainSequence::s_jump_label().value);
    call_original!(this, collect, method);
}

pub(crate) fn launch_menu(chapter: u8, item: engage::app::basicmenuitem::BasicMenuItem) -> BasicMenuResult {
    if crate::general_grants::blocks_missions()&&!crate::missions::enabled(){return BasicMenuResult::se_miss();}
    if chapter>3{if let Err(e)=crate::firene::launch(chapter){
        crate::campaign::status(&e);
        {engage_ap_runtime::campaign::notice(&e);engage_ap_runtime::worker::log("mission_route_refused",serde_json::json!({"mission":chapter,"reason":e,"before_queue":true}));}
        return BasicMenuResult::se_miss();}}
    let user = GameUserData::get_instance();
    if user.is_null()
        || !crate::routing_policy::expanded_launch_allowed(
            chapter,
            user.get_sequence().value,
            ACTIVE.load(Ordering::Relaxed),
            HubSequence::is_exit(),
        )
    {
        return BasicMenuResult::se_miss();
    }
    if let Err(e)=crate::campaign::refresh() {
        crate::ownership::log("campaign_launch_blocked",serde_json::json!({"reason":e}));
        return BasicMenuResult::se_miss();
    }
    if !crate::recruits::prepare() || !crate::ownership::validate_party() {
        return BasicMenuResult::se_miss();
    }
    use engage::app::basicmenuitem::IBasicMenuItemMethods;
    let ap_campaign=crate::general_grants::blocks_missions()&&crate::missions::enabled();
    if ap_campaign {
        if let Err(error) = crate::missions::begin(chapter) {
            engage_ap_runtime::worker::log(
                "campaign_mission_start_refused",
                serde_json::json!({"mission": chapter, "reason": error}),
            );
            crate::campaign::status(&error);
            return BasicMenuResult::se_miss();
        }
    }
    if !crate::menu_teardown::arm(item.get_menu()) {
        if ap_campaign {
            if let Err(error) = crate::missions::cancel_begin(chapter) {
                crate::campaign::status(&error);
            }
        }
        return BasicMenuResult::se_miss();
    }
    record("mission_requested", i32::from(chapter));
    
    crate::mission_exit_audit::clear_victory();
    COMPLETED_SAVE_SEEN.store(false, Ordering::Relaxed);
    ACTIVE.store(chapter, Ordering::Relaxed);
    // Native hub exit performs its own child/scene teardown. Direct map entry
    // retains native chapter initialization, including its opening scripts.
    
    crate::native_entry::queue_validated_hub_chapter(chapter);
    
    MainSequence::set_s_jump_label(MainSequence_Label::map());
    HubSequence::exit_2(MainSequence_Label::map());
    record("mission_queued", 12);
    BasicMenuResult::se_decide().with_close_all(true)
}

pub(super) fn enabled() -> bool { ENABLED.load(Ordering::Relaxed) }

pub fn install() {
    // Exact marker contents prevent accidentally arming a normal probe install.
    if !engage_ap_runtime::general_network::enabled() {
        return;
    }
    if MainSequence::jump_to_label_impl_method_info().method_ptr as usize != unity::module_base() + 0x1edd130 {
        
        engage_ap_runtime::campaign::delivery_blocked("AP mission routing hook is unavailable. Use the supported Engage version.");
        println!("[Engage AP] MainSequence.JumpToLabelImpl mismatch; routing unavailable");
        return;
    }
    ENABLED.store(true, Ordering::Relaxed);
    skyline::install_hooks!(root_transition);
    
    crate::loot_checks::install();
    crate::collected_tiles::install();
    crate::pending_menu::install();
    crate::ap_chat::install();

    crate::result_presentation::install();
    crate::depart_menu::install();
    crate::emblem_prep::install();
    crate::plugin_settings::install_toggles();

    {
        crate::mission_exit_audit::install();
        crate::mission_exit::install();

    }
    crate::native_entry::install();
    crate::ownership::install();
    crate::recruits::install();
    crate::plugin_settings::install_sync();
    println!("[Engage AP] campaign routes ready");
}
