//! PH-07 Chapters 4–6 native adapters. Access is a bound applied-receipt capability.

mod native{
 use engage::app::{bitfield32::IBitField32,disposdata::{DisposData,IDisposDataMethods},structdataarray_1::IStructDataArray_1Methods};
 use engage::List_1Ext;
 use engage_ap_campaign_core::locations;
 use engage_ap_runtime::worker;
 use std::sync::Mutex;
 use unity::{Cast,Il2CppString,SystemObject};

 const CHAPTER5_DEFAULTS:[(&str,i8,i8);2]=[("PID_アルフレッド",11,4),("PID_セリーヌ",15,4)];
 static CHAPTER5_TABLE:Mutex<Option<usize>>=Mutex::new(None);

 // These are selectable slots. Match the two named rows by position and
 // flags, and use the same empty PID representation as the generic slots.
 fn chapter5_rows(expected:Option<&str>)->Option<(usize,[DisposData;2],Il2CppString)>{
  let table=DisposData::try_get("Player".into());
  if table.is_null(){return None;}
  let list=table.base().base();
  let mut defaults=Vec::new();
  let mut generic=None;
  for row in list.iter(){
   if row.is_null()||row.get_flag().is_null()||row.get_force_type().value!=0||row.get_flag().m_value()!=135{continue;}
   let pid=row.get_pid();
   let name=if pid.is_null(){String::new()}else{pid.to_string()};
   if CHAPTER5_DEFAULTS.iter().any(|(pid,x,y)|row.get_dispos_x()==*x&&row.get_dispos_y()==*y&&expected.unwrap_or(pid)==name){
    defaults.push(row);
   }else if (row.get_dispos_x(),row.get_dispos_y())==(12,3)&&name.is_empty(){
    generic=Some(pid);
   }
  }
  if defaults.len()!=2{return None;}
  defaults.sort_by_key(|row|row.get_dispos_x());
  if defaults[0].get_dispos_x()!=11||defaults[1].get_dispos_x()!=15{return None;}
  Some((table.as_instance().as_ptr() as usize,[defaults[0],defaults[1]],generic?))
 }

 pub fn stage_chapter5(){
  if !active_chapter(5){return;}
  let mut staged=CHAPTER5_TABLE.lock().unwrap();
  if staged.is_some(){return;}
  let Some((table,rows,empty_pid))=chapter5_rows(None) else{
   worker::log("firene_chapter5_defaults_unmatched",serde_json::json!({"mission":5}));
   return;
  };
  for row in rows{row.set_pid(empty_pid);}
  *staged=Some(table);
  worker::log("firene_chapter5_defaults_cleared",serde_json::json!({"mission":5,"slots":2}));
 }

