//! Production guest arrival, retained Retry and ownership-safe cleanup.

mod native{
 use engage::app::{gameuserdata::{GameUserData,IGameUserDataMethods},gamevariable::IGameVariableMethods,singletonclass_1::ISingletonClass_1Methods,
  unit::{Unit,IUnit,IUnitMethods,Unit_Status},unitpool::UnitPool,persondata::{PersonData,IPersonDataMethods},jobdata::{JobData,IJobDataMethods},
  structdata_1::{StructData_1,IStructData_1Methods},random_2::Random_2,mapdispos::{MapDispos,MapDispos_ActualData,IMapDispos_ActualDataMethods},disposdata::{DisposData,IDisposDataMethods,DisposData_Directions},structdataarray_1::IStructDataArray_1Methods,force::Force_Type,
  goddata::IGodDataMethods,godunit::{GodUnit,IGodUnitMethods},skillarray::{SkillArray,ISkillArray},skilldata::ISkillDataMethods,capabilitybase_1::ICapabilityBase_1Methods,bitfield32::IBitField32,unititem::{UnitItem,IUnitItem,IUnitItemMethods},itemdata::IItemDataMethods,transporter::{Transporter,ITransporter_Data}};
 use engage_ap_campaign_core::{guests::{Plan,Journal,Phase,Actor,resolve_cleanup,resolve_reserves,Equipment,check_equipment,check_wave_equipment,ArrivalSource,filene_sources,restored,RestoreState,transition,Transition,defer_restore_validation,title_discarded,retry_after_casualties,RetryAction,RetryContext,bow_user,authored_slots,chapter3_capacity,is_arrival_wave,is_reinforcement_mission,wave_capacity,wave_roster_ceiling},run::Run};
 use engage_ap_runtime::{worker,campaign as ui};
 use std::{collections::BTreeSet,sync::atomic::{AtomicBool,Ordering}};
 use unity::{Cast,ClassIdentity,OptionalMethod};
 use unity::{SystemObject,IlNull};
 use engage::List_1Ext;
 use engage::app::{unitactor::IUnitActorMethods,gameuserrestartdata::GameUserRestartData,
  maprestartmenu::{MapRestartMenu_ConfirmRestartItemYes,IMapRestartMenu_ConfirmRestartItemYes},basicmenu::BasicMenu_Result,
  trademenuitem::{TradeMenuItem,ITradeMenuItemMethods},sortiesequencetrade::SortieSequenceTrade,
  itemgainsequence::ItemGainSequence,procinst::ProcInst,
  basicmenuitem::BasicMenuItem_Attribute,mapmind::{MapMind,IMapMindMethods},
  mapunitcommandmenu::{MapUnitCommandMenu_TradeMenuItem,MapUnitCommandMenu_TransporterMenuItem},sortietradeitemmenuitem::{SortieTradeItemMenuItem,ISortieTradeItemMenuItem}};
 use serde_json::json;
 
 include!("fabrication_prep.rs");

 const FAB_KEY:&str="G_APFabricationsV1";
 static FAB_ACTIVE:AtomicBool=AtomicBool::new(false);
 static FAB_IDENTITIES:std::sync::Mutex<Vec<(String,String)>>=std::sync::Mutex::new(Vec::new());
 fn remember_fabrications(j:&Journal) {
  let active=matches!(j.phase,Phase::Active|Phase::Spawning|Phase::Cleaning);
  let mut ids=FAB_IDENTITIES.lock().unwrap();ids.clear();
  if active {ids.extend(j.plan.guests.iter().map(|g|(g.pid.clone(),g.class.clone())));}
  FAB_ACTIVE.store(active,Ordering::Release);
 }
 const KEY:&str="G_APGuestWaveProbeV1";
 static ACTIVE:AtomicBool=AtomicBool::new(false);
 static BLOCKED:AtomicBool=AtomicBool::new(false);
 static ATTEMPT_BLOCKED:AtomicBool=AtomicBool::new(false);
 static TRADE_UI_READY:AtomicBool=AtomicBool::new(false);
 static TRANSFER_GUARDS_READY:AtomicBool=AtomicBool::new(false);
 
 static INDICATOR_IDENTITIES:std::sync::Mutex<Vec<(String,String)>>=std::sync::Mutex::new(Vec::new());
 static INDICATORS_VALID:AtomicBool=AtomicBool::new(false);
 fn remember_indicators(j:&Journal){
  
  if let Ok(mut ids)=INDICATOR_IDENTITIES.lock(){
   ids.clear();if matches!(j.phase,Phase::Active|Phase::Spawning|Phase::Cleaning){ids.extend(j.plan.guests.iter().map(|g|(g.pid.clone(),g.class.clone())));}
  }
  
 }
 
 pub fn indicator_guest(u:Unit)->bool{
  equipment_guest(u) && u.get_force_type().value == 0 && !u.check_status(Unit_Status::pure_hide())
 }

 pub fn equipment_guest(u: Unit) -> bool {
  if !active() || u.is_null()
   || !matches!(u.get_force_type().value, 0 | 3) || !u.check_status(Unit_Status::dispos_guset()) { return false; }
  let Some(id)=pid(u)else{return false;};let job=u.get_job();if job.is_null(){return false;}
  let class=job.get_jid().to_string();
  (FAB_ACTIVE.load(Ordering::Acquire) && FAB_IDENTITIES.try_lock().is_ok_and(|ids|ids.iter().any(|(p,j)|*p==id&&*j==class)))
    || (INDICATORS_VALID.load(Ordering::Acquire) && INDICATOR_IDENTITIES.try_lock().is_ok_and(|ids|ids.iter().any(|(p,j)|*p==id&&*j==class)))
 }
 
 fn real_item(item: UnitItem) -> bool {
  !item.is_null() && !matches!(item.m_index(), 0 | 2) && !item.m_item().is_null()
 }

 fn holds_item(unit: Unit, item: UnitItem) -> bool {
  (0..8).any(|slot| unit.get_item(slot).as_instance().as_ptr() == item.as_instance().as_ptr())
 }

 pub fn guest_equipment(unit: Unit, item: UnitItem) -> bool {
  real_item(item) && equipment_guest(unit) && holds_item(unit, item)
 }

 // Combat can present a calculated copy. Match its data only inside the
 // identified guest's own inventory. Transfer guards still require identity.
 pub fn guest_battle_item(unit: Unit, item: UnitItem) -> bool {
  real_item(item) && equipment_guest(unit) && (0..8).any(|slot| {
   let held = unit.get_item(slot);
   real_item(held) && held.m_item().as_instance().as_ptr() == item.m_item().as_instance().as_ptr()
  })
 }

 // Menu rows receive only the physical item. ItemData is shared with permanent units.
 pub fn guest_loan_item(item: UnitItem) -> bool {
  if !active() || !real_item(item) { return false; }
  let pool = UnitPool::s_units();
  !pool.is_null() && pool.iter().any(|unit| !unit.is_null()
   && unit.check_status(Unit_Status::dispos_guset()) && holds_item(unit, item) && equipment_guest(unit))
 }

 pub fn rewind_reserves()->Result<Vec<Unit>,String>{
  let (run,owned)=context()?;let Some(j)=read(&run)?else{return Ok(Vec::new())};
  let indices=resolve_reserves(&j.plan,&owned,&actors()?).map_err(str::to_owned)?;
  Ok(units()?.into_iter().filter(|u|indices.contains(&u.get_index())).collect())
 }
 
 pub fn rewind_guests()->Result<Vec<Unit>,String>{let (run,owned)=context()?;let Some(j)=read(&run)?else{return Ok(Vec::new())};let indices=resolve_cleanup(&j.plan,&owned,&actors()?).map_err(str::to_owned)?;Ok(units()?.into_iter().filter(|u|indices.contains(&u.get_index())).collect())}
 
 pub fn rewind_before_wave()->Result<bool,String>{let (run,_)=context()?;match read(&run)?.map(|j|j.phase){None|Some(Phase::Planned)=>Ok(true),Some(Phase::Active|Phase::Closed)=>Ok(false),_=>Err("Rewind reached an incomplete wave operation".into())}}
 
 pub fn rewind_owned_snapshot()->Result<serde_json::Value,String>{let (_,owned)=context()?;Ok(json!({"placement":owned_snapshot(&owned)?,"persistent":owned_invariants(&owned)?}))}
 
 pub fn rewind_validate_owned()->Result<(),String>{
  let (_,owned)=context()?;let pool=actors()?;
  for id in &owned{let matches=pool.iter().filter(|a|a.force!=7&&a.pid==*id).collect::<Vec<_>>();
   if matches.len()!=1||matches[0].guest||!matches!(matches[0].force,0|3|4){return Err("Owned record missing, duplicated or not permanent after rewind".into());}
  }Ok(())
 }
 
 pub fn rewind_journal()->Result<Option<Journal>,String>{let (run,_)=context()?;read(&run)}
 
 pub fn rewind_plan(pin:Option<&Journal>)->Result<engage_ap_campaign_core::guests::RewindAction,String>{
  let (run,owned)=context()?;let selected=read(&run)?;
  let action=engage_ap_campaign_core::guests::rewind_action(&run.binding.key(),pin,selected.as_ref(),&owned,&actors()?).map_err(str::to_owned)?;
  if action==engage_ap_campaign_core::guests::RewindAction::Rearm{
   if loot::failed()||restore_blocked(){return Err("Guest recovery already blocked before confirmed rewind".into());}
   if let Some(j)=pin{if j.phase==Phase::Active{
    let owners=j.plan.guests.iter().map(|g|format!("guest:{}",g.pid)).collect();
    check_wave_equipment(j.equipment.as_ref().ok_or("Pinned guest loan baseline missing")?,&equipment_snapshot()?,&owners).map_err(str::to_owned)?;
    for u in rewind_guests_from(j)?{if !u.get_god_unit().is_null(){return Err("Pinned guest has an Emblem; rewind cleanup refused".into());}}
   }}
  }Ok(action)
 }
 
 fn rewind_guests_from(j:&Journal)->Result<Vec<Unit>,String>{
  let (_,owned)=context()?;let indices=resolve_cleanup(&j.plan,&owned,&actors()?).map_err(str::to_owned)?;
  Ok(units()?.into_iter().filter(|u|indices.contains(&u.get_index())).collect())
 }
 
