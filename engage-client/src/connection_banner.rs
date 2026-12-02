//! A private BondPopUp prefab instance; never calls bond Create/SetIcon/reward APIs.
use engage::app::{bondpopupcontroller::{BondPopUpController,IBondPopUpController},gameui::GameUI,resourcemanager_2::ResourceManager_2,noticemanager::{NoticeManager,INoticeManagerMethods},gameuserdata::{GameUserData,IGameUserDataMethods},singletonclass_1::ISingletonClass_1Methods,textmeshmessage::TextMeshMessage};
use engage::unity_engine::{object_2::{Object_2,IObject_2Methods},gameobject::{GameObject,IGameObjectMethods},component::IComponentMethods,transform::ITransformMethods,behaviour::IBehaviourMethods,animator::IAnimatorMethods,vector2::Vector2,vector3::Vector3,recttransform::{RectTransform,IRectTransformMethods},ui::{image::Image,layoutelement::{LayoutElement,ILayoutElementMethods}}};
use engage::tm_pro::{textmeshprougui::TextMeshProUGUI,tmp_text::ITMP_TextMethods};
use engage_ap_runtime::{connection_banner as state,worker};
use std::{sync::Mutex,time::Instant};
use unity::{Cast,ClassIdentity};
// PrefabPath is a C# const, not populated static storage. Verified in local metadata.
const PREFAB:&str="UI/Hub/ReliancePopUp/Prefabs/BondPopUpRoot";
fn instantiate_toast(parent: GameObject) -> GameObject {
 let root = ResourceManager_2::instantiate(PREFAB, parent);
 if !root.is_null() {
  // Keep AP banners below both default-order UI (0) and BasicMenu (500),
  // including when a banner is instantiated after the menu has opened.
  let priority = engage::app::gameui::GameUI_Priority { value: -1 };
  GameUI::try_set_sort_order(root, priority);
  root.get_transform().set_as_first_sibling();
 }
 root
}
struct Live {id:i32,generation:u64,result:state::Result,start:Instant}
static LIVE:Mutex<Option<Live>>=Mutex::new(None);
static FAILED:Mutex<Option<u64>>=Mutex::new(None);
static LOADING:Mutex<bool>=Mutex::new(false);
fn destroy(id:i32){let o=Object_2::find_object_from_instance_id(id);if !o.is_null(){Object_2::destroy_2(o);}}
fn child(root:GameObject,path:&str)->Option<GameObject>{let t=root.get_transform().find(path);if t.is_null(){None}else{Some(t.get_game_object())}}
pub fn leave_gameplay() {
 state::begin(false);
 if let Some(active) = LIVE.lock().unwrap().take() {
  destroy(active.id);
  worker::log("ap_connection_banner_closed_at_title", serde_json::json!({"generation":active.generation}));
 }
}

