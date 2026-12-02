//! Game-thread current campaign adapter. Worker code never accesses SDK objects.
use engage::app::{gameuserdata::{GameUserData,IGameUserDataMethods},singletonclass_1::ISingletonClass_1Methods,hubsequence::HubSequence};
use engage_ap_runtime::{campaign as network,general_network as net};
use unity::Cast;
use std::sync::atomic::{AtomicBool,Ordering};
static READY:AtomicBool=AtomicBool::new(false);
pub fn enabled()->bool{net::enabled()}
pub fn gamedata_loaded(){READY.store(true,Ordering::Relaxed);observe_scene();}
pub fn observe_scene(){
 if !READY.load(Ordering::Relaxed){return;}
 let user=GameUserData::get_instance();
 if !user.is_null(){network::observe_scene(user.get_sequence().value,crate::routing::active_mission());}
}
pub fn idle()->bool{
 let user=GameUserData::get_instance();
 !user.is_null()&&user.get_sequence().value==4&&crate::routing::active_mission()==0&&!HubSequence::is_exit()
}
pub fn refresh()->Result<(),String>{crate::missions::refresh()}
pub fn record(mission:u8,key:&str){
 if !crate::general_grants::blocks_missions(){return;}
 let result=crate::missions::authorize_check(mission).and_then(|_|crate::general_grants::bound_network())
  .and_then(|run|crate::missions::record_script_check(&run.binding,mission,key));
 if let Err(e)=result{crate::loot_checks::staging_failed(&e);status(&e);}
}
pub fn status(text:&str){
 let friendly=network::friendly_error(text);network::delivery_status(&friendly);
 static LAST:std::sync::Mutex<String>=std::sync::Mutex::new(String::new());let mut last=LAST.lock().unwrap();
 if *last!=friendly{*last=friendly.clone();if let Some(key)=crate::ap_chat::binding(){engage_ap_runtime::ap_log::event(&key,&friendly);}}
}
pub fn reset_local_state(){
 crate::result_presentation::reset();
 crate::guest_rewind::reset();crate::hub_services::reset();crate::creation_network::reset();
 network::reset_save_toasts();network::clear_delivery_error();crate::ownership::set_campaign_fixture(None);
}
pub fn loaded(){
 reset_local_state();
 if !enabled(){status("AP campaign runtime is unavailable. Check the installation.");return;}
 if let Err(e)=crate::general_grants::resume_saved_session(){status(&e);return;}
 let (received,rejected)=net::snapshot().ok().flatten().map(|r|(r.items.len(),r.rejected.len())).unwrap_or_default();
 network::progress(received,None,rejected);
}
pub fn poll(){
 engage_ap_runtime::poll_saved_connection();
 #[cfg(feature="completion-loot-fixture")]crate::completion_loot_fixture::tick();
 #[cfg(feature="admission-fixture")]crate::admission_fixture::tick();
 #[cfg(feature="battle-recovery-fixture")]crate::battle_recovery_fixture::tick();
 crate::guest_rewind::tick();if crate::guest_rewind::held(){return;}
 observe_scene();if !enabled(){return;}
 crate::loot_checks::filter_loaded_enemy_drops();
 crate::loot_checks::retry_staged();
 crate::general_grants::observe_network_feedback();
 if idle(){
  #[cfg(feature="shop-recovery-fixture")]crate::shop_recovery_fixture::tick();
  crate::general_grants::poll_network();
 }
}
pub fn initialize(){
 crate::general_grants::install();crate::missions::install();crate::native_toasts::install();
 network::register_game_tick(poll);engage_ap_runtime::initialize_embedded();
}
