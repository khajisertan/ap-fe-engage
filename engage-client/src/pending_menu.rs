//! Native Archipelago list/detail panel. Receipt inspection is strictly read-only.
use engage::app::{basicmenu::{BasicMenu,IBasicMenu,IBasicMenuMethods},basicmenuitem::{BasicMenuItem,IBasicMenuItem,IBasicMenuItemMethods},
 basicmenuitemcontent::{BasicMenuItemContent,IBasicMenuItemContentMethods},hubsequence::{HubSequence,IHubSequenceMethods},hubminimap::{HubMiniMap,IHubMiniMap},hubmenu::{HubMenu,HubMenu_HubMenuItem},mapsystemmenu::{MapSystemMenu,MapSystemMenu_MapSystemMenuItem},
 materiallistmenucontent::{MaterialListMenuContent,IMaterialListMenuContent},materiallistmenuitemcontent::{MaterialListMenuItemContent,IMaterialListMenuItemContent},
 materiallistmenusequence::MaterialListMenuSequence,procinst::{ProcInst,IProcInstMethods},ut::Ut};
use engage::system::collections::generic::list_1::{List_1,IList_1Methods};
use engage::tm_pro::tmp_text::ITMP_TextMethods;
use engage::unity_engine::{component::IComponentMethods,gameobject::{GameObject,IGameObjectMethods},transform::ITransformMethods,color::Color,ui::{image::Image,graphic::IGraphicMethods},recttransform::IRectTransformMethods,vector2::Vector2,ui::layoutelement::{LayoutElement,ILayoutElementMethods}};
use engage::{BasicMenuExt,BasicMenuItemExt,BasicMenuItemMethods,BasicMenuResult,TitleBar};
use engage_ap_runtime::{pending_delivery::delivery_scroll_after_refresh,tracker::{Table,Row as TrackerRow,ViewOptions,apply_view,filters,sorts},worker};
use unity::{Cast,Il2CppString,OptionalMethod,SystemObject};
use std::sync::{Mutex,atomic::{AtomicUsize,AtomicBool,Ordering}};
use std::time::{Instant,Duration};
static CHAT:AtomicBool=AtomicBool::new(false);
pub fn is_open()->bool{SEQUENCE.load(Ordering::Relaxed)!=0}
pub fn open_chat(parent:ProcInst)->bool{open_panel(parent,true)}
fn open_panel(parent:ProcInst,chat:bool)->bool{
 if is_open()||!parent.get_child().is_null(){return false;}
 CHAT.store(chat,Ordering::Relaxed);
 MaterialListMenuSequence::create_bind(parent);let seq=parent.get_child();if seq.is_null(){CHAT.store(false,Ordering::Relaxed);return false;}
 SEQUENCE.store(address(seq),Ordering::Relaxed);seq.override_class().override_virtual_method("OnDispose",unity::method_info!(sequence_dispose,0));true
}
fn chat()->bool{CHAT.load(Ordering::Relaxed)}
static SEQUENCE:AtomicUsize=AtomicUsize::new(0);
static MENU:AtomicUsize=AtomicUsize::new(0);
static RESTORE_PARENT:AtomicBool=AtomicBool::new(false);
static HIDDEN_HUB_MAP:AtomicUsize=AtomicUsize::new(0);
static OWNED_HUB_MAP:AtomicUsize=AtomicUsize::new(0);
static HUB_MAP_SUPPRESSION_LOGGED:AtomicBool=AtomicBool::new(false);
// Native Update (0x28bd15c..0x28bd17c) reapplies IsShow to the root every
// frame. Participate in that decision instead of fighting SetActive in a poll.
#[skyline::hook(offset=0x28bcf80)]
fn ap_panel_hub_map_is_show(map:HubMiniMap,method:OptionalMethod)->bool{
 let root=map.m_root();
 if MENU.load(Ordering::Relaxed)!=0&&!root.is_null()
    &&address(root)==OWNED_HUB_MAP.load(Ordering::Relaxed){
  if !HUB_MAP_SUPPRESSION_LOGGED.swap(true,Ordering::Relaxed){
   worker::log("ap_panel_hub_map_visibility_suppressed",serde_json::json!({"native_is_show":false}));
  }
  return false;
 }
 call_original!(map,method)
}
fn hub_map_object(seq:ProcInst)->Option<GameObject>{
 let mut parent=seq.get_super();
 for _ in 0..16{
  if parent.is_null(){break;}
  if let Some(hub)=parent.try_cast::<HubSequence>(){
   let map=hub.get_mini_map();
   if !map.is_null(){
    // HubMiniMap is the controller; its separately instantiated prefab root
    // owns the rendered markers/map. Disabling the controller is insufficient.
    let object=map.m_root();if !object.is_null(){return Some(object);}
   }
   break;
  }
  parent=parent.get_super();
 }
 None
}
fn conceal_hub_map(seq:ProcInst){
 if let Some(object)=hub_map_object(seq){
  OWNED_HUB_MAP.store(address(object),Ordering::Relaxed);
  HUB_MAP_SUPPRESSION_LOGGED.store(false,Ordering::Relaxed);
  let active=object.get_active_self();
  if active{HIDDEN_HUB_MAP.store(address(object),Ordering::Relaxed);object.set_active(false);}
  worker::log("ap_panel_hub_map_hidden",serde_json::json!({"target":"visual_root","was_active":active,"active_after":object.get_active_self()}));
 }else{
  worker::log("ap_panel_hub_map_missing",serde_json::json!({"target":"visual_root"}));
 }
}
fn restore_hub_map(seq:ProcInst){
 OWNED_HUB_MAP.store(0,Ordering::Relaxed);
 let hidden=HIDDEN_HUB_MAP.swap(0,Ordering::Relaxed);
 if hidden!=0{if let Some(object)=hub_map_object(seq){
  if address(object)==hidden{object.set_active(true);worker::log("ap_panel_hub_map_restored",serde_json::json!({"active_after":object.get_active_self()}));}
 }}
}
fn restore_parent(seq:ProcInst){
 restore_hub_map(seq);
 if !RESTORE_PARENT.swap(false,Ordering::Relaxed){return;}
 let parent=seq.get_super();
 if !parent.is_null(){if let Some(menu)=parent.try_cast::<BasicMenu>(){menu.set_active(true);}}
}
// Owned by the panel's native content root, so native disposal also destroys it.
// An Image without a sprite renders a solid quad; alpha 1 prevents parent UI
// or the map from bleeding through. Existing pane transforms are unchanged.
fn add_backdrop(content:MaterialListMenuContent){
 let root=content.get_game_object();
 let background=GameObject::new("AP Panel Background".into());
 background.set_layer(root.get_layer());
 let rect=background.add_component_2::<engage::unity_engine::recttransform::RectTransform>();
 rect.set_parent_2(root.get_transform(),false);
 rect.set_anchor_min(Vector2{x:0.0,y:0.0});rect.set_anchor_max(Vector2{x:1.0,y:1.0});
 rect.set_offset_min(Vector2{x:0.0,y:0.0});rect.set_offset_max(Vector2{x:0.0,y:0.0});
 let image=background.add_component_2::<Image>();
 image.set_color(Color{r:0.025,g:0.065,b:0.115,a:1.0});image.set_raycast_target(false);
 rect.set_as_first_sibling();
}
fn conceal_parent(seq:ProcInst,content:MaterialListMenuContent){
 let parent=seq.get_super();if parent.is_null(){return;}
 let Some(menu)=parent.try_cast::<BasicMenu>()else{return;};
 let old=menu.m_menu_content();if old.is_null(){return;}
 // Never disable an ancestor of our own visual root.
 if content.get_transform().is_child_of(old.get_transform()){return;}
 if old.get_game_object().get_active_self(){RESTORE_PARENT.store(true,Ordering::Relaxed);menu.set_active(false);}
}
fn set_label(content:MaterialListMenuContent,name:&str,text:&str){
 let o=Ut::find_child_game_object_2(content.get_game_object(),name);if o.is_null(){return;}
 let t=o.get_component::<engage::tm_pro::textmeshprougui::TextMeshProUGUI>();if !t.is_null(){t.set_text(text);}
}
fn tracker_label(content:MaterialListMenuContent,name:&str,x:f32,y:f32,w:f32,text:&str){
 use engage::unity_engine::object_2::{Object_2,IObject_2Methods};
 use engage::tm_pro::textalignmentoptions::TextAlignmentOptions;
 let source=content.m_item_help_text().get_game_object();
 let cloned=Object_2::instantiate_5(source,content.get_transform(),false);
 if cloned.is_null(){return;}
 let Some(o)=cloned.try_cast::<GameObject>()else{return;};
 o.set_name(name);o.set_active(true);
 use engage::unity_engine::behaviour::IBehaviourMethods;
 let localization=o.get_component::<engage::app::textmeshmessage::TextMeshMessage>();if !localization.is_null(){localization.set_enabled(false);}
 let layout=o.get_component::<LayoutElement>();if !layout.is_null(){layout.set_ignore_layout(true);}
 let t=o.get_component::<engage::tm_pro::textmeshprougui::TextMeshProUGUI>();if t.is_null(){return;}
 t.set_margin(engage::unity_engine::vector4::Vector4{x:0.0,y:0.0,z:0.0,w:0.0});
 t.set_text(text);t.set_font_size(25.0);t.set_enable_word_wrapping(false);t.set_alignment(TextAlignmentOptions::top_left());
 let rect=ITMP_TextMethods::get_rect_transform(t);rect.set_anchor_min(Vector2{x:0.5,y:0.5});rect.set_anchor_max(Vector2{x:0.5,y:0.5});rect.set_pivot(Vector2{x:0.0,y:1.0});
 rect.set_size_delta(Vector2{x:w,y:42.0});rect.set_anchored_position(Vector2{x,y});
}
fn tracker_layout(content:MaterialListMenuContent){
 // The native material list supplies scrolling rows, frame, fonts and details.
 // Place category and two-column headers above it, like the weapon shop.
 tracker_label(content,"AP Tracker Tabs",60.0,440.0,840.0,"Deliveries   Items   Locations   Hints");
 tracker_label(content,"AP Tracker Column",100.0,385.0,625.0,"Delivery");
 tracker_label(content,"AP Tracker Status",750.0,385.0,120.0,"");

 // Reuse the prefab's native header band; retain its sprite/material.
 let band=Ut::find_child_game_object_2(content.get_game_object(),"Border");
 if !band.is_null(){
  let rect=band.get_component::<engage::unity_engine::recttransform::RectTransform>();
  if !rect.is_null(){
   rect.set_parent_2(content.get_transform(),false);
   rect.set_anchor_min(Vector2{x:0.5,y:0.5});rect.set_anchor_max(Vector2{x:0.5,y:0.5});
   rect.set_pivot(Vector2{x:0.0,y:1.0});rect.set_size_delta(Vector2{x:840.0,y:40.0});
   rect.set_anchored_position(Vector2{x:45.0,y:390.0});
  }
  band.set_active(true);
  let tabs=Ut::find_child_game_object_2(content.get_game_object(),"AP Tracker Tabs");
  if !tabs.is_null(){band.get_transform().set_sibling_index(tabs.get_transform().get_sibling_index());}
 }
 // Ten visible rows: 12px top padding + 10*80px height - 9*10px
 // spacing = 722px. Clip the spare recycling rows below this boundary.
 let viewport=Ut::find_child_game_object_2(content.get_game_object(),"Viewport");
 if !viewport.is_null(){let r=viewport.get_component::<engage::unity_engine::recttransform::RectTransform>();
  if !r.is_null(){r.set_anchored_position(Vector2{x:0.0,y:-218.0});r.set_size_delta(Vector2{x:840.0,y:722.0});}
 }
 // Keep the table's left edge fixed; use the spare space to its right.
 for (name,width,x) in [("WdwMaterialList",900.0,465.0),("Contents",840.0,0.0)]{
  let search=if name=="Contents"{Ut::find_child_game_object_2(content.get_game_object(),"WdwMaterialList")}else{content.get_game_object()};
  if search.is_null(){continue;}
  let o=Ut::find_child_game_object_2(search,name);
  if !o.is_null(){let r=o.get_component::<engage::unity_engine::recttransform::RectTransform>();
   if !r.is_null(){r.set_size_delta(Vector2{x:width,y:1080.0});r.set_anchored_position(Vector2{x,y:0.0});}
  }
 }
 // The window sprite and selection frame are independently sized children;
 // changing their parent alone does not change their rendered geometry.
 let window=Ut::find_child_game_object_2(content.get_game_object(),"WdwMaterialList");
 if !window.is_null(){let frame=Ut::find_child_game_object_2(window,"Wdw");
  if !frame.is_null(){let r=frame.get_component::<engage::unity_engine::recttransform::RectTransform>();
   if !r.is_null(){r.set_anchor_min(Vector2{x:0.0,y:0.0});r.set_anchor_max(Vector2{x:1.0,y:1.0});r.set_offset_min(Vector2{x:0.0,y:0.0});r.set_offset_max(Vector2{x:0.0,y:0.0});}
  }
  let cursor=Ut::find_child_game_object_2(window,"BackCursor");
  if !cursor.is_null(){let r=cursor.get_component::<engage::unity_engine::recttransform::RectTransform>();
   if !r.is_null(){r.set_size_delta(Vector2{x:790.0,y:80.0});}
  }
  let scroll=Ut::find_child_game_object_2(window,"ScrollArea");
  if !scroll.is_null(){let r=scroll.get_component::<engage::unity_engine::recttransform::RectTransform>();
   if !r.is_null(){r.set_anchor_min(Vector2{x:0.0,y:1.0});r.set_anchor_max(Vector2{x:1.0,y:1.0});r.set_pivot(Vector2{x:0.5,y:1.0});r.set_anchored_position(Vector2{x:0.0,y:-218.0});r.set_size_delta(Vector2{x:0.0,y:722.0});}
  }
 }
 let scrollbar=Ut::find_child_game_object_2(content.get_game_object(),"Scrollbar Vertical");
 if !scrollbar.is_null(){let r=scrollbar.get_component::<engage::unity_engine::recttransform::RectTransform>();
  if !r.is_null(){r.set_anchor_min(Vector2{x:1.0,y:0.0});r.set_anchor_max(Vector2{x:1.0,y:1.0});r.set_pivot(Vector2{x:0.5,y:1.0});r.set_anchored_position(Vector2{x:-18.0,y:0.0});r.set_size_delta(Vector2{x:12.0,y:0.0});}
 }
 // Configure every pooled row before native binding/layout, including the
 // spare recycled row. Native vertical scrolling owns only the row position.
 let viewport=Ut::find_child_game_object_2(content.get_game_object(),"Viewport");
 if !viewport.is_null(){let list=Ut::find_child_game_object_2(viewport,"Content");
  if !list.is_null(){let t=list.get_transform();for i in 0..t.get_child_count(){layout_tracker_row(t.get_child(i).get_game_object());}}
 }
 // Raise the existing detail frame into the shop's upper-left information area.
 let frame=Ut::find_child_game_object_2(content.get_game_object(),"WdwSkillHelp");
 if !frame.is_null(){let rect=frame.get_component::<engage::unity_engine::recttransform::RectTransform>();
  if !rect.is_null(){rect.set_anchored_position(Vector2{x:-320.0,y:390.0});}
 }
}
struct Model{view:Table,tab:u8,last:Instant,options:[ViewOptions;4],slot:u32}
static MODEL:Mutex<Option<Model>>=Mutex::new(None);
fn address(p:impl SystemObject)->usize{p.as_instance().as_ptr() as usize}
extern "C" fn entry_help(_:BasicMenuItem,_:OptionalMethod)->Il2CppString{"View deliveries, items, locations, and hints.".into()}
// MaterialListMenuSequence inherits ProcInst.OnDispose. Clear ownership even
// when a scene transition disposes the sequence without visiting Close.
extern "C" fn sequence_dispose(seq:ProcInst,_:OptionalMethod){
 if SEQUENCE.compare_exchange(address(seq),0,Ordering::Relaxed,Ordering::Relaxed).is_ok(){
  MENU.store(0,Ordering::Relaxed);*MODEL.lock().unwrap()=None;
 }
 restore_parent(seq);
 unsafe{ProcInst::on_dispose(seq);}
}
struct Entry;
impl BasicMenuItemMethods for Entry{
 extern "C" fn get_name(_:BasicMenuItem,_:OptionalMethod)->Il2CppString{"Archipelago".into()}
 extern "C" fn a_call(this:BasicMenuItem,_:OptionalMethod)->BasicMenuResult{
  if open_panel(this.get_menu().into(),false){BasicMenuResult::se_decide()}else{BasicMenuResult::se_miss()}
 }
}
pub fn insert_entry(menu:BasicMenu,items:List_1<BasicMenuItem>){
 if items.is_null()||!(menu.try_cast::<HubMenu>().is_some()||menu.try_cast::<MapSystemMenu>().is_some()){return;}
 if crate::general_grants::presentation_snapshot().is_err(){return;}
 let item:BasicMenuItem=if menu.try_cast::<HubMenu>().is_some(){HubMenu_HubMenuItem::new().into()}else{MapSystemMenu_MapSystemMenuItem::new().into()};
 let class=item.override_class();class.override_virtual_method("GetName",unity::method_info!(Entry::get_name,0));
 class.override_virtual_method("ACall",unity::method_info!(Entry::a_call,0));
 class.override_virtual_method("BuildAttribute",unity::method_info!(Entry::build_attribute,0));
 if menu.try_cast::<MapSystemMenu>().is_some(){
  crate::depart_menu::set_battle_help(item,unity::method_info!(entry_help,0));
 }else{class.override_virtual_method("GetHelpText",unity::method_info!(entry_help,0));}
 items.add(item);
}
struct Row;
impl BasicMenuItemMethods for Row{
 extern "C" fn get_name(this:BasicMenuItem,_:OptionalMethod)->Il2CppString{this.m_name()}
}
// Native BasicMenu still dereferences a selected row while processing input.
// Keep a non-rendered inert anchor when no receipt exists; it is UI plumbing,
// never a receipt/header/action and never contributes to the queue count.
struct EmptyAnchor;
impl BasicMenuItemMethods for EmptyAnchor{
 extern "C" fn get_name(_:BasicMenuItem,_:OptionalMethod)->Il2CppString{"".into()}
 extern "C" fn a_call(_:BasicMenuItem,_:OptionalMethod)->BasicMenuResult{BasicMenuResult::new()}
}
fn snapshot(tab:u8)->Table{
 if tab==0{
  let v=crate::general_grants::pending_view();
  return Table{identity:v.identity,summary:format!("{} — {}",v.pages[0].title,v.pages[0].text),rows:v.pages.into_iter().skip(1).map(|p|TrackerRow{key:p.title.clone(),title:p.title,status:String::new(),detail:p.text,meta:Default::default()}).collect()};
 }
 let result=(||->Result<Table,String>{
  let (run,state)=crate::general_grants::mission_snapshot(false)?;
  let pending=crate::missions::tracker_pending(&run)?;
  let metadata=engage_ap_runtime::tracker::snapshot(&run.binding);
  if let Some(model)=MODEL.lock().unwrap().as_mut(){model.slot=run.binding.slot;}
  let mut table=engage_ap_runtime::tracker::build(&run,&state,&pending,&metadata,tab,engage_ap_runtime::setup_connection_ready());
  if tab==2{
   let access = engage_ap_campaign_core::locations::MissionAccess::new(&run, &state.applied_indices())?;
   engage_ap_runtime::tracker::annotate_access(&mut table,|mission|{
    if mission<=3{Ok(())}else{crate::firene::launch_from_snapshot(mission,&access)}
   });
  }Ok(table)
 })();result.unwrap_or_else(|e|Table::unavailable(&e))
}