pub fn poll(notices:NoticeManager){
 let mut live=LIVE.lock().unwrap();
 if let Some(active)=live.as_ref(){
  let pending=state::candidate();
  let warning=active.result==state::Result::ReceiptConflict;
  let expired=if warning{
   pending!=Some((active.generation,active.result)) || Object_2::find_object_from_instance_id(active.id).is_null()
  }else{active.start.elapsed().as_secs_f32()>=5.0 || pending.is_some_and(|(_,r)|r==state::Result::ReceiptConflict)};
  if active.generation!=state::generation()||expired{
   destroy(active.id);worker::log("ap_connection_banner_closed",serde_json::json!({"generation":active.generation}));*live=None;
  }else{return;}
 }
 let Some(key)=state::candidate()else{return;};
 if *FAILED.lock().unwrap()==Some(key.0){return;}
 let user=GameUserData::get_instance();
 if user.is_null()||!matches!(user.get_sequence().value,2..=5)||notices.is_null()||!notices.can_show(){return;}
 if crate::general_grants::presentation_snapshot().is_err(){return;}
 let parent=GameUI::get_root();if parent.is_null(){return;}
 let mut loading=LOADING.lock().unwrap();
 if !*loading{BondPopUpController::load_prefab_async();*loading=true;return;}
 if BondPopUpController::is_loading_prefab(){return;}
 worker::log("ap_connection_banner_instantiating",serde_json::json!({"path":PREFAB}));
 let root=instantiate_toast(parent);
 if root.is_null(){*FAILED.lock().unwrap()=Some(key.0);worker::log("ap_connection_banner_prefab_unavailable",serde_json::json!({}));return;}
 worker::log("ap_connection_banner_instantiated",serde_json::json!({"instance":root.get_instance_id()}));
 // Disable the native auto-destruction controller before the next Unity frame.
 let controller=root.get_component::<BondPopUpController>();
 if controller.is_null(){destroy(root.get_instance_id());return;}
 controller.set_enabled(false);
 let result=(||->Option<()>{
  let contents="BondPopUp/Contents";
  child(root,&format!("{contents}/IconRoot"))?.get_transform().set_as_first_sibling();
  child(root,&format!("{contents}/UnitGrp"))?.set_active(false);
  child(root,&format!("{contents}/IconRoot/Image1"))?.set_active(false);
  let icon=child(root,&format!("{contents}/IconRoot/Image0"))?.get_component::<Image>();
  if !crate::guest_indicators::ap_icon(icon,Some(crate::guest_indicators::ApIcon::Item)){return None;}
  let text=child(root,&format!("{contents}/TextRoot/Text"))?;
  let localization=text.get_component::<TextMeshMessage>();if !localization.is_null(){localization.set_enabled(false);}
  let label=text.get_component::<TextMeshProUGUI>();if label.is_null(){return None;}
  label.set_text(key.1.text());
  let animator=controller.m_animator();if animator.is_null(){return None;}
  // Sample the fully open pose of the two-second native clip, then hold it.
  animator.play_3("BondPopUp",0,0.25f32);animator.update(0.0f32);animator.set_speed(0.0f32);animator.set_enabled(false);
  // Native IconRoot ignores layout and floats 180 pixels away. Give the AP
  // logo an actual row slot, after sampling so animation cannot restore offsets.
  let slot=child(root,&format!("{contents}/IconRoot"))?;
  let layout=slot.get_component::<LayoutElement>();if layout.is_null(){return None;}
  layout.set_ignore_layout(false);layout.set_min_width(56.0f32);layout.set_preferred_width(56.0f32);
  layout.set_min_height(56.0f32);layout.set_preferred_height(56.0f32);
  let image_rect=icon.get_component_2::<RectTransform>();if image_rect.is_null(){return None;}
  image_rect.set_size_delta(Vector2{x:36.,y:36.});image_rect.set_anchored_position(Vector2{x:0.,y:0.});
  image_rect.set_local_scale(Vector3{x:1.,y:1.,z:1.});
  let frame=child(root,"BondPopUp/Wdw")?.get_component::<RectTransform>();if frame.is_null(){return None;}
  // Native -40 height inset assumes large portraits; keep its sliced sprite
  // and color but fit a compact 56-pixel content row with eight pixels padding.
  frame.set_size_delta(Vector2{x:0.,y:8.});
  if key.1==state::Result::ReceiptConflict{
   use engage::unity_engine::{color::Color,ui::graphic::IGraphicMethods};
   let background=frame.get_component_2::<Image>();if background.is_null(){return None;}
   background.set_color(Color{r:0.80,g:0.10,b:0.12,a:1.0});
  }
  Some(())
 })();
 if result.is_none(){*FAILED.lock().unwrap()=Some(key.0);destroy(root.get_instance_id());worker::log("ap_connection_banner_layout_unavailable",serde_json::json!({}));return;}
 state::shown(key);*live=Some(Live{id:root.get_instance_id(),generation:key.0,result:key.1,start:Instant::now()});
 worker::log("ap_connection_banner_shown",serde_json::json!({"result":key.1.text(),"persistent":key.1==state::Result::ReceiptConflict,"generation":key.0,"prefab":"BondPopUpRoot"}));
}