 pub fn rewind_commit(pin:Option<&Journal>)->Result<(),String>{
  use engage_ap_campaign_core::guests::RewindAction;
  let action=rewind_plan(pin)?;
  let before=rewind_owned_snapshot()?;
  if action==RewindAction::Rearm{
   let mut j=pin.ok_or("Rewind plan unavailable")?.clone();
   let guests=rewind_guests_from(&j)?;
   if engage_ap_campaign_core::guests::contact_guest(j.plan.mission()).is_some() && !guests.is_empty() {
    return Err("Rewind did not restore the original contact actor; reload the saved attempt".into());
   }
   // All guards and loan checks complete before retiring native history entries.
   crate::guest_rewind::retire_guest_history(&guests)?;
   if !guests.is_empty(){write(&j)?;cleanup()?;}
   j.phase=Phase::Planned;j.equipment=None;write(&j)?;
   let (_,owned)=context()?;restored(Some(&j),&owned,&actors()?).map_err(str::to_owned)?;
  }
  if rewind_owned_snapshot()?!=before{return Err("Confirmed rewind cleanup changed selected permanent state".into());}
  worker::log("guest_rewind_commit_applied",json!({"action":action,"journal":rewind_journal()?,"selected_owned_state_preserved":true,"owned_state":before}));Ok(())
 }
 fn story_marker_number(text:&str,prefix:&str,suffix:&str)->Option<u8>{
  let number=text.strip_prefix(prefix)?.strip_suffix(suffix)?;
  if number.len()!=3 || !number.bytes().all(|byte|byte.is_ascii_digit()){return None;}
  number.parse().ok()
 }
 pub fn supported_mission()->bool{
  let mission=crate::routing::active_mission();
  mission==3 || (is_reinforcement_mission(mission) && crate::firene::active_chapter(mission))
 }
 pub fn restore_blocked()->bool{BLOCKED.load(Ordering::Acquire)||attempt_blocked()}
 pub fn attempt_blocked()->bool{ATTEMPT_BLOCKED.load(Ordering::Acquire)}
 pub fn save_loaded(){
  RETRY_CAPTURE.lock().unwrap().clear();
  ATTEMPT_BLOCKED.store(false,Ordering::Release);loaded();
 }
 pub fn active()->bool{ACTIVE.load(Ordering::Acquire)||FAB_ACTIVE.load(Ordering::Acquire)}
 pub fn reset_runtime(){FAB_ACTIVE.store(false,Ordering::Release);FAB_IDENTITIES.lock().unwrap().clear();INDICATORS_VALID.store(false,Ordering::Release);loot::reset();ACTIVE.store(false,Ordering::Release);BLOCKED.store(false,Ordering::Release);ATTEMPT_BLOCKED.store(false,Ordering::Release);}
 fn read(run:&Run)->Result<Option<Journal>,String>{
  read_at(run,KEY)
 }
 fn read_at(run:&Run,key:&str)->Result<Option<Journal>,String>{
  let v=GameUserData::get_instance().get_variable();if !v.is_exist(key){return Ok(None);}
  let s=v.get_string(key);if s.is_null(){return Err("Guest probe journal missing; stop without saving".into());}
  let j=Journal::parse(&s.to_string(),&run.binding.key()).map_err(str::to_owned)?;
  if (key==FAB_KEY)!=(j.plan.schema==6){return Err("Guest journal kind mismatch".into());}
  use engage::app::chapterdata::IChapterDataMethods;
  let user=GameUserData::get_instance();let chapter=user.get_chapter();
  if matches!(user.get_sequence().value,2|3) && !chapter.is_null()
   && chapter.get_cid().to_string()!=engage_ap_campaign_core::mission::chapter_id(j.plan.mission()) {
   // Routes without a wave can retain the closed journal from an earlier map.
   if j.phase==Phase::Closed{return Ok(None);}
   return Err("Reinforcement journal belongs to another mission; reload without saving".into());
  }
  if key==FAB_KEY{remember_fabrications(&j);}else{remember_indicators(&j);}Ok(Some(j))
 }
 fn write(j:&Journal)->Result<(),String>{
  let key=if j.plan.schema==6{FAB_KEY}else{KEY};
  worker::log("guest_journal_write_enter",json!({"phase":j.phase,"mission":j.plan.mission()}));
  let v=GameUserData::get_instance().get_variable();let body=j.encode().map_err(str::to_owned)?;
  let exists=v.is_exist(key);let old=if exists{let value=v.get_string(key);if value.is_null(){return Err("Guest journal old value unreadable".into());}Some(value.to_string())}else{None};
  engage_ap_campaign_core::guests::history_write_safe(old.as_deref(),&body).map_err(str::to_owned)?;
  worker::log("guest_journal_native_write_before",json!({"phase":j.phase,"previous_bytes":old.as_ref().map(String::len),"next_bytes":body.len(),"wire":"APGZ2","rewind_membership_unchanged":true}));
  if exists{v.set_string(key,body.as_str());}else if !v.entry_2(key,body.as_str()){return Err("Guest probe journal write failed".into());}
  worker::log("guest_journal_native_write_after",json!({"phase":j.phase,"bytes":body.len()}));
  let got=v.get_string(key);if got.is_null()||got.to_string()!=body{return Err("Guest probe journal readback failed; stop without saving".into());}
  if key==FAB_KEY{remember_fabrications(j);return Ok(());}
  INDICATORS_VALID.store(j.phase==Phase::Active,Ordering::Release);
  remember_indicators(j);ACTIVE.store(matches!(j.phase,Phase::Spawning|Phase::Active|Phase::Cleaning),Ordering::Release);Ok(())
 }
 fn context()->Result<(Run,BTreeSet<String>),String>{
  let (r,s)=crate::general_grants::mission_snapshot(false)?;
  let owned=s.ownership(&r).map_err(str::to_owned)?.characters;
  Ok((r,owned))
 }
 fn units()->Result<Vec<Unit>,String>{let p=UnitPool::s_units();if p.is_null(){return Err("Guest probe unit pool unavailable".into());}Ok(p.iter().filter(|u|!u.is_null()).collect())}
 fn pid(u:Unit)->Option<String>{if u.is_null(){return None;}let p=u.get_person();if p.is_null()||p.get_pid().is_null(){None}else{Some(p.get_pid().to_string())}}
 fn actors()->Result<Vec<Actor>,String>{
  let mut rows=all_actors()?;
  if FAB_ACTIVE.load(Ordering::Acquire){
   let ids=FAB_IDENTITIES.lock().unwrap();
   rows.retain(|a|!a.guest || !ids.iter().any(|(id,_)|id==&a.pid));
  }
  Ok(rows)
 }
 fn all_actors()->Result<Vec<Actor>,String>{Ok(units()?.into_iter().filter_map(|u|Some(Actor{index:u.get_index(),pid:pid(u)?,class:if u.get_job().is_null(){String::new()}else{u.get_job().get_jid().to_string()},force:u.get_force_type().value,guest:u.check_status(Unit_Status::dispos_guset())})).collect())}
 pub(crate) fn equipment_row(owner:String,slot:i32,item:UnitItem)->Option<Equipment>{
  if item.is_null()||item.m_index()==0{return None;}
  let engrave=item.m_engrave();
  Some(Equipment{owner,slot,catalogue_index:item.m_index(),uses:item.m_endurance(),refine:item.m_refine_level(),flags:item.m_flags().value,consumable:!item.m_item().is_null()&&(item.m_item().get_iid().to_string()=="IID_傷薬"||(cfg!(feature="guest-waves")&&item.m_item().get_kind().value==7)),
   engrave:if engrave.is_null(){None}else{Some(engrave.get_gid().to_string())}})
 }
 fn equipment_owner(u:Unit)->String{
  if cfg!(feature="guest-waves")&&u.check_status(Unit_Status::dispos_guset()){
   if let Some(id)=pid(u){return format!("guest:{id}");}
  }
  format!("unit:{}",u.get_index())
 }
 fn equipment_snapshot()->Result<Vec<Equipment>,String>{
  let mut rows=vec![];
  for u in units()?{if u.get_force_type().value==7{continue;}
   for slot in 0..8{if let Some(r)=equipment_row(equipment_owner(u),slot,u.get_item(slot)){rows.push(r);}}
  }
  if !Transporter::class().raw().static_fields.is_null(){let convoy=Transporter::s_data();if !convoy.is_null(){
   for (slot,row) in convoy.iter().enumerate(){if !row.is_null(){if let Some(r)=equipment_row("convoy".into(),slot as i32,row.m_unit_item()){rows.push(r);}}}
  }}
  rows.sort_by(|a,b|(&a.owner,a.slot).cmp(&(&b.owner,b.slot)));Ok(rows)
 }
 fn owned_snapshot(owned:&BTreeSet<String>)->Result<serde_json::Value,String>{
  let mut rows=units()?.into_iter().filter_map(|u|{
   let id=pid(u)?;if !owned.contains(&id)||u.get_force_type().value==7{return None;}
   Some(json!({"pid":id,"index":u.get_index(),"force":u.get_force_type().value,"x":u.get_x(),"z":u.get_z(),"on_map":u.is_on_map(),"hp":u.get_hp(),"level":u.get_level(),"exp":u.get_exp(),"sp":u.get_skill_point(),
    "capabilities":(0..11).map(|i|u.get_capability(i,false)).collect::<Vec<_>>(),
    "items":(0..8).filter_map(|n|{let item=u.get_item(n);if item.is_null()||item.m_index()==0{None}else{Some(json!({"id":item.m_index(),"uses":item.m_endurance()}))}}).collect::<Vec<_>>()}))
  }).collect::<Vec<_>>();
  rows.sort_by_key(|v|v["pid"].as_str().unwrap_or("").to_owned());Ok(json!(rows))
 }
 // Compare persistent ownership state separately from permitted reserve placement.
 fn skills(s:SkillArray)->Option<Vec<u32>>{if s.is_null()||s.m_list().is_null(){None}else{Some(s.m_list().iter().map(|e|e.value).collect())}}
 fn owned_invariants(owned:&BTreeSet<String>)->Result<serde_json::Value,String>{
  let mut rows=units()?.into_iter().filter_map(|u|{
   let id=pid(u)?;if !owned.contains(&id)||u.get_force_type().value==7{return None;}
   let god=u.get_god_unit();
   Some(json!({"pid":id,"index":u.get_index(),"class":u.get_job().get_jid().to_string(),"guest":u.check_status(Unit_Status::dispos_guset()),
    "hp":u.get_hp(),"level":u.get_level(),"internal":u.get_internal_level(),"exp":u.get_exp(),"sp":u.get_skill_point(),
    "base":(0..11).map(|i|u.get_base_capability().get(i)).collect::<Vec<_>>(),
    "selected":u.m_selected_weapon_mask().m_value(),"aptitude":u.m_aptitude().m_value(),
    "private_skills":skills(u.get_private_skill()),"equipped_skills":skills(u.get_equip_skill_2()),"skill_pool":skills(u.get_equip_skill_pool()),
    "class_skill":if u.get_learned_job_skill().is_null(){None}else{Some(u.get_learned_job_skill().get_sid().to_string())},
    "emblem":if god.is_null(){None}else{Some(json!({"gid":god.get_actual_gid().to_string(),"bond":god.get_level(u),"parent":pid(god.get_parent())}))},
    "equipment":(0..8).filter_map(|slot|equipment_row(format!("unit:{}",u.get_index()),slot,u.get_item(slot))).collect::<Vec<_>>()}))
  }).collect::<Vec<_>>();rows.sort_by_key(|r|r["pid"].as_str().unwrap_or("").to_owned());Ok(json!(rows))
 }
 fn battle()->Result<(),String>{
  let u=GameUserData::get_instance();
  if u.is_null()||!supported_mission()||u.get_sequence().value!=3{return Err("Reinforcement allocation requires a supported AP battle".into());}Ok(())
 }

