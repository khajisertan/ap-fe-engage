//! Production hub services, gated by the installation marker.

mod armory;

mod native{
 use engage::app::{basicmenu::{BasicMenu,IBasicMenu,IBasicMenuMethods},basicmenuitem::{BasicMenuItem,BasicMenuItem_Attribute},
  hubmenu::{HubMenu,HubMenu_InventoryItem,HubMenu_GodItem},hubfacilitydata::{HubFacilityData,IHubFacilityDataMethods},
  hubdisposdata::{HubDisposData,IHubDisposDataMethods},hubutil::{HubUtil,HubUtil_TimezoneType},
  hubsequence::HubSequence,procinst::{ProcInst,IProcInstMethods},gameuserdata::{GameUserData,IGameUserDataMethods},
  singletonclass_1::ISingletonClass_1Methods,eventscript::EventScript};
 use engage::moon_sharp::interpreter::dynvalue::DynValue;
 use engage::{BasicMenuItemAttribute};
 use engage::app::basicmenucontent::BasicMenuContent;
 use engage::system::collections::generic::list_1::{List_1,IList_1Methods};
 use unity::{Cast,Il2CppString,Array,OptionalMethod};
 use engage_ap_runtime::{worker,general_network};
 use std::sync::{OnceLock,Mutex,atomic::{AtomicU8,Ordering}};
 use engage::app::shopcontent::ShopContent;
 static STOCK_SCOPE:AtomicU8=AtomicU8::new(0);
 struct StockScope(u8);
 impl StockScope{fn enter(shop:u8)->Self{Self(STOCK_SCOPE.swap(shop,Ordering::Relaxed))}}
 impl Drop for StockScope{fn drop(&mut self){STOCK_SCOPE.store(self.0,Ordering::Relaxed);}}
 use crate::hub_services_policy as policy;
 static SCOPE:Mutex<Option<String>>=Mutex::new(None);
 static SEEN:Mutex<Vec<String>>=Mutex::new(Vec::new());
 fn armed()->bool{engage_ap_runtime::general_network::enabled()}
 pub fn reset(){*SCOPE.lock().unwrap()=None;SEEN.lock().unwrap().clear();}
 fn refresh(){
  reset();if !armed()||!crate::native_toasts::gamedata_ready(){return;}
  if let Ok(run)=crate::general_grants::bound_network(){*SCOPE.lock().unwrap()=Some(run.binding.key());}
 }
 fn active()->bool{
  if !armed(){return false;}
  let expected=SCOPE.lock().unwrap().clone();let Some(expected)=expected else{return false;};
  let user=GameUserData::get_instance();if user.is_null(){return false;}
  let matches=general_network::snapshot().ok().flatten().is_some_and(|r|r.binding.key()==expected);
  policy::context(true,matches,user.get_sequence().value,crate::routing::active_mission())
 }
 fn log(stage:&str,detail:serde_json::Value){
  let key=format!("{}:{}",stage,detail);let mut seen=SEEN.lock().unwrap();
  if seen.len()>=96||seen.contains(&key){return;}seen.push(key);drop(seen);worker::log(stage,detail);
 }
 extern "C" fn inventory_attr(this:BasicMenuItem,_:OptionalMethod)->BasicMenuItem_Attribute{
  if active(){BasicMenuItemAttribute::enable()}else{unsafe{HubMenu_InventoryItem::build_attribute(this)}}
 }
 extern "C" fn god_attr(this:BasicMenuItem,_:OptionalMethod)->BasicMenuItem_Attribute{
  if active(){BasicMenuItemAttribute::enable()}else{unsafe{HubMenu_GodItem::build_attribute(this)}}
 }
 #[skyline::hook(offset=0x28b6ef0)]
 fn hub_menu(parent:ProcInst,method:OptionalMethod){
  refresh();
  call_original!(parent,method);
  if !active(){return;}
  let child=parent.get_child();if child.is_null(){return;}
  if let Some(menu)=child.try_cast::<BasicMenu>(){
   log("hub_management_layout_ready",serde_json::json!({"full_rows":menu.m_full_menu_item_list().get_count(),"visible_rows":menu.get_show_row_num(),"insertion":"before_constructor"}));
  }
 }
 // The factory inlines HubMenu::.ctor, so intercept its shared base constructor
 // and require the receiver to be a HubMenu before touching the input list.
 #[skyline::hook(offset=0x24533f0)]
 fn menu_ctor(this:BasicMenu,items:List_1<BasicMenuItem>,content:BasicMenuContent,method:OptionalMethod){
  if !items.is_null()&&active()&&this.try_cast::<HubMenu>().is_some(){prepare_rows(items);}
  if !items.is_null() && this.try_cast::<engage::app::noticeboardtopmenu::NoticeBoardTopMenu>().is_some() {
   prepare_donations(items);
  }
  #[cfg(feature="loot-checks")]
  crate::pending_menu::insert_entry(this,items);
  crate::depart_menu::prepare_menu(this,items);
  crate::menu_rows::prepare(this,items);
  call_original!(this,items,content,method);
  crate::depart_menu::constructed(this);
 }
 // InvestmentMenu checks these flags on each country after constructing its rows.
 // Only override this board instance if entering Donations would leave no target.
 fn prepare_donations(items: List_1<BasicMenuItem>) {
  use engage::app::{hubnationdata::{HubNationData,IHubNationDataMethods},
   noticeboardtopmenu::NoticeBoardTopMenu_InvestmentItem,structdata_1::{StructData_1,IStructData_1Methods}};
  if crate::general_grants::loot_save_binding().is_none() { return; }
  let count = StructData_1::<HubNationData>::get_count();
  if (0..count).any(|i| {
   let nation = StructData_1::<HubNationData>::get_2(i);
   !nation.is_null() && nation.is_investment_enable() && !nation.get_is_not_level()
  }) { return; }
  for i in 0..items.get_count() {
   let item = items.get_item(i);
   if item.is_null() || item.try_cast::<NoticeBoardTopMenu_InvestmentItem>().is_none() { continue; }
   item.override_class().override_virtual_method("BuildAttribute",unity::method_info!(empty_donations_attr,0));
   item.override_class().override_virtual_method("ACall",unity::method_info!(empty_donations_call,0));
   log("hub_donations_unavailable",serde_json::json!({"country_records":count}));
   break;
  }
 }
 extern "C" fn empty_donations_attr(row:BasicMenuItem,_:OptionalMethod)->BasicMenuItem_Attribute {
  let original = unsafe { engage::app::noticeboardtopmenu::NoticeBoardTopMenu_InvestmentItem::build_attribute(row) };
  if original.value == BasicMenuItemAttribute::enable().value { BasicMenuItemAttribute::disable() } else { original }
 }
 extern "C" fn empty_donations_call(_:BasicMenuItem,_:OptionalMethod)->engage::BasicMenuResult {
  engage::BasicMenuResult::se_miss()
 }
 fn prepare_rows(items:List_1<BasicMenuItem>){
  let mut patched=Vec::new();
  for i in 0..items.get_count(){let item=items.get_item(i);if item.is_null(){continue;}
   if item.try_cast::<HubMenu_InventoryItem>().is_some(){item.override_class().override_virtual_method("BuildAttribute",unity::method_info!(inventory_attr,0));patched.push("inventory");}
   else if item.try_cast::<HubMenu_GodItem>().is_some(){item.override_class().override_virtual_method("BuildAttribute",unity::method_info!(god_attr,0));patched.push("emblems");}
  }
  // Insert before constructor assigns row indices, parent/content and counts.
  // Native order is Emblem Rings, Inventory, then remaining hub entries.
  let mut added=Vec::new();
  if !patched.contains(&"inventory"){
   let row=HubMenu_InventoryItem::new();let item=unsafe{row.cast::<BasicMenuItem>()};
   item.override_class().override_virtual_method("BuildAttribute",unity::method_info!(inventory_attr,0));
   items.insert(0,item);added.push("inventory");
  }
  if !patched.contains(&"emblems"){
   let row=HubMenu_GodItem::new();let item=unsafe{row.cast::<BasicMenuItem>()};
   item.override_class().override_virtual_method("BuildAttribute",unity::method_info!(god_attr,0));
   items.insert(0,item);added.push("emblems");
  }
  log("hub_management_menu_patched",serde_json::json!({"rows":patched,"added":added,"phase":"before_native_constructor","total_rows":items.get_count(),"story_flags_changed":false}));
 }
 #[skyline::hook(offset=0x23ebca0)]
 fn hub_init(this:HubSequence,method:OptionalMethod){refresh();call_original!(this,method);}
 // Skip the daily child sequence before it checks the timer or presents the award.
 #[skyline::hook(offset=0x23f4270)]
 fn daily_relay_ticket(this:HubSequence,method:OptionalMethod){
  if crate::general_grants::blocks_missions(){
   log("relay_ticket_daily_event_skipped",serde_json::json!({}));
   return;
  }
  call_original!(this,method);
 }
 // ReceiveRelayTicket is inlined when scanning. GetItem dispatches each queued
 // reward and already ends the sequence when the cursor reaches the list count.
 #[skyline::hook(offset=0x1d36ac0)]
 fn amiibo_reward(this:engage::app::amiibosequence::AmiiboSequence,method:OptionalMethod){
  use engage::app::amiibosequence::{IAmiiboSequence,AmiiboSequence_ItemType};
  if crate::general_grants::blocks_missions(){
   let rewards=this.m_gain_item_list();
   let start=this.m_gain_item_index();
   let mut index=start;
   let count=rewards.get_count();
   while index>=0 && index<count && rewards.get_item(index).r#type==AmiiboSequence_ItemType::relay_ticket(){
    index+=1;
   }
   if index!=start{
    this.set_m_gain_item_index(index);
    log("relay_ticket_amiibo_reward_skipped",serde_json::json!({"entries":index-start}));
   }
  }
  call_original!(this,method);
 }
 #[skyline::hook(offset=0x28a80d0)]
 fn facility(this:HubFacilityData,method:OptionalMethod)->bool{
  let native=call_original!(this,method);if native||this.is_null(){return native;}
  let aid=this.get_aid();if aid.is_null()||!policy::facility(&aid.to_string())||!active(){return native;}
  log("hub_facility_access_override",serde_json::json!({"aid":aid.to_string(),"native":native}));true
 }
 #[skyline::hook(offset=0x2a60020)]
 fn placement(data:HubDisposData,zone:HubUtil_TimezoneType,method:OptionalMethod)->bool{
  let native=call_original!(data,zone,method);
  if data.is_null(){return native;}
  if native {
   // The opening and later Somniel portal use the same Move_Gmap placement.
   let aid=data.get_aid();
   if !aid.is_null() && aid.to_string()=="Move_Gmap" {
    let user=GameUserData::get_instance();
    if !user.is_null() && user.get_sequence().value==4 && crate::general_grants::blocks_missions() {
     let locator=data.get_locator();
     let script=data.get_script_name();
     if !locator.is_null() && !script.is_null() && locator.to_string()=="Exit" && script.to_string()=="ToGmap" {
      log("hub_world_map_portal_disabled",serde_json::json!({"chapter":data.get_chapter().to_string()}));
      return false;
     }
    }
   }
   return true;
  }
  let aid=data.get_aid();if aid.is_null(){return native;}
  let text=|s:Il2CppString|if s.is_null(){String::new()}else{s.to_string()};
  if !policy::merchant(&aid.to_string(),&text(data.get_locator()),&text(data.get_chapter()),data.get_phase().value,data.get_timezone_flag().value,&text(data.get_flag_name()),&text(data.get_any_condition()))||!active(){return native;}
  log("hub_merchant_placement_override",serde_json::json!({"aid":aid.to_string(),"locator":text(data.get_locator())}));true
 }
 #[skyline::hook(offset=0x2a65d10)]
 fn initialize_conditions(method:OptionalMethod){
  call_original!(method);if !active(){return;}
  HubUtil::set_is_condition_weapon_opened(true);HubUtil::set_is_condition_item_opened(true);HubUtil::set_is_condition_refinement_opened(true);
  log("hub_service_conditions_ready",serde_json::json!({"scope":"scene cache only","stock_prices_costs_unchanged":true}));
 }
 // Item/weapon storefronts use generic ShopDataBase, not ShopData.
 // Scope the shared condition override to the two native buy-list builders.
 #[skyline::hook(offset=0x204a590)]
 fn item_stock(method:OptionalMethod)->Array<ShopContent>{
  let _scope=StockScope::enter(if active(){1}else{0});let result=call_original!(method);
  if active(){log("hub_shop_content_ready",serde_json::json!({"shop":"item","rows":if result.is_null(){0}else{result.len()},"native_stock_accounting":true}));}result
 }
 #[skyline::hook(offset=0x21cb5f0)]
 fn weapon_stock(method:OptionalMethod)->Array<ShopContent>{
  let enabled=active();
  let result={
   let _scope=StockScope::enter(if enabled{2}else{0});
   call_original!(method)
  };
  if !enabled||result.is_null()||!active(){return result;}
  let result=super::armory::extend(result);
  log("hub_shop_content_ready",serde_json::json!({"shop":"weapon","rows":result.len(),"native_stock_accounting":true}));result
 }
 #[skyline::hook(offset=0x21ae400)]
 fn stock_condition(conditions:Il2CppString,method:OptionalMethod)->bool{
  let native=call_original!(conditions,method);if conditions.is_null()||!active(){return native;}
  let shop=STOCK_SCOPE.load(Ordering::Relaxed);if !matches!(shop,1|2){return native;}
  let condition=conditions.to_string();
  let snapshot=general_network::snapshot().ok().flatten();
  if let Some(run)=snapshot{
   if engage_ap_campaign_core::start_policy::policy().shop_thresholds.contains_key(&condition){
    let clears=run.distinct_story_clears();let allowed=engage_ap_campaign_core::start_policy::shop_unlocked(shop,&condition,clears);
    log("hub_production_stock_gate",serde_json::json!({"shop":shop,"condition":condition,"distinct_clears":clears,"allowed":allowed,"native":native}));return allowed;
   }
   return native;
  }
  if native||!policy::stock_condition(shop,&condition){return native;}
  log("hub_initial_stock_override",serde_json::json!({"shop":shop,"condition":condition,"native_stock_prices_limits_unchanged":true}));true
 }
 #[skyline::hook(offset=0x22a12d0)]
 fn convoy_available(method:OptionalMethod)->bool{
  let native=call_original!(method);if native||!active(){return native;}
  log("hub_convoy_access_override",serde_json::json!({"native":native,"capacity_item_rules_unchanged":true}));true
 }
 extern "C" fn lua_active(_:Array<DynValue>,_:OptionalMethod)->DynValue{DynValue::new_boolean(active())}
 pub fn register(script:EventScript){if armed(){crate::lua_bridge::register(script,"AP_HubServicesActive",lua_active);}}
 pub fn install(){if armed(){crate::shopsanity::install();
  skyline::install_hooks!(hub_menu,menu_ctor,hub_init,daily_relay_ticket,amiibo_reward,facility,placement,initialize_conditions,item_stock,weapon_stock,stock_condition,convoy_available);log("hub_services_ready",serde_json::json!({"version":env!("CARGO_PKG_VERSION"),"facilities":5,"merchants":3,"initial_stock_condition":"M004"}));}}
}
pub use native::{install,reset,register};
pub fn shops_ready()->bool{crate::shopsanity::ready()}




