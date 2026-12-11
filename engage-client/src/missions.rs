//! Current campaign mission context and recovery bridge. Persisted keys remain stable.

mod native{
    use engage::app::{gameuserdata::{GameUserData,GameUserData_Sequences,IGameUserDataMethods},singletonclass_1::ISingletonClass_1Methods,gamevariable::IGameVariableMethods,chapterdata::IChapterDataMethods};
    use engage_ap_campaign_core::{run::Run,mission::{self,Context}};
    use engage_ap_runtime::{general_network as net,general_delivery::SaveState,worker,campaign as ui};
    use engage::app::gamevariable::IGameVariable;
    use engage::system::collections::generic::hashset_1::IHashSet_1Methods;
    use serde_json::json;
    use std::sync::OnceLock;
    use unity::Cast;
    const KEY:&str="G_APMissionContext";
    pub fn enabled()->bool{net::enabled()}
    fn snapshot(verify:bool)->Result<(Run,SaveState),String>{
        crate::lua_bridge::ensure_ready()?;
        if !enabled(){return Err("AP missions are not enabled".into());}
        crate::general_grants::mission_snapshot(verify)
    }
    fn context(run:&Run)->Result<Context,String>{
        let vars=GameUserData::get_instance().get_variable();let key=run.binding.key();
        if !vars.is_exist(KEY){return Ok(Context::idle(key));}
        let body=vars.get_string(KEY);if body.is_null(){return Err("Missing mission context".into());}
        let context = Context::parse(&body.to_string(),&key).map_err(str::to_owned)?;
        if context.mission != 0 && !mission::supported(&run.binding.contract, context.mission) {
            return Err("Saved mission requires a matching campaign".into());
        }
        Ok(context)
    }
    pub fn tracker_pending(run:&Run)->Result<std::collections::BTreeSet<i64>,String>{Ok(context(run)?.pending_checks)}
    /// Read-only presentation snapshot, including pending checks restored from a save.
    pub fn attempt_pending(run:&Run,mission:u8)->Result<std::collections::BTreeSet<i64>,String>{
        let c=context(run)?;
        if mission==0||c.mission!=mission||c.completed{return Err("Attempt summary context mismatch".into());}
        Ok(c.pending_checks)
    }

    fn write(c:&Context)->Result<(),String>{
        let vars=GameUserData::get_instance().get_variable();let body=c.encode().map_err(str::to_owned)?;
        let previous=if vars.is_exist(KEY){let old=vars.get_string(KEY);if old.is_null(){return Err("Missing mission context".into());}Some(old.to_string())}else{None};
        let rewindable=vars.m_rewindable();
        if !rewindable.is_null() && rewindable.contains(KEY.into()) && engage::app::maphistory::MapHistory::rewind_is_created() && engage::app::maphistory::MapHistory::rewind_is_enable() {
            engage_ap_campaign_core::guests::history_write_safe(previous.as_deref(),&body).map_err(str::to_owned)?;
        }
        worker::log("mission_context_write",json!({"mission":c.mission,"pending":c.pending_checks.len(),"previous_utf16":previous.as_deref().map(|s|s.encode_utf16().count()),"next_utf16":body.len(),"rewindable":!rewindable.is_null() && rewindable.contains(KEY.into())}));
        if vars.is_exist(KEY){vars.set_string(KEY,body.as_str());}else if !vars.entry_2(KEY,body.as_str()){return Err("Cannot persist mission context".into());}
        let got=vars.get_string(KEY);if got.is_null()||got.to_string()!=body{return Err("Mission context readback failed".into());}Ok(())
    }
    fn fixture(run:&Run,state:&SaveState)->Result<(),String>{
        let owned=state.ownership(&run).map_err(str::to_owned)?;
        crate::ownership::set_campaign_fixture(Some(crate::ownership_data::Fixture{id:"campaign-bound".into(),characters:owned.characters,emblems:owned.emblems}));Ok(())
    }
    fn resumable_context(run: &Run, user: GameUserData) -> Result<Context, String> {
        let saved = context(run)?;
        // Native clear data can restore the pre-finale AP variables in the
        // Somniel after the victory has already committed to the bound run.
        if saved.mission != 26
            || !run.final_victory
            || user.get_sequence().value != GameUserData_Sequences::hub().value
            || !user.is_completed("CID_M026")
        {
            return Ok(saved);
        }
        if !saved.pending_checks.is_empty() {
            return Err("Completed finale checkpoint has unexpected pending AP checks".into());
        }
        crate::mission_rewards::complete(run, 26)?;
        let idle = Context::idle(run.binding.key());
        write(&idle)?;
        worker::log("campaign_postgame_context_reconciled", json!({
            "saved_mission": saved.mission, "saved_completed": saved.completed,
        }));
        Ok(idle)
    }
    fn clear_check(run:&Run,mission:u8)->Result<(),String>{
        crate::loot_checks::flush_pending(&run.binding)?;
        let c=context(run)?;
        if c.mission!=mission{return Err("Mission completion context changed".into());}
        let count=net::with_store(|store|store.transact(|current|c.commit_to(current))).map_err(|e|e.to_string())?;
        crate::result_presentation::committed(run,mission,count);
        worker::log("mission_checks_committed",json!({"mission":mission,"new":count,"pending":c.pending_checks}));
        Ok(())
    }
    fn stage_saved_check(binding:&engage_ap_campaign_core::run::Binding,mission:u8,key:&str)->Result<(Context,bool),String>{
        authorize_saved_check(mission,binding)?;
        let run=net::snapshot().map_err(|e|e.to_string())?.ok_or("Campaign missing")?;
        if run.binding!=*binding{return Err("Campaign changed".into());}
        let mut c=context(&run)?;
        // Native exploration can award a check after victory. Accept the
        // check on this local copy and persist the original completion state.
        let completed = std::mem::replace(&mut c.completed, false);
        let new = c.stage(&run.binding.contract, mission, key).map_err(str::to_owned)?;
        c.completed = completed;
        write(&c)?;
        worker::log("mission_check_staged",json!({"mission":mission,"key":key,"new":new,"pending":c.pending_checks.len()}));
        Ok((c,new))
    }

