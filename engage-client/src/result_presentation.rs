//! Presentation-only completion facts. Never advances completion to fit the UI.
use std::sync::Mutex;
use engage_ap_runtime::{worker,ap_log};
use engage_ap_campaign_core::{run::Run,mission_rewards::Payment};
use engage::root::mvproot::{MVPRoot,IMVPRoot};
use engage::unity_engine::{component::IComponentMethods,transform::ITransformMethods,object_2::Object_2,gameobject::GameObject,gameobject::IGameObjectMethods,recttransform::IRectTransformMethods,vector2::Vector2,behaviour::IBehaviourMethods};
use engage::tm_pro::tmp_text::ITMP_TextMethods;
use unity::{Cast,OptionalMethod};
struct Facts{key:String,mission:u8,checks:usize,gold:u32,ready:bool,access:Option<Vec<u8>>,unlocked:Vec<u8>}
static FACTS:Mutex<Option<Facts>>=Mutex::new(None);
pub fn reset(){*FACTS.lock().unwrap()=None;}
fn accessible(expected:&Run)->Option<Vec<u8>>{
 let (run,state)=crate::general_grants::mission_snapshot(false).ok()?;if run.binding!=expected.binding{return None;}let indices=state.applied_indices();
 let missions:std::collections::BTreeSet<_>=run.binding.contract.locations().into_iter().map(|l|l.mission).filter(|m|*m>3).collect();
 let view=engage_ap_campaign_core::locations::MissionAccess::new(&run,&indices).ok()?;
 Some(missions.into_iter().filter(|m|crate::firene::launch_from_snapshot(*m,&view).is_ok()).collect())
}
fn mission_name(m:u8)->String{if let Some(r)=engage_ap_campaign_core::locations::paralogue(m){return r.name.clone();}if let Some(r)=engage_ap_campaign_core::dlc_routes::route(m){return r.name.clone();}format!("Chapter {m}")}

pub fn begin(run:&Run,mission:u8){let access=accessible(run);*FACTS.lock().unwrap()=Some(Facts{key:run.binding.key(),mission,checks:0,gold:0,ready:false,access,unlocked:vec![]});}
pub fn committed(run:&Run,mission:u8,count:usize){
 let now=accessible(run);let key=run.binding.key();let mut f=FACTS.lock().unwrap();
 if f.as_ref().is_none_or(|v|v.key!=key||v.mission!=mission){*f=Some(Facts{key:key.clone(),mission,checks:0,gold:0,ready:false,access:None,unlocked:vec![]});}
 let f=f.as_mut().unwrap();let first=!f.ready;f.checks+=count;f.ready=true;
 if let (Some(before),Some(now))=(&f.access,now){f.unlocked=now.into_iter().filter(|m|!before.contains(m)).collect();}
 if first||count>0{ap_log::event(&key,&format!("Mission {mission} complete: {count} new AP checks committed."));}
 if first{for m in &f.unlocked{ap_log::event(&key,&format!("Mission now available: {}",mission_name(*m)));}}
}
pub fn paid(run:&Run,p:&Payment){
 let mut f=FACTS.lock().unwrap();if let Some(f)=f.as_mut().filter(|f|f.key==run.binding.key()&&f.mission==p.mission){f.gold=f.gold.saturating_add(p.amount);}
 ap_log::event(&run.binding.key(),&format!("Mission {} {:?} reward delivered: {} gold.",p.mission,p.kind,p.amount));
}
#[skyline::hook(offset=0x1bf12a0)]
fn ap_results_start(root:MVPRoot,method:OptionalMethod){
 call_original!(root,method);
 let Some(key)=crate::ap_chat::binding()else{return;};let mission=crate::routing::active_mission();
 let summary=(||->Result<usize,String>{
  let (run,_)=crate::general_grants::mission_snapshot(false)?;
  if run.binding.key()!=key{return Err("Attempt summary binding changed".into());}
  let pending=crate::missions::attempt_pending(&run,mission)?;
  let locations=run.binding.contract.locations();
  // Count only collected, still-unsent checks for this mission. Never invent
  // completion credit or include checks already committed on an earlier clear.
  Ok(pending.iter().filter(|code|locations.iter().any(|l|l.code==**code&&l.mission==mission)
   &&!run.local_checks.contains(code)&&!run.server_checks.contains(code)).count())
 })();
 worker::log("ap_results_native_open",serde_json::json!({"mission":mission,"attempt_checks":summary.as_ref().ok(),"summary_error":summary.as_ref().err(),"commit_timing_unchanged":true}));
 let Ok(count)=summary else{return;};
 let text=format!("Archipelago\nChecks collected: {count}\nSent after exiting the mission.");
 let source=root.m_turn_title_text();if source.is_null(){return;}
 // Native Turn/Title is a horizontal-layout cell inside Menu/Contents.
 // Clone under Menu instead, outside both the row and vertical list layouts.
 let menu=root.get_transform().find("Menu");if menu.is_null(){return;}
 let menu_rect=menu.get_game_object().get_component::<engage::unity_engine::recttransform::RectTransform>();
 if menu_rect.is_null(){return;}
 let cloned=Object_2::instantiate_5(source.get_game_object(),menu,false);if cloned.is_null(){return;}
 let Some(o)=cloned.try_cast::<GameObject>()else{return;};
 let local=o.get_component::<engage::app::textmeshmessage::TextMeshMessage>();if !local.is_null(){local.set_enabled(false);}
 let label=o.get_component::<engage::tm_pro::textmeshprougui::TextMeshProUGUI>();if label.is_null(){return;}
 label.set_text(text.as_str());label.set_rich_text(false);label.set_font_size(24.0);label.set_enable_word_wrapping(true);label.set_enable_auto_sizing(false);
 // The cloned title retains its LayoutElement: ignore layout explicitly.
 use engage::unity_engine::ui::layoutelement::{LayoutElement,ILayoutElementMethods};
 let layout=o.get_component::<LayoutElement>();if !layout.is_null(){layout.set_ignore_layout(true);}
 label.set_alignment(engage::tm_pro::textalignmentoptions::TextAlignmentOptions::top_left());
 let rect=ITMP_TextMethods::get_rect_transform(label);
 rect.set_anchor_min(Vector2{x:0.5,y:0.5});rect.set_anchor_max(Vector2{x:0.5,y:0.5});rect.set_pivot(Vector2{x:0.5,y:1.0});
 rect.set_size_delta(Vector2{x:600.0,y:120.0});rect.set_anchored_position(Vector2{x:0.0,y:-105.0});
 // Move the complete native block, including its dividers, not layout-driven cells.
 let pos=menu_rect.get_anchored_position();menu_rect.set_anchored_position(Vector2{x:pos.x,y:pos.y+80.0});

}
pub fn install(){if MVPRoot::start_method_info().method_ptr as usize==unity::module_base()+0x1bf12a0{skyline::install_hooks!(ap_results_start);}}
