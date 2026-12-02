//! Chapter 3 rewind reconciliation; optional controls and deep traces are diagnostic-only.

#[path = "rewind_mission_checks.rs"]
mod mission_checks;

mod native {
 use engage::app::{maphistory::{MapHistory,MapHistory_Mode,MapHistory_Rewind_ModeScope,MapHistory_Rewind,MapHistory_RewindUnitMap,IMapHistory_UnitMapBase_2Methods},gameuserdata::{GameUserData,IGameUserDataMethods},gamevariable::{IGameVariable,IGameVariableMethods},singletonclass_1::ISingletonClass_1Methods,unit::{Unit,IUnit,IUnitMethods},persondata::IPersonDataMethods,unitpool::UnitPool,jobdata::IJobDataMethods,unitfor::UnitFor,stream_2::Stream_2,unitactor::IUnitActorMethods};
 use engage::system::collections::generic::hashset_1::IHashSet_1Methods;
 use engage_ap_runtime::{worker,campaign as ui};
 use serde_json::json;
 use std::sync::{Mutex,atomic::{AtomicBool,Ordering}};
 use unity::{Cast,OptionalMethod,Il2CppString,SystemObject};
 use engage::List_1Ext;
 const KEYS:[&str;4]=["G_APCampaignLedger","G_APFreshStartV1","G_APMissionContext","G_APMissionRewardsV1"];
 const WAVE:&str="G_APGuestWaveProbeV1";
 #[derive(Clone,Debug)]
 struct ReservePin{pid:String,class:String,unit_index:i32,history_index:i32}
 static RESERVES:Mutex<Vec<ReservePin>>=Mutex::new(Vec::new());
 #[derive(Clone)]
 struct GuestPin{pid:String,class:String,unit_index:i32,pure_hide:bool,hidden_by_us:bool}
 static GUESTS:Mutex<Vec<GuestPin>>=Mutex::new(Vec::new());
 static SETTLE:std::sync::atomic::AtomicU8=std::sync::atomic::AtomicU8::new(0);
 