    // Loot queue draining during completion must finish before the batch commits.
    pub fn stage_check(binding:&engage_ap_campaign_core::run::Binding,mission:u8,key:&str)->Result<bool,String>{
        stage_saved_check(binding, mission, key).map(|(_, new)| new)
    }

    pub fn record_script_check(binding:&engage_ap_campaign_core::run::Binding,mission:u8,key:&str)->Result<(),String>{
        let (context, new) = stage_saved_check(binding, mission, key)?;
        if context.completed {
            crate::completion_retry_policy::commit(|attempt| {
                let count = net::with_store(|store| {
                    if attempt > 0 { store.recover_journal()?; }
                    store.transact(|run| context.commit_to(run))
                }).map_err(|error| error.to_string())?;
                worker::log("post_battle_script_checks_committed", json!({"mission":mission,"key":key,"new":count}));
                Ok(())
            })?;
        } else if new {
            crate::ownership::log("campaign_check_pending_completion", json!({"mission":mission,"key":key}));
        }
        Ok(())
    }
    pub fn install(){if enabled(){#[cfg(feature="diagnostic-inspection")]crate::plugin_settings::install_battle_status();crate::guest_runtime::install();worker::log("campaign_mission_adapter_ready",json!({"version":env!("CARGO_PKG_VERSION"),"contract_version":engage_ap_campaign_core::contract_digest::VERSION}));}}
    pub fn refresh()->Result<(),String>{let (run,state)=snapshot(false)?;fixture(&run,&state)}
    pub fn validate_party()->bool{match snapshot(true){Ok(_)=>true,Err(e)=>{ui::delivery_blocked(&e);false}}}
    pub fn begin(mission:u8)->Result<(),String>{
        crate::lua_bridge::require_registration()?;
        crate::runtime_patches::ensure_scripts(Some(&mission::chapter_id(mission)))?;
        crate::time_crystal::require_ready()?;
        if crate::guest_runtime::active(){return Err("Wait for temporary guests to finish recovery before launching another mission".into());}
        let (run,state)=snapshot(true)?;let u=GameUserData::get_instance();let old=resumable_context(&run,u)?;
        
        crate::loot_checks::flush_pending(&run.binding)?;
        if !crate::loot_checks::ready() { return Err("AP loot hook unavailable for this build".into()); }
        if u.get_chapter().is_null(){return Err("Chapter unavailable during mission launch".into());}
        old.resume(&u.get_chapter().get_cid().to_string(),u.get_sequence().value).map_err(str::to_owned)?;
        if old.completed{clear_check(&run,old.mission)?;crate::mission_rewards::complete(&run,old.mission)?;}
        fixture(&run,&state)?;
        if mission>3{crate::firene::launch(mission)?;}
        let c = Context::start(run.binding.key(), &run.binding.contract, mission).map_err(str::to_owned)?;
        // Only a fresh Depart starts a new wave. Native retries and loaded
        // battles keep the journal belonging to their checkpoint.
        crate::guest_runtime::begin_attempt(&run)?;
        write(&c)?;
        if let Err(error) = crate::mission_rewards::begin(&run, mission) {
            write(&old).map_err(|restore| format!("{error}. Mission context restore failed: {restore}"))?;
            return Err(error);
        }
        crate::result_presentation::begin(&run,mission);
        worker::log("campaign_mission_started",json!({"mission":mission,"acked":state.applied_count(),"received":run.items.len()}));Ok(())
    }
    pub fn cancel_begin(mission: u8) -> Result<(), String> {
        let (binding, attempt) = exit_attempt(mission)?;
        abandon(mission, &binding, attempt)
    }
    
    pub fn exit_attempt(mission: u8) -> Result<(String, u64), String> {
        let (run, _) = snapshot(false)?;
        let current = context(&run)?;
        let reward = crate::mission_rewards::current_attempt(&run)?;
        if current.mission != mission || current.completed || reward.mission != mission || reward.completed {
            return Err("No matching unfinished AP attempt".into());
        }
        Ok((run.binding.key(), reward.id))
    }
    
    pub fn abandon(mission: u8, binding: &str, attempt: u64) -> Result<(), String> {
        let (run, _) = snapshot(false)?;
        let current = context(&run)?;
        if run.binding.key() != binding || current.mission != mission || current.completed {
            return Err("AP exit no longer matches the active attempt".into());
        }
        crate::loot_checks::flush_pending(&run.binding)?;
        crate::mission_rewards::abandon(&run, mission, attempt)?;
        write(&Context::idle(run.binding.key()))?;
        worker::log("mission_checks_abandoned",json!({"mission":mission,"attempt":attempt,"discarded":current.pending_checks}));
        Ok(())
    }
    pub fn complete(mission:u8)->Result<(),String>{
        if mission == 26 { return Err("Final victory requires the Sombron witness".into()); }
        persist_victory(mission)
    }

    fn persist_victory(mission:u8)->Result<(),String>{
        let (run,_)=snapshot(false)?;let mut c=context(&run)?;
        if c.mission!=mission{return Err("Completed mission differs from bound context".into());}
        c.completed=true;
        let attempts=crate::completion_retry_policy::commit(|number|{
            if number>0 {net::with_store(|store|store.recover_journal()).map_err(|e|e.to_string())?;}
            #[cfg(feature="completion-loot-fixture")]
            crate::completion_loot_fixture::hit(crate::completion_loot_policy::Point::CompletionContext,&run.binding.key(),mission)?;
            write(&c)?;
            #[cfg(feature="completion-loot-fixture")]
            crate::completion_loot_fixture::hit(crate::completion_loot_policy::Point::CompletionCheck,&run.binding.key(),mission)?;
            clear_check(&run,mission)
        })?;
        if attempts>1{worker::log("chapter_clear_metadata_recovered_in_place",json!({"mission":mission,"attempts":attempts,"native_gold_settlement_repeated":false}));}
        crate::mission_rewards::complete(&run,mission)?;
        worker::log("campaign_mission_completion_persisted",json!({"mission":mission}));Ok(())
    }
    
    pub fn complete_final() -> Result<(), String> {
        authorize_check(26)?;
        persist_victory(26)
    }
    pub fn authorize_check(mission:u8)->Result<(),String>{
        let (run,_)=snapshot(false)?;let c=context(&run)?;let u=GameUserData::get_instance();
        if c.mission!=mission||u.get_chapter().is_null()||u.get_chapter().get_cid().to_string()!=engage_ap_campaign_core::mission::chapter_id(mission){return Err("AP check has no matching mission context".into());}Ok(())
    }
    
    pub fn authorize_saved_check(mission: u8, binding: &engage_ap_campaign_core::run::Binding) -> Result<(), String> {
        if !enabled() {
            return Err("AP loot is unavailable for this save".into());
        }
        binding.validate().map_err(str::to_owned)?;
        let user = GameUserData::get_instance();
        if user.is_null() || user.get_chapter().is_null() {
            return Err("AP loot has no saved chapter".into());
        }
        let vars = user.get_variable();
        if vars.is_null() || !vars.is_exist(KEY) || vars.get_string(KEY).is_null() {
            return Err("AP loot has no saved mission context".into());
        }
        let context = Context::parse(&vars.get_string(KEY).to_string(), &binding.key()).map_err(str::to_owned)?;
        if context.mission != mission || user.get_chapter().get_cid().to_string() != mission::chapter_id(mission) {
            return Err("AP loot has no matching saved mission".into());
        }
        let plan = engage_ap_campaign_core::fresh_start::Plan::new(binding.clone()).map_err(str::to_owned)?;
        let marker = vars.get_string("G_APFreshStartV1");
        if marker.is_null() || marker.to_string() != format!("complete:{}", plan.id()) {
            return Err("AP loot save is missing its fresh-start proof".into());
        }
        Ok(())
    }
    pub fn loaded()->Result<(u8,bool),String>{
        crate::mission_rewards::loaded();
        let (run,state)=snapshot(false)?;let u=GameUserData::get_instance();
        if u.get_chapter().is_null(){return Err("Chapter unavailable during mission restore".into());}
        let c=resumable_context(&run,u)?;let active=c.resume(&u.get_chapter().get_cid().to_string(),u.get_sequence().value).map_err(str::to_owned)?;
        let cid = (active != 0).then(|| mission::chapter_id(active));
        if let Err(error) = crate::runtime_patches::ensure_scripts(cid.as_deref()) {
            crate::lua_bridge::unavailable(&error);
            return Err(error);
        }
        fixture(&run,&state)?;
        
        if let Err(error) = crate::loot_checks::flush_pending(&run.binding) { ui::delivery_blocked(&error); }
        if c.completed{clear_check(&run,c.mission)?;crate::mission_rewards::complete(&run,c.mission)?;}
        worker::log("campaign_mission_restored",json!({"mission":c.mission,"active":active,"pending_checks":c.pending_checks,"completed":c.completed,"sequence":u.get_sequence().value,"acked":state.applied_count(),"received":run.items.len()}));
        Ok((active,c.completed))
    }
}
pub use native::*;









