//! Opening formation bridge for validated production starters. No new ownership.

mod native{
 use engage::app::{disposdata::{DisposData,IDisposDataMethods,DisposData_FlagField},bitfield32::IBitField32,
  structdataarray_1::IStructDataArray_1Methods};
 use engage::system::{object::{Object,IObjectMethods},collections::generic::list_1::{List_1,IList_1Methods}};
 use engage_ap_runtime::worker;
 use engage::List_1Ext;
 use unity::{Cast,Il2CppString,SystemObject};
 use std::sync::{Mutex,atomic::{AtomicBool,Ordering}};
 static IN_SCOPE:AtomicBool=AtomicBool::new(false);
 // Scalar restoration records only: never retain managed handles across frames.
 struct AsyncRows{table:usize,saved:Vec<(usize,String,i32,i8,i8)>,selected:Vec<Option<String>>,positions:Vec<[i8;2]>}
 static ASYNC_ROWS:Mutex<Option<AsyncRows>>=Mutex::new(None);
 pub fn restore_async(){
  let Some(staged)=ASYNC_ROWS.lock().unwrap().take() else{return;};
  let array=DisposData::try_get("OwnArmy".into());
  let live=(!array.is_null()).then(||array.as_instance().as_ptr() as usize);
  let rows=if array.is_null(){Vec::new()}else{array.base().base().iter().collect::<Vec<_>>()};
  let unchanged=staged.saved.iter().enumerate().all(|(n,(index,_,_,_,_))|{
   rows.get(*index).is_some_and(|r|!r.is_null()&&!r.get_flag().is_null()
    &&r.get_force_type().value==0 && match &staged.selected[n] {
        Some(pid) => !r.get_pid().is_null() && r.get_pid().to_string()==*pid && r.get_flag().m_value()==(7|0x100)
            && [r.get_dispos_x(),r.get_dispos_y()]==staged.positions[n],
        None => (r.get_pid().is_null() || r.get_pid().to_string().is_empty()) && r.get_flag().m_value()==0
            && [r.get_dispos_x(),r.get_dispos_y()]==[staged.saved[n].3,staged.saved[n].4],
    })
  });
  use crate::deployment_lifecycle_policy::{cleanup,Cleanup};
  match cleanup(staged.table,live,unchanged){
   Cleanup::RetireUnloaded|Cleanup::RetireReplaced=>{
    worker::log("production_async_rows_retired",serde_json::json!({"reason":if live.is_none(){"table_unloaded"}else{"table_replaced"},"restored":false,"staged_state_cleared":true}));return;
   },
   Cleanup::RefuseChanged=>{
    worker::log("production_async_rows_restore_failed",serde_json::json!({"reason":"staged rows changed; no writes","staged_state_cleared":true}));return;
   },
   Cleanup::Restore=>{},
  }
  let mut matches=true;
  for (index,pid,flags,x,y) in staged.saved{
   if let Some(row)=rows.get(index).filter(|r|!r.is_null()){
    row.set_pid(pid.as_str());row.get_flag().set_m_value(flags);row.set_dispos_x(x);row.set_dispos_y(y);
    matches &= row.get_pid().to_string()==pid&&row.get_flag().m_value()==flags&&row.get_dispos_x()==x&&row.get_dispos_y()==y;
   }else{matches=false;}
  }
  worker::log("production_async_rows_restored",serde_json::json!({"group":"OwnArmy","readback_matches":matches}));
 }
 // A casualty remains an owned identity, but cannot fill a scripted formation row.
 fn opening_members(run:&engage_ap_campaign_core::run::Run)->Option<[Option<String>;4]>{
  use engage::app::{unit::{IUnitMethods,Unit_Status},unitpool::UnitPool,persondata::IPersonDataMethods};
  let members=&run.binding.contract.starting_characters;
  let pool=UnitPool::s_units();if pool.is_null(){return None;}
  let mut reserves=std::collections::BTreeSet::new();
  let mut casualties=std::collections::BTreeSet::new();
  for unit in pool.iter().filter(|u|!u.is_null() && matches!(u.get_force_type().value,0|3|4)){
   let person=unit.get_person();
   if person.is_null()||person.get_pid().is_null()||unit.check_status(Unit_Status::dispos_guset()){continue;}
   let id=person.get_pid().to_string();
   if !crate::ownership::owns_character(&id){continue;}
   if unit.get_force_type().value==4 && unit.is_dead(){casualties.insert(id);}
   else if matches!(unit.get_force_type().value,0|3) && !unit.is_dead() && !members.contains(&id) && crate::recruits::original(&id).is_some(){reserves.insert(id);}
  }
  let slots=crate::opening_formation_policy::select(members,&casualties,reserves)?;
  // Only a confirmed casualty authorizes a vacancy. An unresolved living
  // baseline still goes through the existing recovery path.
  if slots.iter().flatten().any(|pid|crate::recruits::original(pid).is_none()){return None;}
  Some(slots)
 }
 fn stage_row(row: DisposData, selected: Option<&str>, position: [i8;2]) -> bool {
    if let Some(pid)=selected {
        row.set_pid(pid);
        row.get_flag().set_m_value(7|0x100);
        row.set_dispos_x(position[0]);
        row.set_dispos_y(position[1]);
        true
    } else {
        // Immediate team placement tests IsValid; async placement uses
        // CanDispos, which also tests the three difficulty bits.
        row.set_pid("");
        row.get_flag().set_m_value(0);
        !row.is_valid() && !row.is_difficulty()
    }
 }
 pub fn chapter3_formation()->Option<Vec<String>>{
  let held=ASYNC_ROWS.lock().ok()?;
  let mut members=vec![engage_ap_campaign_core::deployment::ALEAR.to_string()];
  members.extend(held.as_ref()?.selected.iter().flatten().cloned());
  Some(members)
 }
 pub fn stage_async(group:Il2CppString){
  if crate::routing::active_mission()!=3||group.is_null()||group.to_string()!="Player"{return;}
  if ASYNC_ROWS.lock().unwrap().is_some(){return;}
  let Some(run)=context() else{return;};
  let Some(members)=opening_members(&run) else{return;};
  let array=DisposData::try_get("OwnArmy".into());if array.is_null(){return;}
  let list=array.base().base();let rows=list.iter().enumerate().filter(|(_,r)|!r.is_null()&&!r.get_pid().is_null()&&r.get_force_type().value==0).collect::<Vec<_>>();
  if rows.len()!=3||rows.iter().any(|(_,r)|r.get_flag().is_null()||r.get_flag().m_value()&!7!=0){
   worker::log("production_async_rows_blocked",serde_json::json!({"reason":"unexpected OwnArmy rows"}));return;
  }
  let positions=&engage_ap_campaign_core::start_policy::policy().opening_formations[&3];
  let saved=rows.iter().map(|(i,r)|(*i,r.get_pid().to_string(),r.get_flag().m_value(),r.get_dispos_x(),r.get_dispos_y())).collect();
  let selected=members[1..4].to_vec();
  let mut valid = true;
  for (n,(_,row)) in rows.iter().enumerate(){
      valid &= stage_row(*row,selected[n].as_deref(),positions[n+1]);
  }
  worker::log("production_async_rows_prepared",serde_json::json!({"mission":3,"group":"OwnArmy","selected":selected,"restoration":"map exit or next load"}));
  *ASYNC_ROWS.lock().unwrap()=Some(AsyncRows{table:array.as_instance().as_ptr() as usize,saved,selected,positions:positions[1..4].to_vec()});
  if !valid {
      restore_async();
      worker::log("production_async_rows_blocked",serde_json::json!({"reason":"vacant row remained eligible"}));
  }
 }
 pub struct Placement{list:List_1<DisposData>,count:i32,rows:Vec<(DisposData,String,i32,i8,i8)>}
 impl Drop for Placement{fn drop(&mut self){
  while self.list.get_count()>self.count{self.list.remove_at(self.list.get_count()-1);}
  for (row,pid,flags,x,y) in &self.rows{row.set_pid(pid.as_str());row.get_flag().set_m_value(*flags);row.set_dispos_x(*x);row.set_dispos_y(*y);}
  let matches=self.list.get_count()==self.count&&self.rows.iter().all(|(r,p,f,x,y)|r.get_pid().to_string()==*p&&r.get_flag().m_value()==*f&&r.get_dispos_x()==*x&&r.get_dispos_y()==*y);
  IN_SCOPE.store(false,Ordering::Relaxed);
  worker::log("production_formation_rows_restored",serde_json::json!({"row_count":self.list.get_count(),"expected":self.count,"rows_restored":self.rows.len(),"readback_matches":matches}));
 }}
 fn context()->Option<engage_ap_campaign_core::run::Run>{
  if !crate::missions::enabled(){return None;}
  let (run,_)=crate::general_grants::mission_snapshot(false).ok()?;
  Some(run)
 }
 pub fn owns_baseline(pid:&str)->bool{
  if crate::firene::baseline(pid){return true;}
  let scoped=IN_SCOPE.load(Ordering::Relaxed)||(crate::routing::active_mission()==3&&ASYNC_ROWS.lock().unwrap().as_ref().is_some_and(|s|s.selected.iter().flatten().any(|p|p==pid)));
  scoped&&crate::ownership::owns_character(pid)&&crate::recruits::original(pid).is_some()
 }
 pub fn prepare(group:Il2CppString)->Option<Placement>{
  if group.is_null()||IN_SCOPE.load(Ordering::Relaxed){return None;}
  let mission=crate::routing::active_mission();let group=group.to_string();
  let indices:&[usize]=match (mission,group.as_str()) {(1,"Hero")|(3,"Lueur")=>&[0],(1,"Ally")|(3,"OwnArmy")=>&[1,2,3],(2,"Player")=>&[0,1,2,3],_=>return None};
  let run=context()?;
  let members=opening_members(&run)?;
  // A starting twin already occupies its authored allied-NPC row in Chapter 1.
  // Preserve that existing scripted treatment, never place its owned record twice.
  let indices=indices.iter().copied().filter(|i|mission!=1||group!="Ally"||members[*i].as_deref().is_some_and(|pid|!matches!(pid,"PID_クラン"|"PID_フラン"))).collect::<Vec<_>>();
  let formation=engage_ap_campaign_core::start_policy::policy().opening_formations.get(&mission)?;
  let array=DisposData::try_get(group.as_str().into());if array.is_null(){return None;}
  let list=array.base().base();let count=list.get_count();let originals=list.iter().filter(|row|!row.is_null()&&!row.get_pid().is_null()&&row.get_force_type().value==0).collect::<Vec<_>>();
  if originals.is_empty(){return None;}
  // Reuse the proven temporary PID/Fix substitution for authored slots.
  // Only Chapter 1 needs two extra managed rows; NPC rows remain untouched.
  if originals.iter().any(|r|r.get_flag().is_null()||r.get_flag().m_value()&!7!=0){worker::log("production_formation_blocked",serde_json::json!({"reason":"unexpected authored player flags","mission":mission,"group":group}));return None;}
  let expected=if mission==1{1}else{indices.len()};if originals.len()!=expected{return None;}
  let saved=originals.iter().map(|r|(*r,r.get_pid().to_string(),r.get_flag().m_value(),r.get_dispos_x(),r.get_dispos_y())).collect();
  IN_SCOPE.store(true,Ordering::Relaxed);
  let guard=Placement{list,count,rows:saved};
  // Chapter 1 has one native player row even when every candidate is
  // absent or already represented by a twin's allied row.
  if indices.is_empty() && !stage_row(originals[0],None,[0,0]){return None;}
  for (n,index) in indices.iter().enumerate(){
   let row=if n<originals.len(){originals[n]}else{
    let source=originals[0];let object=unsafe{source.cast::<Object>()}.memberwise_clone();let row=unsafe{object.cast::<DisposData>()};
    let flag_object=unsafe{source.get_flag().cast::<Object>()}.memberwise_clone();row.set_flag(unsafe{flag_object.cast::<DisposData_FlagField>()});
    list.add(row);row
   };
   if !stage_row(row,members[*index].as_deref(),formation[*index]){return None;}
  }
  worker::log("production_formation_prepared",serde_json::json!({"mission":mission,"group":group,"selected":indices.iter().map(|i|serde_json::json!({"pid":members[*i],"position":formation[*i]})).collect::<Vec<_>>(),"temporary_npcs_unchanged":true,"creation_flags":false}));
  Some(guard)
 }
}
pub use native::{chapter3_formation,prepare,owns_baseline,stage_async,restore_async};