 static PREVIEW:AtomicBool=AtomicBool::new(false);
 static PENDING:AtomicBool=AtomicBool::new(false);
 static FAILED:AtomicBool=AtomicBool::new(false);
 static PROTECTED:Mutex<Option<Vec<Option<String>>>>=Mutex::new(None);
 static OWNED:Mutex<Option<serde_json::Value>>=Mutex::new(None);
 static WAVE_PIN:Mutex<Option<Option<engage_ap_campaign_core::guests::Journal>>>=Mutex::new(None);
 static BOUNDARY:Mutex<&'static str>=Mutex::new("none");
 pub fn reset(){PREVIEW.store(false,Ordering::Release);PENDING.store(false,Ordering::Release);FAILED.store(false,Ordering::Release);*WAVE_PIN.lock().unwrap()=None;*PROTECTED.lock().unwrap()=None;RESERVES.lock().unwrap().clear();*OWNED.lock().unwrap()=None;GUESTS.lock().unwrap().clear();SETTLE.store(0,Ordering::Release);}
 pub fn held()->bool{PREVIEW.load(Ordering::Acquire)||PENDING.load(Ordering::Acquire)||FAILED.load(Ordering::Acquire)}
 fn relevant()->bool{crate::native_toasts::gamedata_ready()&&crate::missions::enabled()&&crate::guest_runtime::supported_mission()}
 fn protected()->Result<Vec<Option<String>>,String>{
  let u=GameUserData::get_instance();if u.is_null()||u.get_variable().is_null(){return Err("Rewind AP variables unavailable".into());}let vars=u.get_variable();
  KEYS.iter().map(|key|{if !vars.is_exist(*key){Ok(None)}else{let value=vars.get_string(*key);if value.is_null(){Err("Rewind AP state unreadable".into())}else{Ok(Some(value.to_string()))}}}).collect()
 }
 fn fail(reason:&str){FAILED.store(true,Ordering::Release);worker::log("guest_rewind_blocked",json!({"reason":reason,"recovery":"Close without saving and reload the saved attempt","native_units":units_snapshot()}));ui::delivery_blocked("Rewind state needs recovery; close without saving and reload saved attempt");}
 fn confirm_protected()->Result<(),String>{
  let selected=protected()?;
  let mut baseline=PROTECTED.lock().unwrap();
  let latest=baseline.as_ref().ok_or("Missing AP snapshot at rewind confirmation")?;
  for (i,key) in KEYS.iter().enumerate(){
   if latest[i]==selected[i]{continue;}
   if *key!="G_APMissionContext"{return Err(format!("Protected AP value {key} changed at rewind confirmation"));}
   let (Some(previous),Some(current))=(&latest[i],&selected[i]) else{return Err("Rewind changed mission context presence".into());};
   let run=crate::general_grants::bound_network()?;
   let mission=crate::routing::active_mission();
   let removed=super::mission_checks::removed_checks(previous,current,&run.binding,mission)?;
   worker::log("guest_rewind_pending_checks_restored",json!({"mission":mission,"removed":removed}));
  }
  // Guest cleanup and the subsequent settled frame must preserve the exact
  // selected state. Preview cancellation still compares to the original pin.
  *baseline=Some(selected);
  Ok(())
 }
 fn state()->serde_json::Value{
  let user=GameUserData::get_instance();if user.is_null()||user.get_variable().is_null(){return json!({"user":false});}
  let vars=user.get_variable();let keys=KEYS.iter().copied().chain([WAVE]).map(|key|{
   let exists=vars.is_exist(key);let set=vars.m_rewindable();
   json!({"key":key,"exists":exists,"rewindable":!set.is_null()&&set.contains(key.into())})
  }).collect::<Vec<_>>();
  let wave=if vars.is_exist(WAVE){let value=vars.get_string(WAVE);if value.is_null(){None}else{engage_ap_campaign_core::guests::journal_body(&value.to_string()).ok().and_then(|body|serde_json::from_str::<serde_json::Value>(&body).ok())}}else{None};
  let created=MapHistory::rewind_is_created();
  json!({"sequence":user.get_sequence().value,"created":created,"user_rewind_enabled":user.get_is_rewind_enable(),"enabled":created&&MapHistory::rewind_is_enable(),"previewing":created&&MapHistory::rewind_is_previewing(),
   "use_count":if created{Some(MapHistory::rewind_get_use_count())}else{None},"max_use_count":if created{Some(MapHistory::rewind_get_max_use_count())}else{None},
   "last_split":if created{Some(MapHistory::rewind_get_last_split_index())}else{None},"keys":keys,"wave":wave})
 }
 
