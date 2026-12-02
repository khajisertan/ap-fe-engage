//! Save-bound mission routing context.
use serde::{Deserialize,Serialize};
use std::{collections::BTreeMap, sync::OnceLock};

const CONTEXT_SCHEMA: u8 = 1;
pub fn chapter_id(mission: u8) -> String {
    if let Some(route) = crate::dlc_routes::route(mission) {
        return route.chapter_id.clone();
    }
    crate::locations::paralogue(mission)
        .map_or_else(|| format!("CID_M{mission:03}"), |route| route.chapter_id.clone())
}

pub fn supported(contract: &crate::contract::Contract, mission: u8) -> bool {
    let enabled = match mission {
        1..=26 | 101..=115 => contract.is_release_contract(),
        116..=121 => contract.divine_paralogues(),
        122..=127 => contract.supports_xenologue(mission),
        _ => false,
    };
    enabled && contract.victory_chapter().is_none_or(|cutoff| {
        if mission < 100 {
            mission <= cutoff
        } else {
            side_clear_floors().get(&mission).is_some_and(|&floor| floor < cutoff)
        }
    })
}

fn side_clear_floors() -> &'static BTreeMap<u8, u8> {
    #[derive(Deserialize)]
    struct Policy { side_clear_floors: BTreeMap<u8, u8> }
    static FLOORS: OnceLock<Policy> = OnceLock::new();
    &FLOORS.get_or_init(|| {
        serde_json::from_str(include_str!("../../worlds/fe_engage/generation_policy.json"))
            .expect("side route clear floors")
    }).side_clear_floors
}

pub fn pre_goal_unlock(contract: &crate::contract::Contract, story_clears: usize) -> bool {
    contract.victory_chapter().is_none_or(|cutoff| story_clears < usize::from(cutoff))
}

fn commit_victory(run: &mut crate::run::Run, mission: u8, locations: &[crate::Location]) {
    let reached = if let Some(cutoff) = run.binding.contract.victory_chapter() {
        (1..=cutoff).contains(&mission) && (1..=cutoff).all(|chapter| {
            locations.iter().any(|row| {
                row.mission == chapter && row.key.ends_with(".clear")
                    && (run.local_checks.contains(&row.code) || run.server_checks.contains(&row.code))
            })
        })
    } else {
        mission == 26
    };
    if reached {
        run.final_victory = true;
    }
}

pub fn completion_location(contract: &crate::run::Contract, mission: u8) -> Option<crate::Location> {
    contract.locations().into_iter().find(|location| {
        location.mission == mission
            && if crate::dlc_routes::is_divine(mission) {
                location.key.ends_with(".acquire")
            } else {
                location.key.ends_with(".clear")
            }
    })
}
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Context {pub schema:u8,pub binding:String,pub mission:u8,pub completed:bool, #[serde(default)] pub pending_checks:std::collections::BTreeSet<i64>}
impl Context{
    pub fn start(binding: String, contract: &crate::contract::Contract, mission: u8) -> Result<Self, &'static str> {
        if !supported(contract, mission) { return Err("campaign_mission_unsupported"); }
        Ok(Self { mission, ..Self::idle(binding) })
    }

    pub fn idle(binding: String) -> Self {
        Self { schema: CONTEXT_SCHEMA, binding, mission: 0, completed: false, pending_checks: Default::default() }
    }

    pub fn encode(&self)->Result<String,&'static str>{
        let mut compact=self.clone();
        compact.binding=format!("sha256:{}",crate::run::binding_digest(&self.binding));
        serde_json::to_string(&compact).map_err(|_|"campaign_mission_context_corrupt")
    }
    pub fn parse(body:&str,binding:&str)->Result<Self,&'static str>{
        let mut c:Self=serde_json::from_str(body).map_err(|_|"campaign_mission_context_corrupt")?;
        let id = c.binding.strip_prefix("sha256:").ok_or("campaign_mission_context_mismatch")?;
        if id != crate::run::binding_digest(binding) || c.schema != CONTEXT_SCHEMA
            || !matches!(c.mission, 0..=26 | 101..=127)
            || (c.mission == 0 && (c.completed || !c.pending_checks.is_empty()))
        {
            return Err("campaign_mission_context_mismatch");
        }
        c.binding = binding.to_owned();
        Ok(c)
    }
    pub fn stage(&mut self,contract:&crate::run::Contract,mission:u8,key:&str)->Result<bool,&'static str>{
        if self.mission!=mission||mission==0||self.completed{return Err("mission_check_attempt_mismatch");}
        let code=contract.locations().into_iter().find(|l|l.mission==mission&&l.key==key).ok_or("mission_check_unknown")?.code;
        Ok(self.pending_checks.insert(code))
    }
    pub fn commit_to(&self,run:&mut crate::run::Run)->Result<usize,&'static str>{
        if !self.completed||self.mission==0||self.binding!=run.binding.key(){return Err("mission_check_completion_missing");}
        let locations=run.binding.contract.locations();
        if self.pending_checks.iter().any(|code|!locations.iter().any(|l|l.code==*code&&l.mission==self.mission)){return Err("mission_check_wrong_mission");}
        let mut checks=self.pending_checks.clone();
        if self.mission!=26{checks.insert(completion_location(&run.binding.contract,self.mission).ok_or("mission_check_clear_missing")?.code);}
        else if !supported(&run.binding.contract, self.mission){return Err("campaign_goal_contract_invalid");}
        let before=run.local_checks.len();run.local_checks.extend(checks);
        commit_victory(run, self.mission, &locations);
        Ok(run.local_checks.len()-before)
    }
    /// Completed context stays in hub so an interrupted check write can retry
    /// before another attempt replaces the durable native completion evidence.
    pub fn resume(&self,cid:&str,sequence:i32)->Result<u8,&'static str>{
        if self.mission==0{return if sequence==4 {Ok(0)}else{Err("campaign_mission_context_missing")};}
        if cid!=chapter_id(self.mission){return Err("campaign_mission_chapter_mismatch");}
        match sequence{4 if self.completed=>Ok(0),1|2|3|5|7=>Ok(self.mission),_=>Err("campaign_mission_sequence_mismatch")}
    }
}
