//! AP ownership replaces the story unlock only. Native history/charge gates stay intact.
use engage::app::{gameuserdata::{GameUserData,IGameUserDataMethods},gamevariable::IGameVariableMethods};
use engage_ap_runtime::{general_delivery::SaveState,worker};
use engage_ap_campaign_core::{capabilities,run::Binding};
use std::{cell::{RefCell,Cell},sync::atomic::{AtomicBool,Ordering}};
use unity::{Cast,OptionalMethod};
const GETTER:usize=0x25166b0;
const KEY:&str="G_APCampaignLedger";
static READY:AtomicBool=AtomicBool::new(false);
thread_local!{
 static CACHE:RefCell<Option<(String,bool)>>=const{RefCell::new(None)};
 static READ_NATIVE:Cell<bool>=const{Cell::new(false)};
}
pub fn require_ready()->Result<(),String>{
 if READY.load(Ordering::Acquire){Ok(())}else{Err("AP Time Crystal unlock hook is unavailable. Use the supported Engage version.".into())}
}
fn owned(body:&str)->bool{
 let Ok(saved)=serde_json::from_str::<SaveState>(body)else{return false;};
 let Ok(binding)=serde_json::from_str::<Binding>(&saved.binding)else{return false;};
 capabilities::saved_time_crystal(&binding,saved.schema,saved.pending,saved.acked.iter().chain(saved.completed.values()).map(|item|item.item))
}
#[skyline::hook(offset=0x25166b0)]
fn rewind_unlocked(this:GameUserData,method:OptionalMethod)->bool{
 if READ_NATIVE.get(){return call_original!(this,method);}
 if this.is_null(){return call_original!(this,method);}
 let vars=this.get_variable();
 if vars.is_null()||!vars.is_exist(KEY){return call_original!(this,method);}
 let value=vars.get_string(KEY);if value.is_null(){return false;}
 let body=value.to_string();
 let owned=CACHE.with(|cache|{
  let mut cache=cache.borrow_mut();
  if let Some((previous,value))=&*cache{if previous==&body{return *value;}}
  let value=owned(&body);*cache=Some((body,value));value
 });
 // Scripted disable still wins. Acknowledged ownership alone cannot bypass it.
 owned&&call_original!(this,method)
}
pub fn grant(user:GameUserData)->Result<bool,String>{
 require_ready()?;
 if user.is_null(){return Err("Time Crystal save is unavailable".into());}
 let vars=user.get_variable();if vars.is_null(){return Err("Time Crystal save variables are unavailable".into());}
 let value=vars.get_string(KEY);if value.is_null(){return Err("Time Crystal receipt state is unavailable".into());}
 let saved:SaveState=serde_json::from_str(&value.to_string()).map_err(|_|"Time Crystal receipt state is invalid")?;
 // A replayed duplicate must not re-enable a scripted disable or refill history.
 if capabilities::time_crystal_owned(saved.acked.iter().chain(saved.completed.values()).map(|item|item.item)){return Ok(true);}
 user.set_is_rewind_enable(true);
 READ_NATIVE.set(true);let enabled=user.get_is_rewind_enable();READ_NATIVE.set(false);
 if enabled{Ok(false)}else{Err("Time Crystal unlock readback failed".into())}
}
pub fn install(){
 if GameUserData::get_is_rewind_enable_method_info().method_ptr as usize!=unity::module_base()+GETTER
  || GameUserData::set_is_rewind_enable_method_info().method_ptr as usize!=unity::module_base()+0x2516760{
  worker::log("time_crystal_hook_refused",serde_json::json!({"reason":"supported method pointer changed"}));return;
 }
 skyline::install_hooks!(rewind_unlocked);READY.store(true,Ordering::Release);
 worker::log("time_crystal_ready",serde_json::json!({"unlock":"AP save-local acknowledged receipt","native_history_and_usage_limits":true}));
}

#[cfg(any(feature="admission-fixture",feature="completion-loot-fixture"))]
pub fn qualification_snapshot()->serde_json::Value{
 use engage::app::{maphistory::MapHistory,singletonclass_1::ISingletonClass_1Methods};
 let user=GameUserData::get_instance();
 if user.is_null(){return serde_json::json!({"available":false});}
 let vars=user.get_variable();let body=if vars.is_null()||!vars.is_exist(KEY){None}else{let value=vars.get_string(KEY);(!value.is_null()).then(||value.to_string())};
 let created=MapHistory::rewind_is_created();
 serde_json::json!({"available":true,"owned":body.as_deref().is_some_and(owned),"unlocked":user.get_is_rewind_enable(),"history_created":created,
  "uses":if created{Some(MapHistory::rewind_get_use_count())}else{None},"native_max_uses":if created{Some(MapHistory::rewind_get_max_use_count())}else{None}})
}