 fn pin_reserves()->Result<(),String>{
  let pins=crate::guest_runtime::rewind_reserves()?.iter().map(|u|ReservePin{pid:u.get_person().get_pid().to_string(),class:u.get_job().get_jid().to_string(),unit_index:u.get_index(),history_index:u.get_map_history_index()}).collect::<Vec<_>>();
  if pins.iter().any(|p|p.history_index<0||p.history_index>=250)||pins.iter().map(|p|p.history_index).collect::<std::collections::BTreeSet<_>>().len()!=pins.len(){return Err("Reserve has no valid native history identity before preview".into());}
  worker::log("guest_rewind_reserves_pinned",json!({"reserves":pins.iter().map(|p|json!({"pid":p.pid,"class":p.class,"unit_index":p.unit_index,"history_index":p.history_index})).collect::<Vec<_>>()}));
  *RESERVES.lock().unwrap()=pins;Ok(())
 }
 fn pin_guests()->Result<(),String>{
  *GUESTS.lock().unwrap()=crate::guest_runtime::rewind_guests()?.iter().map(|u|GuestPin{pid:u.get_person().get_pid().to_string(),class:u.get_job().get_jid().to_string(),unit_index:u.get_index(),pure_hide:u.check_status(engage::app::unit::Unit_Status::pure_hide()),hidden_by_us:false}).collect();Ok(())
 }
 // Before the native latest-state search, retain the history identity captured
 // for this exact owned record. Native inverse transfer restores its pre-arrival
 // ID 255; the next latest reload otherwise allocates a second owned record.
 fn preserve_reserve_ids(stage:&str)->Result<(),String>{
  let pins=RESERVES.lock().unwrap().clone();let pool=UnitPool::s_units();if pool.is_null(){return Err("Reserve pool unavailable during history preservation".into());}
  let units=pool.iter().filter(|u|!u.is_null()&&u.get_force_type().value!=7).collect::<Vec<_>>();
  for pin in pins{
   let matches=units.iter().filter(|u|!u.get_person().is_null()&&u.get_person().get_pid().to_string()==pin.pid).collect::<Vec<_>>();
   if matches.len()!=1{return Err("Reserve missing or duplicated before native latest reload".into());}let u=**matches.first().unwrap();
   if u.get_index()!=pin.unit_index||u.get_job().is_null()||u.get_job().get_jid().to_string()!=pin.class||u.check_status(engage::app::unit::Unit_Status::dispos_guset())||!matches!(u.get_force_type().value,0|3|4)||!crate::ownership::owns_character(&pin.pid){return Err("Pinned reserve identity changed during preview".into());}
   let current=u.get_map_history_index();
   if units.iter().any(|other|other.get_index()!=u.get_index()&&other.get_map_history_index()==pin.history_index){return Err("Reserve history ID collides with another unit".into());}
   if current==pin.history_index{continue;}
   if current!=255{return Err("Reserve history ID changed unexpectedly".into());}
   u.set_map_history_index(pin.history_index);
   if u.get_map_history_index()!=pin.history_index{return Err("Reserve history identity readback failed".into());}
   worker::log("guest_rewind_reserve_history_preserved",json!({"stage":stage,"pid":pin.pid,"unit_index":pin.unit_index,"from_history":current,"history_index":pin.history_index,"force":u.get_force_type().value}));
  }Ok(())
 }
 const _: [();4]=[();core::mem::size_of::<MapHistory_Rewind_ModeScope>()];
 struct ReadScope(MapHistory_Rewind_ModeScope);
 impl ReadScope{fn new()->Self{let mut scope=MapHistory_Rewind_ModeScope{m_prev_mode:MapHistory_Mode::none()};scope.ctor(MapHistory_Mode::read());Self(scope)}}
 impl Drop for ReadScope{fn drop(&mut self){self.0.dispose();}}
 fn guest_visibility(before_wave:bool)->Result<(),String>{
  // Match native PreviewApply: suppress history recording for transient flags
  // and derived state refreshes, restoring the previous mode on every exit.
  let _read_scope=ReadScope::new();
  let pins=GUESTS.lock().unwrap().clone();let pool=UnitPool::s_units();if pool.is_null(){return Err("Guest pool unavailable during preview visibility".into());}
  for pin in pins{
   let matches=pool.iter().filter(|u|!u.is_null()&&u.get_force_type().value!=7&&!u.get_person().is_null()&&u.get_person().get_pid().to_string()==pin.pid).collect::<Vec<_>>();
   if matches.is_empty(){continue;}if matches.len()!=1{return Err("Guest duplicated during preview visibility".into());}let u=matches[0];
   if engage_ap_campaign_core::guests::contact_guest(crate::routing::active_mission())==Some(pin.pid.as_str())
       && u.get_force_type().value==engage_ap_campaign_core::guests::contact_original_force(crate::routing::active_mission()) && !u.check_status(engage::app::unit::Unit_Status::dispos_guset()) {
    continue;
   }
   if u.get_index()!=pin.unit_index||u.get_job().is_null()||u.get_job().get_jid().to_string()!=pin.class||!u.check_status(engage::app::unit::Unit_Status::dispos_guset())||crate::ownership::owns_character(&pin.pid){return Err("Guest identity changed during preview visibility".into());}
   let status=engage::app::unit::Unit_Status::pure_hide();
   if before_wave&&!u.check_status(status){
    u.set_status(status);u.update_state();u.update_actor();
    if let Some(p)=GUESTS.lock().unwrap().iter_mut().find(|p|p.unit_index==pin.unit_index){p.hidden_by_us=true;}
    worker::log("guest_rewind_guest_hidden",json!({"pid":pin.pid,"unit_index":pin.unit_index,"pure_hide":u.check_status(status),"reason":"wave absent at selected history point"}));
   }else if !before_wave&&pin.hidden_by_us{
    if pin.pure_hide{u.set_status(status);}else{u.clear_status(status);}u.update_state();u.update_actor();
    if let Some(p)=GUESTS.lock().unwrap().iter_mut().find(|p|p.unit_index==pin.unit_index){p.hidden_by_us=false;}
    worker::log("guest_rewind_guest_hide_restored",json!({"pid":pin.pid,"unit_index":pin.unit_index,"pure_hide":u.check_status(status)}));
   }
  }Ok(())
 }
 pub fn retire_guest_history(guests:&[Unit])->Result<(),String>{
  use engage::app::singletonclass_1::SingletonClass_1;
  const DELETE_OFFSET:usize=0x2b23470;
  const EXPECTED:&[u8]=&[253,123,191,169,253,3,0,145,63,252,3,113,97,0,0,84,253,123,193,168,192,3,95,214,8,16,64,249,9,25,64,185,63,1,1,107,233,0,0,84,9,5,128,82,40,32,41,155,225,3,31,170,0,129,0,145,253,123,193,168,13,34,193,23,120,187,101,151,225,3,31,170,42,187,101,151];
  let actual=unsafe{core::slice::from_raw_parts((unity::module_base()+DELETE_OFFSET) as *const u8,EXPECTED.len())};
  if actual!=EXPECTED{return Err("Audited guest history deletion routine changed".into());}
  let map=SingletonClass_1::<MapHistory_RewindUnitMap>::get_instance();
  if map.is_null(){return Err("Native guest history map unavailable".into());}
  // Validate the complete set before the first mutation. No owned/reserve entry
  // is removed, and an already-cleared native slot is left alone.
  for u in guests{
   if u.is_null()||!u.check_status(engage::app::unit::Unit_Status::dispos_guset())||u.get_person().is_null()||crate::ownership::owns_character(&u.get_person().get_pid().to_string()){return Err("History retirement requires a verified unowned guest".into());}
   let id=u.get_map_history_index();if !(0..250).contains(&id){return Err("Guest native history identity unavailable at commit".into());}
   let mapped=map.base().try_get(id,false);
   if !mapped.is_null()&&mapped.as_instance().as_ptr()!=u.as_instance().as_ptr(){return Err("Guest native history slot belongs to another record".into());}
  }
  for u in guests{let id=u.get_map_history_index();if map.base().try_get(id,false).is_null(){continue;}
   unsafe{unity::il2cpp_call!((unity::module_base()+DELETE_OFFSET) as *mut u8,();(MapHistory_RewindUnitMap)map,(i32)id);}
   if !map.base().try_get(id,false).is_null(){return Err("Guest history retirement readback failed".into());}
   worker::log("guest_rewind_guest_history_retired",json!({"unit_index":u.get_index(),"history_index":id}));
  }Ok(())
 }
 fn unit_row(u:Unit)->serde_json::Value{
  if u.is_null(){return json!(null);}let person=u.get_person();let job=u.get_job();let actor=u.get_actor();
  json!({"pid":if person.is_null()||person.get_pid().is_null(){None}else{Some(person.get_pid().to_string())},
   "class":if job.is_null()||job.get_jid().is_null(){None}else{Some(job.get_jid().to_string())},
   "unit_index":u.get_index(),"history_index":u.get_map_history_index(),"force":u.get_force_type().value,"on_map":u.is_on_map(),"x":u.get_x(),"z":u.get_z(),
   "guest":u.check_status(engage::app::unit::Unit_Status::dispos_guset()),"pure_hide":u.check_status(engage::app::unit::Unit_Status::pure_hide()),"dispos_hide":u.check_status(engage::app::unit::Unit_Status::dispos_hide()),
   "actor_exists":!actor.is_null(),"actor_visible":!actor.is_null()&&actor.get_is_visible(),"model_exists":!actor.is_null()&&!actor.get_unit_model().is_null()})
 }
 fn tracked(row:&serde_json::Value)->bool{
  let Some(pid)=row["pid"].as_str()else{return false;};
  crate::ownership::owns_character(pid)||RESERVES.lock().unwrap().iter().any(|p|p.pid==pid)||row["guest"]==true
 }
 fn units_snapshot()->serde_json::Value{
  let pool=UnitPool::s_units();if pool.is_null(){return json!({"pool":false});}
  // Bounded native enumeration, matching DeserializeLatest's force-mask search.
  let mut members=std::collections::BTreeSet::new();let mut cursor=UnitPool::get_first(0x7fu32,0);let mut cycle=false;
  for _ in 0..256{if cursor.is_null(){break;}if !members.insert(cursor.get_index()){cycle=true;break;}cursor=UnitFor::get_next_2(cursor,0x7fu32);}
  let rows=pool.iter().filter(|u|!u.is_null()).filter_map(|u|{let mut row=unit_row(u);if !tracked(&row){return None;}row["native_force_list_member"]=json!(members.contains(&u.get_index()));Some(row)}).collect::<Vec<_>>();
  json!({"units":rows,"native_force_list_indices":members,"enumeration_cycle":cycle,"enumeration_complete":cursor.is_null()})
 }
 #[skyline::hook(offset=0x270a870)]
 fn deserialize_latest(this:MapHistory_Rewind,method:OptionalMethod){
  let scoped=PREVIEW.load(Ordering::Acquire);if scoped&&!FAILED.load(Ordering::Acquire){if let Err(e)=preserve_reserve_ids("before_latest").and_then(|_|guest_visibility(false)){fail(&e);}}
  call_original!(this,method);
  
 }