 fn wave_deployed(run:&Run,owned:&BTreeSet<String>,pool:&[Unit])->Result<BTreeSet<String>,String>{
  let baseline=crate::mission_exit::launch_roster(run,crate::routing::active_mission())?;
  Ok(pool.iter().filter_map(|u|{
   let id=pid(*u)?;
   let deployed=match u.get_force_type().value{
    0=>true,
    4=>baseline.as_ref().is_none_or(|b|b.living.contains(&id)),
    _=>false,
   };
   (deployed && owned.contains(&id)).then_some(id)
  }).collect())
 }
 fn preview(replace_planned:bool)->Result<(),String>{
  battle()?;let (run,owned)=context()?;
  if let Some(j)=read(&run)?{if j.phase!=Phase::Closed&&!(replace_planned&&j.phase==Phase::Planned){worker::log("guest_probe_plan",json!({"journal":j}));ui::notice("Guest plan captured; use Spawn only before acting");return Ok(());}}
  let occupied=actors()?.iter().filter(|a|a.force!=7).map(|a|a.pid.clone()).collect();
  
  let plan={
   // Opening Chapter 3 has a fixed seeded four-unit formation, no sortie picker.
   // Include casualties so a fallen starter can never become a reinforcement.
   let pool=units()?;
   let mut deployed=if crate::routing::active_mission()==3{run.binding.contract.starting_characters.iter().cloned().collect::<BTreeSet<_>>()}else{BTreeSet::new()};
   deployed.extend(wave_deployed(&run,&owned,&pool)?);
   let mut eligible=BTreeSet::new();
   for u in &pool{if u.get_force_type().value!=3||u.is_on_map()||u.is_dead()||u.check_status(Unit_Status::dispos_guset()){continue;}
    if crate::routing::active_mission()==6&&(u.get_job().is_null()||u.get_job().get_jid().to_string()!=engage_ap_campaign_core::catalogue::CHAPTER6_THIEF){continue;}
    if let Some(id)=pid(*u){if owned.contains(&id)&&!deployed.contains(&id)&&pool.iter().filter(|other|other.get_force_type().value!=7&&pid(**other).as_deref()==Some(id.as_str())).count()==1{eligible.insert(id);}}
   }
   
   let free=UnitPool::get_count(1u32<<7).max(0) as usize;
   let mission=crate::routing::active_mission();
   // The journal also excludes dead starters from reserve selection. They do
   // not take an additional battlefield slot when a living reserve starts.
   let formation=if mission==3 { crate::production_deployment::chapter3_formation() } else { None };
   let capacity=wave_capacity(mission,deployed.len()).unwrap_or_else(||{
    let slots=formation.as_ref().map_or(deployed.len(),Vec::len);
    chapter3_capacity(slots,3)
   });
   let plan=if !authored_slots(mission).is_empty(){
    Plan::authored_wave(&run.binding,&owned,&occupied,&deployed,&eligible,free,mission)
   }else{
    Plan::backfill(&run.binding,&owned,&occupied,&deployed,&eligible,capacity,free)
   }.map_err(str::to_owned)?;
   if mission==6&&plan.wave_len()!=1{return Err("Chapter 6 requires one eligible support unit".into());}
   worker::log("guest_production_selection",json!({"opening_formation":formation,"deployed":deployed,"eligible_reserves":eligible,"mission":mission,"roster_ceiling":wave_roster_ceiling(mission),"capacity":capacity,"free_pool":free,"count":plan.guests.len(),"reserves":plan.reserves,"bow_selected":plan.guests.iter().any(bow_user),"schema":plan.schema}));plan
  };
  
  let j=Journal{plan,phase:Phase::Planned,equipment:None};
  write(&j)?;worker::log("guest_probe_plan",json!({"journal":j,"mission":j.plan.mission(),"production_selection":cfg!(feature="guest-waves")}));Ok(())
 }
 
 fn arrival_rows(plan:&Plan)->Result<Vec<DisposData>,String>{
  if plan.mission()==3{
   let table=DisposData::try_get("Filene".into());if table.is_null(){return Err("Native Filene arrival metadata unavailable".into());}
   let rows=table.base().base().iter().filter(|r|!r.is_null()).collect::<Vec<_>>();
   let source=rows.iter().map(|r|ArrivalSource{pid:if r.get_pid().is_null(){String::new()}else{r.get_pid().to_string()},force:r.get_force_type().value}).collect::<Vec<_>>();
   worker::log("guest_wave_source_rows",json!({"rows":source,"mission":3}));
   let indices=filene_sources(&source).map_err(str::to_owned)?;return Ok(indices.into_iter().map(|i|rows[i]).collect());
  }
  let slots=authored_slots(plan.mission());
  if slots.is_empty(){return Err("Unknown Firene reinforcement layout".into());}
  let mut rows=Vec::new();
  for slot in slots{
   let table=DisposData::try_get(slot.group.into());if table.is_null(){return Err("Firene arrival group missing".into());}
   let found=table.base().base().iter().filter(|r|!r.is_null()&&!r.get_pid().is_null()&&r.get_pid().to_string()==slot.pid).collect::<Vec<_>>();
   if found.len()!=1{return Err("Firene arrival source missing or duplicated".into());}let source=found[0];
   let person=StructData_1::<PersonData>::try_get(slot.pid.into());
   if source.get_force_type().value!=2||[source.get_dispos_x(),source.get_dispos_y()]!=slot.source||source.get_level_n()!=0||source.get_level_h()!=0||source.get_level_l()!=0||person.is_null()||person.get_level()!=slot.level||i16::from(person.get_internal_level())!=i16::from(slot.internal_level){return Err("Authored arrival metadata differs; stop without saving".into());}
   rows.push(source);
  }
  worker::log("guest_wave_source_rows",json!({"mission":plan.mission(),"levels":slots.iter().map(|s|s.level).collect::<Vec<_>>(),"destinations":slots.iter().map(|s|s.destination).collect::<Vec<_>>(),"authored_rows_unchanged":true}));Ok(rows)
 }
 
