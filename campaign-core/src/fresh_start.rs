//! Explicit fresh-start plan. Separate from indexed AP receipts and native saves.
use crate::{catalogue::{self,RecruitPlan},run::Binding};
use serde::{Serialize,Deserialize};
use sha2::{Digest,Sha256};
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan { pub schema:u8,pub binding:Binding,pub characters:Vec<RecruitPlan>,pub emblems:Vec<String> }
impl Plan {
 pub fn new(binding:Binding)->Result<Self,&'static str>{
  binding.validate()?;
  let selection=crate::start_policy::cached(&binding.contract.class_seed,binding.contract.class_options)?;
  Ok(Self{schema:2,binding,characters:selection.characters,emblems:selection.emblems})
 }
 pub fn validate(&self)->Result<(),&'static str>{if Self::new(self.binding.clone())?!=*self{return Err("fresh_start_plan_conflict");}Ok(())}
 pub fn id(&self)->String {format!("{:x}",Sha256::digest(serde_json::to_vec(self).expect("typed plan")))}
}
/// One-shot approval scoped to the exact live creation sequence and campaign.
/// Network reentry, cancellation/new setup and campaign load must call clear.
#[derive(Default)]
pub struct Intent(Option<(usize,String)>);
impl Intent {
 pub const fn new()->Self{Self(None)}
 pub fn arm(&mut self,owner:usize,plan:&Plan){self.0=Some((owner,plan.id()));}
 pub fn clear(&mut self){self.0=None;}
 pub fn take(&mut self,owner:usize,plan:&Plan)->Result<bool,&'static str>{
  match self.0.take(){None=>Ok(false),Some((o,id)) if o==owner&&id==plan.id()=>Ok(true),Some(_)=>Err("fresh_start_intent_changed")}
 }
 pub fn armed(&self)->bool{self.0.is_some()}
}
#[cfg(test)]mod tests{
 use super::*;
 fn binding()->Binding {
  Binding{seed:"fresh-test".into(),team:0,slot:1,contract:crate::run::Contract::current(
   "fresh-class-seed",catalogue::ClassOptions{randomize_characters:true,..Default::default()}).unwrap()}
 }
 #[test]fn current_contract_refuses_nonmatching_fresh_start(){
  let mut b=binding();b.contract.contract_version=0;
  assert_eq!(Plan::new(b),Err("campaign_version_unsupported"));
 }
 #[test]fn starter_plan_is_stable_level_one_without_receipt_credit(){let b=binding();let p=Plan::new(b.clone()).unwrap();assert_eq!(p,Plan::new(b.clone()).unwrap());assert!(p.characters.iter().all(|p|p.effective_level==1));let r=crate::run::Run::new(b).unwrap();assert!(r.items.is_empty()&&r.recruit_plans.is_empty()&&r.local_checks.is_empty());}
 #[test]fn mutated_kit_and_foreign_binding_refuse(){let mut p=Plan::new(binding()).unwrap();p.characters[0].kit.clear();assert!(p.validate().is_err());let p=Plan::new(binding()).unwrap();let mut b=binding();b.seed="other".into();assert_ne!(p.id(),Plan::new(b).unwrap().id());}
 #[test]fn intent_cannot_survive_cancel_other_sequence_or_other_room(){let p=Plan::new(binding()).unwrap();let mut i=Intent::default();assert!(!i.take(1,&p).unwrap());i.arm(1,&p);i.clear();assert!(!i.take(1,&p).unwrap());i.arm(1,&p);assert!(i.take(2,&p).is_err());assert!(!i.armed());i.arm(1,&p);let mut b=binding();b.slot=2;assert!(i.take(1,&Plan::new(b).unwrap()).is_err());i.arm(1,&p);assert!(i.take(1,&p).unwrap());assert!(!i.take(1,&p).unwrap());}
}
