// Included inside guest_runtime::native for synchronous access to guards.
mod loot {
 use super::*;
 use engage::app::itemgainsequence::{IItemGainSequence,IItemGainSequenceMethods};
 use engage::app::itemdata::{ItemData,IItemDataMethods};
 use engage::app::procinst::IProcInstMethods;
 use std::sync::Mutex;
 use crate::guest_loot_policy as policy;
 static FAILED:AtomicBool=AtomicBool::new(false);
 pub fn failed()->bool{FAILED.load(Ordering::Acquire)}
 pub fn reset(){FAILED.store(false,Ordering::Release);}
 pub fn save_loaded(){if FAILED.swap(false,Ordering::AcqRel){worker::log("guest_loot_recovered_by_load",json!({}));}}

 fn plans()->Result<Vec<(String,String)>,String>{
  let (run,owned)=context()?;
  let mut plans=Vec::new();
  for key in [KEY,FAB_KEY] {
   if let Some(j)=read_at(&run,key)? {
    if j.phase==Phase::Active {plans.extend(j.plan.guests.into_iter().filter(|g|!owned.contains(&g.pid)).map(|g|(g.pid,g.class)));}
   }
  }
  Ok(plans)
 }
 fn matches_plan(u:Unit,plans:&[(String,String)])->bool{
  if !guest_unit(u)||!matches!(u.get_force_type().value,0|2|3|4|5|6)||u.get_job().is_null(){return false;}
  let Some(id)=pid(u)else{return false;};let class=u.get_job().get_jid().to_string();plans.iter().any(|(p,j)|*p==id&&*j==class)
 }
 fn ap_recipient(u:Unit)->Result<bool,String>{Ok(matches_plan(u,&plans()?))}
 fn loan(item:UnitItem)->Result<bool,String>{
  if item.is_null(){return Ok(false);}let plans=plans()?;
  Ok(units()?.into_iter().filter(|u|matches_plan(*u,&plans)).any(|u|(0..8).any(|slot|{
   let held=u.get_item(slot);!held.is_null()&&held.as_instance().as_ptr()==item.as_instance().as_ptr()
  })))
 }
 fn classify(item:UnitItem,count:i32)->Result<policy::Route,String>{
  let valid=!item.is_null()&&item.m_index()>0&&!item.m_item().is_null();
  let data=if valid{Some(item.m_item())}else{None};
  policy::preflight(valid,loan(item)?,data.map_or(-1,|d|d.get_kind().value),data.is_some_and(|d|d.is_inventory()),count,Transporter::get_count(),Transporter::can_add()).map_err(str::to_owned)
 }
 fn stop(reason:&str,at:&str,count:i32){
  if !matches!(reason,"storage_full"|"loan_reward"|"recovery_required"){INDICATORS_VALID.store(false,Ordering::Release);}
  FAILED.store(true,Ordering::Release);BLOCKED.store(true,Ordering::Release);
  worker::log("guest_reward_blocked",json!({"reason":reason,"at":at,"remaining":count,"convoy_count":Transporter::get_count()}));
  ui::delivery_blocked("Guest loot stopped. Do not save. Reload the saved attempt; free convoy space before retrying if storage was full.");
 }
 fn abort_gain(this:ItemGainSequence,reason:&str,at:&str,count:i32){
  // End the native count loop on refusal. Recovery still requires reload;
  // do not leave an empty Gain/Branch loop running without a popup.
  this.set_m_count(0);stop(reason,at,count);
 }
 fn protected()->Result<Vec<Option<String>>,String>{
  let vars=GameUserData::get_instance().get_variable();
  ["G_APCampaignLedger","G_APFreshStartV1","G_APMissionContext","G_APMissionRewardsV1"].iter().map(|key|{
   if !vars.is_exist(*key){return Ok(None);}let v=vars.get_string(*key);if v.is_null(){return Err("Unreadable protected state".into());}Ok(Some(v.to_string()))
  }).collect()
 }
 fn counter(item:ItemData)->Option<i32>{
  if item.is_inventory(){Some(item.get_inventory())}else{let u=GameUserData::get_instance();match item.get_kind().value{17=>Some(u.get_piece_of_bond()),18=>Some(u.get_gold()),_=>None}}
 }
 #[skyline::hook(offset=0x203ee80)]
 fn guest_loot_create(parent:ProcInst,item:UnitItem,recipient:Unit,label:unity::Il2CppString,count:i32,method:OptionalMethod){
  if active(){
   match loan(item){Ok(true)=>{stop("loan_reward","create",count);return;},Err(e)=>{stop(&e,"create",count);return;},_=>{}}
   let target=match ap_recipient(recipient){Ok(v)=>v,Err(e)=>{stop(&e,"create",count);return;}};
   if target{
    if BLOCKED.load(Ordering::Acquire)||failed(){stop("recovery_required","create",count);return;}
    match classify(item,count){Ok(route)=>worker::log("guest_reward_preflight",json!({"pid":pid(recipient),"count":count,"route":format!("{route:?}"),"convoy_count":Transporter::get_count()})),Err(e)=>{stop(&e,"create",count);return;}}
   }
  }
  // Keep native recipient until Gain, so every count iteration can recheck
  // identity/capacity at the actual insertion point. Constructor retains refs.
  
  crate::retry_retention::gain_created(item,recipient);
  call_original!(parent,item,recipient,label,count,method);
 }
 #[skyline::hook(offset=0x203e6c0)]
 fn guest_loot_gain(this:ItemGainSequence,method:OptionalMethod){
  
  let reward=(!this.is_null()).then(||{
   let (item,recipient)=(this.m_unit_item(),this.m_unit());
   crate::retry_retention::gain_before(item,recipient,this.m_count()).map(|gain|(gain,item,recipient))
  }).flatten();
  gain(this,||call_original!(this,method));
  
  if let Some((gain,item,recipient))=reward{
   crate::retry_retention::gain_after(gain,item,recipient,this.m_count(),!failed());
  }
 }
 fn gain(this:ItemGainSequence,native:impl FnOnce()){
  if !active()||this.is_null(){native();return;}
  let item=this.m_unit_item();let recipient=this.m_unit();let count=this.m_count();
  match loan(item){Ok(true)=>{abort_gain(this,"loan_reward","gain",count);return;},Err(e)=>{abort_gain(this,&e,"gain",count);return;},_=>{}}
  let target=match ap_recipient(recipient){Ok(v)=>v,Err(e)=>{abort_gain(this,&e,"gain",count);return;}};
  if !target||count<=0{native();return;}
  if BLOCKED.load(Ordering::Acquire)||failed(){abort_gain(this,"recovery_required","gain",count);return;}
  
  let route=match classify(item,count){Ok(r)=>r,Err(e)=>{abort_gain(this,&e,"gain",count);return;}};
  let before=(||->Result<_,String>{
   let (_,owned)=context()?;let before=equipment_snapshot()?;
   Ok((owned_snapshot(&owned)?,owned,before,protected()?))
  })();
  let (owned_before,owned,inventory_before,ap_before)=match before{Ok(v)=>v,Err(e)=>{abort_gain(this,&e,"before_gain",count);return;}};
  let stored_before=Transporter::get_count();let data=item.m_item();let resource_before=counter(data);
  // Null recipient selects the native convoy route synchronously. Restore the
  // guest for Branch/Tutorial and subsequent native count iterations.
  this.set_m_unit(Unit::null());
  native();
  this.set_m_unit(recipient);
  let checked=(||->Result<(),String>{
   if owned_snapshot(&owned)?!=owned_before||protected()?!=ap_before{return Err("Protected party/AP state changed during loot".into());}
   let after=equipment_snapshot()?;
   if inventory_before.iter().filter(|e|e.owner!="convoy").collect::<Vec<_>>()!=after.iter().filter(|e|e.owner!="convoy").collect::<Vec<_>>(){return Err("Unit inventory changed during guest loot".into());}
   let signature=|e:&Equipment|(e.catalogue_index,e.uses,e.refine,e.flags,e.engrave.clone());
   let before_convoy=inventory_before.iter().filter(|e|e.owner=="convoy").map(signature).collect::<Vec<_>>();
   let after_convoy=after.iter().filter(|e|e.owner=="convoy").map(signature).collect::<Vec<_>>();
   let remaining=policy::additions(&before_convoy,&after_convoy).map_err(str::to_owned)?;
   match route{
    policy::Route::Convoy=>{
     if Transporter::get_count()!=stored_before+1||remaining.len()!=1||remaining[0].0!=item.m_index()||remaining[0].1!=item.m_endurance()||remaining[0].2!=item.m_refine_level()||this.m_count()!=count-1{return Err("Native guest reward insertion/count readback failed".into());}
    },
    policy::Route::Counter=>{if Transporter::get_count()!=stored_before||!remaining.is_empty(){return Err("Counter reward unexpectedly changed convoy".into());}}
   }
   worker::log("guest_reward_gain_verified",json!({"pid":pid(recipient),"iid":data.get_iid().to_string(),"route":format!("{route:?}"),"remaining_before":count,"remaining_after":this.m_count(),"convoy_before":stored_before,"convoy_after":Transporter::get_count(),"resource_before":resource_before,"resource_after":counter(data),"unit_inventories_and_ap_state_unchanged":true}));Ok(())
  })();
  if let Err(e)=checked{abort_gain(this,&e,"after_gain",count);}
 }
 pub fn install(){
  if ItemGainSequence::create_bind_3_method_info().method_ptr as usize==unity::module_base()+0x203ee80&&ItemGainSequence::gain_method_info().method_ptr as usize==unity::module_base()+0x203e6c0{
   skyline::install_hooks!(guest_loot_create,guest_loot_gain);worker::log("guest_loot_guards_ready",json!({"recheck":"create and every native Gain","counter_classification":"native IsInventory plus gold/bond","postcondition":"one ordinary item per Gain; protected inventories/AP state"}));
  }else{worker::log("guest_loot_guards_skipped",json!({"reason":"method pointer mismatch"}));}
 }

}