 fn resolve_arrival(plan:&Plan,source:DisposData,slot_index:usize,u:Unit)->Result<(i32,i32,DisposData_Directions),String>{
  use engage::system::object::{Object,IObjectMethods};
  // Keep temporary managed objects on this synchronous stack, referenced by
  // ActualData during calculation; never retain clones in an unmanaged Vec.
  let slot=authored_slots(plan.mission()).get(slot_index);
  let row=if let Some(slot)=slot.filter(|s|s.source!=s.destination){
   let object=unsafe{source.cast::<Object>()}.memberwise_clone();let row=unsafe{object.cast::<DisposData>()};
   if row.is_null()||row.as_instance().as_ptr()==source.as_instance().as_ptr(){return Err("Firene arrival position clone failed".into());}
   row.set_dispos_x(slot.destination[0]);row.set_dispos_y(slot.destination[1]);row
  }else{source};
  let actual=MapDispos_ActualData::new(row,row);
  let requested=(row.get_dispos_x() as i32,row.get_dispos_y() as i32);let (ok,x,z)=actual.calc_dispos_xz(u);
  worker::log("guest_wave_position_resolved",json!({"pid":pid(u),"mission":plan.mission(),"slot":slot_index,"requested":requested,"resolved":[x,z],"success":ok,"native_resolver":"MapDispos.ActualData.CalcDisposXZ"}));
  if slot.is_some_and(|slot|[source.get_dispos_x(),source.get_dispos_y()]!=slot.source){return Err("Shared arrival metadata changed; close without saving".into());}
  if !ok||x<0||z<0||units()?.iter().any(|other|other.is_on_map()&&other.get_x()==x&&other.get_z()==z){return Err("Native reinforcement arrival has no verified free destination; close without saving".into());}
  Ok((x,z,actual.get_dispos_dir()))
 }
 fn spawn()->Result<(),String>{
  if restore_blocked(){return Err("Guest recovery is blocked; reload the saved attempt".into());}
  battle()?;let (run,owned)=context()?;let mut j=read(&run)?.ok_or("Preview guests first")?;
  j.plan.validate_mission(crate::routing::active_mission()).map_err(str::to_owned)?;
  if j.phase!=Phase::Planned{return Err("Guest probe already attempted; clean up instead of respawning".into());}
  let before=actors()?;
  let pool=units()?;
  
  if !authored_slots(j.plan.mission()).is_empty(){
   let selected=wave_deployed(&run,&owned,&pool)?;
   if selected!=j.plan.deployed{
    restored(None,&owned,&before).map_err(str::to_owned)?;
    preview(true)?;
    j=read(&run)?.ok_or("Replanned guest journal missing")?;
    worker::log("guest_wave_replanned_for_sortie",json!({"mission":j.plan.mission(),"deployed":j.plan.deployed}));
   }
  }
  
  restored(Some(&j),&owned,&before).map_err(str::to_owned)?;
  if j.plan.wave_len()==0{j.phase=Phase::Closed;write(&j)?;worker::log("guest_wave_no_capacity_or_candidates",json!({"schema":j.plan.schema}));return Ok(());}
  let preserved=owned_snapshot(&owned)?;
  let invariant=owned_invariants(&owned)?;
  let reserve_indices=resolve_reserves(&j.plan,&owned,&before).map_err(str::to_owned)?;
  if pool.iter().any(|u|reserve_indices.contains(&u.get_index())&&(u.get_force_type().value!=3||u.is_on_map()||u.is_dead())){return Err("Pinned reserve is not an eligible undeployed record; stop without saving".into());}
  if j.plan.guests.iter().any(|g|owned.contains(&g.pid)||before.iter().any(|a|a.force!=7&&a.pid==g.pid)){return Err("Guest candidate is already present/owned; stop".into());}
  
  // Use original Filene placement metadata and native collision/terrain search.
  // Never rewrite authored rows or displace an existing player/enemy unit.
  
  let arrival_rows=arrival_rows(&j.plan)?;
  if arrival_rows.len() < j.plan.wave_len() {
   return Err("Guest wave lacks authored arrival rows".into());
  }
  if UnitPool::get_count(1u32<<7)<j.plan.guests.len() as i32{return Err("Guest wave lacks free unit slots".into());}
  for g in &j.plan.guests{
   if StructData_1::<PersonData>::try_get(g.pid.as_str().into()).is_null()||StructData_1::<JobData>::try_get(g.class.as_str().into()).is_null(){return Err("Guest metadata unavailable".into());}
  }
  ATTEMPT_BLOCKED.store(true,Ordering::Release);
  j.phase=Phase::Spawning;write(&j)?;
  for (n,g) in j.plan.guests.iter().enumerate(){
   let u=UnitPool::get_first(1u32<<7,0);if u.is_null(){return Err("Guest allocation unavailable; clean up and stop".into());}
   u.create(StructData_1::<PersonData>::try_get(g.pid.as_str().into()),StructData_1::<JobData>::try_get(g.class.as_str().into()),g.displayed_level as i32,Random_2::get_game());
   // Native DisposData guest bit maps to this status. UnitDelete uses it to
   // return player guests to force Empty rather than retaining a party record.
   u.set_status(Unit_Status::dispos_guset());
   crate::general_grants::configure_guest_probe(u,g)?;
   u.set_skill_point(0);if u.get_skill_point()!=0{return Err("Guest SP initialization unverified; close without saving".into());}
   u.set_status(Unit_Status::dispos_guset());
   
   let (x,z,direction)=resolve_arrival(&j.plan,arrival_rows[n],n,u)?;
   
   MapDispos::setup_unit(u,x,z,Force_Type::player(),direction);
   {
    // SetupUnit creates the actor object, but the usual ProcDispos.Load phase
    // separately starts UnitActor.LoadAsync. Request the native reload flag;
    // PreTick will perform that load with its own standard conditions.
    if u.get_actor().is_null(){u.try_create_actor();}
    if u.get_actor().is_null(){return Err("Guest actor object unavailable; close without saving".into());}
    u.reload_actor();
    worker::log("guest_wave_actor_load_requested",json!({"pid":g.pid,"index":u.get_index(),"actor_exists":true,"native_path":"Unit.ReloadActor -> UnitActor.PreTick -> LoadAsync"}));
   }

   if !u.is_on_map()||u.get_force_type().value!=0||pid(u).as_deref()!=Some(g.pid.as_str()){return Err("Guest placement unverified; clean up and stop".into());}
   #[cfg(feature="battle-recovery-fixture")]
   crate::battle_recovery_fixture::guest_placed(n+1)?;
  }
  // Guests must leave every permanent record untouched before reserve placement.
  if owned_snapshot(&owned)?!=preserved||owned_invariants(&owned)?!=invariant{return Err("Guest spawn changed permanent-party readback; stop without saving".into());}
  
  for (n,index) in reserve_indices.iter().enumerate(){
   let u=*pool.iter().find(|u|u.get_index()==*index).ok_or("Reserve record disappeared")?;
   let slot=j.plan.guests.len()+n;let (x,z,direction)=resolve_arrival(&j.plan,arrival_rows[slot],slot,u)?;
   MapDispos::setup_unit(u,x,z,Force_Type::player(),direction);
   if u.get_actor().is_null(){u.try_create_actor();}
   if u.get_actor().is_null()||!u.is_on_map()||u.get_force_type().value!=0||u.check_status(Unit_Status::dispos_guset()){return Err("Reserve placement unverified; close without saving".into());}
   u.reload_actor();
   worker::log("owned_reserve_arrived",json!({"pid":pid(u),"index":index,"x":x,"z":z,"reused_record":true}));
  }
  if owned_invariants(&owned)?!=invariant{return Err("Reserve arrival changed permanent stats, equipment, skills or Emblem; close without saving".into());}
  // Nonselected owned units must not move either.
  let after=owned_snapshot(&owned)?;
  let unchanged=|v:&serde_json::Value|v.as_array().unwrap().iter().filter(|r|!reserve_indices.contains(&(r["index"].as_i64().unwrap_or(-1) as i32))).cloned().collect::<Vec<_>>();
  if unchanged(&preserved)!=unchanged(&after){return Err("Reserve arrival moved another permanent unit; close without saving".into());}
  worker::log("owned_reserve_preservation_verified",json!({"before":invariant,"after":owned_invariants(&owned)?,"reserves":j.plan.reserves}));
  // The loan guard compares guest owners only. Enemy/permanent inventories
  // do not belong in its saved baseline or the rewind command payload.
  let mut baseline=equipment_snapshot()?;
  baseline.retain(|e|j.plan.guests.iter().any(|g|e.owner==format!("guest:{}",g.pid)));
  j.equipment=Some(baseline);j.phase=Phase::Active;write(&j)?;
  ATTEMPT_BLOCKED.store(false,Ordering::Release);
  let actor_details = match actors() {
   Ok(actors) => actors.iter()
    .filter(|a|j.plan.guests.iter().any(|g|g.pid==a.pid))
    .map(|a|json!({"pid":a.pid,"index":a.index,"force":a.force,"guest":a.guest}))
    .collect::<Vec<_>>(),
   Err(error) => {
    worker::log("guest_spawn_actor_trace_unavailable",json!({"error":error}));
    Vec::new()
   }
  };
  worker::log("guest_probe_spawned",json!({"journal":j,"actors":actor_details}));
  if cfg!(feature="guest-waves"){ui::notice(if j.plan.guests.is_empty(){"Owned reserves arrived. Existing equipment and progression retained."}else if j.plan.reserves.is_empty(){"Temporary reinforcements arrived. Loan equipment: no trading or Emblems."}else{"Reinforcements arrived: purple temporary allies and blue owned reserves."});}
  else{ui::notice("Guests spawned: capture Battle status, then Clean up. No play, trade or save in this first probe.");}Ok(())
 }
 pub fn finish_fabrication_victory()->Result<(),String>{
  if FAB_ACTIVE.load(Ordering::Acquire){return cleanup_at(FAB_KEY);}
  // Old Chapter 5 battle saves used the original reinforcement journal.
  if crate::routing::active_mission()==5 {return cleanup_at(KEY);}
  Ok(())
 }
 fn cleanup()->Result<(),String>{cleanup_at(KEY)}
 fn cleanup_at(key:&str)->Result<(),String>{
  if loot::failed()||restore_blocked(){return Err("Guest recovery blocked; reload without saving".into());}
  let (run,owned)=context()?;let Some(mut j)=read_at(&run,key)? else{return Ok(())};
  if j.phase==Phase::Closed{return Ok(());}
  worker::log("guest_cleanup_journal_read",json!({"phase":j.phase}));
  let pool_actors=all_actors()?;resolve_reserves(&j.plan,&owned,&pool_actors).map_err(str::to_owned)?;
  let indices=resolve_cleanup(&j.plan,&owned,&pool_actors).map_err(str::to_owned)?;
  worker::log("guest_cleanup_identities_resolved",json!({"indices":indices}));
  let preserved=owned_snapshot(&owned)?;
  let invariant=owned_invariants(&owned)?;
  worker::log("guest_cleanup_owned_captured",json!({}));
  // Catalogue indices repeat for identical ordinary items. Compare the complete
  // post-spawn slot/attribute baseline; this diagnostic permits no inventory use.
  let current=units()?;
  if j.phase!=Phase::Planned{let expected=j.equipment.as_ref().ok_or("Guest equipment baseline unavailable; close without saving")?;
   let now=equipment_snapshot()?;
   if cfg!(feature="guest-waves"){
    let owners=j.plan.guests.iter().map(|g|format!("guest:{}",g.pid)).collect();
    check_wave_equipment(expected,&now,&owners).map_err(str::to_owned)?;
   }else{check_equipment(expected,&now).map_err(str::to_owned)?;}

  }
  worker::log("guest_cleanup_equipment_verified",json!({}));
  for index in &indices{let u=current.iter().find(|u|u.get_index()==*index).ok_or("Guest cleanup identity changed")?;
   if !u.get_god_unit().is_null(){return Err("Guest has an Emblem attached; detach before cleanup".into());}
  }
  ATTEMPT_BLOCKED.store(true,Ordering::Release);
  j.phase=Phase::Cleaning;write(&j)?;
  if cfg!(feature="guest-waves"){worker::log("guest_wave_cleanup_before",json!({"guests":current.iter().filter(|u|indices.contains(&u.get_index())).map(|u|json!({"pid":pid(*u),"index":u.get_index(),"force":u.get_force_type().value,"hp":u.get_hp(),"level":u.get_level(),"exp":u.get_exp(),"sp":u.get_skill_point(),"can_grow":u.can_grow(),"dead":u.is_dead()})).collect::<Vec<_>>(),"equipment":equipment_snapshot()?}));}
  for index in &indices{let u=*current.iter().find(|u|u.get_index()==*index).unwrap();
   // Dispose only a verified guest's isolated kit; no convoy or owned-unit
   // items are touched. Empty-pool actors must not retain loan progression.
   for slot in 0..8{let item=u.get_item(slot);if !item.is_null()&&item.m_index()!=0{item.dispose();}}
   u.item_close_up();u.set_exp(0);u.set_skill_point(0);
   if (0..8).any(|slot|{let item=u.get_item(slot);!item.is_null()&&item.m_index()!=0})||u.get_exp()!=0||u.get_skill_point()!=0{return Err("Guest loan/progression disposal unverified; close without saving".into());}
   worker::log("guest_cleanup_actor_before",json!({"index":index}));
   u.delete_actor();u.transfer(Force_Type::empty(),true);
   worker::log("guest_cleanup_actor_after",json!({"index":index}));
  }
  if !resolve_cleanup(&j.plan,&owned,&all_actors()?).map_err(str::to_owned)?.is_empty(){return Err("Guest cleanup unverified; stop without saving".into());}
  if owned_snapshot(&owned)?!=preserved||owned_invariants(&owned)?!=invariant{return Err("Guest cleanup changed permanent-party readback; stop without saving".into());}
  j.phase=Phase::Closed;write(&j)?;
  ATTEMPT_BLOCKED.store(false,Ordering::Release);
  worker::log("guest_probe_cleaned",json!({"removed_indices":indices,"owned_roster_untouched":true,"loan_kits_disposed":true,"guest_exp_sp_discarded":true,"reserves_retained":j.plan.reserves,"owned_state":invariant}));ui::notice("Guest cleanup verified; original party retained");Ok(())
 }