 // Observe this secondary restore path too; the 0.6.55 rebind did not fire in
 // the failed cancellation. No map entry, actor or history identity is changed.
 
 #[skyline::hook(offset=0x1de0840)]
 fn preview_setup(method:OptionalMethod){
  let scoped=relevant();if scoped{
   PREVIEW.store(true,Ordering::Release);
   if let Err(e)=crate::guest_runtime::rewind_validate_owned(){fail(&e);}
   match crate::guest_runtime::rewind_journal(){Ok(value)=>*WAVE_PIN.lock().unwrap()=Some(value),Err(e)=>fail(&e)}
   if let Err(e)=pin_reserves().and_then(|_|pin_guests()){fail(&e);}
   match crate::guest_runtime::rewind_owned_snapshot(){Ok(value)=>*OWNED.lock().unwrap()=Some(value),Err(e)=>fail(&e)}
   match protected(){Ok(value)=>*PROTECTED.lock().unwrap()=Some(value),Err(e)=>fail(&e)}
   worker::log("guest_rewind_preview_before",state());worker::log("guest_rewind_preview_units_before",units_snapshot());
  }
  call_original!(method);
  if scoped{worker::log("guest_rewind_preview_ready",state());}
 }
 #[skyline::hook(offset=0x1de0900)]
 fn preview_apply(index:i32,method:OptionalMethod)->bool{
  APPLY_TRACE.set((index, None, false));
  BATTLE_READ.set(None);
  let ok=call_original!(index,method);
  if PREVIEW.load(Ordering::Acquire)&&ok&&!FAILED.load(Ordering::Acquire){
   let result=preserve_reserve_ids("after_apply").and_then(|_|crate::guest_runtime::rewind_before_wave()).and_then(guest_visibility);if let Err(e)=result{fail(&e);}
   SETTLE.store(2,Ordering::Release);
  }
  if PREVIEW.load(Ordering::Acquire){worker::log("guest_rewind_preview_applied",json!({"index":index,"success":ok,"state":state(),"native_units":units_snapshot()}));}ok
 }

