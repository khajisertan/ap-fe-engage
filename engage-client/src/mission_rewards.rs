//! Native save-backed currency; no host-side currency acknowledgements.

#[path="mission_reward_wire.rs"]
pub(crate) mod wire;

mod native {
    use engage::app::{gameuserdata::{GameUserData,IGameUserDataMethods},singletonclass_1::ISingletonClass_1Methods,gamevariable::IGameVariableMethods,chapterdata::{ChapterData,IChapterDataMethods},structdata_1::{StructData_1,IStructData_1Methods}};
    use engage_ap_campaign_core::{run::Run,mission_rewards::{self as core,Backend,Settled}};
    use engage_ap_runtime::{worker,campaign as ui};
    use serde_json::json;
    use unity::Cast;
    use std::sync::Mutex;
    const KEY:&str="G_APMissionRewardsV1";
    static BLOCKED:Mutex<Option<String>>=Mutex::new(None);
    pub fn loaded(){if let Ok(mut blocked)=BLOCKED.lock(){*blocked=None;}}
    fn healthy()->Result<(),String>{
        let blocked=BLOCKED.lock().map_err(|_|"mission_reward_runtime_unavailable")?;
        match blocked.as_ref(){Some(e)=>Err(e.clone()),None=>Ok(())}
    }
    use engage_ap_campaign_core::run::Binding;
    use super::wire;
    struct Save<'a>(&'a Binding);
    impl Backend for Save<'_> {
        fn read(&mut self)->Result<Option<String>,&'static str>{
            let u=GameUserData::get_instance();if u.is_null(){return Err("mission_reward_save_unavailable");}
            let v=u.get_variable();if v.is_null(){return Err("mission_reward_variables_unavailable");}
            if !v.is_exist(KEY){return Ok(None);}
            let s=v.get_string(KEY);if s.is_null(){return Err("mission_reward_ledger_missing");}Ok(Some(wire::unpack(&s.to_string(), self.0)?))
        }
        fn write(&mut self,body:&str)->Result<(),&'static str>{
            #[cfg(feature="completion-loot-fixture")]
            if let (Some(old),Ok(next))=(self.read()?,serde_json::from_str::<core::Ledger>(body)){
                let old=core::Ledger::parse(&old,&next.binding)?;
                if old.pending.is_some()&&next.pending.is_none(){
                    crate::completion_loot_fixture::hit(crate::completion_loot_policy::Point::FundingAck,&next.binding,0).map_err(|_|"mission_reward_fixture_ack")?;
                }
            }
            let u=GameUserData::get_instance();if u.is_null(){return Err("mission_reward_save_unavailable");}
            let v=u.get_variable();if v.is_null(){return Err("mission_reward_variables_unavailable");}
            let compact=wire::pack(body,self.0)?;
            if v.is_exist(KEY){
                if engage::app::maphistory::MapHistory::rewind_is_created() && engage::app::maphistory::MapHistory::rewind_is_enable(){
                    let prior=v.get_string(KEY);
                    if prior.is_null(){return Err("mission_reward_ledger_missing");}
                    engage_ap_campaign_core::guests::history_write_safe(Some(&prior.to_string()),&compact)?;
                }
                v.set_string(KEY,compact.as_str());
            }else if !v.entry_2(KEY,compact.as_str()){return Err("mission_reward_write_failed");}Ok(())
        }
        fn gold(&mut self)->Result<u32,&'static str>{let n=GameUserData::get_instance().get_gold();u32::try_from(n).map_err(|_|"mission_reward_gold_invalid")}
        fn set_gold(&mut self,n:u32)->Result<(),&'static str>{GameUserData::get_instance().set_gold(i32::try_from(n).map_err(|_|"mission_reward_gold_invalid")?);Ok(())}
    }
    pub fn begin(run:&Run,mission:u8)->Result<(),String>{
        healthy()?;
        let key=run.binding.key();let mut b=Save(&run.binding);let mut s=core::load(&mut b,&key).map_err(str::to_owned)?;
        let user = GameUserData::get_instance();
        let vars = user.get_variable();
        s.initialize_story_claims([4, 5, 8, 14, 20].into_iter().filter(|mission| {
            let flag = format!("G_Cleared_M{mission:03}");
            vars.is_exist(flag.as_str()) && vars.get_bool(flag.as_str())
        }));
        let c=StructData_1::<ChapterData>::try_get(engage_ap_campaign_core::mission::chapter_id(mission).as_str().into());
        if c.is_null(){return Err("mission_reward_chapter_missing".into());}
        let replay = if mission == 26 {
            false
        } else if core::story_amount(mission).is_some() {
            s.story_claimed(mission)
        } else {
            let loc=engage_ap_campaign_core::mission::completion_location(&run.binding.contract, mission).ok_or("mission_reward_clear_unknown")?;
            run.local_checks.contains(&loc.code)||run.server_checks.contains(&loc.code)
        };
        s.begin(mission,c.get_recommended_level(),replay).map_err(str::to_owned)?;core::persist(&mut b,&s).map_err(str::to_owned)?;
        worker::log("mission_reward_attempt",json!({"attempt":s.current,"replay_gold":core::replay_amount(mission,c.get_recommended_level()).ok()}));Ok(())
    }
    
    pub fn current_attempt(run: &Run) -> Result<core::Attempt, String> {
        bound_attempt(&run.binding)
    }

    pub(crate) fn bound_attempt(binding: &Binding) -> Result<core::Attempt, String> {
        let ledger = core::load(&mut Save(binding), &binding.key()).map_err(str::to_owned)?;
        ledger.safe().map_err(str::to_owned)?;
        ledger.current.ok_or_else(|| "Mission reward attempt missing".into())
    }
    
    pub fn abandon(run: &Run, mission: u8, attempt: u64) -> Result<(), String> {
        let mut save = Save(&run.binding);
        let mut ledger = core::load(&mut save, &run.binding.key()).map_err(str::to_owned)?;
        ledger.abandon(mission, attempt).map_err(str::to_owned)?;
        core::persist(&mut save, &ledger).map_err(str::to_owned)
    }
    pub fn complete(run:&Run,mission:u8)->Result<(),String>{
        let mut b=Save(&run.binding);
        let mut s=core::load(&mut b,&run.binding.key()).map_err(str::to_owned)?;
        if s.complete(mission).map_err(str::to_owned)?{
            core::persist(&mut b,&s).map_err(str::to_owned)?;
            worker::log("mission_reward_completed",json!({"attempt":s.current,"unpaid":s.unpaid.len()}));
        }
        settle(run)
    }
    pub fn settle(run:&Run)->Result<(),String>{
        healthy()?;
        let result=settle_inner(run);
        if let Err(e)=&result{
            let message=format!("{e}; reward delivery stopped; load a known-good checkpoint before this payment; retain journals");
            if let Ok(mut blocked)=BLOCKED.lock(){*blocked=Some(message.clone());}
            worker::log("mission_reward_delivery_stopped",json!({"error":message}));
            return Err(message);
        }result
    }
    fn settle_inner(run:&Run)->Result<(),String>{
        let mut b=Save(&run.binding);
        let before=b.gold().map_err(str::to_owned)?;
        match core::settle_one(&mut b,&run.binding.key()).map_err(str::to_owned)?{
            Settled::Paid(p)=>{crate::result_presentation::paid(run,&p);let after=b.gold().map_err(str::to_owned)?;worker::log("mission_reward_paid",json!({"payment":p,"gold_before":before,"gold_after":after}));ui::notice(&format!("Chapter {}: +{} gold",p.mission,p.amount));},
            Settled::Deferred=>{},Settled::None=>{}
        }Ok(())
    }
    pub fn story_funds(mission:u8)->Result<(),String>{
        let run=crate::general_grants::bound_network()?;
        let mut b=Save(&run.binding);if b.read().map_err(str::to_owned)?.is_none(){return Err("mission_reward_attempt_missing; load a checkpoint with reward history".into());}
        let mut s=core::load(&mut b,&run.binding.key()).map_err(str::to_owned)?;
        if s.story(mission).map_err(str::to_owned)?{core::persist(&mut b,&s).map_err(str::to_owned)?;}
        settle(&run)
    }
}
pub use native::*;

