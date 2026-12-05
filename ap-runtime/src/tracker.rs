//! Read-only tracker snapshots and optional AP presentation cache.
//! This module never grants items, sends checks, or requests paid hints.
use std::{collections::{BTreeMap,BTreeSet},sync::{Arc,Mutex}};
use serde::{Deserialize,Serialize};
use serde_json::{Value,json};
use engage_ap_campaign_core::run::{Binding,Run};
use crate::general_delivery::SaveState;
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct Row {pub key:String,pub title:String,pub status:String,pub detail:String,pub meta:RowMeta}
#[derive(Clone,Default,Debug,PartialEq,Eq)]
pub struct RowMeta {pub mission:u8,pub check_kind:u8,pub recent:usize,pub count:usize,pub recipient:u32,pub world:u32,pub world_name:String,pub location_name:String,pub available:bool}
#[derive(Clone,Copy,Default,Debug,PartialEq,Eq)]
pub struct ViewOptions {pub filter:usize,pub sort:usize}
pub fn filters(tab:u8)->&'static [&'static str]{match tab{2=>&["All","Unchecked","Checked","Staged / pending","Available missions"],3=>&["All","Not found","Found","For me","In my world"],_=>&["All"]}}
pub fn sorts(tab:u8)->&'static [&'static str]{match tab{1=>&["Received order","Name","Newest first","Received count"],2=>&["Campaign order","Name","Mission"],3=>&["Name","World","Location"],_=>&["Receipt order"]}}
impl ViewOptions {
 pub fn label(self,tab:u8)->String{format!("{} / {}",filters(tab)[self.filter%filters(tab).len()],sorts(tab)[self.sort%sorts(tab).len()])}
}
pub fn apply_view(mut table:Table,tab:u8,options:ViewOptions,slot:u32)->Table{
 if tab==0{return table;}
 let total=table.rows.len();let filter=options.filter%filters(tab).len();let sort=options.sort%sorts(tab).len();
 table.rows.retain(|r|match (tab,filter){
  (2,1)=>r.status!="Yes",(2,2)=>r.status=="Yes",(2,3)=>matches!(r.status.as_str(),"Staged"|"Pending"),(2,4)=>r.meta.mission>0&&r.meta.available,
  (3,1)=>r.status!="Yes",(3,2)=>r.status=="Yes",(3,3)=>r.meta.recipient==slot,(3,4)=>r.meta.world==slot,_=>true});
 table.rows.sort_by(|a,b|{
  let order=match (tab,sort){
   (1,1)|(2,1)|(3,0)=>a.title.to_lowercase().cmp(&b.title.to_lowercase()),
   (1,2)=>b.meta.recent.cmp(&a.meta.recent),(1,3)=>b.meta.count.cmp(&a.meta.count),
   (2,0)=>return campaign_order(&a.meta).cmp(&campaign_order(&b.meta)),
   (2,2)=>a.meta.mission.cmp(&b.meta.mission),
   (3,1)=>a.meta.world_name.to_lowercase().cmp(&b.meta.world_name.to_lowercase()),
   (3,2)=>a.meta.location_name.to_lowercase().cmp(&b.meta.location_name.to_lowercase()),
   _=>return std::cmp::Ordering::Equal};
  order.then_with(||a.key.cmp(&b.key))
 });
 table.summary.push_str(&format!("\n{} — {} / {} entries",options.label(tab),table.rows.len(),total));table
}

fn campaign_order(meta: &RowMeta) -> (bool, u8, u8) {
    (meta.mission == 0, meta.mission, meta.check_kind)
}