fn filtered_snapshot(tab:u8)->Table{
 if chat(){return crate::ap_chat::table();}
 let table=snapshot(tab);
 let (options,slot)={let guard=MODEL.lock().unwrap();guard.as_ref().map(|m|(m.options[tab as usize],m.slot)).unwrap_or_default()};
 apply_view(table,tab,options,slot)
}
fn header_guide(tab:u8){
 use engage::app::{titlebar::{TitleBar as NativeTitleBar,ITitleBar,ITitleBar_Title},singletonclass_1::ISingletonClass_1Methods,keyhelptitlebarcontroller::{IKeyHelpTitleBarController,IKeyHelpTitleBarControllerMethods}};
 let bar=NativeTitleBar::get_instance();if bar.is_null(){return;}
 let title=bar.m_current_title();if title.is_null(){return;}
 let guide=title.key_help();if guide.is_null(){return;}
 let objects=guide.m_help_object();if objects.is_null(){return;}
 guide.hide();
 // Native enum: B=1, X=2, LeftRight=17. SetText uses the existing text
 // child, preserving native blue glyphs, font, and horizontal layout.
 for (index,label) in [(17,"Category"),(2,"Sort / Filter"),(1,"Back")]{

  if index==2&&tab==0&&!chat(){continue;}
  let label=if chat()&&index==2{"Chat"}else if chat()&&index==17{"History"}else{label};
  if index>=objects.get_count(){continue;}let object=objects.get_item(index);if object.is_null(){continue;}
  guide.set_text(object,label);object.set_active(true);
  object.get_transform().set_as_first_sibling();
 }
}
extern "C" fn option_name(row:BasicMenuItem,_:OptionalMethod)->Il2CppString{
 let guard=MODEL.lock().unwrap();let Some(m)=guard.as_ref()else{return "Unavailable".into();};
 let o=m.options[m.tab as usize];
 if row.m_name().to_string()=="filter"{format!("Filter: {}",filters(m.tab)[o.filter%filters(m.tab).len()]).as_str().into()}
 else{format!("Sort: {}",sorts(m.tab)[o.sort%sorts(m.tab).len()]).as_str().into()}
}
extern "C" fn option_cycle(row:BasicMenuItem,_:OptionalMethod)->BasicMenuResult{
 {let mut guard=MODEL.lock().unwrap();let Some(m)=guard.as_mut()else{return BasicMenuResult::se_miss();};
 let tab=m.tab;let o=&mut m.options[tab as usize];
 if row.m_name().to_string()=="filter"{o.filter=(o.filter+1)%filters(tab).len();}else{o.sort=(o.sort+1)%sorts(tab).len();}}
 row.get_menu().rebuild_instant(false);BasicMenuResult::se_decide()
}
extern "C" fn open_options(menu:BasicMenu,_:OptionalMethod)->BasicMenuResult{
 if chat(){return crate::ap_chat::compose(menu);}
 use engage::app::{basicdialog::{BasicDialog,IBasicDialogMethods},basicdialogitemno::BasicDialogItemNo};
 let tab={let guard=MODEL.lock().unwrap();let Some(m)=guard.as_ref()else{return BasicMenuResult::se_miss();};m.tab};
 let parent:ProcInst=menu.into();if tab==0||!parent.get_child().is_null(){return BasicMenuResult::se_miss();}
 let list=List_1::<BasicMenuItem>::new();
 for key in ["filter","sort"]{
  if tab==1&&key=="filter"{continue;}
  let row:BasicMenuItem=BasicDialogItemNo::new_2("".into()).into();row.set_m_name(key.into());
  let class=row.override_class();class.override_virtual_method("GetName",unity::method_info!(option_name,0));
  class.override_virtual_method("ACall",unity::method_info!(option_cycle,0));list.add(row);
 }
 list.add(BasicDialogItemNo::new_2("Done".into()).into());
 let dialog=BasicDialog::create_basic_dialog_bind(parent,list);if dialog.is_null(){return BasicMenuResult::se_miss();}
 dialog.set_m_reserved_select_index(0);dialog.set_m_reserved_scroll_index(0);
 dialog.set_text("Sort / Filter\nSelect a setting to cycle its choices.\nDone or B applies and returns.");
 BasicMenuResult::se_decide()
}
extern "C" fn resume_panel(menu:BasicMenu,_:OptionalMethod){
 unsafe{BasicMenu::on_resume(menu.as_instance());}
 let tab={let guard=MODEL.lock().unwrap();let Some(m)=guard.as_ref()else{return;};m.tab};
 replace(menu,filtered_snapshot(tab),tab,false);
}