/// Independently owned copy of the already-qualified compact connection banner.
/// No notice queue, reward API or connection-state acknowledgement is touched.
pub fn message(message:&str,unit_pid:Option<&str>)->Option<GameObject>{
 let parent=GameUI::get_root();if parent.is_null(){return None;}
 let mut loading=LOADING.lock().unwrap();if !*loading{BondPopUpController::load_prefab_async();*loading=true;return None;}
 if BondPopUpController::is_loading_prefab(){return None;}
 let root=instantiate_toast(parent);if root.is_null(){return None;}
 // Disable the native auto-destruction controller before the next Unity frame.
 let controller=root.get_component::<BondPopUpController>();
 if controller.is_null(){destroy(root.get_instance_id());return None;}
 controller.set_enabled(false);
 let result=(||->Option<()>{
  let contents="BondPopUp/Contents";
  child(root,&format!("{contents}/IconRoot"))?.get_transform().set_as_first_sibling();
  child(root,&format!("{contents}/UnitGrp"))?.set_active(false);
  child(root,&format!("{contents}/IconRoot/Image1"))?.set_active(false);
  let icon=child(root,&format!("{contents}/IconRoot/Image0"))?.get_component::<Image>();
  if !crate::guest_indicators::ap_icon(icon,Some(crate::guest_indicators::ApIcon::Item)){return None;}
  let text=child(root,&format!("{contents}/TextRoot/Text"))?;
  let localization=text.get_component::<TextMeshMessage>();if !localization.is_null(){localization.set_enabled(false);}
  let label=text.get_component::<TextMeshProUGUI>();if label.is_null(){return None;}
  label.set_text(message);label.set_rich_text(false);
  let text_slot=child(root,&format!("{contents}/TextRoot"))?;
  let mut text_layout=text_slot.get_component::<LayoutElement>();
  if text_layout.is_null(){
   let ty=unity::SystemType::from_il2cpp_type(LayoutElement::class().raw().get_type())?;
   text_layout=text_slot.add_component(ty).try_cast::<LayoutElement>()?;
  }
  if text_layout.is_null(){return None;}
  text_layout.set_ignore_layout(false);text_layout.set_min_width(660.0);text_layout.set_preferred_width(660.0);text_layout.set_min_height(70.0);text_layout.set_preferred_height(70.0);
  ITMP_TextMethods::get_rect_transform(label).set_size_delta(Vector2{x:660.0,y:70.0});
  let animator=controller.m_animator();if animator.is_null(){return None;}
  // Sample the fully open pose of the two-second native clip, then hold it.
  animator.play_3("BondPopUp",0,0.25f32);animator.update(0.0f32);animator.set_speed(0.0f32);animator.set_enabled(false);
  label.set_enable_auto_sizing(false);label.set_font_size(26.0);
  label.set_enable_word_wrapping(false);label.set_max_visible_lines(1);
  label.set_overflow_mode(engage::tm_pro::textoverflowmodes::TextOverflowModes::ellipsis());
  label.set_alignment(engage::tm_pro::textalignmentoptions::TextAlignmentOptions::left());
  ITMP_TextMethods::get_rect_transform(label).set_size_delta(Vector2{x:660.0,y:70.0});
  // Native IconRoot ignores layout and floats 180 pixels away. Give the AP
  // logo an actual row slot, after sampling so animation cannot restore offsets.
  let slot=child(root,&format!("{contents}/IconRoot"))?;
  let layout=slot.get_component::<LayoutElement>();if layout.is_null(){return None;}
  layout.set_ignore_layout(false);layout.set_min_width(56.0f32);layout.set_preferred_width(56.0f32);
  layout.set_min_height(56.0f32);layout.set_preferred_height(56.0f32);
  let image_rect=icon.get_component_2::<RectTransform>();if image_rect.is_null(){return None;}
  image_rect.set_size_delta(Vector2{x:36.,y:36.});image_rect.set_anchored_position(Vector2{x:0.,y:0.});
  image_rect.set_local_scale(Vector3{x:1.,y:1.,z:1.});
  let frame=child(root,"BondPopUp/Wdw")?.get_component::<RectTransform>();if frame.is_null(){return None;}
  // Native -40 height inset assumes large portraits; keep its sliced sprite
  // and color but fit a compact 56-pixel content row with eight pixels padding.
  frame.set_size_delta(Vector2{x:0.,y:8.});
  // Reuse the prefab's native palette-aware UnitIcon, not a copied texture.
  if let Some(pid)=unit_pid{
   use engage::app::{unitpool::UnitPool,uniticon::IUnitIconMethods};
   let unit=UnitPool::try_get_from_person(pid,false);let sprite=controller.m_unit_icon();
   if !unit.is_null()&&!sprite.is_null(){
    sprite.set_icon(unit);
    let object=sprite.get_game_object();let transform=object.get_transform();
    transform.set_parent_2(slot.get_transform(),false);object.set_active(true);
    let rect=object.get_component::<RectTransform>();
    if !rect.is_null(){
     // UnitGrp's original corner anchors/pivot survive reparenting. Reset
     // them before centering inside the compact icon slot. Unit art includes
     // transparent padding, so its rect is larger than the AP logo's rect.
     // Give wide mounted sprites a little breathing room before the text.
     layout.set_min_width(72.0f32);layout.set_preferred_width(72.0f32);
     // Preserve the shared 716px content width: 72 + 644 == 56 + 660.
     text_layout.set_min_width(644.0f32);text_layout.set_preferred_width(644.0f32);
     ITMP_TextMethods::get_rect_transform(label).set_size_delta(Vector2{x:644.0,y:70.0});
     rect.set_anchor_min(Vector2{x:0.5,y:0.5});rect.set_anchor_max(Vector2{x:0.5,y:0.5});
     rect.set_pivot(Vector2{x:0.5,y:0.5});rect.set_size_delta(Vector2{x:80.,y:80.});
     rect.set_anchored_position(Vector2{x:-8.,y:0.});rect.set_local_scale(Vector3{x:1.,y:1.,z:1.});
     icon.get_game_object().set_active(false);
    }
   }
  }
  Some(())
 })();
 if result.is_none(){destroy(root.get_instance_id());return None;}Some(root)
}
pub fn active()->bool{LIVE.lock().unwrap().is_some()}
