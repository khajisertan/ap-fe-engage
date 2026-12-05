//! Native Settings-style Depart submenus and tactical Retreat entry.
//! Rows carry the originating binding; every action rechecks it and live access.
use engage::app::{basicmenu::{BasicMenu,IBasicMenu,IBasicMenuMethods},
 basicmenucontent::{BasicMenuContent,IBasicMenuContent,IBasicMenuContentMethods},
 basicmenuitemcontent::IBasicMenuItemContentMethods,
 basicmenuitem::{BasicMenuItem,IBasicMenuItem,IBasicMenuItemMethods},
 basicdialog::{BasicDialog,IBasicDialogMethods},basicdialogitemno::BasicDialogItemNo,
 hubmenu::{HubMenu,HubMenu_HubMenuItem,IHubMenu_HubMenuItemMethods,HubMenu_NextItem,HubMenu_NextChapterItem,HubMenu_GmapItem,HubMenu_SubSystemMenu},
 mapsystemmenu::{MapSystemMenu,MapSystemMenu_MapSystemMenuItem},procinst::{ProcInst,IProcInstMethods}};
use engage::system::collections::generic::list_1::{List_1,IList_1Methods};
use engage::{BasicMenuItemMethods,BasicMenuItemAttribute,BasicMenuResult};
use engage_ap_runtime::worker;
use unity::{Cast,Il2CppString,OptionalMethod,SystemObject};
use engage::unity_engine::{color::Color,recttransform::IRectTransformMethods,transform::ITransformMethods,vector3::Vector3};
use std::cell::RefCell;
use engage::tm_pro::{tmp_fontasset::ITMP_FontAssetMethods,tmp_text::ITMP_TextMethods};
use crate::depart_policy::{CheckProgress,GROUPS};
use engage_ap_campaign_core::run::Run;
use engage_ap_campaign_core::mission::supported;
use engage_ap_runtime::general_delivery::SaveState;

struct RowStatus {
    access: Result<(), String>,
    checks: CheckProgress,
}

struct DepartStatus {
    binding: String,
    groups: Vec<RowStatus>,
    missions: std::collections::BTreeMap<u8, RowStatus>,
}

thread_local! {
    static STAGED: RefCell<Option<Vec<String>>> = const { RefCell::new(None) };
    static STATUS: RefCell<Option<DepartStatus>> = const { RefCell::new(None) };
}