 pub fn loaded(){
  INDICATORS_VALID.store(false,Ordering::Release);
  
  FAB_ACTIVE.store(false,Ordering::Release);
  ACTIVE.store(false,Ordering::Release);BLOCKED.store(false,Ordering::Release);
  let user=GameUserData::get_instance();if user.is_null(){return;}
  let vars=user.get_variable();if vars.is_null(){return;}
  {
   use engage::app::chapterdata::IChapterDataMethods;
   let chapter=user.get_chapter();
   if vars.is_exist(FAB_KEY) {
    let result=(||->Result<(),String>{
     let (run,owned)=context()?;
     let j=read_at(&run,FAB_KEY)?.ok_or("Fabrication journal missing")?;
     let indices=resolve_cleanup(&j.plan,&owned,&all_actors()?).map_err(str::to_owned)?;
     if j.phase==Phase::Closed && indices.is_empty(){return Ok(());}
     if j.phase!=Phase::Active || indices.len()!=j.plan.guests.len(){return Err("Incomplete Fabrication roster; reload without saving".into());}
     let owners=j.plan.guests.iter().map(|g|format!("guest:{}",g.pid)).collect();
     check_wave_equipment(j.equipment.as_ref().ok_or("Fabrication kit baseline missing")?,&equipment_snapshot()?,&owners).map_err(str::to_owned)
    })();
    if let Err(e)=result{BLOCKED.store(true,Ordering::Release);ui::delivery_blocked(&e);return;}
   }
   if !vars.is_exist(KEY){
    // Unrelated saves and ordinary pre-arrival saves need no AP guest context.
    if !vars.is_exist("G_APCampaignLedger")||chapter.is_null()||!story_marker_number(&chapter.get_cid().to_string(), "CID_M", "").is_some_and(is_reinforcement_mission)||!matches!(user.get_sequence().value,2|3){return;}
    let suspect=actors().ok().is_some_and(|a|a.iter().any(|a|(a.guest&&a.force!=7||matches!(a.force,0|3)&&!crate::ownership::owns_character(&a.pid))&&engage_ap_campaign_core::catalogue::catalogue().playable().any(|c|c.id==a.pid)));
    if !suspect{return;}
   }
   let result=(||->Result<RestoreState,String>{
    let (run,owned)=context()?;let j=read(&run)?;let state=restored(j.as_ref(),&owned,&actors()?).map_err(str::to_owned)?;
    if let Some(j)=&j{if state==RestoreState::Active{
     let owners=j.plan.guests.iter().map(|g|format!("guest:{}",g.pid)).collect();
     check_wave_equipment(j.equipment.as_ref().ok_or("Guest equipment baseline missing")?,&equipment_snapshot()?,&owners).map_err(str::to_owned)?;
    }}Ok(state)
   })();
   match result{Ok(state)=>{INDICATORS_VALID.store(state==RestoreState::Active,Ordering::Release);ACTIVE.store(state==RestoreState::Active,Ordering::Release);worker::log("guest_restore_validated",json!({"state":state,"sequence":user.get_sequence().value}));},Err(e)=>{
    ACTIVE.store(true,Ordering::Release);BLOCKED.store(true,Ordering::Release);worker::log("guest_journal_load_blocked",json!({"reason":e}));ui::delivery_blocked(&e);
   }}return;
  }
  
 }
 pub fn before_transition(destination:i32)->bool{
  {
   let relevant=supported_mission()||active();
   let pending=if relevant{GameUserRestartData::get_target().value}else{-1};
   if relevant{worker::log("guest_root_transition_enter",json!({"destination":destination,"pending_restart_target":pending,"snapshot":checkpoint_snapshot()}));}
   let user=GameUserData::get_instance();
   if relevant&&!user.is_null(){
    if let Ok(pool)=actors(){if title_discarded(destination,user.get_sequence().value,pending,&pool){
     reset_runtime();
     worker::log("guest_title_attempt_discarded",json!({"destination":destination,"sequence":user.get_sequence().value,"pending_restart_target":pending,"live_guest_count":0,"journal_unchanged":true,"native_teardown":true}));
     return true;
    }}
   }
   if attempt_blocked(){return matches!(destination,2|17..=23);}
   if defer_restore_validation(destination,pending){
    if relevant{worker::log("guest_restore_validation_deferred",json!({"destination":destination,"pending_restart_target":pending,"until":"SaveLoaded or native checkpoint Load completion"}));}
    return true;
   }
  }
  
  {
   if loot::failed(){ui::delivery_blocked("Guest loot recovery requires loading the saved attempt without saving");return false;}
   loaded();if BLOCKED.load(Ordering::Acquire){return matches!(destination,17..=23);}
   if active(){let decision=transition(destination);worker::log("guest_root_transition_policy",json!({"destination":destination,"decision":decision}));
    match decision{Transition::Preserve=>return true,Transition::Refuse=>{ui::delivery_blocked("Unknown transition with active guests; close without saving");return false;},Transition::Cleanup=>{}}
   }
  }
  if !active(){return true;}match cleanup_at(FAB_KEY).and_then(|_|cleanup()){Ok(())=>true,Err(e)=>{ui::delivery_blocked(&format!("Guest cleanup stopped transition: {e}; close without saving"));false}}
 }
 #[cfg(feature="battle-recovery-fixture")]
 pub fn qualification_snapshot()->Result<serde_json::Value,String>{
  let (run,owned)=context()?;
  let user=GameUserData::get_instance();let vars=user.get_variable();
  let keys=["G_APCampaignLedger","G_APFreshStartV1","G_APMissionContext","G_APMissionRewardsV1","G_APShopPendingV1","G_APRetryRewardsV1"];
  let protected=keys.iter().map(|key|{
   let body=if vars.is_exist(*key){let value=vars.get_string(*key);if value.is_null(){None}else{Some(value.to_string())}}else{None};
   json!({"key":key,"value":body})
  }).collect::<Vec<_>>();
  let mut inventories=std::collections::BTreeMap::new();
  for u in units()?{if let Some(id)=pid(u){if owned.contains(&id){inventories.insert(id,crate::battle_recovery_fixture::digest(&crate::native_inventory_snapshot::unit_bytes(u.m_item_list())?));}}}
  Ok(json!({"mission":crate::routing::active_mission(),"sequence":user.get_sequence().value,"gold":user.get_gold(),"protected":protected,
   "owned":owned_invariants(&owned)?,"placement":owned_snapshot(&owned)?,"inventories":inventories,
   "convoy":crate::battle_recovery_fixture::digest(&crate::native_inventory_snapshot::convoy_bytes()?),"equipment":equipment_snapshot()?,
   "journal":read(&run)?,"actors":actors()?.iter().filter(|a|a.force!=7).map(|a|json!({"pid":a.pid,"index":a.index,"class":a.class,"force":a.force,"guest":a.guest})).collect::<Vec<_>>() }))
 }
 
 fn checkpoint_snapshot()->serde_json::Value{
  let user=GameUserData::get_instance();
  if user.is_null(){return json!({"user":false});}
  let vars=user.get_variable();let body=if vars.is_null()||!vars.is_exist(KEY){None}else{let s=vars.get_string(KEY);if s.is_null(){None}else{Some(s.to_string())}};
  json!({"journal":body,"actors":actors().ok().map(|a|a.into_iter().filter(|a|a.guest&&a.force!=7).map(|a|json!({"pid":a.pid,"index":a.index,"class":a.class,"force":a.force})).collect::<Vec<_>>()),"sequence":user.get_sequence().value})
 }
 