 // PreviewApply catches and rethrows managed errors after disposing its mode
 // scope. Eden's final stack only shows the rethrow. Keep scalar breadcrumbs
 // on the applying thread and write them only if the native call fails.
 thread_local! {
  static APPLY_TRACE: std::cell::Cell<(i32, Option<(i32, u8, u16)>, bool)> =
      const { std::cell::Cell::new((-1, None, false)) };
  static BATTLE_READ: std::cell::Cell<Option<(u8, bool, u32)>> = const { std::cell::Cell::new(None) };
 }
 #[skyline::hook(offset=0x270a024, inline)]
 fn before_history_entry(ctx:&mut skyline::hooks::InlineCtx){
  use engage::app::maphistory::IMapHistory_Base_1;
  use unity::FromIlInstance;
  let history=MapHistory_Rewind::from_il_instance(unity::IlInstance::from_raw(ctx.registers[19].x() as *mut ()));
  let index=ctx.registers[21].w() as i32;
  let entries=history.m_commands();
  let entry=if !entries.is_null() && index>=0 && (index as usize)<entries.len() {
   let header=entries.get(index as usize);
   Some((index,header.m_type,header.m_size))
  } else {None};
  APPLY_TRACE.set((ctx.registers[20].w() as i32,entry,true));
  BATTLE_READ.set(None);
 }
 // Immediately after BattleCalc's ReadUnit: the ID has been consumed and
 // X0 holds the resolved Unit. Keep this only for a possible exception.
 #[skyline::hook(offset=0x271fbe0, inline)]
 fn battle_read_unit(ctx:&mut skyline::hooks::InlineCtx){
  use engage::app::{maphistory::IMapHistory_Rewind,stream_2::IStream_2Methods};
  use unity::FromIlInstance;
  let history=MapHistory_Rewind::from_il_instance(unity::IlInstance::from_raw(ctx.registers[19].x() as *mut ()));
  let reader=history.m_reader();
  let buffer=reader.get_m_buffer();
  if !buffer.is_null(){
   if let Some(id)=usize::try_from(reader.get_position()).ok().and_then(|p|p.checked_sub(1))
       .and_then(|p|buffer.as_slice().get(p)).copied(){
    BATTLE_READ.set(Some((id,ctx.registers[0].x()!=0,ctx.registers[24].w())));
   }
  }
 }
 #[skyline::hook(offset=0x270a03c, inline)]
 fn after_history_entry(_: &mut skyline::hooks::InlineCtx){
  let (target,last,_)=APPLY_TRACE.get();
  APPLY_TRACE.set((target,last,false));
 }
 #[skyline::hook(offset=0x270a568, inline)]
 fn preview_exception(ctx:&mut skyline::hooks::InlineCtx){
  use unity::FromIlInstance;
  let instance=unity::IlInstance::from_raw(ctx.registers[19].x() as *mut ());
  let exception=engage::system::object::Object::from_il_instance(instance);
  let class=exception.get_class();
  let message=class.hierarchy().find(|c|c.name()=="Exception" && c.namespace()=="System")
   .and_then(|base|base.declared_fields().iter().find(|f|f.is_instance() && f.get_name().as_deref()==Some("_message")))
   .and_then(|field|{
    let offset=usize::try_from(field.offset).ok()?;
    let text=unsafe{*(instance.as_ptr().cast::<u8>().add(offset).cast::<Il2CppString>())};
    (!text.is_null()).then(||text.to_string())
   });
  let (target,entry,in_entry)=APPLY_TRACE.get();
  worker::log("rewind_preview_exception",json!({"target":target,"last_entry_index_type_size":entry,
   "inside_entry":in_entry,"battle_unit_id_resolved_remaining":BATTLE_READ.get(),
   "exception":class.name(),"message":message}));
 }
 fn finish(boundary:&'static str){
  if PREVIEW.load(Ordering::Acquire){*BOUNDARY.lock().unwrap()=boundary;PENDING.store(true,Ordering::Release);worker::log("guest_rewind_validation_pending",json!({"boundary":boundary,"state":state(),"native_units":units_snapshot()}));}
 }
 #[skyline::hook(offset=0x1de0a10)]
 fn preview_decide(method:OptionalMethod){
  let scoped=PREVIEW.load(Ordering::Acquire);
  let pin=WAVE_PIN.lock().unwrap().clone();
  if scoped&&!FAILED.load(Ordering::Acquire){
   match pin.as_ref(){Some(j)=>{if let Err(e)=crate::guest_runtime::rewind_plan(j.as_ref()){fail(&e);}},None=>fail("Confirmed rewind has no pinned wave context")}
  }
  call_original!(method);
  // Native commit must finish first; rearm synchronously before gameplay and
  // authored arrival scripts can resume. Never compare rewound EXP to latest EXP.
  if scoped&&!FAILED.load(Ordering::Acquire){
   let result=(||{confirm_protected()?;
    let _read_scope=ReadScope::new();crate::guest_runtime::rewind_commit(pin.as_ref().ok_or("Confirmed rewind pin missing")?.as_ref())
   })();if let Err(e)=result{fail(&e);}
  }
  
  if !FAILED.load(Ordering::Acquire) && !MapHistory::rewind_is_previewing() {
   crate::death_link::rewind_confirmed();
  }
  finish("confirm");
 }
 #[skyline::hook(offset=0x1de0ad0)]
 fn preview_cancel(method:OptionalMethod){call_original!(method);finish("cancel");}
 // Run on the game thread only after native preview has ended. Never use save-
 // load callbacks during preview; transient native pools are not restored saves.
 pub fn tick(){
  if PREVIEW.load(Ordering::Acquire)&&!PENDING.load(Ordering::Acquire){let n=SETTLE.load(Ordering::Acquire);if n>0{SETTLE.store(n-1,Ordering::Release);if n==1{worker::log("guest_rewind_preview_settled",units_snapshot());}}}
  if !PENDING.load(Ordering::Acquire)||FAILED.load(Ordering::Acquire)||!crate::native_toasts::gamedata_ready(){return;}
  let user=GameUserData::get_instance();if user.is_null()||user.get_sequence().value!=3{return;}
  if !MapHistory::rewind_is_created(){fail("Native rewind history disappeared during preview");return;}
  if MapHistory::rewind_is_previewing(){return;}
  let before=PROTECTED.lock().unwrap().clone();
  match protected(){Ok(after) if before.as_ref()==Some(&after)=>{},_=>{fail("Protected AP state changed during rewind");return;}}
  if let Err(e)=crate::guest_runtime::rewind_validate_owned(){fail(&e);return;}
  if *BOUNDARY.lock().unwrap()=="cancel"{
   let before=OWNED.lock().unwrap().clone();
   match crate::guest_runtime::rewind_owned_snapshot(){Ok(after) if before.as_ref()==Some(&after)=>{},_=>{fail("Cancel did not restore the permanent party exactly");return;}}
  }
  crate::guest_runtime::loaded();
  if crate::guest_runtime::restore_blocked(){fail("Guest/reserve identities or loans do not match restored history");return;}
  let boundary=*BOUNDARY.lock().unwrap();
  worker::log("guest_rewind_reconciled",json!({"boundary":boundary,"protected_ap_state_unchanged":true,"owned_cancel_state_unchanged":boundary=="cancel","state":state()}));
  crate::guest_runtime::observe_visuals();
  *WAVE_PIN.lock().unwrap()=None;*PROTECTED.lock().unwrap()=None;RESERVES.lock().unwrap().clear();*OWNED.lock().unwrap()=None;GUESTS.lock().unwrap().clear();SETTLE.store(0,Ordering::Release);PENDING.store(false,Ordering::Release);PREVIEW.store(false,Ordering::Release);
 }
 // Trace native writer entry, not a claim that its mode/running gates accepted
 // a command. These hooks do not register extra transfers or variable writes.

