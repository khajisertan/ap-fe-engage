//! Current campaign authority and deterministic reward planning.
//! No SDK, filesystem or managed objects; callers persist candidates before grants.
use crate::{catalogue::{self,RecruitPlan},NetworkItem,MAX_RECEIPTS};
use serde::{Deserialize,Serialize};
use sha2::{Digest,Sha256};
use std::collections::{BTreeMap,BTreeSet};
pub type Result<T>=std::result::Result<T,&'static str>;

pub use crate::contract::{binding_digest, Binding, Contract, StartingPartner};

#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(tag="kind",deny_unknown_fields)]
pub enum Reward {
    TimeCrystal, EngageLinkRing, BondRing {id:String},
    Character {id:String},Emblem {id:String},Equipment {id:String,quantity:u32},
    Resource {id:String,quantity:u32},RegionalKey {id:String},Cache {code:i64},
}
pub fn reward(code:i64)->Result<Reward> {
    let c=catalogue::catalogue();
    if let Some(row)=c.characters.iter().find(|r|r.code==Some(code)){return Ok(Reward::Character{id:row.id.clone()});}
    if let Some(row)=c.emblems.iter().find(|r|r.code==code) {
        if row.adapter!="god-pool" {return Err("campaign_linked_emblem_unqualified");}
        return Ok(Reward::Emblem{id:row.id.clone()});
    }
    if let Some(row)=c.equipment.iter().find(|r|r.code==code){return Ok(Reward::Equipment{id:row.id.clone(),quantity:1});}
    if let Some(row)=c.resources.iter().find(|r|r.code==code){return Ok(Reward::Resource{id:row.id.clone(),quantity:row.diagnostic_quantity});}
    if let Some(row)=c.regional_keys.iter().find(|r|r.code==code){return Ok(Reward::RegionalKey{id:row.id.clone()});}
    Err("campaign_item_unsupported")
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SeedExclusion { FellXenologue, DivineParalogues, EngageLink }

impl SeedExclusion {
    pub fn description(self) -> &'static str {
        match self {
            Self::FellXenologue => "Fell Xenologue is disabled",
            Self::DivineParalogues => "Divine Paralogues are disabled",
            Self::EngageLink => "this slot has no EngageLink partners",
        }
    }
}

#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Run {
    pub schema:u8,pub binding:Binding,pub items:Vec<NetworkItem>,pub local_checks:BTreeSet<i64>,pub server_checks:BTreeSet<i64>,
    pub recruit_plans:BTreeMap<usize,RecruitPlan>,
    /// The original NetworkItem stays at its AP index for exact replay comparison.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub rejected: BTreeMap<usize, SeedExclusion>,
    /// Pin order is independent of receipt order when an earlier grant is deferred.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recruit_pin_order: Vec<usize>,
    #[serde(default,skip_serializing_if="BTreeMap::is_empty")]
    pub cache_plans:BTreeMap<usize,crate::reward_policy::CachePlan>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub final_victory: bool,
    /// Exact prices for checks bought locally after purchase reconciliation was added.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub shop_purchases: BTreeMap<i64, u32>,
}
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct Ownership {pub characters:BTreeSet<String>,pub emblems:BTreeSet<String>}
impl Run {
    pub fn eligible_count(&self) -> usize { self.items.len() - self.rejected.len() }
    pub fn ownership(&self,acked:usize)->Result<Ownership>{
        self.validate()?;if acked>self.items.len(){return Err("campaign_save_history_mismatch");}
        self.ownership_indices(&(0..acked).filter(|i| !self.rejected.contains_key(i)).collect())
    }
    pub fn ownership_indices(&self,indices:&BTreeSet<usize>)->Result<Ownership>{
        self.validate()?;
        let mut owned=Ownership{characters:self.binding.contract.starting_characters.iter().cloned().collect(),emblems:self.binding.contract.starting_emblems.iter().cloned().collect()};
        for index in indices{let item=self.items.get(*index).ok_or("campaign_save_history_mismatch")?;match self.binding.contract.reward(item.item)?{
            Reward::Character{id}=>{owned.characters.insert(id);},Reward::Emblem{id}=>{owned.emblems.insert(id);},_=>{}}}
        Ok(owned)
    }
    pub fn new(binding:Binding)->Result<Self> {
        binding.validate()?;Ok(Self{schema:2,binding,items:Vec::new(),rejected:BTreeMap::new(),local_checks:BTreeSet::new(),server_checks:BTreeSet::new(),recruit_plans:BTreeMap::new(),recruit_pin_order:Vec::new(),cache_plans:BTreeMap::new(),final_victory:false,shop_purchases:BTreeMap::new()})
    }