fn rows(view:&Table)->List_1<BasicMenuItem>{
 let list=List_1::<BasicMenuItem>::new();
 for item in &view.rows{let row=BasicMenuItem::new_impl::<Row>();row.set_m_name(item.title.as_str().into());list.add(row);}
 if list.get_count()==0{let row=BasicMenuItem::new_impl::<EmptyAnchor>();row.set_m_name("".into());list.add(row);}
 list
}
extern "C" fn name(_:BasicMenu,_:OptionalMethod)->Il2CppString{"Archipelago — Deliveries".into()}
extern "C" fn row_select(this:BasicMenuItem,_:OptionalMethod){
 unsafe{BasicMenuItem::on_select(this);}render(this.get_menu());
}
extern "C" fn row_width(_:BasicMenuItem,_:OptionalMethod)->f32{if chat(){1630.0}else{790.0}}
fn wire_rows(list:List_1<BasicMenuItem>){
 for i in 0..list.get_count(){let class=list.get_item(i).override_class();
  class.override_virtual_method("OnSelect",unity::method_info!(row_select,0));
  class.override_virtual_method("GetWidth",unity::method_info!(row_width,0));
 }
}
fn render(menu:BasicMenu){
 let raw_content=menu.m_menu_content();if raw_content.is_null(){return;}
 let Some(content)=raw_content.try_cast::<MaterialListMenuContent>()else{return;};
 let guard=MODEL.lock().unwrap();let Some(model)=guard.as_ref()else{return;};
 let view=&model.view;menu.set_cursor_hide(view.rows.is_empty());
 if chat(){
  TitleBar::open_header("Archipelago","Log / Chat","");header_guide(0);
  set_label(content,"AP Tracker Tabs",&view.summary);return;
 }
 let category=["Deliveries","Items","Locations","Hints"][model.tab as usize];
 let help=if model.tab==0{category.to_string()}else{format!("{} — {}",category,model.options[model.tab as usize].label(model.tab))};
 TitleBar::open_header("Archipelago",help.as_str(),"");header_guide(model.tab);
 let page=view.rows.get(menu.get_select_index().max(0) as usize);
 let body=match page{Some(page)=>format!("{}\n\n{}\n\n{}",page.title,page.detail,view.summary),None=>format!("{}\n\n{}",if model.tab!=0&&model.options[model.tab as usize].filter!=0{"No matching entries."}else if model.tab==3{"No revealed hints to display."}else{"No entries to display."},view.summary)};
 let text=content.m_item_help_text();if !text.is_null(){text.set_text(body.as_str());}
 set_label(content,"AP Tracker Tabs",&(0..4).map(|i|if i==model.tab{format!("[{}]",["Deliveries","Items","Locations","Hints"][i as usize])}else{["Deliveries","Items","Locations","Hints"][i as usize].into()}).collect::<Vec<String>>().join("   "));
 let (left,right)=match model.tab{1=>("Item","Received"),2=>("Location","Checked"),3=>("Hint","Found"),_=>("Delivery","")};
 set_label(content,"AP Tracker Column",left);set_label(content,"AP Tracker Status",right);
 // Update recycled native value widgets without rebuilding the menu/cursor.
 for i in 0..menu.m_full_menu_item_list().get_count(){
  let row=menu.m_full_menu_item_list().get_item(i);
  // Logical rows need not have a visual: native pooling leaves off-screen
  // rows (and the opening empty anchor) unbound. try_cast panics on null.
  let visual=row.get_menu_item_content();if visual.is_null(){continue;}
  if let Some(c)=visual.try_cast::<MaterialListMenuItemContent>(){let value=c.m_value();if !value.is_null(){value.get_game_object().set_active(model.tab!=0&&!view.rows.is_empty());value.set_text(view.rows.get(i as usize).map(|r|r.status.as_str()).unwrap_or(""));}}
 }
}
fn replace(menu:BasicMenu,next:Table,tab:u8,reset:bool){
 let mut guard=MODEL.lock().unwrap();let Some(model)=guard.as_mut()else{return;};
 let changed=reset||model.view.identity!=next.identity||!model.view.rows.iter().map(|r|(&r.key,&r.title)).eq(next.rows.iter().map(|r|(&r.key,&r.title)));
 let old_index=menu.get_select_index();
 let index=if reset{0}else{engage_ap_runtime::tracker::selection(&model.view,&next,old_index)};
 let scroll=if reset{0}else{delivery_scroll_after_refresh(old_index,menu.get_scroll_index(),index,next.rows.len(),menu.get_show_row_num())};
 model.view=next;model.tab=tab;model.last=Instant::now();
 if !changed{drop(guard);render(menu);return;}
 let empty=model.view.rows.is_empty();let list=rows(&model.view);drop(guard);
 menu.set_cursor_hide(empty);wire_rows(list);
 for i in 0..list.get_count(){let row=list.get_item(i);row.set_m_menu(menu);row.set_m_full_index(i);}
 menu.set_m_full_menu_item_list(list);menu.set_m_reserved_select_index(index);menu.set_m_reserved_scroll_index(scroll);
 menu.set_m_memory_display_index((index-scroll).max(0));menu.rebuild_instant(false);
 menu.update_select_index_old();menu.update_scroll_index_old();render(menu);
}
extern "C" fn tick(menu:BasicMenu,_:OptionalMethod)->BasicMenuResult{
 let proc:ProcInst=menu.into();if !proc.get_child().is_null(){return BasicMenuResult::new();}
 
 let tab={let guard=MODEL.lock().unwrap();match guard.as_ref(){Some(m) if m.last.elapsed()>=Duration::from_secs(1)=>m.tab,_=>return BasicMenuResult::new()}};
 replace(menu,filtered_snapshot(tab),tab,false);BasicMenuResult::new()
}
fn change_tab(menu:BasicMenu,delta:u8){
 if chat(){crate::ap_chat::page(delta==3);replace(menu,crate::ap_chat::table(),0,true);return;}
 let tab={let guard=MODEL.lock().unwrap();let Some(m)=guard.as_ref()else{return;};(m.tab+delta)%4};
 let started=Instant::now();let next=filtered_snapshot(tab);let snapshot_us=started.elapsed().as_micros();
 let row_count=next.rows.len();let rebuild=Instant::now();replace(menu,next,tab,true);
 #[cfg(feature="admission-fixture")]
 worker::log("ap_tracker_tab_timing",serde_json::json!({"tab":tab,"rows":row_count,"snapshot_us":snapshot_us,"rebuild_us":rebuild.elapsed().as_micros()}));
 #[cfg(not(feature="admission-fixture"))]
 let _=(snapshot_us,row_count,rebuild);
 worker::log("ap_tracker_tab",serde_json::json!({"tab":tab,"read_only":true}));
}
extern "C" fn tab_left(menu:BasicMenu,trigger:bool,_:OptionalMethod){if trigger{change_tab(menu,3);}}
extern "C" fn tab_right(menu:BasicMenu,trigger:bool,_:OptionalMethod){if trigger{change_tab(menu,1);}}
// The panel owns Back independently of any selected receipt, including zero rows.
extern "C" fn panel_back(_:BasicMenu,_:OptionalMethod)->BasicMenuResult{
 worker::log("ap_panel_back_requested",serde_json::json!({}));
 BasicMenuResult::close_cancel()
}
extern "C" fn dispose(menu:BasicMenu,_:OptionalMethod){
 MENU.store(0,Ordering::Relaxed);*MODEL.lock().unwrap()=None;
 unsafe{BasicMenu::on_dispose(menu);}
}
// Scope the native row builder by its owner, including recycled/cloned rows.
// Native material rows inspect inventory; AP rows only render the snapshot.
fn layout_tracker_row(object:GameObject){
 let layout=object.get_component::<LayoutElement>();
 if !layout.is_null(){layout.set_preferred_width(if chat(){1630.0}else{790.0});layout.set_min_height(80.0);}
 // Content's vertical layout has 25px left padding. Name starts another
 // 30px in; status starts 680px in. Both match the panel's column headings.
 for (name,x,width) in [("Name",30.0,if chat(){1540.0}else{625.0}),("Count",680.0,120.0)]{
  let o=Ut::find_child_game_object_2(object,name);if o.is_null(){continue;}
  let text=o.get_component::<engage::tm_pro::textmeshprougui::TextMeshProUGUI>();if text.is_null(){continue;}
  let r=o.get_component::<engage::unity_engine::recttransform::RectTransform>();if r.is_null(){continue;}
  r.set_anchor_min(Vector2{x:0.0,y:0.5});r.set_anchor_max(Vector2{x:0.0,y:0.5});r.set_pivot(Vector2{x:0.0,y:0.5});
  r.set_size_delta(Vector2{x:width,y:64.0});r.set_anchored_position(Vector2{x,y:0.0});
  text.set_margin(engage::unity_engine::vector4::Vector4{x:0.0,y:0.0,z:0.0,w:0.0});
  text.set_font_size(26.0);text.set_enable_auto_sizing(false);text.set_line_spacing(0.0);text.set_rich_text(false);
  text.set_enable_word_wrapping(name=="Name");text.set_alignment(engage::tm_pro::textalignmentoptions::TextAlignmentOptions::left());
 }
}
#[skyline::hook(offset=0x25c92b0)]
fn ap_panel_row_build(content:MaterialListMenuItemContent,item:BasicMenuItem,method:OptionalMethod){
 if item.is_null()||address(item.get_menu())!=MENU.load(Ordering::Relaxed){call_original!(content,item,method);return;}
 let base:BasicMenuItemContent=content.into();
 unsafe{BasicMenuItemContent::build(base,item);}
 let empty=item.m_name().to_string().is_empty();
 base.get_game_object().set_active(!empty);
 if empty{return;}
 if !content.m_icon().is_null(){content.m_icon().get_game_object().set_active(false);}
 if !content.m_value().is_null(){
  let value=content.m_value();value.set_rich_text(false);value.set_font_size(24.0);value.set_enable_auto_sizing(false);
  let guard=MODEL.lock().unwrap();let data=guard.as_ref().and_then(|m|m.view.rows.get(item.m_full_index() as usize));

  value.set_text(data.map(|r|r.status.as_str()).unwrap_or(""));value.get_game_object().set_active(data.is_some_and(|r|!r.status.is_empty()));
 }
 layout_tracker_row(base.get_game_object());
}
#[skyline::hook(offset=0x25c9e10)]
fn ap_panel_sequence_open(seq:MaterialListMenuSequence,method:OptionalMethod){
 if address(seq)!=SEQUENCE.load(Ordering::Relaxed){call_original!(seq,method);return;}
 worker::log("ap_panel_open_begin",serde_json::json!({}));
 let content=MaterialListMenuContent::create();
 if content.is_null(){worker::log("ap_panel_failed",serde_json::json!({"stage":"content"}));return;}
 add_backdrop(content);
 // Hide the native material category controls and headings for this instance.
 for label in ["Category","Stock","DetailTitle","Message2"]{
  let object=Ut::find_child_game_object_2(content.get_game_object(),label);
  if !object.is_null(){object.set_active(false);}
 }
 let detail=content.m_item_help_text();
 if !detail.is_null(){detail.set_rich_text(false);detail.set_font_size(26.0);detail.set_enable_auto_sizing(false);detail.set_line_spacing(0.0);detail.set_enable_word_wrapping(true);
  let layout=detail.get_component_2::<LayoutElement>();
  if !layout.is_null(){layout.set_preferred_width(500.0);layout.set_preferred_height(650.0);}
  ITMP_TextMethods::get_rect_transform(detail).set_size_delta(Vector2{x:500.0,y:650.0});}
 tracker_layout(content);
 if chat(){chat_layout(content);}
 let view=if chat(){crate::ap_chat::table()}else{snapshot(0)};let list=rows(&view);wire_rows(list);
 *MODEL.lock().unwrap()=Some(Model{view,tab:0,last:Instant::now(),options:[ViewOptions::default();4],slot:0});
 let menu=<BasicMenu as BasicMenuExt>::build(list,content.into());MENU.store(address(menu),Ordering::Relaxed);
 let class=menu.override_class();class.override_virtual_method("GetName",unity::method_info!(name,0));
 class.override_virtual_method("BCall",unity::method_info!(panel_back,0));
 class.override_virtual_method("XCall",unity::method_info!(open_options,0));
 class.override_virtual_method("OnResume",unity::method_info!(resume_panel,0));
 class.override_virtual_method("KeyLeft",unity::method_info!(tab_left,1));class.override_virtual_method("KeyRight",unity::method_info!(tab_right,1));
 class.override_virtual_method("CustomCall",unity::method_info!(tick,0));class.override_virtual_method("OnDispose",unity::method_info!(dispose,0));
 menu.create_bind(seq,BasicMenuExt::create_default_desc(menu),"ArchipelagoPanel");menu.bind_parent_menu();
 // Match MaterialListMenu.CreateBind (0x25c78d8..0x25c78ec): reserve one
 // content row for native scrolling instead of letting selection leave view.
 menu.set_show_row_num((menu.get_show_row_max()-1).clamp(1,10));
 conceal_parent(seq.into(),content);conceal_hub_map(seq.into());
 render(menu);
 worker::log("ap_panel_opened",serde_json::json!({"layout":"native_material_list_detail","read_only":true}));
}
#[skyline::hook(offset=0x25ca050)]
fn ap_panel_sequence_close(seq:MaterialListMenuSequence,method:OptionalMethod){
 if address(seq)==SEQUENCE.load(Ordering::Relaxed){SEQUENCE.store(0,Ordering::Relaxed);MENU.store(0,Ordering::Relaxed);*MODEL.lock().unwrap()=None;TitleBar::close_header();restore_parent(seq.into());}
 call_original!(seq,method);
}
pub fn install(){skyline::install_hooks!(ap_panel_sequence_open,ap_panel_sequence_close,ap_panel_row_build,ap_panel_hub_map_is_show);}

