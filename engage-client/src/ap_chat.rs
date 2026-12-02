//! Native AP log entry and explicit keyboard/send actions. No gameplay mutations.
use engage::app::{basicmenu::BasicMenu,procinst::{ProcInst,IProcInstMethods},softwarekeyboard::{SoftwareKeyboard,SoftwareKeyboard_Preset},pad::Pad,hubsequence::HubSequence};
use engage::{BasicMenuResult};
use engage::system::{action_1::Action_1,object::Object};
use engage_ap_runtime::{ap_log,tracker::{Table,Row},worker};
use unity::{Cast,Il2CppString,OptionalMethod,FromIlInstance,IlInstance,IntPtr};
use std::sync::{Mutex,atomic::{AtomicUsize,Ordering}};
static EDITING:Mutex<Option<String>>=Mutex::new(None);
static PAGE:AtomicUsize=AtomicUsize::new(0);
pub fn binding()->Option<String>{crate::general_grants::presentation_snapshot().ok().map(|v|v.0)}
pub fn table()->Table{
 let Some(key)=binding()else{return Table::unavailable("No bound AP run.");};
 let mut h=ap_log::state().lock().unwrap();h.select(&key);let entries=h.entries(&key);
 let page=PAGE.load(Ordering::Relaxed).min(entries.len().saturating_sub(1)/128);PAGE.store(page,Ordering::Relaxed);
 let end=entries.len().saturating_sub(page*128);let start=end.saturating_sub(128);
 let mut rows=Vec::new();for e in &entries[start..end]{
  // Bounded plain-text rows preserve every character; the full history is paged
  // so a busy room never allocates thousands of native menu objects at once.
  let chars:Vec<char>=e.text.replace('\n'," ").chars().collect();
  for (i,part) in chars.chunks(100).enumerate(){rows.push(Row{key:format!("{}:{i}",e.id),title:part.iter().collect(),status:String::new(),detail:String::new(),meta:Default::default()});}
 }
 let mut summary=format!("History {}-{} of {}",start+usize::from(end>0),end,entries.len());
 if !h.status.is_empty(){summary.push_str("  |  ");summary.push_str(&h.status);}
 if !h.draft.is_empty(){
  summary.push_str("\nDraft: ");
  summary.extend(h.draft.chars().map(|c|if c.is_control()||matches!(c,'\u{2028}'|'\u{2029}'){' '}else{c}));
 }
 Table{identity:key,summary,rows}
}
extern "C" fn edited(text:Il2CppString,_:OptionalMethod){
 let Some(key)=EDITING.lock().unwrap().take()else{return;};if text.is_null()||binding().as_deref()!=Some(&key){return;}
 let value=text.to_string();if value.is_empty(){return;}
 let mut h=ap_log::state().lock().unwrap();if h.selected==key{h.draft=value;if let Err(e)=h.submit(&key){h.status=e.into();}}
}
pub fn compose(menu:BasicMenu)->BasicMenuResult{
 let parent:ProcInst=menu.into();if !parent.get_child().is_null(){return BasicMenuResult::se_miss();}
 let Some(key)=binding()else{return BasicMenuResult::se_miss();};
 let draft={let mut h=ap_log::state().lock().unwrap();h.select(&key);h.draft.clone()};
 *EDITING.lock().unwrap()=Some(key);
 let method=unity::method_info_for_fn(edited as *mut u8,1);
 let callback=Action_1::<Il2CppString>::new(Object::from_il_instance(IlInstance::null()),IntPtr(method as *const _ as *mut()));
 SoftwareKeyboard::create_bind(parent,500,draft.as_str(),"Archipelago chat — confirm to send","",SoftwareKeyboard_Preset::default(),callback);
 BasicMenuResult::se_decide()
}
pub fn page(older:bool){
 if older{PAGE.fetch_add(1,Ordering::Relaxed);}else{let _=PAGE.fetch_update(Ordering::Relaxed,Ordering::Relaxed,|n|Some(n.saturating_sub(1)));}
}
pub fn shortcut(parent:ProcInst)->bool{
 if parent.is_bind()||!parent.get_child().is_null()||crate::pending_menu::is_open(){return false;}
 crate::chat_guide::eligible_frame();
 if !Pad::is_trigger(engage::nn::hid::npadbutton::NpadButton::stick_l()){return false;}
 let Some(_key)=binding() else{return false;};
 #[cfg(feature="admission-fixture")]
 crate::admission_fixture::seed_chat_paging(&_key);
 PAGE.store(0,Ordering::Relaxed);let opened=crate::pending_menu::open_chat(parent);if opened{worker::log("ap_log_opened",serde_json::json!({"source":"L3"}));}opened
}
#[skyline::hook(offset=0x23f26d0)]
fn ap_chat_hub_tick(hub:HubSequence,method:OptionalMethod){
 use engage::app::{gameuserdata::{GameUserData,IGameUserDataMethods},singletonclass_1::ISingletonClass_1Methods,hubsequence::HubSequence_Label};
 let parent:ProcInst=hub.into();
 if parent.get_label()==HubSequence_Label::main().value && !HubSequence::is_exit() {
  let user=GameUserData::get_instance();
  if !user.is_null() && matches!(user.get_sequence().value,4|5) && shortcut(parent) {return;}
 }
 call_original!(hub,method);
}
pub fn install(){crate::chat_guide::install();if HubSequence::tick_method_info().method_ptr as usize==unity::module_base()+0x23f26d0{skyline::install_hooks!(ap_chat_hub_tick);}}
