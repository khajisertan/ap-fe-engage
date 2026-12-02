//! Save-coupled native currency claims, independent of monotonic AP checks.
use serde::{Deserialize,Serialize};
use std::collections::BTreeSet;
const MAX_UNPAID:usize=64;
pub fn replay_amount(mission:u8,level:u8)->Result<u32,&'static str>{
 if (!(1..=25).contains(&mission) && crate::locations::paralogue(mission).is_none() && crate::dlc_routes::route(mission).is_none())||!(1..=40).contains(&level){return Err("mission_reward_level_unsupported");}
 Ok(250*(u32::from(level)+1))
}
pub fn story_amount(mission:u8)->Option<u32>{match mission{4|5=>Some(10000),8=>Some(30000),14=>Some(40000),20=>Some(50000),_=>None}}
fn validate_attempt(mission: u8, level: u8, replay: bool) -> Result<(), &'static str> {
 if mission == 26 && level == 40 && !replay { return Ok(()); }
 replay_amount(mission, level).map(|_| ())
}
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Attempt{pub id:u64,pub mission:u8,pub level:u8,pub replay:bool,pub completed:bool,pub story_claimed:bool}
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
pub enum Kind{Replay,Story}
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Payment{pub attempt:u64,pub mission:u8,pub level:u8,pub kind:Kind,pub amount:u32}
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pending{pub payment:Payment,pub before:u32,pub after:u32}
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ledger {
 pub schema:u8,pub binding:String,pub next_id:u64,pub current:Option<Attempt>,pub unpaid:Vec<Payment>,pub pending:Option<Pending>,
 #[serde(default, skip_serializing_if = "Option::is_none")]
 story_claims: Option<BTreeSet<u8>>,
}
impl Ledger{
 pub fn new(binding:String)->Self{Self{schema:1,binding,next_id:1,current:None,unpaid:vec![],pending:None,story_claims:None}}
 /// Older saves only retained the current attempt and queued payments. Their
 /// own native clear flags are the migration baseline for earlier payouts.
 pub fn initialize_story_claims(&mut self, saved_clears: impl IntoIterator<Item = u8>) {
  if self.story_claims.is_some() { return; }
  let mut claims: BTreeSet<_> = saved_clears.into_iter().filter(|mission| story_amount(*mission).is_some()).collect();
  claims.extend(self.unpaid.iter().filter(|payment| payment.kind == Kind::Story).map(|payment| payment.mission));
  if let Some(attempt) = self.current.as_ref().filter(|attempt| attempt.story_claimed) {
   claims.insert(attempt.mission);
  }
  self.story_claims = Some(claims);
 }
 pub fn story_claimed(&self, mission: u8) -> bool {
  self.story_claims.as_ref().is_some_and(|claims| claims.contains(&mission))
 }
 pub fn parse(body:&str,binding:&str)->Result<Self,&'static str>{
  if body.len()>65536{return Err("mission_reward_ledger_too_large");}
  let s:Self=serde_json::from_str(body).map_err(|_|"mission_reward_ledger_corrupt")?;s.validate(binding)?;Ok(s)
 }
 pub fn validate(&self,binding:&str)->Result<(),&'static str>{
  if self.schema!=1||self.binding!=binding||binding.is_empty()||self.next_id==0||self.unpaid.len()>MAX_UNPAID{return Err("mission_reward_ledger_mismatch");}
  if self.story_claims.as_ref().is_some_and(|claims| claims.iter().any(|mission| story_amount(*mission).is_none())) {
   return Err("mission_reward_story_unsupported");
  }
  if let Some(a)=&self.current{validate_attempt(a.mission,a.level,a.replay)?;if a.id==0||a.id>=self.next_id||a.story_claimed&&(!a.completed||a.replay||a.mission==26){return Err("mission_reward_attempt_invalid");}}
  let mut keys=std::collections::BTreeSet::new();
  for p in &self.unpaid{
   replay_amount(p.mission,p.level)?;
   let expected=match p.kind{Kind::Replay=>replay_amount(p.mission,p.level)?,Kind::Story=>story_amount(p.mission).ok_or("mission_reward_story_unsupported")?};
   if p.attempt==0||p.attempt>=self.next_id||p.amount!=expected||!keys.insert((p.attempt,matches!(p.kind,Kind::Story))){return Err("mission_reward_payment_invalid");}
  }
  if let Some(p)=&self.pending{if self.unpaid.first()!=Some(&p.payment)||crate::resources::add_200("gold",p.before,p.payment.amount)!=Ok(p.after){return Err("mission_reward_pending_invalid");}}
  Ok(())
 }
 pub fn safe(&self)->Result<(),&'static str>{if self.pending.is_some(){Err("mission_reward_uncertain; stop deliveries and load a known-good checkpoint before this payment; do not delete journals")}else{Ok(())}}
 pub fn begin(&mut self,mission:u8,level:u8,replay:bool)->Result<(),&'static str>{
  self.safe()?;validate_attempt(mission,level,replay)?;
  if self.unpaid.len()>=MAX_UNPAID{return Err("mission_reward_backlog_full; spend gold before another mission");}
  let next=self.next_id.checked_add(1).ok_or("mission_reward_attempt_overflow")?;
  self.current=Some(Attempt{id:self.next_id,mission,level,replay,completed:false,story_claimed:false});self.next_id=next;Ok(())
 }
 pub fn complete(&mut self,mission:u8)->Result<bool,&'static str>{
  self.safe()?;let a=self.current.as_ref().ok_or("mission_reward_attempt_missing")?;
  if a.mission!=mission{return Err("mission_reward_attempt_mismatch");}if a.completed{return Ok(false);}
  if a.replay{
   if self.unpaid.len()>=MAX_UNPAID{return Err("mission_reward_backlog_full");}
   self.unpaid.push(Payment{attempt:a.id,mission:a.mission,level:a.level,kind:Kind::Replay,amount:replay_amount(a.mission,a.level)?});
  }
  self.current.as_mut().unwrap().completed=true;Ok(true)
 }
 pub fn abandon(&mut self, mission: u8, attempt: u64) -> Result<(), &'static str> {
  self.safe()?;
  let current = self.current.as_ref().ok_or("mission_reward_attempt_missing")?;
  if current.mission != mission || current.id != attempt || current.completed {
   return Err("mission_reward_attempt_mismatch");
  }
  self.current = None;
  Ok(())
 }
 pub fn story(&mut self,mission:u8)->Result<bool,&'static str>{
  self.safe()?;let a=self.current.as_ref().ok_or("mission_reward_attempt_missing")?;
  if a.mission!=mission||!a.completed{return Err("mission_reward_story_before_clear");}
  if a.replay||a.story_claimed||self.story_claimed(mission){return Ok(false);}
  let amount=story_amount(mission).ok_or("mission_reward_story_unsupported")?;
  if self.unpaid.len()>=MAX_UNPAID{return Err("mission_reward_backlog_full");}
  self.unpaid.push(Payment{attempt:a.id,mission,level:a.level,kind:Kind::Story,amount});
  self.current.as_mut().unwrap().story_claimed=true;
  if let Some(claims) = self.story_claims.as_mut() { claims.insert(mission); }
  Ok(true)
 }
}
pub trait Backend{
 fn read(&mut self)->Result<Option<String>,&'static str>;
 fn write(&mut self,body:&str)->Result<(),&'static str>;
 fn gold(&mut self)->Result<u32,&'static str>;
 fn set_gold(&mut self,value:u32)->Result<(),&'static str>;
}
pub fn load(b:&mut impl Backend,binding:&str)->Result<Ledger,&'static str>{match b.read()?{Some(s)=>Ledger::parse(&s,binding),None=>Ok(Ledger::new(binding.into()))}}
pub fn persist(b:&mut impl Backend,s:&Ledger)->Result<(),&'static str>{
 s.validate(&s.binding)?;let body=serde_json::to_string(s).map_err(|_|"mission_reward_serialize_failed")?;b.write(&body)?;
 if b.read()?.as_deref()!=Some(body.as_str()){return Err("mission_reward_write_unverified");}Ok(())
}
#[derive(Debug,PartialEq,Eq)]pub enum Settled{None,Deferred,Paid(Payment)}
pub fn settle_one(b:&mut impl Backend,binding:&str)->Result<Settled,&'static str>{
 let mut s=load(b,binding)?;s.safe()?;let Some(p)=s.unpaid.first().cloned() else{return Ok(Settled::None)};
 let before=b.gold()?;let cap=crate::resources::cap_200("gold")?;
 if before>cap{return Err("mission_reward_gold_invalid");}
 if p.amount>cap-before{return Ok(Settled::Deferred);}
 let after=before+p.amount;s.pending=Some(Pending{payment:p.clone(),before,after});persist(b,&s)?;
 crate::recovery::balance(before,after,|value|{if let Some(v)=value{b.set_gold(v)?;}b.gold()},"mission_reward_gold_unverified; stop deliveries and restore checkpoint")?;
 let pending=s.clone();s.unpaid.remove(0);s.pending=None;
 // Successful gold readback is proof only in this uninterrupted callback.
 // A loaded pending ledger remains guarded by safe() above.
 for _ in 0..3 {
  let current=load(b,binding)?;
  if current==s{return Ok(Settled::Paid(p));}
  if current!=pending{return Err("mission_reward_ack_conflict");}
  let _=persist(b,&s);
  let observed=load(b,binding)?;
  if observed==s{return Ok(Settled::Paid(p));}
  if observed!=pending{return Err("mission_reward_ack_conflict");}
 }
 Err("mission_reward_ack_retry_exhausted")
}