 pub fn install(){
  let methods=[(MapHistory::rewind_preview_setup_method_info().method_ptr as usize,0x1de0840),(MapHistory::rewind_preview_apply_method_info().method_ptr as usize,0x1de0900),(MapHistory::rewind_preview_decide_method_info().method_ptr as usize,0x1de0a10),(MapHistory::rewind_preview_cancel_method_info().method_ptr as usize,0x1de0ad0),(MapHistory::transfer_method_info().method_ptr as usize,0x1dda3b0),(MapHistory::variable_method_info().method_ptr as usize,0x1ddcf30),(MapHistory_RewindUnitMap::restore_method_info().method_ptr as usize,0x217b2c0),(MapHistory_Rewind::deserialize_latest_method_info().method_ptr as usize,0x270a870),(Unit::deserialize_method_info().method_ptr as usize,0x1a506b0),(Unit::clear_for_rewind_preview_method_info().method_ptr as usize,0x1a0ec30)];
  if !methods.iter().all(|(actual,offset)|*actual==unity::module_base()+offset){FAILED.store(true,Ordering::Release);worker::log("guest_rewind_hooks_refused",json!({"reason":"Audited native method pointer changed"}));return;}
  skyline::install_hooks!(preview_setup,preview_apply,preview_decide,preview_cancel,deserialize_latest,
   before_history_entry,after_history_entry,battle_read_unit,preview_exception);

  worker::log("guest_rewind_adapter_ready",json!({"scope":"Chapter 3","automatic_unlock":false,"diagnostic_controls":false,"reserve_history_identity_preservation":true,"guest_preview_pure_hide":true,"confirmed_arrival_rearm":true,"preview_delivery_hold":true}));
 }
}
pub use native::*;