    fn starter_assignments(&self) -> Result<BTreeMap<String, RecruitPlan>> {
        if !self.binding.contract.class_options.include_uniques {
            return Ok(BTreeMap::new());
        }
        let contract = &self.binding.contract;
        Ok(crate::start_policy::cached(&contract.class_seed, contract.class_options)?
            .characters.into_iter().map(|plan| (plan.pid.clone(), plan)).collect())
    }

    fn recruit_plan(&self, index: usize, pid: &str, progress: &[u8], assignments: &BTreeMap<String, RecruitPlan>) -> Result<RecruitPlan> {
        let contract = &self.binding.contract;
        if let Some(original) = assignments.get(pid) {
            let mut plan = original.clone();
            plan.receipt_index = index as u64;
            return Ok(plan);
        }
        let mut reserved:BTreeSet<String> = assignments.values().map(|plan| &plan.base_class)
            .filter(|base| catalogue::is_unique_line(base)).cloned().collect();
        if let Some(classes)=&contract.avatar_classes {
            reserved.extend(classes.iter().filter(|id|catalogue::is_unique_line(id)).cloned());
        }
        catalogue::plan_with_uniques(&contract.class_seed, index as u64, pid, contract.class_options,
            progress, contract.randomize_dlc_classes, &reserved).map_err(|_| "campaign_plan_invalid")
    }
    pub fn validate(&self)->Result<()> {
        self.binding.validate()?;
        if self.schema!=2||self.items.len()>MAX_RECEIPTS{return Err("campaign_receipt_limit");}
        if self.rejected.keys().next_back().is_some_and(|i| *i >= self.items.len()) {
            return Err("campaign_receipt_disposition_invalid");
        }
        for (i, item) in self.items.iter().enumerate() {
            if item.flags & !7 != 0 { return Err("campaign_receipt_invalid"); }
            if self.binding.contract.receipt_rejection(item.item)? != self.rejected.get(&i).copied() {
                return Err("campaign_receipt_disposition_invalid");
            }
        }
        let locations=self.binding.contract.locations();
        if self.local_checks.iter().chain(&self.server_checks).any(|code|!locations.iter().any(|l|l.code==*code)){return Err("campaign_location_unsupported");}
        for (&code, &price) in &self.shop_purchases {
            if !self.binding.contract.shopsanity() || !self.local_checks.contains(&code)
                || price == 0 || price > crate::resources::cap_200("gold")?
                || !crate::shops::catalogue().iter().any(|stock| stock.location.code == code)
            {
                return Err("campaign_shop_purchase_invalid");
            }
        }
        let mixed = self.binding.contract.class_options.include_uniques;
        let indices: Vec<usize> = if mixed {
            let ordered: BTreeSet<_> = self.recruit_pin_order.iter().copied().collect();
            if ordered.len() != self.recruit_pin_order.len() || !ordered.iter().eq(self.recruit_plans.keys()) {
                return Err("campaign_recruit_pin_order_invalid");
            }
            self.recruit_pin_order.clone()
        } else {
            if !self.recruit_pin_order.is_empty() {
                return Err("campaign_recruit_pin_order_invalid");
            }
            self.recruit_plans.keys().copied().collect()
        };
        let mut assignments = self.starter_assignments()?;
        for index in &indices {
            let pinned = &self.recruit_plans[index];
            if pinned.receipt_index!=*index as u64 {return Err("campaign_plan_receipt_conflict");}
            let item=self.items.get(*index).ok_or("campaign_plan_receipt_conflict")?;
            if self.binding.contract.reward(item.item)?!=(Reward::Character{id:pinned.pid.clone()}){return Err("campaign_plan_receipt_conflict");}
            pinned.validate().map_err(|_|"campaign_plan_invalid")?;
            // Recover the bounded count that can produce the stored effective
            // level. At the cap all counts 20..25 produce the same plan.
            let count=if pinned.effective_level==40 {20}else{(pinned.effective_level-1)/2};
            let progress=(1..=count).collect::<Vec<_>>();
            if self.recruit_plan(*index, &pinned.pid, &progress, &assignments)? != *pinned {
                return Err("campaign_plan_seed_conflict");
            }
            if mixed {
                assignments.entry(pinned.pid.clone()).or_insert_with(|| pinned.clone());
            }
        }
        for (index,plan) in &self.cache_plans {
            let item=self.items.get(*index).ok_or("campaign_plan_receipt_conflict")?;
            if !matches!(self.binding.contract.reward(item.item)?,Reward::Cache{..})||crate::reward_policy::CachePlan::for_code(item.item,plan.clears as usize)?!=*plan{return Err("campaign_cache_plan_invalid");}
        }Ok(())
    }
    pub fn receive(&mut self,index:usize,items:&[NetworkItem])->Result<usize> {
        self.validate()?;
        if index>self.items.len(){return Err("campaign_receipt_gap");}
        if index.checked_add(items.len()).filter(|n|*n<=MAX_RECEIPTS).is_none(){return Err("campaign_receipt_limit");}
        let overlap=(self.items.len()-index).min(items.len());
        if self.items[index..index+overlap] != items[..overlap] { return Err("campaign_receipt_conflict"); }
        let mut exclusions = Vec::new();
        for (offset,item) in items[overlap..].iter().enumerate() {
            if item.flags & !7 != 0 { return Err("campaign_receipt_invalid"); }
            if let Some(reason) = self.binding.contract.receipt_rejection(item.item)? {
                exclusions.push((self.items.len() + offset, reason));
            }
        }
        self.rejected.extend(exclusions);
        self.items.extend_from_slice(&items[overlap..]);
        Ok(items.len()-overlap)
    }
    pub fn distinct_story_clears(&self)->usize {
        self.binding.contract.locations().iter().filter(|l|l.key.ends_with(".clear")&&(1..=25).contains(&l.mission)
            &&(self.local_checks.contains(&l.code)||self.server_checks.contains(&l.code))).count()
    }
    /// Clone/validate/persist this candidate BEFORE native pending/mutation.
    /// An existing pin always wins over later campaign progress.
    pub fn pin_recruit(&mut self,index:usize)->Result<RecruitPlan> {
        self.validate()?;
        if let Some(old)=self.recruit_plans.get(&index){return Ok(old.clone());}
        let Reward::Character{id}=self.binding.contract.reward(self.items.get(index).ok_or("campaign_receipt_gap")?.item)? else{return Err("campaign_plan_not_character");};
        let count=self.distinct_story_clears() as u8;
        let progress=(1..=count).collect::<Vec<_>>();
        let mut assignments = self.starter_assignments()?;
        for prior in &self.recruit_pin_order {
            let plan = &self.recruit_plans[prior];
            assignments.entry(plan.pid.clone()).or_insert_with(|| plan.clone());
        }
        let plan = self.recruit_plan(index, &id, &progress, &assignments)?;
        if self.binding.contract.class_options.include_uniques {
            self.recruit_pin_order.push(index);
        }
        self.recruit_plans.insert(index,plan.clone());Ok(plan)
    }
    pub fn pin_cache(&mut self,index:usize)->Result<crate::reward_policy::CachePlan>{
        self.validate()?;
        if let Some(p)=self.cache_plans.get(&index){return Ok(p.clone());}
        let code=self.items.get(index).ok_or("campaign_receipt_gap")?.item;
        if !matches!(self.binding.contract.reward(code)?,Reward::Cache{..}){return Err("campaign_cache_unknown");}
        let p=crate::reward_policy::CachePlan::for_code(code,self.distinct_story_clears())?;
        self.cache_plans.insert(index,p.clone());Ok(p)
    }
    pub fn validate_save_prefix(&self,items:&[NetworkItem])->Result<()> {
        self.validate()?;if !self.items.starts_with(items){return Err("campaign_save_history_mismatch");}Ok(())
    }
    pub fn regional_stage(&self,id:&str,acked:usize)->Result<usize> {
        if acked>self.items.len(){return Err("campaign_save_history_mismatch");}
        let key=catalogue::catalogue().regional_keys.iter().find(|r|r.id==id).ok_or("campaign_region_unknown")?;
        Ok(self.items[..acked].iter().filter(|r|r.item==key.code).count().min(key.copies as usize))
    }
}

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {schema:u8,data:String,sha256:String}
pub fn encode(run:&Run)->Result<Vec<u8>> {
    run.validate()?;let data=serde_json::to_string(run).map_err(|_|"campaign_journal_encode")?;
    let envelope=Envelope{schema:2,sha256:format!("{:x}",Sha256::digest(data.as_bytes())),data};
    let body=serde_json::to_vec(&envelope).map_err(|_|"campaign_journal_encode")?;
    if body.len()>crate::MAX_JOURNAL_BYTES{return Err("campaign_journal_size");}
    Ok(body)
}
pub fn decode(body:&[u8])->Result<Run> {
    if body.len()>crate::MAX_JOURNAL_BYTES{return Err("campaign_journal_size");}
    let envelope:Envelope=serde_json::from_slice(body).map_err(|_|"campaign_journal_corrupt")?;
    if envelope.schema!=2{return Err("campaign_version_unsupported");}
    if format!("{:x}",Sha256::digest(envelope.data.as_bytes()))!=envelope.sha256{return Err("campaign_journal_checksum");}
    let run:Run=serde_json::from_str(&envelope.data).map_err(|_|"campaign_journal_corrupt")?;run.validate()?;Ok(run)
}
pub fn extends(new:&Run,old:&Run)->bool {
    new.binding==old.binding&&new.items.starts_with(&old.items)&&old.local_checks.is_subset(&new.local_checks)
        &&old.rejected.iter().all(|(i,reason)|new.rejected.get(i)==Some(reason))
        &&old.server_checks.is_subset(&new.server_checks)&&old.recruit_plans.iter().all(|(i,p)|new.recruit_plans.get(i)==Some(p))
        &&old.cache_plans.iter().all(|(i,p)|new.cache_plans.get(i)==Some(p))
        &&new.recruit_pin_order.starts_with(&old.recruit_pin_order)
        &&old.shop_purchases.iter().all(|(code, price)|new.shop_purchases.get(code)==Some(price))
        &&(!old.final_victory || new.final_victory)
}
pub fn select(copies:[Option<&[u8]>;2])->Result<Option<Run>> {
    if copies.iter().all(Option::is_none){return Ok(None);}
    let a=decode(copies[0].ok_or("campaign_journal_incomplete")?)?;
    let b=decode(copies[1].ok_or("campaign_journal_incomplete")?)?;
    if extends(&a,&b){Ok(Some(a))}else if extends(&b,&a){Ok(Some(b))}else{Err("campaign_journal_conflict")}
}