fn binding()->Result<String,String>{crate::general_grants::presentation_snapshot().map(|s|s.0)}
fn cache_status(run:&Run,state:&SaveState,selected_group:Option<u8>){
 let binding=run.binding.key();
 let mut counts=[(0,0);256];
 for location in run.binding.contract.locations(){
  let (total,left)=&mut counts[usize::from(location.mission)];
  *total+=1;
  if !run.local_checks.contains(&location.code)&&!run.server_checks.contains(&location.code){*left+=1;}
 }
 let view=engage_ap_campaign_core::locations::MissionAccess::new(run, &state.applied_indices());
 let mut mission_rows=std::collections::BTreeMap::new();
 let groups=GROUPS.iter().enumerate().map(|(group,(_,missions))|{
  let mut checks=CheckProgress::default();
  let mut access=Err("No available missions.".into());
  let mut first=true;
  for m in missions.iter().copied().filter(|&m|supported(&run.binding.contract,m)){
   let (total,left)=counts[usize::from(m)];
   let mut accessible=false;
   let show_mission=selected_group==Some(group as u8);
   if show_mission || access.is_err() || (!checks.ready && left>0){
    let status=if m<=3{Ok(())}else{view.as_ref().map_err(|e|e.to_string()).and_then(|v|crate::firene::launch_from_snapshot(m,v))};
    accessible=status.is_ok();
    if show_mission{
     let mut mission_checks=CheckProgress::default();
     mission_checks.include_mission(total,left,accessible);
     mission_rows.insert(m,RowStatus{access:status.clone(),checks:mission_checks});
    }
    if first||accessible{access=status;}
   }
   checks.include_mission(total,left,accessible);
   first=false;
  }
  RowStatus{access,checks}
 }).collect();
 STATUS.with(|cache|*cache.borrow_mut()=Some(DepartStatus{binding,groups,missions:mission_rows}));
}
fn row_status<T>(key:&str,kind:char,id:u8,read:impl FnOnce(&RowStatus)->T)->Option<T>{
 STATUS.with(|cache|{
  let cached=cache.borrow();
  let status=cached.as_ref()?;
  if status.binding!=key{return None;}
  match kind {
   'g'=>status.groups.get(usize::from(id)),
   'm'=>status.missions.get(&id),
   _=>None,
  }.map(read)
 })
}
fn decode(row:BasicMenuItem)->Option<(String,char,u8)>{
 let name=row.m_name().to_string();let (key,code)=name.rsplit_once('|')?;
 Some((key.into(),code.chars().next()?,code.get(1..)?.parse().ok()?))
}
fn mission_name(m:u8)->String{
 if let Some(r)=engage_ap_campaign_core::locations::paralogue(m){return r.name.clone();}
 if let Some(r)=engage_ap_campaign_core::dlc_routes::route(m){return r.name.clone();}
 format!("Chapter {m}")
}
fn access(m:u8)->Result<(),String>{
 if m>3{crate::firene::launch(m)}else{crate::general_grants::mission_snapshot(false).map(|_|())}
}
fn group_access(g:u8)->Result<(),String>{
 let (run,state)=crate::general_grants::mission_snapshot(false)?;
 let view=engage_ap_campaign_core::locations::MissionAccess::new(&run, &state.applied_indices())?;
 let (_,missions)=GROUPS.get(g as usize).ok_or("Unknown mission group")?;
 crate::depart_policy::group_access(missions.iter().copied().filter(|m|supported(&run.binding.contract,*m)),
     |mission| if mission<=3 { Ok(()) } else { crate::firene::launch_from_snapshot(mission,&view) })
}
extern "C" fn row_attribute(row:BasicMenuItem,_:OptionalMethod)->BasicMenuItemAttribute{
 let locked=match decode(row){
  Some((key,kind,id))=>row_status(&key,kind,id,|s|s.access.is_err()).unwrap_or_else(||match kind{
   'g'=>group_access(id).is_err(),'m'=>access(id).is_err(),_=>true,
  }),
  _=>true,
 };
 if locked{
  BasicMenuItemAttribute::disable()
 }else{BasicMenuItemAttribute::enable()}
}
pub(crate) fn explain(parent:ProcInst,text:&str){
 if parent.is_null()||!parent.get_child().is_null(){return;}
 let rows=List_1::<BasicMenuItem>::new();rows.add(BasicDialogItemNo::new_2("Back".into()).into());
 let dialog=BasicDialog::create_basic_dialog_bind(parent,rows);if !dialog.is_null(){dialog.set_text(text);}
}
fn label(kind:char,id:u8)->String{
 match kind{
  'g'=>GROUPS.get(usize::from(id)).map_or("Depart",|g|g.0).into(),
  'm'=>mission_name(id),
  _=>"Depart".into(),
 }
}
extern "C" fn row_name(row:BasicMenuItem,_:OptionalMethod)->Il2CppString{
 let Some((key,kind,id))=decode(row)else{return "Depart".into();};
 let name=label(kind,id);
 let Some(checks)=row_status(&key,kind,id,|s|s.checks)else{return name.as_str().into();};
 let content=row.get_menu_item_content();
 let text=(!content.is_null()).then(||content.get_text_mesh_pro_component()).filter(|t|!t.is_null());
 let checkmark=checks.complete() && text.is_some_and(|t|{
  let font=t.get_font();
  !font.is_null()&&font.has_character(0x2713)
 });
 let label=checks.label(&name,checkmark);
 if checks.ready && text.is_some_and(|t|t.get_rich_text()){
  format!("<color=#73C7FF>{label}</color>").as_str().into()
 }else{label.as_str().into()}
}
extern "C" fn row_content_built(row:BasicMenuItem,_:OptionalMethod){
 unsafe{BasicMenuItem::on_build_menu_item_content(row.as_instance());}
 let content=row.get_menu_item_content();
 if content.is_null(){return;}
 let Some((key,kind,id))=decode(row)else{return;};
 let Some(checks)=row_status(&key,kind,id,|s|s.checks)else{return;};
 let text=content.get_text_mesh_pro_component();
 // Native Settings updates row colors during selection. Keep the tint in
 // the actual label and regenerate it when the native widget is recycled.
 if checks.ready{
  if text.is_null(){
   content.set_text_base_color(Color{r:0.45,g:0.78,b:1.0,a:1.0});
  }else{text.set_rich_text(true);}
 }
 content.set_text(row_name(row,None));
}
extern "C" fn row_help(row:BasicMenuItem,_:OptionalMethod)->Il2CppString{
 let Some((key,kind,id))=decode(row)else{return "Choose a mission group.".into();};
 let help=row_status(&key,kind,id,|s|{
  if kind=='g' && s.access.is_ok(){return s.checks.help();}
  let mut text=crate::depart_policy::mission_help(s.access.clone());
  if s.checks.complete(){text.push_str("\nAll checks found.");}
  else if s.checks.total>0{text.push_str(&format!("\nChecks left: {}.",s.checks.remaining));}
  text
 }).unwrap_or_else(||match kind{
  'g'=>match group_access(id){
   Ok(())=>"Choose a mission group.".into(),
   Err(reason)=>crate::depart_policy::lock_subtitle(&reason),
  },
  'm'=>crate::depart_policy::mission_help(access(id)),
  _=>"Choose a mission group.".into(),
 });
 help.as_str().into()
}
extern "C" fn submenu_name(_:BasicMenu,_:OptionalMethod)->Il2CppString{"Depart".into()}
fn submenu(row:BasicMenuItem,group:Option<u8>)->BasicMenuResult{
 let Ok((run,state))=crate::general_grants::mission_snapshot(false)else{return BasicMenuResult::se_miss();};
 let key=run.binding.key();
 let codes:Vec<String>=if let Some(g)=group{
  let Some((_,missions))=GROUPS.get(g as usize)else{return BasicMenuResult::se_miss();};
  missions.iter().filter(|m|supported(&run.binding.contract,**m)).map(|m|format!("{key}|m{m}")).collect()
 }else{GROUPS.iter().enumerate().filter(|(_,(_,missions))|missions.iter().any(|m|supported(&run.binding.contract,*m)))
  .map(|(g,_)|format!("{key}|g{g}")).collect()};
 if codes.is_empty(){return BasicMenuResult::se_miss();}
 let parent=row.get_menu();let proc:ProcInst=parent.into();
 if !proc.get_child().is_null(){return BasicMenuResult::se_miss();}
 cache_status(&run,&state,group);
 // Match native SystemItem::ACall before positioning its submenu.
 if let Some(hub_row)=row.try_cast::<HubMenu_HubMenuItem>(){hub_row.set_help_visible(false);row.force_rebuild_layout();}
 STAGED.with(|s|*s.borrow_mut()=Some(codes));
 HubMenu_SubSystemMenu::create_bind(parent,row);
 let consumed=STAGED.with(|s|s.borrow_mut().take().is_none());
 let child=proc.get_child();
 if group.is_some(){if let Some(child_menu)=child.try_cast::<BasicMenu>(){
  // Provisional placement; rendered top edges are aligned after native
  // opening/layout, when both menu dimensions are final.
  child_menu.set_anchor_type(parent.get_anchor_type(),parent.get_x()+parent.get_w(),parent.get_y());
  // Native opening initializes rows/cursor later; do not move it here.
 }}
 worker::log("depart_submenu_opened",serde_json::json!({"group":group,"rows_replaced":consumed}));
 if child.is_null(){BasicMenuResult::se_miss()}else{BasicMenuResult::se_decide()}
}
extern "C" fn row_select(row:BasicMenuItem,_:OptionalMethod)->BasicMenuResult{
 let Some((key,kind,id))=decode(row)else{return BasicMenuResult::se_miss();};
 if binding().ok().as_ref()!=Some(&key){explain(row.get_menu().into(),"Campaign changed. Close Depart and open it again.");return BasicMenuResult::se_miss();}
 if kind=='g'{if group_access(id).is_err(){return BasicMenuResult::se_miss();}return submenu(row,Some(id));}
 if access(id).is_err(){return BasicMenuResult::se_miss();}
 crate::routing::launch_menu(id,row)
}
extern "C" fn depart_select(row:BasicMenuItem,_:OptionalMethod)->BasicMenuResult{submenu(row,None)}
extern "C" fn depart_name(_:BasicMenuItem,_:OptionalMethod)->Il2CppString{"Depart".into()}
extern "C" fn depart_help(_:BasicMenuItem,_:OptionalMethod)->Il2CppString{"Choose an Archipelago mission.".into()}
struct Retreat;
impl BasicMenuItemMethods for Retreat{
 extern "C" fn get_name(_:BasicMenuItem,_:OptionalMethod)->Il2CppString{"Retreat".into()}
 extern "C" fn a_call(row:BasicMenuItem,_:OptionalMethod)->BasicMenuResult{
  if crate::mission_exit::open_retreat(row.get_menu().into()){BasicMenuResult::se_decide()}else{BasicMenuResult::se_miss()}
 }
}
extern "C" fn retreat_help(_:BasicMenuItem,_:OptionalMethod)->Il2CppString{"End this attempt and return to the Somniel.".into()}
// MapBasicMenuItem's SDK binding defines GetHelpText at slot 28. Name-based
// lookup walks abstract slots first; unity-nx 0.1.2 assumes their metadata is
// non-null and reads MethodInfo.name at null + 0x10. Patch only this known slot
// on our already-cloned battle entry; do not scan the native abstract slots.
pub(crate) fn set_battle_help(row:BasicMenuItem,method:&'static unity::MethodInfo){
 let class=row.get_class();
 let entry=&mut class.raw_mut().get_vtable_mut()[28];
 entry.method_ptr=method.method_ptr;
 entry.method_info=method;
}
// Called before the shared native BasicMenu constructor assigns indices/content.
pub fn prepare_menu(menu:BasicMenu,items:List_1<BasicMenuItem>){
 if items.is_null(){return;}
 if menu.try_cast::<HubMenu_SubSystemMenu>().is_some(){
  if let Some(codes)=STAGED.with(|s|s.borrow_mut().take()){
   items.clear();
   for code in codes{
    let row:BasicMenuItem=HubMenu_HubMenuItem::new().into();row.set_m_name(code.as_str().into());
    let class=row.override_class();class.override_virtual_method("GetName",unity::method_info!(row_name,0));
    class.override_virtual_method("GetHelpText",unity::method_info!(row_help,0));
    class.override_virtual_method("OnBuildMenuItemContent",unity::method_info!(row_content_built,0));
    class.override_virtual_method("ACall",unity::method_info!(row_select,0));
    class.override_virtual_method("BuildAttribute",unity::method_info!(row_attribute,0));items.add(row);
   }
   menu.override_class().override_virtual_method("GetName",unity::method_info!(submenu_name,0));
   menu.override_class().override_virtual_method("Tick",unity::method_info!(depart_tick,0));
   menu.override_class().override_virtual_method("OnResume",unity::method_info!(depart_resume,0));
  }
  return;
 }
 if binding().is_err(){return;}
 if menu.try_cast::<HubMenu>().is_some(){
  use engage::app::{gameuserdata::{GameUserData,IGameUserDataMethods},singletonclass_1::ISingletonClass_1Methods};
  let user=GameUserData::get_instance();
  if user.is_null()||!crate::hub_services_policy::context(true,true,user.get_sequence().value,crate::routing::active_mission()){return;}
  for i in 0..items.get_count(){let row=items.get_item(i);
   if row.try_cast::<HubMenu_NextItem>().is_some()||row.try_cast::<HubMenu_NextChapterItem>().is_some()||row.try_cast::<HubMenu_GmapItem>().is_some(){
    let class=row.override_class();class.override_virtual_method("GetName",unity::method_info!(depart_name,0));
    class.override_virtual_method("GetHelpText",unity::method_info!(depart_help,0));
    class.override_virtual_method("ACall",unity::method_info!(depart_select,0));
    class.override_virtual_method("BuildAttribute",unity::method_info!(Retreat::build_attribute,0));
    worker::log("depart_native_entry_replaced",serde_json::json!({}));
   }
  }
 }else if menu.try_cast::<MapSystemMenu>().is_some()&&crate::mission_exit::retreat_available(){
  let row:BasicMenuItem=MapSystemMenu_MapSystemMenuItem::new().into();let class=row.override_class();
  class.override_virtual_method("GetName",unity::method_info!(Retreat::get_name,0));
  set_battle_help(row,unity::method_info!(retreat_help,0));
  class.override_virtual_method("ACall",unity::method_info!(Retreat::a_call,0));
  class.override_virtual_method("BuildAttribute",unity::method_info!(Retreat::build_attribute,0));
  items.add(row);
  worker::log("retreat_battle_entry_added",serde_json::json!({}));
 }
}