 pub fn restore_chapter5(){
  let Some(staged)=CHAPTER5_TABLE.lock().unwrap().take() else{return;};
  let Some((table,rows,_))=chapter5_rows(Some("")) else{return;};
  if table!=staged{return;}
  for (row,(pid,_,_)) in rows.into_iter().zip(CHAPTER5_DEFAULTS){row.set_pid(pid);}
 }
 pub fn paralogue_help(mission: u8) -> String {
  let Some(route) = locations::paralogue(mission) else { return String::new(); };
  let plural = if route.key_copies == 1 { "" } else { "s" };
  let emblem = route.emblem.as_ref().and_then(|id| {
   engage_ap_campaign_core::catalogue::catalogue().emblems.iter().find(|entry| &entry.id == id)
  });
  let ownership = emblem.map_or_else(String::new, |entry| format!(", and ownership of {}", entry.name));
  format!("Requires {} applied {} Key{plural}, {} distinct story clears{ownership}.", route.key_copies, route.region, route.story_clears)
 }
 pub fn launch(mission:u8)->Result<(),String>{
  let (run,state)=crate::general_grants::mission_snapshot(false)?;
  launch_from_snapshot(mission,&run,&state.applied_indices())
 }
 // Shared eligibility rules; callers with a coherent snapshot can reuse it.
 pub fn launch_from_snapshot(mission:u8,run:&engage_ap_campaign_core::run::Run,
  applied:&std::collections::BTreeSet<usize>)->Result<(),String>{
  if !engage_ap_campaign_core::mission::supported(&run.binding.contract, mission) {
   return Err("This mission is outside the AP campaign.".into());
  }
  if engage_ap_campaign_core::dlc_routes::is_divine(mission) {
   use engage::app::{
    chapterdata::{ChapterData, IChapterDataMethods},
    dlcmanager::{DLCManager, DLCManager_Content},
    structdata_1::{IStructData_1Methods, StructData_1},
   };
   use engage_ap_campaign_core::dlc_routes;
   let route = dlc_routes::route(mission).ok_or("Unknown Divine route")?;
   if !run.binding.contract.divine_paralogues() { return Err("Enable Divine Paralogues in the AP campaign".into()); }
   if !dlc_routes::divine_access(run, mission) {
    return Err(format!("{} requires {} distinct story clears ({}/{})",
        route.name, route.story_clears, run.distinct_story_clears(), route.story_clears));
   }
   if !DLCManager::has_content(DLCManager_Content::e0()) {
    return Err("Install the Expansion Pass to launch Divine Paralogues".into());
   }
   let chapter = StructData_1::<ChapterData>::try_get(route.chapter_id.as_str().into());
   if chapter.is_null() || !chapter.is_dlc_god() || chapter.get_recommended_level() != route.recommended_level {
    return Err(format!("{} data differs from the audited map", route.name));
   }
   return Ok(());
  }
  if engage_ap_campaign_core::dlc_routes::is_xenologue(mission) {
   use engage::app::{
    chapterdata::{ChapterData, IChapterDataMethods},
    dlcmanager::{DLCManager, DLCManager_Content},
    gameuserdata::{GameUserData, IGameUserDataMethods, IGameUserData_StatusFieldMethods},
    singletonclass_1::ISingletonClass_1Methods,
    structdata_1::{IStructData_1Methods, StructData_1},
   };
   use engage_ap_campaign_core::dlc_routes;
   let route = dlc_routes::route(mission).ok_or("Unknown Xenologue route")?;
   if !run.binding.contract.supports_xenologue(mission) { return Err("Enable this Fell Xenologue route in the AP campaign".into()); }
   if !dlc_routes::xenologue_access(run, mission) {
    return Err(format!("{} requires {} distinct story clears ({}/{})",
        route.name, route.story_clears, run.distinct_story_clears(), route.story_clears));
   }
   if !DLCManager::has_content(DLCManager_Content::e0()) {
    return Err("Install the Expansion Pass to launch Fell Xenologue".into());
   }
   let chapter = StructData_1::<ChapterData>::try_get(route.chapter_id.as_str().into());
   if chapter.is_null() || !chapter.is_dlc_evil() || chapter.get_hold_level() != route.hold_level {
    return Err(format!("{} data differs from the audited map", route.name));
   }
   let user = GameUserData::get_instance();
   if user.is_null() || user.get_status().is_null() || user.is_evil_map() || user.is_recollection_map() {
    return Err("Fell Xenologue requires a settled Somniel".into());
   }
   return Ok(());
  }
  if let Some(route) = locations::paralogue(mission) {
   if !locations::paralogue_access(run, applied, route).map_err(str::to_owned)? {
    return Err(format!("{} Story clears: {}/{}.", paralogue_help(mission),
        run.distinct_story_clears(), route.story_clears));
   }
   return Ok(());
  }
  if mission == 26 {
   let progress = final_progress(run)?;
   return if progress.final_battle_unlocked() { Ok(()) } else {
    Err(format!("Final battle requires story chapters cleared ({}/{})", progress.current, progress.required))
   };
  }
  if !locations::access(run,applied,mission).map_err(str::to_owned)?{
   if mission>=23{return Err("Receive and apply a Gradlon Key before launching this mission".into());}
   if mission>=21{return Err("Receive and apply a Lythos Key before launching this mission".into());}
   if mission>=18{return Err("Receive and apply two Elusia Keys before launching this mission".into());}
   if mission==17{return Err("Receive and apply two Firene Keys before launching this mission".into());}
   if mission>=15{return Err("Receive and apply two Solm Keys before launching this mission".into());}
   let region=if mission>=12{"Solm"}else if mission>=10{"Elusia"}else if mission>=7{"Brodia"}else{"Firene"};
   return Err(format!("Receive and apply a {region} Key before launching this mission"));
  }Ok(())
 }
 fn final_progress(run: &engage_ap_campaign_core::run::Run)
  -> Result<engage_ap_campaign_core::goal::Progress, String>
 {
  let goal = run.binding.contract.goal.ok_or("Chapter 26 requires a matching final-battle campaign")?;
  goal.final_battle_progress(run).map_err(str::to_owned)
 }
 pub fn final_help() -> String {
  let progress = crate::general_grants::mission_snapshot(false)
   .and_then(|(run, _)| final_progress(&run));
  match progress {
   Ok(progress) => format!("{}/{} story chapters cleared. Defeat Sombron to win.", progress.current, progress.required),
   Err(error) => error,
  }
 }
 pub fn active_chapter(mission:u8)->bool{
  crate::routing::active_mission()==mission && crate::general_grants::bound_network().is_ok_and(|r|engage_ap_campaign_core::mission::supported(&r.binding.contract, mission))
 }
 pub fn active()->bool{active_chapter(4)}
 pub fn baseline(pid:&str)->bool{active_chapter(crate::routing::active_mission())&&crate::ownership::owns_character(pid)&&crate::recruits::original(pid).is_some()}
 pub fn suppress_ally(pid:&str,force:i32)->bool{
  let mission=crate::routing::active_mission();
  if force!=2 {return false;}
  if matches!((mission, pid), (101, "PID_ジャン") | (102, "PID_アンナ")) {
   return active_chapter(mission) && crate::ownership::owns_character(pid);
  }
  if mission==9 && pid==engage_ap_campaign_core::guests::JADE {
   return active_chapter(9) && crate::ownership::owns_character(pid);
  }
  if mission==15 && pid==engage_ap_campaign_core::guests::SEADALL {
   return active_chapter(15) && crate::ownership::owns_character(pid);
  }
  if mission==19 && pid==engage_ap_campaign_core::guests::SAPHIR {
   return active_chapter(19) && crate::ownership::owns_character(pid);
  }
  engage_ap_campaign_core::guests::authored_slots(mission).iter().any(|slot|slot.pid==pid)&&active_chapter(mission)
 }
}
pub use native::*;