 fn after_native_retry(target:i32,completed:bool)->Result<(),String>{
  use engage::app::chapterdata::IChapterDataMethods;
  let user=GameUserData::get_instance();if user.is_null(){return Err("Retry user data unavailable".into());}let chapter=user.get_chapter();
  let (run,owned)=context()?;let mut j=read(&run)?;let pool=actors()?;
  let mission=crate::routing::active_mission();
  let retry=RetryContext{success:true,target,completed,mission,sequence:user.get_sequence().value};
  let prior_dead=if j.is_some() && target==1 && !completed && retry.sequence==2 && !chapter.is_null()
    && chapter.get_cid().to_string()==engage_ap_campaign_core::mission::chapter_id(mission) {
   crate::mission_exit::launch_roster(&run,mission)?.map(|b|owned.difference(&b.living).cloned().collect()).unwrap_or_default()
  }else{BTreeSet::new()};
  let action=retry_after_casualties(j.as_ref(),&owned,&pool,retry,&prior_dead).map_err(str::to_owned)?;
  if action==RetryAction::Rearm{
   let preserved=owned_snapshot(&owned)?;
   let vars=user.get_variable();
   let keys=["G_APCampaignLedger","G_APFreshStartV1","G_APMissionContext","G_APMissionRewardsV1"];
   let snapshot_protected=||->Result<Vec<Option<String>>,String>{keys.iter().map(|key|{
    if !vars.is_exist(*key){return Ok(None);}let value=vars.get_string(*key);
    if value.is_null(){return Err("Protected AP state is not readable; reload saved attempt".into());}Ok(Some(value.to_string()))
   }).collect()};
   let protected=snapshot_protected()?;
   let journal=j.as_mut().ok_or("Retry plan missing")?;
   journal.phase=Phase::Planned;journal.equipment=None;write(journal)?;
   let after=snapshot_protected()?;
   if protected!=after||owned_snapshot(&owned)?!=preserved{return Err("Guest rearm changed protected state; close without saving".into());}
   worker::log("guest_retry_wave_rearmed",json!({"target":target,"plan_retained":true,"guest_count":journal.plan.guests.len(),"guests":journal.plan.guests,"owned_roster_and_ap_state_unchanged":true}));
  }
  loaded();Ok(())
 }
 
 
 static RETRY_CAPTURE:std::sync::Mutex<crate::retry_capture_gate::Gate<crate::retry_retention::Before>>=std::sync::Mutex::new(crate::retry_capture_gate::Gate::new());
 
 
 fn retry_identity(mission:u8)->Result<crate::retry_capture_gate::Identity,String>{
  let (run,_)=crate::general_grants::mission_snapshot(false)?;
  let attempt=crate::mission_rewards::current_attempt(&run)?;
  if attempt.mission!=mission || attempt.completed {return Err("Retry attempt changed before authorization".into());}
  Ok(crate::retry_capture_gate::Identity{binding:run.binding.id(),attempt:attempt.id,mission})
 }
 
 pub fn prepare_retry_transition(destination:i32)->bool {
  let mission=crate::routing::active_mission();
  if destination!=12 || !crate::retry_retention::selected(mission) || GameUserRestartData::get_target().value!=1 || !GameUserRestartData::is_keep_level(){
   RETRY_CAPTURE.lock().unwrap().clear();return true;
  }
  // Normal confirmations already captured while the defeat screen was intact.
  // Other native entry points must capture before root teardown, never in Load.
  let result=(||->Result<(),String>{
   let identity=retry_identity(mission)?;
   if !RETRY_CAPTURE.lock().unwrap().matches(&identity){
    let image=capture_retry_retention(mission,"authorization")?.ok_or("Retry retention capture unavailable")?;
    RETRY_CAPTURE.lock().unwrap().authorize(identity,image);
   }
   Ok(())
  })();
  if let Err(error)=result{RETRY_CAPTURE.lock().unwrap().clear();retry_capture_refused(mission,"before_retry_transition",&error);return false;}
  worker::log("guest_retry_capture_authorized",json!({"mission":mission,"destination":destination}));true
 }
 
 fn capture_retry_retention(mission:u8,stage:&'static str)->Result<Option<crate::retry_retention::Before>,String>{
  #[cfg(feature="battle-recovery-fixture")]
  let _scope=crate::battle_recovery_fixture::capture_scope(stage);
  #[cfg(not(feature="battle-recovery-fixture"))]let _=stage;
  
  if crate::retry_retention::selected(mission) {
   return crate::retry_retention::capture(mission).map(Some);
  }
  Ok(None)
 }
 
 fn retry_capture_refused(mission:u8, stage:&str, error:&str){
  worker::log("ph11_retry_blocked",json!({"mission":mission,"stage":stage,"reason":error}));
  ui::delivery_blocked("Retry was cancelled because rewards could not be captured.");
 }
 
 #[skyline::hook(offset=0x251ddb0)]
 fn restart_data_load(target:i32,keep_level:bool,keep_achieve:bool,completed:bool,method:OptionalMethod)->bool{
  
  let mission = crate::routing::active_mission();
  
  let retention = if target == 1 && keep_level && keep_achieve && !completed && crate::retry_retention::selected(mission) {
   // Serialization must have succeeded before confirmation/root teardown.
   // Consume the immutable authorized image instead of recapturing here.
   let result=retry_identity(mission).and_then(|identity|RETRY_CAPTURE.lock().unwrap().take(&identity).map_err(str::to_owned));
   match result {
    Ok(image) => Some(image),
    Err(error) => {
     ACTIVE.store(true,Ordering::Release);ATTEMPT_BLOCKED.store(true,Ordering::Release);
     retry_capture_refused(mission, "missing_authorized_capture", &error);
     return false;
    }
   }
  } else {
   RETRY_CAPTURE.lock().unwrap().clear();None
  };
  
  crate::death_link::end_battle();
  
  if !completed { crate::mission_exit_audit::clear_victory(); }
  
  crate::mission_exit_audit::restart(mission, "before_checkpoint_restore", json!({
      "target":target, "keep_level":keep_level, "keep_achieve":keep_achieve, "completed":completed,
  }));
  let relevant=supported_mission()||active();
  if relevant{worker::log("guest_native_restart_before",json!({"target":target,"keep_level":keep_level,"keep_achieve":keep_achieve,"completed":completed,"snapshot":checkpoint_snapshot()}));}
  let success=call_original!(target,keep_level,keep_achieve,completed,method);
  
  if success { crate::retry_retention::reset(); }
  
  if success {
      crate::mission_exit_audit::restart(mission, "after_checkpoint_restore", json!({"target":target}));
      crate::mission_exit::checkpoint_restored(mission, target, completed);
  }
  
  if success {
      if let Some(image) = retention {
          let retained = crate::retry_retention::restore(mission, image);
          match retained {
              Ok(()) => crate::mission_exit_audit::restart(mission, "after_retry_retention", json!({"target":target})),
              Err(error) => {
                  ACTIVE.store(true, Ordering::Release);
                  ATTEMPT_BLOCKED.store(true, Ordering::Release);
                  worker::log("ph11_retry_blocked", json!({"mission":mission,"reason":error}));
                  ui::delivery_blocked("Retry retention could not be verified. Close without saving and reload.");
                  return success;
              }
          }
      }
  }
  if relevant{worker::log("guest_native_restart_after",json!({"target":target,"success":success,"snapshot":checkpoint_snapshot()}));if success{if let Err(e)=after_native_retry(target,completed){
   ACTIVE.store(true,Ordering::Release);ATTEMPT_BLOCKED.store(true,Ordering::Release);worker::log("guest_retry_rearm_blocked",json!({"reason":e}));ui::delivery_blocked(&e);
  }}}
  success
 }
 
 #[skyline::hook(offset=0x251e1d0)]
 fn restart_set_target(target:i32,keep_level:bool,method:OptionalMethod){
  if supported_mission()||active(){worker::log("guest_native_restart_target_set",json!({"target":target,"keep_level":keep_level}));}
  call_original!(target,keep_level,method)
 }
 
 #[skyline::hook(offset=0x218d6f0)]
 fn retry_confirm(this:MapRestartMenu_ConfirmRestartItemYes,method:OptionalMethod)->BasicMenu_Result{
  RETRY_CAPTURE.lock().unwrap().clear();
  
  if this.m_keep_level() && crate::retry_retention::selected(crate::routing::active_mission()){
   let mission = crate::routing::active_mission();
   if let Err(error) = capture_retry_retention(mission,"menu") {
    retry_capture_refused(mission, "menu_preflight", &error);
    return BasicMenu_Result::se_miss();
   }
   // Final capture is the old loader-side check, moved before native ACall.
   // A failure still leaves the original defeat screen and live attempt intact.
   let capture=(||->Result<(),String>{
    let identity=retry_identity(mission)?;
    let image=capture_retry_retention(mission,"authorization")?.ok_or("Retry retention capture unavailable")?;
    RETRY_CAPTURE.lock().unwrap().authorize(identity,image);Ok(())
   })();
   if let Err(error)=capture{retry_capture_refused(mission,"before_retry_authorization",&error);return BasicMenu_Result::se_miss();}
  }
  let relevant=supported_mission()||active();
  if relevant{worker::log("guest_retry_menu_confirm",json!({"keep_level":this.m_keep_level(),"source":"MapRestartMenu.ConfirmRestartItemYes.ACall"}));}
  let result=call_original!(this,method);
  if relevant{worker::log("guest_retry_menu_confirm_after",json!({"pending_restart_target":GameUserRestartData::get_target().value,"result":result.value}));}
  result
 }
 #[skyline::hook(offset=0x1a351c0)]
 fn can_trade(u:Unit,method:OptionalMethod)->bool{
  if active(){
   
   if !TRANSFER_GUARDS_READY.load(Ordering::Acquire)||guest_unit(u){return false;}
  }call_original!(u,method)
 }
 
 fn guest_unit(u:Unit)->bool{!u.is_null()&&u.get_force_type().value!=7&&u.check_status(Unit_Status::dispos_guset())}
 
 fn blocked_transfer(from:Unit,to:Unit,path:&str)->bool{
  if active()&&(guest_unit(from)||guest_unit(to)){
   worker::log("guest_transfer_blocked",json!({"path":path,"from":if from.is_null(){None}else{pid(from)},"to":if to.is_null(){None}else{pid(to)}}));
   ui::notice("Guest loan equipment cannot be transferred");return true;
  }false
 }
 
 fn guest_trade_pair(from:Unit,to:Unit)->bool{active()&&(guest_unit(from)||guest_unit(to))}
 
 pub(crate) fn bind_commands(row: engage::app::basicmenuitem::BasicMenuItem) {
     static CONVOY: std::sync::OnceLock<unity::Class> = std::sync::OnceLock::new();
     crate::menu_rows::bind::<MapUnitCommandMenu_TransporterMenuItem, _>(row, &CONVOY, || [
         (MapUnitCommandMenu_TransporterMenuItem::get_map_attribute_method_info(), unity::method_info!(guest_convoy_attribute, 0)),
         (MapUnitCommandMenu_TransporterMenuItem::get_command_help_method_info(), unity::method_info!(guest_convoy_help, 0)),
         (MapUnitCommandMenu_TransporterMenuItem::a_call_method_info(), unity::method_info!(guest_convoy_call, 0)),
     ]);
     if TRADE_UI_READY.load(Ordering::Acquire) {
         static TRADE: std::sync::OnceLock<unity::Class> = std::sync::OnceLock::new();
         crate::menu_rows::bind::<MapUnitCommandMenu_TradeMenuItem, _>(row, &TRADE, || [
             (MapUnitCommandMenu_TradeMenuItem::get_map_attribute_method_info(), unity::method_info!(order_trade_attribute, 0)),
             (MapUnitCommandMenu_TradeMenuItem::get_command_help_method_info(), unity::method_info!(order_trade_help, 0)),
             (MapUnitCommandMenu_TradeMenuItem::a_call_method_info(), unity::method_info!(order_trade_call, 0)),
         ]);
     }
 }