fn chat_layout(content:MaterialListMenuContent){
 let root=content.get_game_object();
 for name in ["WdwSkillHelp","Border","AP Tracker Column","AP Tracker Status"]{let o=Ut::find_child_game_object_2(root,name);if !o.is_null(){o.set_active(false);}}
 let window=Ut::find_child_game_object_2(root,"WdwMaterialList");
 for (parent,name,w,x) in [(root,"WdwMaterialList",1740.0,0.0),(window,"Contents",1680.0,0.0),(root,"Viewport",1680.0,0.0)]{
  if parent.is_null(){continue;}let o=Ut::find_child_game_object_2(parent,name);if o.is_null(){continue;}let r=o.get_component::<engage::unity_engine::recttransform::RectTransform>();if r.is_null(){continue;}
  let size=r.get_size_delta();let pos=r.get_anchored_position();r.set_size_delta(Vector2{x:w,y:size.y});r.set_anchored_position(Vector2{x,y:pos.y});
 }
 let o=Ut::find_child_game_object_2(root,"AP Tracker Tabs");
 if !o.is_null(){
  let t=o.get_component::<engage::tm_pro::textmeshprougui::TextMeshProUGUI>();
  if !t.is_null(){
   t.set_rich_text(false);
   t.set_parse_ctrl_characters(false);
   t.set_max_visible_lines(2);
   t.set_overflow_mode(engage::tm_pro::textoverflowmodes::TextOverflowModes::ellipsis());
   let r=ITMP_TextMethods::get_rect_transform(t);
   r.set_anchored_position(Vector2{x:-790.0,y:435.0});r.set_size_delta(Vector2{x:1580.0,y:80.0});
  }
 }
 let cursor=Ut::find_child_game_object_2(window,"BackCursor");if !cursor.is_null(){let r=cursor.get_component::<engage::unity_engine::recttransform::RectTransform>();if !r.is_null(){r.set_size_delta(Vector2{x:1630.0,y:80.0});}}
}