fn check_kind(key: &str) -> u8 {
    if key.ends_with(".clear") { 2 }
    else if key.contains(".recruit.") || key.ends_with(".recruit")
        || key.contains(".emblem.") || key.ends_with(".acquire") { 0 }
    else { 1 }
}
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct Table {pub identity:String,pub summary:String,pub rows:Vec<Row>}
impl Table {pub fn unavailable(s:&str)->Self{Self{identity:String::new(),summary:clean(s),rows:vec![]}}}
pub fn clean(s:&str)->String{s.chars().filter(|c|!c.is_control()).map(|c|if matches!(c,'<'|'>'){' '}else{c}).take(240).collect()}
#[derive(Clone,Default,Debug,Serialize,Deserialize)]
pub struct Names {pub items:BTreeMap<i64,String>,pub locations:BTreeMap<i64,String>}
#[derive(Clone,Debug,Serialize,Deserialize,PartialEq,Eq)]
pub struct Hint {pub receiving_player:u32,pub finding_player:u32,pub item:i64,pub location:i64,pub found:bool,#[serde(default)]pub entrance:String}
#[derive(Clone,Debug,Serialize,Deserialize,PartialEq,Eq)]
pub struct Scouted {pub item:i64,pub location:i64,pub player:u32}
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct CarriedReward {pub item:String,pub recipient:String}
#[derive(Clone,Default,Debug,Serialize,Deserialize)]
pub struct Metadata {
 pub identity:String,pub team:u32,pub slot:u32,pub players:BTreeMap<u32,String>,pub games:BTreeMap<u32,String>,
 pub names:BTreeMap<String,Names>,pub hints:Vec<Hint>,pub hints_known:bool,
 #[serde(skip)]pub hints_live:bool,
 #[serde(default)]pub scouted:Vec<Scouted>,
}
impl Metadata {
 /// Only reveal metadata for this exact run and a location in our own world.
 /// Conflicting cached records fail closed to the generic AP label.
 pub fn carried_reward(&self,b:&Binding,location:i64)->Option<CarriedReward>{
  if self.identity!=b.key()||self.team!=b.team||self.slot!=b.slot{return None;}
  let mut known=self.hints.iter().filter(|h|h.finding_player==b.slot&&h.location==location)
   .map(|h|(h.item,h.receiving_player)).chain(self.scouted.iter().filter(|s|s.location==location).map(|s|(s.item,s.player)));
  let first=known.next()?;
  if first.1==0||known.any(|x|x!=first){return None;}
  Some(CarriedReward{item:clean(&self.item(first.1,first.0)),recipient:clean(&self.player(first.1))})
 }
 /// A purchase requires the actual scout and both resolved display names.
 pub fn shop_reward(&self,b:&Binding,location:i64)->Option<CarriedReward>{
  if self.identity!=b.key() || self.team!=b.team || self.slot!=b.slot {return None;}
  let mut rows=self.scouted.iter().filter(|s|s.location==location);
  let first=rows.next()?;
  if first.player==0 || rows.any(|s|s!=first){return None;}
  let game=self.games.get(&first.player)?;
  let item=self.names.get(game).and_then(|n|n.items.get(&first.item))
      .or_else(||self.names.get("Archipelago")?.items.get(&first.item))?;
  let recipient=self.players.get(&first.player)?;
  if item.trim().is_empty() || recipient.trim().is_empty(){return None;}
  Some(CarriedReward{item:item.clone(),recipient:recipient.clone()})
 }
 pub fn key(&self)->String{format!("_read_hints_{}_{}",self.team,self.slot)}
 pub fn player(&self,slot:u32)->String{if slot==0{"Server".into()}else{self.players.get(&slot).cloned().unwrap_or_else(||format!("Player {slot}"))}}
 pub fn item(&self,slot:u32,id:i64)->String{
  if slot==self.slot{return crate::campaign::general_item_name(id);}
  self.games.get(&slot).and_then(|g|self.names.get(g)).and_then(|n|n.items.get(&id)).cloned().unwrap_or_else(||format!("Item {id}"))
 }
 pub fn location(&self,slot:u32,id:i64)->String{
  if id<0{return "Starting inventory / server grant".into();}
  self.games.get(&slot).and_then(|g|self.names.get(g)).and_then(|n|n.locations.get(&id)).cloned().unwrap_or_else(||format!("Location {id}"))
 }
 pub fn players(&mut self,p:&Value){if let Some(a)=p.as_array(){for p in a{if p["team"].as_u64()==Some(self.team as u64){if let Some(slot)=p["slot"].as_u64().and_then(|n|u32::try_from(n).ok()){if let Some(name)=p["alias"].as_str().filter(|n|!n.trim().is_empty()).or(p["name"].as_str()){self.players.insert(slot,clean(name));}}}}}}
 fn hint_value<'a>(&self, p: &'a Value) -> Option<&'a Value> {
    let key = self.key();
    match p["cmd"].as_str() {
        Some("Retrieved") => p["keys"].get(&key),
        Some("SetReply") if p["key"] == key => p.get("value"),
        _ => None,
    }
 }
 pub fn observe(&mut self,p:&Value)->bool{
  match p["cmd"].as_str().unwrap_or(""){
   "LocationInfo"=>{
    // Replies may be split or repeated and may arrive before the name package.
    let Ok(items)=serde_json::from_value::<Vec<Scouted>>(p["locations"].clone())else{return false;};
    if items.len()>8192||items.iter().any(|s|s.location<0||s.player==0){return false;}
    let mut next=self.scouted.clone();
    for item in items{if !next.contains(&item){next.push(item);}}
    if next.len()>8192{return false;}self.scouted=next;true
   },
   "RoomUpdate"=>{self.players(&p["players"]);true},
   "Retrieved"|"SetReply"=>{
    let Some(value)=self.hint_value(p) else{return false};
    let Ok(mut hints)=serde_json::from_value::<Vec<Hint>>(value.clone()) else{return false};
    if hints.len()>8192{return false;}
    hints.retain(|h|h.receiving_player==self.slot||h.finding_player==self.slot);
    hints.sort_by_key(|h|(h.finding_player,h.location,h.receiving_player,h.item));
    hints.dedup_by_key(|h|(h.finding_player,h.location,h.receiving_player,h.item));
    for h in &mut hints{h.entrance=clean(&h.entrance);}
    self.hints=hints;self.hints_known=true;self.hints_live=true;true
   },
   "DataPackage"=>{
    let Some(games)=p["data"]["games"].as_object()else{return false};
    for (game,data) in games{if game!="Archipelago" && !self.games.values().any(|g|g==game){continue;}
     let read=|field:&str|->BTreeMap<i64,String>{data[field].as_object().into_iter().flat_map(|m|m.iter()).take(100000).filter_map(|(name,id)|id.as_i64().map(|id|(id,clean(name)))).collect()};
     self.names.insert(game.clone(),Names{items:read("item_name_to_id"),locations:read("location_name_to_id")});
    }true
   },_=>false
  }
 }
}
static CACHE: Mutex<Option<Arc<Metadata>>> = Mutex::new(None);
// Serialize binding changes, cold loads and writes so an older packet cannot
// overwrite a newer catalog on disk. Warm readers only take CACHE.
static CACHE_UPDATE: Mutex<()> = Mutex::new(());
static REVISION:std::sync::atomic::AtomicU64=std::sync::atomic::AtomicU64::new(1);
/// Presentation invalidation only; never drives receipt/check authority.
pub fn revision()->u64{REVISION.load(std::sync::atomic::Ordering::Acquire)}
fn path(b:&Binding)->std::path::PathBuf{std::path::PathBuf::from(crate::worker::directory()).join("tracker-v1").join(format!("{}.json",b.id()))}
fn read(b:&Binding)->Metadata{
 let loaded=std::fs::metadata(path(b)).ok().filter(|m|m.len()<=16*1024*1024).and_then(|_|std::fs::read(path(b)).ok()).and_then(|v|serde_json::from_slice::<Metadata>(&v).ok()).filter(|m|m.identity==b.key());
 loaded.unwrap_or_else(||Metadata{identity:b.key(),team:b.team,slot:b.slot,..Default::default()})
}
pub fn snapshot(b: &Binding) -> Arc<Metadata> {
    let key = b.key();
    let cached = || CACHE.lock().unwrap().as_ref().filter(|m| m.identity == key).cloned();
    if let Some(view) = cached() { return view; }
    let _update = CACHE_UPDATE.lock().unwrap();
    if let Some(view) = cached() { return view; }
    let view = Arc::new(read(b));
    *CACHE.lock().unwrap() = Some(Arc::clone(&view));
    view
}
/// Resolve one tooltip without cloning the entire tracker/name catalogue.
pub fn carried_reward(b:&Binding,location:i64)->Option<CarriedReward>{
 snapshot(b).carried_reward(b,location)
}
pub fn shop_reward(b:&Binding,location:i64)->Option<CarriedReward>{
 snapshot(b).shop_reward(b,location)
}
pub fn carried_description(reward:Option<&CarriedReward>)->String{
 match reward{
  Some(r)=>format!("AP reward: {}\nFor: {}\nSent after mission completion.",r.item,r.recipient),
  None=>"Archipelago check. Reward unknown.\nSent after mission completion.".into(),
 }
}
pub fn connected(b:&Binding,p:&Value)->Value{
 let _update = CACHE_UPDATE.lock().unwrap();
 let mut m=read(b);m.hints_live=false;m.players(&p["players"]);
 if let Some(slots)=p["slot_info"].as_object(){for (slot,info) in slots{if let (Ok(slot),Some(game))=(slot.parse::<u32>(),info["game"].as_str()){m.games.insert(slot,clean(game));if let Some(name)=info["name"].as_str(){m.players.entry(slot).or_insert_with(||clean(name));}}}}
 let mut games:BTreeSet<_>=m.games.values().cloned().collect();let key=m.key();*CACHE.lock().unwrap()=Some(Arc::new(m));
 REVISION.fetch_add(1,std::sync::atomic::Ordering::Release);
 {let mut packets=vec![json!({"cmd":"SetNotify","keys":[key]}),json!({"cmd":"Get","keys":[key]})];
 if b.contract.shopsanity(){
  let enabled=b.contract.locations();
  let codes:Vec<_>=engage_ap_campaign_core::shops::catalogue().iter().map(|s|s.location.code)
      .filter(|code|enabled.iter().any(|l|l.code==*code)).collect();
  if !codes.is_empty(){packets.push(json!({"cmd":"LocationScouts","locations":codes,"create_as_hint":0}));}
  games.insert("Archipelago".into());
 }
 for game in games{packets.push(json!({"cmd":"GetDataPackage","games":[game]}));}Value::Array(packets)}
}
pub fn observe(b:&Binding,p:&Value){
 if !matches!(p["cmd"].as_str(),Some("LocationInfo"|"RoomUpdate"|"Retrieved"|"SetReply"|"DataPackage")){return;}
 let _update = CACHE_UPDATE.lock().unwrap();
 if !crate::general_network::worker_is_current(){return;}
 let key = b.key();
 let view = {
  let mut guard = CACHE.lock().unwrap();
  let Some(view) = guard.as_mut().filter(|view| view.identity == key) else { return };
  if matches!(p["cmd"].as_str(), Some("Retrieved" | "SetReply")) && view.hint_value(p).is_none() {
      return;
  }
  if !Arc::make_mut(view).observe(p) { return; }
  Arc::clone(view)
 };
 let m = view.as_ref();
 REVISION.fetch_add(1,std::sync::atomic::Ordering::Release);
 // Disposable presentation cache: corruption/missing files never block play.
 let file=path(b);if let Some(parent)=file.parent(){let _=std::fs::create_dir_all(parent);}
 if let Ok(mut bytes)=serde_json::to_vec(m){
  if bytes.len()>16*1024*1024 && b.contract.shopsanity(){
   // Large multiworld name packages can exceed the offline cache limit.
   // Keep just the names used by this slot's scouted rewards in that case.
   let mut minimal=Metadata{names:BTreeMap::new(),..Metadata::default()};
   minimal.identity=m.identity.clone();minimal.team=m.team;minimal.slot=m.slot;
   minimal.players=m.players.clone();minimal.games=m.games.clone();
   minimal.scouted=m.scouted.clone();minimal.hints=m.hints.clone();minimal.hints_known=m.hints_known;
   for row in &m.scouted{
    for game in m.games.get(&row.player).map(String::as_str).into_iter().chain(Some("Archipelago")){
     if let Some(name)=m.names.get(game).and_then(|n|n.items.get(&row.item)){
      minimal.names.entry(game.into()).or_default().items.insert(row.item,name.clone());
     }
    }
   }
   let Ok(compact)=serde_json::to_vec(&minimal) else{return};bytes=compact;
  }
  if bytes.len()<=16*1024*1024{let _=std::fs::write(file,bytes);}
 }
}
pub fn build(run:&Run,state:&SaveState,pending:&BTreeSet<i64>,metadata:&Metadata,tab:u8,connected:bool)->Table{
 if state.binding!=run.binding.key(){return Table::unavailable("Tracker unavailable for this save.");}
 let fallback=Metadata{identity:run.binding.key(),team:run.binding.team,slot:run.binding.slot,..Default::default()};
 let m=if metadata.identity==run.binding.key(){metadata}else{&fallback};
 let mut table=Table{identity:run.binding.key(),summary:if connected{"Connected".into()}else{"Offline — last-known AP data".into()},rows:vec![]};
 let applied=state.applied_indices();
 if tab==1{
  // Group by AP item identity, preserving first-received order and stable keys.
  #[derive(Default)]
  struct ReceivedGroup {
   id:i64, total:usize, applied:usize, sources:BTreeMap<String,usize>,
   rejection:Option<engage_ap_campaign_core::run::SeedExclusion>,
  }
  let mut groups:Vec<ReceivedGroup>=Vec::new();
  for (i,item) in run.items.iter().enumerate(){
   let index=groups.iter().position(|g|g.id==item.item).unwrap_or_else(||{
    groups.push(ReceivedGroup{id:item.item,rejection:run.rejected.get(&i).copied(),..Default::default()});
    groups.len()-1
   });
   let group=&mut groups[index];
   group.total+=1;
   group.applied+=usize::from(applied.contains(&i));
   *group.sources.entry(m.player(item.player)).or_default()+=1;
  }
  for ReceivedGroup{id,total,applied,sources,rejection} in groups{
   let mut detail=match rejection {
    Some(reason)=>format!("Received: {total}\nRejected: {total}\n{}",reason.description()),
    None=>format!("Received: {total}\nApplied: {applied}\nQueued: {}",total-applied),
   };
   for (sender,count) in sources.iter().take(4){detail.push_str(&format!("\nFrom {sender}: {count}"));}
   if sources.len()>4{detail.push_str(&format!("\nAnd {} other senders",sources.len()-4));}
   table.rows.push(Row{key:format!("item:{id}"),title:clean(&crate::campaign::general_item_name(id)),status:total.to_string(),detail,meta:RowMeta{count:total,recent:run.items.iter().rposition(|i|i.item==id).unwrap_or(0),..Default::default()}});
  }
 }else if tab==2{
  for loc in run.binding.contract.locations(){let (status,detail)=if run.server_checks.contains(&loc.code){("Yes","Confirmed by AP")}else if run.local_checks.contains(&loc.code){("Pending","Completed; awaiting AP confirmation")}else if pending.contains(&loc.code){("Staged","Awaiting mission completion; retreat discards this check")}else{("No","Not checked")};
   table.rows.push(Row{key:format!("location:{}",loc.code),title:clean(&loc.name),status:status.into(),detail:format!("{detail}\n{}",if loc.mission==0{"Hub / shop".into()}else{format!("Mission {}",loc.mission)}),meta:RowMeta{mission:loc.mission,check_kind:check_kind(&loc.key),..Default::default()}});
  }
 }else{
  if !m.hints_live{table.summary.push_str(if m.hints_known{" — cached hints"}else{" — hints not synchronized"});}
  for h in &m.hints{let found=h.found||(h.finding_player==run.binding.slot&&run.server_checks.contains(&h.location));
   table.rows.push(Row{key:format!("hint:{}:{}:{}:{}",h.finding_player,h.location,h.receiving_player,h.item),title:clean(&m.item(h.receiving_player,h.item)),status:if found{"Yes"}else{"No"}.into(),detail:format!("Recipient: {}\nWorld: {}\nLocation: {}{}",m.player(h.receiving_player),m.player(h.finding_player),m.location(h.finding_player,h.location),if h.entrance.is_empty(){String::new()}else{format!("\nEntrance: {}",h.entrance)}),meta:RowMeta{recipient:h.receiving_player,world:h.finding_player,world_name:m.player(h.finding_player),location_name:m.location(h.finding_player,h.location),..Default::default()}});
  }
 }
 table.summary.push_str(&format!(" — {} {}",if tab==1{run.items.len()}else{table.rows.len()},match tab{1=>"received",2=>"locations",_=>"hints"}));table
}
/// Reuse each mission's eligibility for all its rows, only within this snapshot.
/// Returning the distinct count supports diagnostics without retaining stale state.
pub fn annotate_access(table:&mut Table,mut check:impl FnMut(u8)->Result<(),String>)->usize{
 let mut access=BTreeMap::new();
 for row in &mut table.rows{
  let mission=row.meta.mission;if mission==0{continue;}
  let result=access.entry(mission).or_insert_with(||check(mission));
  row.meta.available=result.is_ok();
  let reason=match result{Ok(())=>"Mission available",Err(reason)=>reason.as_str()};
  row.detail.push_str(&format!("\n{}",clean(reason)));
 }
 access.len()
}
pub fn selection(old:&Table,new:&Table,index:i32)->i32{
 if old.identity!=new.identity{return 0;}
 old.rows.get(index.max(0) as usize).and_then(|r|new.rows.iter().position(|n|n.key==r.key)).unwrap_or((index.max(0) as usize).min(new.rows.len().saturating_sub(1))) as i32
}
