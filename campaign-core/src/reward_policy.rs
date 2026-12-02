//! Campaign reward and cache policy.
use serde::{Deserialize,Serialize};
use crate::run::{Reward,Result};
pub const JSON:&str=include_str!("../../worlds/fe_engage/reward_policy.json");
pub const CACHE_CODES:[i64;4]=[6304001,6304002,6304003,6304004];
#[derive(Deserialize)]
struct Policy{equipment_codes:Vec<i64>,caches:Vec<CacheRule>,bond_rings:Vec<NamedItem>,stat_boosters:Vec<NamedItem>,standalone_seals:Vec<i64>}
#[derive(Deserialize)]
struct NamedItem { code:i64, id:String }
#[derive(Deserialize)]
struct CacheRule{code:i64,resources:Vec<(String,u32,u32,u32)>,tiers:Vec<SupplyTier>}
#[derive(Deserialize)]
struct SupplyTier{minimum_clears:u8,equipment:Vec<(String,u32)>}
fn policy()->&'static Policy{
    static P:std::sync::OnceLock<Policy>=std::sync::OnceLock::new();
    P.get_or_init(||serde_json::from_str(JSON).expect("bundled reward policy"))
}
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CachePlan {pub clears:u8,pub resources:Vec<(String,u32)>,pub equipment:Vec<(String,u32)>}
/// Read-only presentation data from the pinned plan and a current native
/// capacity snapshot. This is not delivery authority or permission to grant.
#[derive(Clone,Debug,PartialEq,Eq)]
pub enum CapacityNeed {
    Resource { id:String, quantity:u32, available:u32, spend:u32 },
    Convoy { quantity:u64, available:u32, free:u64 },
}
impl CapacityNeed {
    pub fn explanation(&self)->String {
        match self {
            Self::Resource{id,quantity,available,spend}=>{
                let label=match id.as_str(){"gold"=>"gold","bond_fragments"=>"Bond Fragments","iron"=>"iron","steel"=>"steel","silver"=>"silver",_=>id};
                format!("Spend at least {spend} {label}; this reward needs room for {quantity} ({available} available).")
            },
            Self::Convoy{quantity,available,free}=>format!("Free {free} convoy slot{}; this reward needs {quantity} ({available} available).",if *free==1{""}else{"s"}),
        }
    }
}
pub const CLASS_CHANGE_SEALS:[&str;2]=["IID_マスタープルフ","IID_チェンジプルフ"];
pub fn is_class_change_seal(id:&str)->bool {
    CLASS_CHANGE_SEALS.contains(&id)
}
impl CachePlan {
    pub fn convoy_slots(&self)->u64 {
        self.equipment.iter().filter(|(id,_)|!is_class_change_seal(id)).map(|(_,n)|u64::from(*n)).sum()
    }
    /// Report every blocking resource and convoy condition, without repinning
    /// the reward at a newer clear count or mutating the supplied balances.
    pub fn capacity_needs(&self,balances:&std::collections::BTreeMap<String,u32>,convoy_free:u32)->Result<Vec<CapacityNeed>>{
        let mut needs=Vec::new();
        for (id,quantity) in &self.resources {
            let current=*balances.get(id).ok_or("campaign_resource_unavailable")?;
            let cap=crate::resources::cap_200(id)?;
            let available=cap.checked_sub(current).ok_or("campaign_resource_bounds_invalid")?;
            if *quantity>available{needs.push(CapacityNeed::Resource{id:id.clone(),quantity:*quantity,available,spend:*quantity-available});}
        }
        let quantity=self.convoy_slots();
        if quantity>u64::from(convoy_free){needs.push(CapacityNeed::Convoy{quantity,available:convoy_free,free:quantity-u64::from(convoy_free)});}
        Ok(needs)
    }
    pub fn check_capacity(&self,balances:&std::collections::BTreeMap<String,u32>,convoy_free:u32)->Result<()>{
        for (id,n) in &self.resources {
            let current=*balances.get(id).ok_or("campaign_resource_unavailable")?;
            let cap=crate::resources::cap_200(id)?;
            if current>cap{return Err("campaign_resource_bounds_invalid");}
            if *n>cap-current{return Err("campaign_capacity_deferred");}
        }
        if self.convoy_slots()>convoy_free as u64{return Err("campaign_capacity_deferred");}
        Ok(())
    }