 fn selected_guest()->bool{
  if !active(){return false;}let mind=MapMind::get_instance();!mind.is_null()&&guest_unit(mind.get_unit())
 }
 
 extern "C" fn guest_convoy_attribute(this: MapUnitCommandMenu_TransporterMenuItem, _: OptionalMethod) -> BasicMenuItem_Attribute {
  let native=unsafe { MapUnitCommandMenu_TransporterMenuItem::get_map_attribute(this) };
  if native.value==BasicMenuItem_Attribute::enable().value && selected_guest(){return BasicMenuItem_Attribute::disable();}
  native
 }

 extern "C" fn guest_convoy_help(this: MapUnitCommandMenu_TransporterMenuItem, _: OptionalMethod) -> unity::Il2CppString {
  if selected_guest(){return "Guests cannot use the convoy.".into();}
  unsafe { MapUnitCommandMenu_TransporterMenuItem::get_command_help(this) }
 }

 extern "C" fn guest_convoy_call(this: MapUnitCommandMenu_TransporterMenuItem, _: OptionalMethod) -> BasicMenu_Result {
  if selected_guest(){return BasicMenu_Result::se_miss();}
  unsafe { MapUnitCommandMenu_TransporterMenuItem::a_call(this) }
 }

 extern "C" fn order_trade_attribute(this: MapUnitCommandMenu_TradeMenuItem, _: OptionalMethod) -> BasicMenuItem_Attribute {
  if selected_guest() { return BasicMenuItem_Attribute::disable(); }
  unsafe { MapUnitCommandMenu_TradeMenuItem::get_map_attribute(this) }
 }
 
 extern "C" fn order_trade_help(this: MapUnitCommandMenu_TradeMenuItem, _: OptionalMethod) -> unity::Il2CppString {
  if selected_guest(){return "Guests cannot trade equipment.".into();}
  let native=unsafe { MapUnitCommandMenu_TradeMenuItem::get_command_help(this) };
  if active()&&INDICATOR_IDENTITIES.try_lock().is_ok_and(|ids|!ids.is_empty()){
   return format!("{}\nGuests cannot trade equipment.",native.to_string()).into();
  }
  native
 }

 extern "C" fn order_trade_call(this: MapUnitCommandMenu_TradeMenuItem, _: OptionalMethod) -> BasicMenu_Result {
  if selected_guest() {
   worker::log("guest_trade_selection_blocked",json!({"path":"MapUnitCommandMenu.TradeMenuItem.ACall"}));
   return BasicMenu_Result::se_miss();
  }
  unsafe { MapUnitCommandMenu_TradeMenuItem::a_call(this) }
 }
 
 #[skyline::hook(offset=0x24f0990)]
 fn inventory_trade_attribute(this:SortieTradeItemMenuItem,method:OptionalMethod)->BasicMenuItem_Attribute{
  if guest_trade_pair(this.m_unit(),this.m_reciever_unit()){return BasicMenuItem_Attribute::disable();}call_original!(this,method)
 }
 
 #[skyline::hook(offset=0x229d2d0)]
 fn battle_trade_attribute(this:TradeMenuItem,method:OptionalMethod)->BasicMenuItem_Attribute{
  if guest_trade_pair(this.get_left_unit(),this.get_right_unit()){return BasicMenuItem_Attribute::disable();}call_original!(this,method)
 }
 
 // Filter before the native selector can auto-confirm a sole adjacent partner.
 #[skyline::hook(offset=0x1f55e40)]
 fn trade_targets(this:engage::app::maptarget::MapTarget,method:OptionalMethod){
  use engage::app::maptarget::{IMapTarget,IMapTarget_DataSet,IMapTarget_DataMethods};
  use engage::system::collections::generic::{stack_1::IStack_1Methods,list_1::IList_1Methods};
  call_original!(this,method);
  if !active()||this.is_null(){return;}
  let data=this.m_data_set();if data.is_null(){return;}
  let list=data.m_list();let pool=data.m_stack();if list.is_null()||pool.is_null(){return;}
  let mut removed=0;
  for i in (0..list.get_count()).rev(){
   let entry=list.get_item(i);
   if !entry.is_null()&&guest_trade_pair(this.m_unit(),entry.get_unit()){
    list.remove_at(i);pool.push(entry);removed+=1;
   }
  }
  if removed>0{worker::log("guest_trade_targets_filtered",json!({"removed":removed,"remaining":list.get_count()}));}
 }

 #[skyline::hook(offset=0x229db10)]
 fn battle_trade_first(this:TradeMenuItem,method:OptionalMethod)->BasicMenu_Result{
  if blocked_transfer(this.get_left_unit(),this.get_right_unit(),"TradeMenuItem.SelectFirstItem"){return BasicMenu_Result::se_miss();}call_original!(this,method)
 }
 
 #[skyline::hook(offset=0x229d500)]
 fn battle_trade(this:TradeMenuItem,method:OptionalMethod)->BasicMenu_Result{
  if blocked_transfer(this.get_left_unit(),this.get_right_unit(),"TradeMenuItem.Trade"){return BasicMenu_Result::se_miss();}
  call_original!(this,method)
 }
 
 #[skyline::hook(offset=0x1ff6220)]
 fn inventory_trade(this:SortieSequenceTrade,method:OptionalMethod){
  if blocked_transfer(SortieSequenceTrade::m_trade_from_unit(),SortieSequenceTrade::m_trade_to_unit(),"SortieSequenceTrade.ItemTrade"){return;}
  call_original!(this,method)
 }
 
 #[skyline::hook(offset=0x1ff5bf0)]
 fn inventory_swap(this:SortieSequenceTrade,menu:engage::app::sortietradeitemmenu::SortieTradeItemMenu,unit:Unit,done:bool,method:OptionalMethod){
  if blocked_transfer(SortieSequenceTrade::m_trade_from_unit(),SortieSequenceTrade::m_trade_to_unit(),"SortieSequenceTrade.ItemSwap")||blocked_transfer(unit,Unit::null(),"SortieSequenceTrade.ItemSwap.unit"){return;}
  call_original!(this,menu,unit,done,method)
 }
 include!("guest_loot.rs");
 pub fn loot_save_loaded(){if !restore_blocked(){loot::save_loaded();}}

 
 #[skyline::hook(offset=0x1a4f180)]
 fn set_god_unit(u:Unit,god:GodUnit,method:OptionalMethod){
  if active()&&!u.is_null()&&u.check_status(Unit_Status::dispos_guset())&&!god.is_null(){
     worker::log("guest_probe_emblem_blocked",json!({"pid":pid(u)}));ui::notice("Temporary guest: Emblem assignment disabled");return;
  }
  call_original!(u,god,method)
 }
 pub fn observe_visuals(){
  {
   let result=(||->Result<serde_json::Value,String>{
    let (run,_)=context()?;let Some(j)=read(&run)? else{return Ok(json!({"guests":[]}));};
    let rows=units()?.iter().filter(|u|u.get_force_type().value!=7&&pid(**u).is_some_and(|p|j.plan.guests.iter().any(|g|g.pid==p))).map(|u|{
     let actor=u.get_actor();json!({"pid":pid(*u),"index":u.get_index(),"x":u.get_x(),"z":u.get_z(),"on_map":u.is_on_map(),
      "actor_exists":!actor.is_null(),"model_exists":!actor.is_null()&&!actor.get_unit_model().is_null(),
      "visible":!actor.is_null()&&actor.get_is_visible(),"loading":!actor.is_null()&&actor.is_loading(),"exp":u.get_exp(),"sp":u.get_skill_point(),"can_grow":u.can_grow(),"dead":u.is_dead(),"force":u.get_force_type().value})
    }).collect::<Vec<_>>();Ok(json!({"phase":j.phase,"guests":rows,"reserves":j.plan.reserves,"owned_state":owned_invariants(&context()?.1)?}))
   })();
   match result{Ok(value)=>worker::log("guest_wave_visual_snapshot",value),Err(e)=>worker::log("guest_wave_visual_snapshot_blocked",json!({"reason":e}))}
  }
 }
 pub fn begin_attempt(run: &Run) -> Result<(), String> {
  // Validate both journals before discarding either. A planned wave from an
  // abandoned attempt has no live units, but partial cleanup must block entry.
  if let Some(j) = read(run)? {
   if !matches!(j.phase, Phase::Planned | Phase::Closed) {
    return Err("Previous guests still need cleanup; stop without saving".into());
   }
  }
  if let Some(j) = read_at(run, FAB_KEY)? {
   if j.phase != Phase::Closed {
    return Err("Previous Fabrications still need cleanup".into());
   }
  }
  let vars = GameUserData::get_instance().get_variable();
  for key in [FAB_KEY, KEY] {
   if vars.is_exist(key) && (!vars.remove(key) || vars.is_exist(key)) {
    return Err("Could not reset temporary allies for a new attempt".into());
   }
  }
  FAB_ACTIVE.store(false, Ordering::Release);
  INDICATORS_VALID.store(false, Ordering::Release);
  ACTIVE.store(false, Ordering::Release);
  worker::log("guest_wave_attempt_reset", json!({}));
  Ok(())
 }