fn owned(menu:BasicMenu)->bool{
 // override_virtual_method replaces the metadata too; synthetic MethodInfo
 // has no native name. Inspect the installed vtable pointer, not its name.
 menu.try_cast::<HubMenu_SubSystemMenu>().is_some() && menu.get_class().raw().get_vtable()
  .iter().any(|m|m.method_ptr as usize==submenu_name as usize)
}
fn visible_rows(menu:BasicMenu,count:i32)->i32{
 // Reserve the native pool's extra recycling slot, as in the Deliveries list.
 count.max(1).min((menu.get_show_row_max()-1).max(1))
}
pub fn constructed(menu:BasicMenu){
 if !owned(menu){return;}
 let rows=menu.m_full_menu_item_list();
 let count=rows.get_count();
 let visible=visible_rows(menu,count);
 menu.set_show_row_num(visible);
 worker::log("depart_viewport_initialized",serde_json::json!({"count":count,"pool":menu.get_show_row_max(),"visible":visible,"before_bind":true}));
}
#[skyline::hook(offset=0x245cd60)]
fn ap_depart_visible_rows(menu:BasicMenu,count:i32,method:OptionalMethod){
 // The native factory calls this again after binding, with the full list count.
 // Clamp only our instance, before native submenu positioning runs.
 let count=if owned(menu){visible_rows(menu,count)}else{count};
 call_original!(menu,count,method);
}
// Position during native layout, before the opening animation is rendered.
#[skyline::hook(offset=0x245c230)]
fn ap_depart_update_y(content:BasicMenuContent,method:OptionalMethod){
 call_original!(content,method);
 let menu=content.m_menu();
 if !menu.is_null()&&owned(menu)&&align_mission_top(menu){call_original!(content,method);}
}
// HubMenuSequence.OpenDialogNext supplies the same completion delegate to the
// native destination rows. Keep the Somniel row's ACall and the normal exit.
#[skyline::hook(offset = 0x2a5a1d0)]
fn post_mission_depart(parent: ProcInst, finish: engage::system::action::Action, method: OptionalMethod)
    -> engage::app::hubsolanelorworldmap::HubSolanelOrWorldMap
{
    use engage::app::{
        basicdialogcontent::BasicDialogContent, basicdialogitem::IBasicDialogItemMethods,
        dialogitemhubsolanel::{DialogItemHubSolanel, IDialogItemHubSolanel},
        hubmenusequence::HubMenuSequence, hubsolanelorworldmap::HubSolanelOrWorldMap,
    };
    use unity::{FromIlInstance, IlNull};
    if parent.is_null() || !crate::general_grants::blocks_missions() || !crate::routing::completed_native_exploration()
    {
        return call_original!(parent,finish,method);
    }
    // MainKizunaExit supplies the HubSequence itself and a null action.
    // OpenDialogNext supplies the menu sequence and its completion action.
    let known_caller = if finish.is_null() {
        parent.try_cast::<engage::app::hubsequence::HubSequence>().is_some()
    } else {
        parent.try_cast::<HubMenuSequence>().is_some()
    };
    if !known_caller { return call_original!(parent,finish,method); }
    let Some(return_row) = DialogItemHubSolanel::instantiate() else {
        return call_original!(parent,finish,method);
    };
    // The native row constructor resolves a message ID, initializes its base
    // with the resulting text, and stores this delegate.
    IBasicDialogItemMethods::ctor(return_row, "Return to the Somniel");
    return_row.set_m_func(finish);
    let rows = List_1::<BasicMenuItem>::new();
    rows.add(return_row.into());
    rows.add(BasicDialogItemNo::new_2("Keep exploring".into()).into());
    let dialog = HubSolanelOrWorldMap::new(rows, BasicDialogContent::create());
    let basic: BasicDialog = dialog.into();
    basic.create_bind(parent, IBasicDialogMethods::create_default_desc(basic), Il2CppString::null());
    basic.bind_parent_menu();
    basic.set_text("Return to the Somniel?");
    basic.set_m_reserved_select_index(1);
    dialog
}
pub fn install(){skyline::install_hooks!(ap_depart_visible_rows,ap_depart_update_y,post_mission_depart);}

