//! Bounded, non-interactive log overlay. Native compact banner visuals only.
use engage::app::{noticemanager::{NoticeManager,INoticeManagerMethods},gameuserdata::{GameUserData,IGameUserDataMethods},singletonclass_1::ISingletonClass_1Methods};
use engage::unity_engine::{object_2::{Object_2,IObject_2Methods},gameobject::{GameObject,IGameObjectMethods},component::IComponentMethods,transform::ITransformMethods,recttransform::{RectTransform,IRectTransformMethods},vector2::Vector2,canvasgroup::{CanvasGroup,ICanvasGroupMethods}};
use engage_ap_runtime::ap_log;
use std::{sync::Mutex,time::{Instant,Duration}};
use unity::{Cast,ClassIdentity};
struct Banner{id:i32,start:Instant,y:f32,base:Vector2}
struct Overlay{key:String,live:Vec<Banner>,next:Instant,pending:Option<ap_log::Entry>,last:Instant,checked:Instant}
static LIVE:Mutex<Option<Overlay>>=Mutex::new(None);
pub fn has_binding()->bool{LIVE.lock().unwrap().as_ref().is_some_and(|s|!s.key.is_empty())}
fn destroy(id:i32){let o=Object_2::find_object_from_instance_id(id);if !o.is_null(){Object_2::destroy_2(o);}}
pub fn poll(notices:NoticeManager){
 let mut state=LIVE.lock().unwrap();
 if state.is_none(){*state=Some(Overlay{key:String::new(),live:Vec::new(),next:Instant::now(),pending:None,last:Instant::now(),checked:Instant::now()-Duration::from_secs(1)});}
 let s=state.as_mut().unwrap();let now=Instant::now();let dt=now.duration_since(s.last).as_secs_f32().min(0.1);s.last=now;
 // The scalar presentation snapshot is cached; never reads game fields on worker threads.
 let key=if now.duration_since(s.checked)>=Duration::from_millis(500){s.checked=now;crate::ap_chat::binding().unwrap_or_default()}else{s.key.clone()};
 if key!=s.key{for b in s.live.drain(..){destroy(b.id);}s.key=key.clone();s.pending=None;ap_log::state().lock().unwrap().select(&key);}
 let user=GameUserData::get_instance();let allowed=!key.is_empty()&&!user.is_null()&&matches!(user.get_sequence().value,3|4)&&!notices.is_null()&&notices.can_show()&&!crate::pending_menu::is_open()&&!crate::connection_banner::active();
 s.live.retain(|b|{if now.duration_since(b.start)>Duration::from_secs(8){destroy(b.id);false}else{true}});
 let count=s.live.len();
 for (i,b) in s.live.iter_mut().enumerate(){
  let o=Object_2::find_object_from_instance_id(b.id);if o.is_null(){continue;}let Some(root)=o.try_cast::<GameObject>()else{continue;};
  root.set_active(allowed);let target=(count-1-i) as f32*80.0;b.y+=(target-b.y)*(dt*12.0).min(1.0);
  let popup=root.get_transform().find("BondPopUp");if popup.is_null(){continue;}
  let rect=popup.get_game_object().get_component::<RectTransform>();if !rect.is_null(){rect.set_anchored_position(Vector2{x:b.base.x,y:b.base.y+b.y});}
  let fade=(8.0-now.duration_since(b.start).as_secs_f32()).clamp(0.0,1.0);let group=root.get_component::<CanvasGroup>();if !group.is_null(){group.set_alpha(fade);}
 }
 if !allowed||now<s.next||s.live.len()>=4{return;}
 if s.pending.is_none(){s.pending=ap_log::state().lock().unwrap().pop_overlay(&key);}
 let Some(text)=s.pending.as_ref()else{return;};
 // One-line overlay preview; TMP ellipsis fits the actual width. Full history is unchanged.
 let flat=text.text.split_whitespace().collect::<Vec<_>>().join(" ");
 let mut preview:String=flat.chars().take(100).collect();if flat.chars().count()>100{preview.push_str("...");}
 if let Some(root)=crate::connection_banner::message(&preview,text.unit_pid.as_deref()){
  // Avoid generic AddComponent<T>: this instantiation returned null on native
  // 0.8.58. Reuse an existing group or call Unity's concrete Type overload.
  let mut group=root.get_component::<CanvasGroup>();
  if group.is_null(){
   if let Some(ty)=unity::SystemType::from_il2cpp_type(CanvasGroup::class().raw().get_type()){
    if let Some(added)=root.add_component(ty).try_cast::<CanvasGroup>(){group=added;}
   }
  }
  if group.is_null(){
   destroy(root.get_instance_id());s.pending=None;s.next=now+Duration::from_secs(1);
   engage_ap_runtime::worker::log("ap_log_overlay_component_unavailable",serde_json::json!({"component":"CanvasGroup","history_retained":true}));
   return;
  }
  group.set_interactable(false);group.set_blocks_raycasts(false);
  let popup=root.get_transform().find("BondPopUp");
  if popup.is_null(){destroy(root.get_instance_id());return;}
  let rect=popup.get_game_object().get_component::<RectTransform>();
  if rect.is_null(){destroy(root.get_instance_id());return;}
  let base=rect.get_anchored_position();
  // Retain the sampled native anchors and position. Only animate relative Y;
  // absolute offsets assumed a different canvas origin and hid the next frame.
  rect.set_anchored_position(Vector2{x:base.x,y:base.y-40.0});
  engage_ap_runtime::worker::log("ap_log_overlay_shown",serde_json::json!({"instance":root.get_instance_id(),"native_x":base.x,"native_y":base.y}));
  s.live.push(Banner{id:root.get_instance_id(),start:now,y:-40.0,base});s.pending=None;s.next=now+Duration::from_millis(1000);
 }
}