 pub fn tutorial_campaign() -> Option<String> {
    battle().ok()?;
    if restore_blocked() || !active() {
        return None;
    }
    let (run, _) = context().ok()?;
    let visible = units().ok()?.into_iter().any(|unit| {
        indicator_guest(unit) && unit.is_on_map() && !unit.is_dead()
    });
    visible.then(|| run.binding.key())
 }
 pub fn chapter6_partner_fallen()->bool{
  if !crate::firene::active_chapter(6)||!active()||restore_blocked(){return false;}
  let result=(||->Result<bool,String>{
   let (run,owned)=context()?;
   let Some(j)=read(&run)? else{return Ok(false);};
   if j.phase!=Phase::Active||j.plan.mission()!=6{return Ok(false);}
   let actors=actors()?;
   let mut indices=resolve_cleanup(&j.plan,&owned,&actors).map_err(str::to_owned)?;
   indices.extend(resolve_reserves(&j.plan,&owned,&actors).map_err(str::to_owned)?);
   if indices.len()!=1{return Err("Chapter 6 partner identity unavailable".into());}
   let units=units()?;
   let partner=units.iter().find(|u|u.get_index()==indices[0]).ok_or("Chapter 6 partner record missing")?;
   let fallen=partner.is_dead()||partner.get_hp()==0;
   if fallen{worker::log("firene_chapter6_partner_fallen",json!({"pid":pid(*partner),"index":partner.get_index()}));}
   Ok(fallen)
  })();
  match result{Ok(fallen)=>fallen,Err(e)=>{worker::log("firene_chapter6_partner_check_failed",json!({"reason":e}));ui::delivery_blocked(&e);false}}
 }
 
 fn adopt_contact_guest(mission:u8) -> Result<(), String> {
  let contact = engage_ap_campaign_core::guests::contact_guest(mission).ok_or("Unknown contact guest")?;
  battle()?;
  let (run, owned) = context()?;
  if owned.contains(contact) {
   return Ok(());
  }
  if !TRANSFER_GUARDS_READY.load(Ordering::Acquire) {
   return Err("Contact guest equipment guards are unavailable".into());
  }
  let prior = read(&run)?;
  if prior.as_ref().is_some_and(|j| j.phase == Phase::Active) {
   restored(prior.as_ref(), &owned, &actors()?).map_err(str::to_owned)?;
   return Ok(());
  }
  if prior.as_ref().is_some_and(|j| j.phase != Phase::Planned) {
   return Err("Contact guest journal is in an unexpected phase".into());
  }
  let pool = units()?;
  let mut records = pool.iter().copied().filter(|u| u.get_force_type().value != 7 && pid(*u).as_deref() == Some(contact));
  let actor = records.next().ok_or("Contact guest map actor is missing")?;
  if records.next().is_some() || actor.get_force_type().value != engage_ap_campaign_core::guests::contact_original_force(mission)
      || !actor.is_on_map() || actor.is_dead() || actor.get_job().is_null() || !actor.get_god_unit().is_null()
      || actor.check_status(Unit_Status::dispos_guset()) {
   return Err("Contact guest map actor could not be verified".into());
  }
  let deployed = pool.iter().copied().filter(|u| u.get_force_type() == Force_Type::player())
      .filter_map(pid).filter(|id| owned.contains(id)).collect();
  let plan = match prior {
   Some(journal) => journal.plan,
   None => match mission {
    9 => Plan::chapter9_jade(&run.binding,&owned,deployed),
    15 => Plan::chapter15_seadall(&run.binding,&owned,deployed),
    _ => Plan::elusia_contact(&run.binding,&owned,deployed,mission),
   }.map_err(str::to_owned)?,
  };
  if actor.get_job().get_jid().to_string() != plan.guests[0].class {
   return Err("Contact guest native class differs from the guest plan".into());
  }
  let owner = format!("guest:{contact}");
  let equipment = (0..8).filter_map(|slot| equipment_row(owner.clone(), slot, actor.get_item(slot))).collect();
  let mut journal = Journal { plan, phase: Phase::Spawning, equipment: Some(equipment) };
  ATTEMPT_BLOCKED.store(true,Ordering::Release);
  write(&journal)?;
  actor.set_status(Unit_Status::dispos_guset());
  actor.transfer(Force_Type::player(), true);
  actor.update_state();
  actor.update_actor();
  if actor.get_force_type() != Force_Type::player() || !actor.is_on_map() {
   return Err("Contact guest transfer to player control could not be verified".into());
  }
  journal.phase = Phase::Active;
  restored(Some(&journal), &owned, &actors()?).map_err(str::to_owned)?;
  write(&journal)?;
  ATTEMPT_BLOCKED.store(false,Ordering::Release);
  crate::guest_tutorial::arrived();
  worker::log(if mission==9 {"chapter9_jade_guest_joined"} else if mission==15 {"chapter15_seadall_guest_joined"} else {"elusia_contact_guest_joined"},json!({"mission":mission,"pid":contact,"index":actor.get_index(),"force":actor.get_force_type().value}));
  Ok(())
 }
 pub fn script_marker(marker:&str){
  {
   if !supported_mission(){return;}
   #[cfg(feature="battle-recovery-fixture")]
   if crate::battle_recovery_fixture::hold_marker(marker){return;}
   if restore_blocked(){worker::log("guest_wave_blocked",json!({"marker":marker,"reason":"Guest recovery is blocked; reload the saved attempt"}));return;}
   let result=match marker{
    "M009.jade.talk" if crate::firene::active_chapter(9) => adopt_contact_guest(9),
    "M015.seadall.talk" if crate::firene::active_chapter(15) => adopt_contact_guest(15),
    "M018.linden.talk" if crate::firene::active_chapter(18) => adopt_contact_guest(18),
    "M019.saphir.talk" if crate::firene::active_chapter(19) => adopt_contact_guest(19),
    
    marker if story_marker_number(marker, "M", ".arrival.complete").is_some_and(is_arrival_wave)=>(||{
     let expected=format!("M{:03}.arrival.complete",crate::routing::active_mission());if marker!=expected{return Err("Arrival marker belongs to another mission".into());}
     battle()?;let (run,_)=context()?;
     if let Some(j)=read(&run)?{return match j.phase{Phase::Planned=>{
       spawn()?;crate::guest_tutorial::arrived();
       let wave=read(&run)?.ok_or("Guest wave journal missing")?;
       worker::log("guest_wave_arrived",json!({"mission":wave.plan.mission(),"guest_levels":wave.plan.guests.iter().map(|g|g.effective_level).collect::<Vec<_>>(),"guest_count":wave.plan.guests.len(),"production_selection":wave.plan.schema>=2,"reserve_count":wave.plan.reserves.len(),"retained_retry_plan":wave.plan==j.plan}));Ok(())
      },Phase::Active|Phase::Closed=>{
       worker::log("guest_wave_duplicate_event_ignored",json!({"phase":j.phase}));Ok(())},_=>Err("Guest wave was partially attempted; stop without saving".into())};}
     preview(false)?;spawn()?;crate::guest_tutorial::arrived();let j=read(&run)?.ok_or("Guest wave journal missing")?;worker::log("guest_wave_arrived",json!({"mission":j.plan.mission(),"guest_levels":j.plan.guests.iter().map(|g|g.effective_level).collect::<Vec<_>>(),"guest_count":j.plan.guests.len(),"production_selection":j.plan.schema>=2,"reserve_count":j.plan.reserves.len()}));Ok(())
    })(),
    marker if story_marker_number(marker, "M", ".ending").is_some_and(is_reinforcement_mission)=>{if marker!=format!("M{:03}.ending",crate::routing::active_mission()){return;}let r=cleanup();if r.is_ok(){worker::log("guest_wave_ending_cleanup",json!({}));}r},
    _=>return,
   };
   if let Err(e)=result{worker::log("guest_wave_blocked",json!({"marker":marker,"reason":e}));ui::delivery_blocked(&e);}
  }
  
 }
 
 pub fn install(){
  crate::guest_rewind::install();

  crate::guest_indicators::install();
  crate::guest_tutorial::install();
  
  skyline::install_hooks!(can_trade);
  {
   
   skyline::install_hooks!(set_god_unit,restart_data_load,restart_set_target);
   if TradeMenuItem::trade_method_info().method_ptr as usize==unity::module_base()+0x229d500&&SortieSequenceTrade::item_trade_method_info().method_ptr as usize==unity::module_base()+0x1ff6220&&SortieSequenceTrade::item_swap_method_info().method_ptr as usize==unity::module_base()+0x1ff5bf0&&ItemGainSequence::create_bind_3_method_info().method_ptr as usize==unity::module_base()+0x203ee80{
    skyline::install_hooks!(battle_trade,inventory_trade,inventory_swap);loot::install();TRANSFER_GUARDS_READY.store(true,Ordering::Release);
    worker::log("guest_transfer_guards_ready",json!({"ordinary_trades_enabled":true,"paths":["TradeMenuItem.Trade","SortieSequenceTrade.ItemTrade","SortieSequenceTrade.ItemSwap"]}));
   }else{worker::log("guest_transfer_guards_blocked",json!({"reason":"Native method pointer differs; retaining blanket trade restriction"}));}
   let ui_methods=[
    (engage::app::maptarget::MapTarget::enumerate_trade_method_info().method_ptr as usize,0x1f55e40),
    (MapUnitCommandMenu_TradeMenuItem::get_map_attribute_method_info().method_ptr as usize,0x1e519f0),
    (MapUnitCommandMenu_TradeMenuItem::a_call_method_info().method_ptr as usize,0x1e51b20),
    (SortieTradeItemMenuItem::build_attribute_method_info().method_ptr as usize,0x24f0990),
    (TradeMenuItem::build_attribute_select_method_info().method_ptr as usize,0x229d2d0),
    (TradeMenuItem::select_first_item_method_info().method_ptr as usize,0x229db10),
   ];
   if ui_methods.iter().all(|(actual,offset)|*actual==unity::module_base()+offset){
    skyline::install_hooks!(trade_targets,inventory_trade_attribute,battle_trade_attribute,battle_trade_first);
    TRADE_UI_READY.store(true,Ordering::Release);
    worker::log("guest_trade_ui_guards_ready",json!({"guest_order_trade":"disabled","guest_inventory_rows":"disabled","ordinary_pair":"native"}));
   }else{worker::log("guest_trade_ui_guards_skipped",json!({"reason":"Method pointer differs; transfer mutation guards retained","methods":ui_methods.iter().map(|(actual,offset)|json!({"expected":offset,"actual_offset":actual.saturating_sub(unity::module_base())})).collect::<Vec<_>>()}));}
   let actual=MapRestartMenu_ConfirmRestartItemYes::a_call_method_info().method_ptr as usize;
   if actual==unity::module_base()+0x218d6f0{skyline::install_hooks!(retry_confirm);}
   else{worker::log("guest_retry_menu_hook_skipped",json!({"reason":"method pointer differs from audited address"}));}
  }
 }

}
pub use native::*;
