// Settings rows expand their help width and retain animation/color state. They
// do not tolerate the list's animated recycling path. Rebind on navigation,
// preserving logical selection, then settle help/layout before cursor geometry.
extern "C" fn depart_tick(menu:BasicMenu,_:OptionalMethod){
 let before=(menu.get_select_index(),menu.get_scroll_index());
 unsafe{BasicMenu::tick(menu.as_instance());}
 let proc:ProcInst=menu.into();
 if menu.is_closed()||menu.is_closing()||menu.is_opening()||menu.is_suspend()||!proc.get_child().is_null(){return;}
 let index=menu.get_select_index();let scroll=menu.get_scroll_index();
 if before==(index,scroll){return;}
 rebind(menu);
}
// Align the actual rendered rects, not pre-open logical heights. Preserve
// native anchoring by applying the measured local delta to its stored Y.
fn align_mission_top(menu:BasicMenu)->bool{
 let rows=menu.m_full_menu_item_list();if rows.get_count()==0{return false;}
 if !matches!(decode(rows.get_item(0)),Some((_, 'm', _))){return false;}
 let parent_proc:ProcInst=menu.into();let parent=parent_proc.get_super();if parent.is_null(){return false;}
 let Some(parent)=parent.try_cast::<BasicMenu>()else{return false;};if !owned(parent){return false;}
 let child_content=menu.m_menu_content();let parent_content=parent.m_menu_content();
 if child_content.is_null()||parent_content.is_null(){return false;}
 let child_rect=child_content.get_rect_transform();let parent_rect=parent_content.get_rect_transform();
 if child_rect.is_null()||parent_rect.is_null(){return false;}
 let space=child_rect.get_parent();if space.is_null(){return false;}
 let cr=child_rect.get_rect();let pr=parent_rect.get_rect();
 let child_top=space.inverse_transform_point(child_rect.transform_point(Vector3{x:0.0,y:cr.m_y_min+cr.m_height,z:0.0}));
 let parent_top=space.inverse_transform_point(parent_rect.transform_point(Vector3{x:0.0,y:pr.m_y_min+pr.m_height,z:0.0}));
 let delta=parent_top.y-child_top.y;
 if delta.is_finite()&&delta.abs()>0.5{
  menu.set_y(menu.get_y()+delta);
  worker::log("depart_top_aligned",serde_json::json!({"delta":delta,"before_render":true}));
  return true;
 }
 false
}
extern "C" fn depart_resume(menu:BasicMenu,_:OptionalMethod){
 unsafe{BasicMenu::on_resume(menu.as_instance());}
 let rows=menu.m_full_menu_item_list();
 if rows.get_count()>0{
  if let Some((row_key,kind,id))=decode(rows.get_item(0)){
   STATUS.with(|cache|*cache.borrow_mut()=None);
   if let Ok((run,state))=crate::general_grants::mission_snapshot(false){
    if run.binding.key()==row_key{
     let group=if kind=='m'{GROUPS.iter().position(|(_,missions)|missions.contains(&id))}else{None};
     cache_status(&run,&state,group.map(|g|g as u8));
    }
   }
  }
 }
 rebind(menu);
}
fn rebind(menu:BasicMenu){
 let index=menu.get_select_index();let scroll=menu.get_scroll_index();
 let list=menu.m_full_menu_item_list();let count=list.get_count();
 if index<0||index>=count{return;}
 let visible=menu.get_show_row_num().max(1);
 let scroll=scroll.min(index).max(index-visible+1).clamp(0,(count-visible).max(0));
 menu.set_m_reserved_select_index(index);menu.set_m_reserved_scroll_index(scroll);
 menu.set_m_memory_display_index(index-scroll);menu.rebuild_instant(false);
 // Include the spare recycling slot, which can still have bound content.
 for i in 0..count{
  let row=list.get_item(i);
  if row.get_menu_item_content().is_null(){continue;}
  if let Some(hub_row)=row.try_cast::<HubMenu_HubMenuItem>(){hub_row.set_help_visible(i==index);}
  row.force_rebuild_layout();
 }
 menu.scroll_instant();menu.cursor_move_instant();
 menu.update_select_index_old();menu.update_scroll_index_old();
 worker::log("depart_navigation_rebound",serde_json::json!({"selected":index,"scroll":scroll,"visible":visible}));
}