    pub fn for_code(code:i64,clears:usize)->Result<Self>{
        if clears>25{return Err("campaign_cache_progress_invalid");}
        let rule=policy().caches.iter().find(|r|r.code==code).ok_or("campaign_cache_unknown")?;
        let resources=rule.resources.iter().map(|(id,base,step,divisor)|(id.clone(),base+step*(clears as u32/divisor))).collect();
        let equipment=rule.tiers.iter().rev().find(|t|t.minimum_clears<=clears as u8).map(|t|t.equipment.clone()).unwrap_or_default();
        Ok(Self{clears:clears as u8,resources,equipment})
    }
}
pub fn reward(code:i64)->Result<Reward>{
    if let Some(item) = policy().stat_boosters.iter().find(|r| r.code == code) {
        return Ok(Reward::Equipment { id: item.id.clone(), quantity: 1 });
    }
    if let Some(ring) = policy().bond_rings.iter().find(|r| r.code == code) {
        return Ok(Reward::BondRing { id: ring.id.clone() });
    }
    if code==crate::capabilities::TIME_CRYSTAL{return Ok(Reward::TimeCrystal);}

    if CACHE_CODES.contains(&code){return Ok(Reward::Cache{code});}
    let reward=crate::run::reward(code).or_else(|e|{
        crate::catalogue::catalogue().emblems.iter().find(|g|g.code==code&&g.adapter=="linked-pending")
            .map(|g|Reward::Emblem{id:g.id.clone()}).ok_or(e)
    })?;
    // The campaign pool uses caches and its curated equipment catalogue.
    match &reward {
        Reward::Resource{..}=>Err("campaign_item_unsupported"),
        Reward::Equipment{..}=>{
            if policy().equipment_codes.contains(&code)||policy().standalone_seals.contains(&code){Ok(reward)}else{Err("campaign_item_unsupported")}
        },
        _=>Ok(reward),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{catalogue::ClassOptions, locations, run::{Binding, Contract, Run},
        goal::Goal, start_policy, NetworkItem};

    #[test]
    fn supply_cache_preserves_receipt_identity() {
        let class_options = ClassOptions::default();
        let class_seed = "filler-regression";
        let start = start_policy::generate(class_seed, class_options).unwrap();
        let binding = Binding {
            seed: "release-filler".into(),
            team: 0,
            slot: 1,
            contract: Contract {
                fabrication_backfill: false,
                death_link: false,
                class_change_eligibility: Default::default(),
                avatar_classes: None,
                engagelink_partners: Vec::new(),
                alear_hair: Default::default(),
                contract_version:27,
                catalogue_version: 2,
                catalogue_sha256: crate::contract_digest::current(),
                scope: "campaign".into(),
                class_seed: class_seed.into(),
                class_options,
                stat_policy: "personal-class-rounded-v1".into(),
                randomize_dlc_classes: false,
                randomize_personal_skills: false,
                goal: Some(Goal::StoryClears { required: 20 }),
                
                starting_characters: start.characters.into_iter().map(|plan| plan.pid).collect(),
                starting_emblems: start.emblems,
            },
        };
        let item = |code, location| NetworkItem { item: code, location, player: 1, flags: 0 };
        let new_filler = item(6304004, 1);
        let key = item(6303002, 3);
        let mut run = Run::new(binding.clone()).unwrap();
        let items = [new_filler, key];
        assert_eq!(run.receive(0, &items), Ok(2));
        let journal = crate::run::encode(&run).unwrap();
        let mut restored = crate::run::decode(&journal).unwrap();
        assert_eq!(restored.receive(0, &items), Ok(0));
        assert_eq!(restored.items, items);
        assert_eq!(reward(6304004), Ok(Reward::Cache { code: 6304004 }));
        assert_eq!(reward(6302001), Err("campaign_item_unsupported"));
    }
}
