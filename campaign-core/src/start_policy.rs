//! Versioned production starts and shop progression. Pure; no native state.
use crate::catalogue::{self,ClassOptions,RecruitPlan};
use serde::{Deserialize,Serialize};
use sha2::{Digest,Sha256};
use std::{collections::{BTreeMap,BTreeSet},sync::{Mutex,OnceLock}};
pub const JSON:&str=include_str!("../../worlds/fe_engage/start_policy.json");
#[derive(Deserialize)]
pub struct Policy{pub version:u8,pub party_size:usize,pub starting_gold:u32,pub random_retries:u16,pub martial_monk_class:String,pub max_martial_monks:u8,pub physical_excluded_classes:Vec<String>,pub physical_kinds:Vec<u8>,pub magical_kinds:Vec<u8>,pub melee_kinds:Vec<u8>,pub staff_kind:u8,pub shop_thresholds:BTreeMap<String,u8>,pub opening_formations:BTreeMap<u8,Vec<[i8;2]>>}
pub fn policy()->&'static Policy{static P:OnceLock<Policy>=OnceLock::new();P.get_or_init(||serde_json::from_str(JSON).expect("authored start policy"))}
fn key(seed:&str,purpose:&str)->String{format!("{:x}",Sha256::digest(format!("FEEngageStart1\0{seed}\0{purpose}").as_bytes()))}
fn alear()->&'static str{&catalogue::catalogue().characters.iter().find(|p|p.code.is_none()).expect("Alear").id}
pub fn roles(p:&RecruitPlan)->u8{
 let has=|kinds:&[u8]|kinds.iter().any(|k|p.selected_weapon_mask&(1<<k)!=0);
 u8::from(!policy().physical_excluded_classes.contains(&p.class)&&has(&policy().physical_kinds))|u8::from(has(&policy().magical_kinds))*2|u8::from(has(&policy().melee_kinds))*4
 |u8::from(p.pid!=alear()&&p.selected_weapon_mask&(1<<policy().staff_kind)!=0)*8
}
pub fn viable(plans:&[RecruitPlan])->bool{
 plans.len()==policy().party_size&&plans.first().is_some_and(|p|p.pid==alear())
 &&plans.iter().map(|p|&p.pid).collect::<BTreeSet<_>>().len()==plans.len()
 &&plans.iter().filter(|p|p.class==policy().martial_monk_class).count()<=policy().max_martial_monks as usize
 &&plans.iter().all(|p|p.effective_level==1&&p.validate().is_ok())&&plans.iter().fold(0,|m,p|m|roles(p))==15
}
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
pub struct Selection{pub characters:Vec<RecruitPlan>,pub emblems:Vec<String>,pub method:String,pub attempt:u16}
fn ordered_people(seed:&str)->Vec<String>{let mut p=catalogue::catalogue().characters.iter().filter(|p|p.code.is_some()).map(|p|p.id.clone()).collect::<Vec<_>>();p.sort_by_key(|id|(key(seed,id),id.clone()));p}
pub fn generate(seed:&str,options:ClassOptions)->Result<Selection,&'static str>{generate_with_budget(seed,options,policy().random_retries)}
pub fn fallback(seed:&str,options:ClassOptions)->Result<Selection,&'static str>{generate_with_budget(seed,options,0)}
fn generate_with_budget(seed:&str,options:ClassOptions,budget:u16)->Result<Selection,&'static str>{
 if seed.is_empty()||seed.len()>256||seed.chars().any(char::is_control){return Err("starter_seed_invalid");}
 let mut emblems=catalogue::catalogue().emblems.iter().filter(|g|g.adapter=="god-pool").collect::<Vec<_>>();emblems.sort_by_key(|g|&g.id);
 let emblem=emblems.get(catalogue::stable_choice(seed,"starting-emblem","equippable-v1",emblems.len())?).ok_or("starter_emblem_pool_empty")?.id.clone();
 for attempt in 0..budget{
  let attempt_seed=key(seed,&format!("attempt:{attempt}"));let mut ids=vec![alear().to_owned()];ids.extend(ordered_people(&attempt_seed).into_iter().take(3));
  let mut plans = Vec::with_capacity(ids.len());
  let reserved = BTreeSet::new();
  let mut unique_taken = false;
  for (index, id) in ids.iter().enumerate() {
      let plan = if options.include_uniques && !unique_taken {
          catalogue::plan_with_uniques(&attempt_seed, index as u64, id, options, &[], false, &reserved)?
      } else {
          catalogue::plan(&attempt_seed, index as u64, id, options, &[])?
      };
      unique_taken |= catalogue::is_unique_line(&plan.base_class);
      plans.push(plan);
  }
  if viable(&plans){return Ok(Selection{characters:plans,emblems:vec![emblem],method:"random-retry".into(),attempt});}
 }
 let fallback_seed=key(seed,"fallback");
 let mut alear_plans=catalogue::starter_candidates(&fallback_seed,0,alear(),options)?;
 alear_plans.sort_by_key(|p|(std::cmp::Reverse(roles(p)),key(&fallback_seed,&format!("{}:{}",p.pid,p.class)),p.class.clone()));
 let mut pool=ordered_people(&fallback_seed).into_iter().map(|id|{
  let mut plans=catalogue::starter_candidates(&fallback_seed,1,&id,options)?;
  plans.sort_by_key(|p|(std::cmp::Reverse(roles(p)),key(&fallback_seed,&format!("{}:{}",p.pid,p.class)),p.class.clone()));Ok(plans)
 }).collect::<Result<Vec<_>,&'static str>>()?;
 pool.sort_by_key(|plans|(std::cmp::Reverse(plans.iter().map(roles).max().unwrap_or(0)),key(&fallback_seed,&plans[0].pid),plans[0].pid.clone()));
 for a in alear_plans{
  let mut selected=vec![a];let mut failed=BTreeSet::new();let mask=roles(&selected[0]);let monks=u8::from(selected[0].class==policy().martial_monk_class);
  if search(&pool,0,3,mask,monks,&mut selected,&mut failed){
   for (i,p) in selected.iter_mut().enumerate(){p.receipt_index=i as u64;}
   if !viable(&selected){return Err("starter_fallback_internal_invariant");}
   return Ok(Selection{characters:selected,emblems:vec![emblem],method:"role-first-fallback".into(),attempt:budget});
  }
 }
 Err("starter_guarantees_impossible_in_enabled_pool")
}
fn search(pool:&[Vec<RecruitPlan>],i:usize,left:u8,mask:u8,monks:u8,out:&mut Vec<RecruitPlan>,failed:&mut BTreeSet<(usize,u8,u8,u8)>)->bool{
 if monks>policy().max_martial_monks{return false;}if left==0{return mask==15;}if pool.len()-i<left as usize||failed.contains(&(i,left,mask,monks)){return false;}
 let union=pool[i..].iter().flatten().fold(mask,|m,p|m|roles(p));if union!=15{return false;}
 for p in &pool[i]{let next=monks+u8::from(p.class==policy().martial_monk_class);if next>policy().max_martial_monks{continue;}out.push(p.clone());if search(pool,i+1,left-1,mask|roles(p),next,out,failed){return true;}out.pop();}
 if search(pool,i+1,left,mask,monks,out,failed){return true;}failed.insert((i,left,mask,monks));false
}
/// Bounded memoization prevents re-planning on each receipt/save validation.
pub fn cached(seed:&str,options:ClassOptions)->Result<Selection,&'static str>{
 type Key=(String,bool,bool,bool);static CACHE:OnceLock<Mutex<BTreeMap<Key,Selection>>>=OnceLock::new();let c=CACHE.get_or_init(||Mutex::new(BTreeMap::new()));let k=(seed.to_owned(),options.randomize_characters,options.randomize_alear,options.include_uniques);
 if let Some(v)=c.lock().unwrap().get(&k){return Ok(v.clone());}let v=generate(seed,options)?;let mut c=c.lock().unwrap();if c.len()>=32{c.clear();}c.insert(k,v.clone());Ok(v)
}
/// Exact base-shop groups only; optional combined content remains native.
pub fn shop_unlocked(shop:u8,condition:&str,clears:usize)->bool{
 if !matches!(shop,1|2)||(shop==2&&matches!(condition,"M013"|"M016")){return false;}
 policy().shop_thresholds.get(condition).is_some_and(|n|clears>=*n as usize)
}
#[cfg(test)]mod tests{
 use super::*;
 fn assigned(pid:&str,class:&str,index:u64)->RecruitPlan{
  catalogue::starter_candidates("monk-regression",index,pid,ClassOptions{randomize_characters:true,randomize_alear:true, include_uniques: false}).unwrap().into_iter().find(|p|p.class==class).unwrap()
 }
 #[test]fn two_monks_fail_even_when_all_roles_are_present(){
  let plans=vec![assigned("PID_リュール","JID_ソードファイター",0),assigned("PID_ジャン","JID_モンク",1),assigned("PID_フラン","JID_モンク",2),assigned("PID_クラン","JID_マージ",3)];
  assert_eq!(plans.iter().fold(0,|m,p|m|roles(p)),15);
  assert!(!viable(&plans));
 }
 #[test]fn single_monk_is_not_a_physical_attacker(){
  let mut plans=vec![assigned("PID_リュール","JID_マージ",0),assigned("PID_ジャン","JID_モンク",1),assigned("PID_クラン","JID_マージ",2),assigned("PID_スタルーク","JID_マージ",3)];
  assert_eq!(roles(&plans[1])&1,0);assert!(roles(&plans[1])&8!=0);assert!(!viable(&plans));
  plans[3]=assigned("PID_スタルーク","JID_ソードファイター",3);assert!(viable(&plans));
 }
 #[test]fn thief_monk_mage_sword_fighter_remains_eligible(){
  let plans=vec![assigned("PID_リュール","JID_シーフ",0),assigned("PID_スタルーク","JID_モンク",1),assigned("PID_ルイ","JID_マージ",2),assigned("PID_ヴァンドレ","JID_ソードファイター",3)];
  assert!(viable(&plans));
 }
 #[test]fn dancer_remains_eligible_but_cannot_supply_the_physical_guarantee(){
  let dancer=catalogue::plan("dancer-coverage",1,"PID_セアダス",ClassOptions{randomize_characters:false,randomize_alear:false, include_uniques: false},&[]).unwrap();
  assert_eq!(dancer.class,"JID_ダンサー");assert_eq!(roles(&dancer)&1,0);
  let mut plans=vec![assigned("PID_リュール","JID_マージ",0),dancer,assigned("PID_ジャン","JID_モンク",2),assigned("PID_クラン","JID_マージ",3)];
  assert!(!viable(&plans));plans[0]=assigned("PID_リュール","JID_ソードファイター",0);assert!(viable(&plans));
 }
 #[test]fn production_matrix_and_full_fallback_are_stable_and_viable(){for chars in [false,true]{for alear in [false,true]{let options=ClassOptions{randomize_characters:chars,randomize_alear:alear, include_uniques: false};for n in 0..32{let seed=format!("starter-matrix-{n}");let p=generate(&seed,options).unwrap();assert!(viable(&p.characters));assert_eq!(p,generate(&seed,options).unwrap());assert!(catalogue::emblem_identity(&p.emblems[0]).unwrap().adapter=="god-pool");}let p=generate_with_budget("fallback",options,0).unwrap();assert!(viable(&p.characters));assert_eq!(p.method,"role-first-fallback");}}}
 #[test]fn tiers_exact_boundaries_and_excluded_groups(){for (c,n) in &policy().shop_thresholds{assert!(shop_unlocked(1,c,*n as usize));if *n>0{assert!(!shop_unlocked(1,c,*n as usize-1));}assert_eq!(shop_unlocked(2,c,25),!matches!(c.as_str(),"M013"|"M016"));}for c in ["M005","M026","M004,CC_DLC",""]{assert!(!shop_unlocked(1,c,25));}assert!(!shop_unlocked(0,"M004",25));}
 #[test]fn healer_must_be_a_recruit_and_missing_roles_are_rejected(){let o=ClassOptions{randomize_characters:true,randomize_alear:true, include_uniques: false};let p=generate_with_budget("roles",o,0).unwrap();let mut bad=p.characters.clone();bad[1]=bad[0].clone();assert!(!viable(&bad));assert!(p.characters.iter().skip(1).any(|p|roles(p)&8!=0));}
}
