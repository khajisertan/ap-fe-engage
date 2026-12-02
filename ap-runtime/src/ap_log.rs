//! Session-only presentation history and explicitly submitted chat. Never persists
//! gameplay state, replays chat, or creates checks/items.
use std::{collections::{BTreeMap,BTreeSet,VecDeque},sync::{Mutex,OnceLock}};
use serde_json::Value;
use crate::tracker::Metadata;
#[derive(Clone,Debug)] pub struct Entry {pub id:u64,pub text:String,pub unit_pid:Option<String>}
#[derive(Default)] pub struct History {
 pub selected:String,pub draft:String,pub status:String,
 overlay:VecDeque<(String,Entry)>,histories:BTreeMap<String,VecDeque<Entry>>,next:u64,
 link_notices:VecDeque<(String,u32,u64,u8)>,
 receipts:BTreeSet<(String,usize,bool)>,in_flight:Option<(String,u64)>,online:Option<(String,u64)>,pending:Option<(String,u64,String)>,
}
pub fn plain(s:&str)->String{s.chars().filter(|c|!c.is_control()||*c=='\n').map(|c|match c{'<'=>'‹','>'=>'›',_=>c}).take(2000).collect()}
impl History {
 pub fn select(&mut self,key:&str){if self.selected!=key{self.selected=key.into();self.draft.clear();self.pending=None;self.in_flight=None;self.status.clear();self.overlay.retain(|p|p.0==key);}}
 // Local diagnostics stay in fullscreen history. Only server chat and recruit
 // announcements opt into the non-interactive overlay.
 pub fn append(&mut self,key:&str,text:&str,overlay:bool,pid:Option<&str>){
  if key.is_empty(){return;}self.next+=1;
  let entry=Entry{id:self.next,text:plain(text),unit_pid:pid.map(str::to_owned)};
  if overlay{self.overlay.push_back((key.into(),entry.clone()));while self.overlay.len()>128{self.overlay.pop_front();}}
  let list=self.histories.entry(key.into()).or_default();list.push_back(entry);while list.len()>4096{list.pop_front();}
 }
 pub fn push(&mut self,key:&str,text:&str){self.append(key,text,false,None);}
 pub fn chat(&mut self,key:&str,text:&str){self.append(key,text,true,None);}
 pub fn recruit(&mut self,key:&str,index:usize,pid:&str,text:&str){if !key.is_empty()&&self.receipts.insert((key.into(),index,true)){self.append(key,text,true,Some(pid));}}
 pub fn pop_overlay(&mut self,key:&str)->Option<Entry>{let index=self.overlay.iter().position(|p|p.0==key)?;self.overlay.remove(index).map(|p|p.1)}
 pub fn entries(&self,key:&str)->Vec<Entry>{self.histories.get(key).map(|v|v.iter().cloned().collect()).unwrap_or_default()}
 pub fn connected(&mut self,key:&str,epoch:u64){self.online=Some((key.into(),epoch));self.push(key,"AP connected!");}
 pub fn disconnected(&mut self,key:&str,epoch:u64){if self.online.as_ref()==Some(&(key.into(),epoch)){self.online=None;self.pending=None;self.in_flight=None;self.status="Connection lost; draft retained. Reconnect before sending.".into();self.push(key,"AP disconnected.");}}
 pub fn submit(&mut self,key:&str)->Result<(),&'static str>{
  if self.selected!=key{return Err("Run changed; reopen chat.");}
  let Some((online,epoch))=&self.online else{return Err("Offline. Reconnect before sending.");};
  if online!=key{return Err("Connected to another run.");}
  if self.pending.is_some()||self.in_flight.is_some(){return Err("A message is already waiting to send.");}
  if self.draft.trim().is_empty(){return Err("Enter a message first.");}
  if self.draft.chars().count()>500{return Err("Messages are limited to 500 characters.");}
  self.pending=Some((key.into(),*epoch,self.draft.clone()));self.status="Sending…".into();Ok(())
 }
 pub fn take(&mut self,key:&str,epoch:u64)->Option<String>{if self.pending.as_ref().is_some_and(|p|p.0==key&&p.1==epoch){self.in_flight=Some((key.into(),epoch));self.pending.take().map(|p|p.2)}else{None}}
 pub fn sent(&mut self,key:&str,epoch:u64,text:&str,ok:bool){if self.in_flight.as_ref()!=Some(&(key.into(),epoch)){return;}self.in_flight=None;if self.selected!=key{return;}if ok{if self.draft==text{self.draft.clear();}self.status="Sent.".into();}else{self.status="Send failed; draft retained. Check the connection before retrying.".into();}}
}
static STATE:OnceLock<Mutex<History>>=OnceLock::new();
pub fn state()->&'static Mutex<History>{STATE.get_or_init(||Mutex::new(History::default()))}
pub fn link_notice(key: &str, borrower: u32, attempt: u64, mission: u8, text: &str) {
    let mut h = state().lock().unwrap();
    let id = (key.to_owned(), borrower, attempt, mission);
    if h.link_notices.contains(&id) { return; }
    h.link_notices.push_back(id);
    if h.link_notices.len() > 256 { h.link_notices.pop_front(); }
    h.chat(key, text);
}
pub fn receipt(key:&str,index:usize,applied:bool,text:&str){let mut h=state().lock().unwrap();if h.receipts.insert((key.into(),index,applied)){h.push(key,text);}}
pub fn recruit(key:&str,index:usize,pid:&str,text:&str){state().lock().unwrap().recruit(key,index,pid,text);}
pub fn chat(key:&str,text:&str){state().lock().unwrap().chat(key,text);}
pub fn event(key:&str,text:&str){state().lock().unwrap().push(key,text);}
pub struct Connection {pub key:String,pub epoch:u64}
impl Connection {pub fn open(key:String,epoch:u64)->Self{state().lock().unwrap().connected(&key,epoch);Self{key,epoch}}}
impl Drop for Connection {fn drop(&mut self){state().lock().unwrap().disconnected(&self.key,self.epoch);}}
pub fn packet_text(packet:&Value,m:&Metadata)->Option<String>{
 match packet["cmd"].as_str()? {
  "Print"=>packet["text"].as_str().map(plain),
  "PrintJSON"=>{let parts=packet["data"].as_array()?;let mut text=String::new();for part in parts.iter().take(128){let raw=part["text"].as_str().unwrap_or("");let value=match part["type"].as_str().unwrap_or("text"){
   "player_id"=>raw.parse().ok().map(|n|m.player(n)),
   "item_id"=>raw.parse().ok().map(|n|m.item(part["player"].as_u64().unwrap_or(m.slot as u64) as u32,n)),
   "location_id"=>raw.parse().ok().map(|n|m.location(part["player"].as_u64().unwrap_or(m.slot as u64) as u32,n)),
   _=>None};text.push_str(&plain(value.as_deref().unwrap_or(raw)));if text.len()>8000{break;}}
   Some(plain(&text))},_=>None
 }
}

#[cfg(test)] mod tests {
 use super::*;
 #[test] fn overlay_contains_only_server_chat_and_deduplicated_recruits(){
  let mut h=History::default();h.chat("a","server message");h.connected("a",1);
  h.push("a","check committed");h.push("a","gold paid");h.disconnected("a",1);
  h.recruit("a",4,"PID_Alfred","Alfred joined");h.recruit("a",4,"PID_Alfred","Alfred joined");
  assert_eq!(h.entries("a").len(),6);
  assert_eq!(h.pop_overlay("a").unwrap().text,"server message");
  let recruit=h.pop_overlay("a").unwrap();assert_eq!(recruit.unit_pid.as_deref(),Some("PID_Alfred"));
  assert!(h.pop_overlay("a").is_none());assert!(h.pop_overlay("b").is_none());
 }

 #[test] fn drafts_are_panel_independent_but_not_run_independent(){let mut h=History::default();h.select("a");h.draft="hi".into();h.select("a");assert_eq!(h.draft,"hi");h.select("b");assert!(h.draft.is_empty());}
 #[test] fn sends_pin_epoch_and_require_explicit_submission(){let mut h=History::default();h.select("a");h.draft="hello".into();assert!(h.submit("a").is_err());h.connected("a",3);h.submit("a").unwrap();assert_eq!(h.take("a",4),None);assert_eq!(h.take("b",3),None);assert_eq!(h.take("a",3).as_deref(),Some("hello"));assert!(h.take("a",3).is_none());h.sent("a",3,"hello",false);assert_eq!(h.draft,"hello");}
 #[test] fn disconnect_drops_unsent_and_old_workers_cannot_disconnect_new(){let mut h=History::default();h.select("a");h.connected("a",2);h.draft="x".into();h.submit("a").unwrap();h.disconnected("a",1);assert!(h.pending.is_some());h.disconnected("a",2);assert!(h.pending.is_none());assert_eq!(h.draft,"x");}
 #[test] fn history_is_individual_bounded_and_run_scoped(){let mut h=History::default();for i in 0..4100{h.push("a",&format!("Item {i}"));}assert_eq!(h.entries("a").len(),4096);assert!(h.entries("b").is_empty());assert_eq!(h.entries("a").last().unwrap().text,"Item 4099");}
 #[test] fn text_cannot_inject_rich_text(){assert_eq!(plain("<sprite>\0猫"),"‹sprite›猫");}
 #[test] fn in_flight_cannot_be_submitted_twice_and_stale_ack_cannot_clear_draft(){let mut h=History::default();h.select("a");h.connected("a",1);h.draft="one".into();h.submit("a").unwrap();h.take("a",1).unwrap();assert!(h.submit("a").is_err());h.sent("a",2,"one",true);assert_eq!(h.draft,"one");h.sent("a",1,"one",true);assert!(h.draft.is_empty());}
 #[test] fn editing_while_sending_keeps_the_new_draft(){let mut h=History::default();h.select("a");h.connected("a",1);h.draft="first".into();h.submit("a").unwrap();h.take("a",1);h.draft="second".into();h.sent("a",1,"first",true);assert_eq!(h.draft,"second");}
 #[test] fn changing_runs_discards_queued_send_and_preserves_each_history(){let mut h=History::default();h.select("a");h.connected("a",1);h.draft="secret".into();h.submit("a").unwrap();h.select("b");assert!(h.take("a",1).is_none());assert!(h.draft.is_empty());assert_eq!(h.entries("a").len(),1);assert!(h.entries("b").is_empty());}

}
