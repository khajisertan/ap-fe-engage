//! Exact-byte checkpoint summaries; no native save/header fields are changed.
use engage::app::{gamesavedata::{GameSaveData,GameSaveData_ProcWrite,IGameSaveDataMethods,IGameSaveData_ProcWrite,IGameSaveData_ProcBase},
 gamesavedataheaderreader::{GameSaveDataHeaderReader,GameSaveDataHeaderReader_ProcRead,IGameSaveDataHeaderReader_ProcRead,IGameSaveDataHeaderReader_HandleMethods},
 savedata::SaveData,savedatareadhandle::ISaveDataReadHandleMethods,stream_2::IStream_2Methods};
use engage::app::savedatamenu::SaveDataMenu_MenuItemContent;
use engage::app::gamesavedataheader::{GameSaveDataHeader,IGameSaveDataHeaderMethods};
use unity::{SystemObject,OptionalMethod,Array,Cast,Il2CppString};
use sha2::{Digest,Sha256};
use serde_json::{Value,json};
use std::{collections::BTreeMap,sync::Mutex,path::PathBuf,io::Read};
use engage_ap_runtime::worker;
use crate::save_summary_policy as policy;
// The native full-load path requests this same bounded capacity (0x1e69e84).
const CAPACITY:usize=0x300000;
static PENDING:Mutex<BTreeMap<usize,(String,Value)>>=Mutex::new(BTreeMap::new());
static ROWS:Mutex<BTreeMap<usize,(usize,Value)>>=Mutex::new(BTreeMap::new());
fn address(o:impl SystemObject)->usize{o.as_instance().as_ptr() as usize}
fn directory()->PathBuf{PathBuf::from(worker::directory()).join("save-summaries-v1")}
fn digest(bytes:&[u8])->String{format!("{:x}",Sha256::digest(bytes))}
fn record_path(key:&str)->Option<PathBuf>{(key.len()==64&&key.bytes().all(|c|c.is_ascii_hexdigit())).then(||directory().join(format!("{key}.json")))}
fn read_from(path:&std::path::Path,key:&str)->Option<Value>{
 let mut bytes=vec![];std::fs::File::open(path).ok()?.take(32769).read_to_end(&mut bytes).ok()?;if bytes.len()>32768{return None;}
 let envelope:Value=serde_json::from_slice(&bytes).ok()?;let payload=envelope["payload"].as_str()?;
 if envelope["file_sha256"]!=key||envelope["payload_sha256"]!=digest(payload.as_bytes()){return None;}
 serde_json::from_str(payload).ok()
}
fn read_record(key: &str) -> Option<Value> {
    let path = record_path(key)?;
    policy::read_published(&path, |candidate| read_from(candidate, key))
}
fn publish(key:&str,value:Value)->std::io::Result<()>{
 let Some(path)=record_path(key)else{return Ok(())};std::fs::create_dir_all(directory())?;
 let primary = read_from(&path, key);
 // Finish a synced conflict marker in place. Truncating it on retry could
 // expose the old backup again if power is lost a second time.
 if policy::staged_conflict(&path, |candidate| read_from(candidate, key)).is_some() {
     return policy::finish_staged(&path, primary.is_some());
 }
 let old = primary.as_ref().cloned().or_else(|| read_from(&path.with_extension("bak"), key));
 let value = policy::merge(old.as_ref(), &value);
 if primary.as_ref() == Some(&value) { return Ok(()); }
 let payload = value.to_string();
 let body=json!({"file_sha256":key,"payload_sha256":digest(payload.as_bytes()),"payload":payload}).to_string();
 policy::publish_file(&path, body.as_bytes(), primary.is_some())
}
fn capture()->Option<Value>{
 // Read-only validated snapshot; do not invoke the mission mutation helpers.
 let run=crate::general_grants::shop_snapshot().ok()?;
 let (slot,server)=engage_ap_runtime::save_summary_connection(&run.binding)?;
 let locations=run.binding.contract.locations();
 let checked=locations.iter().filter(|l|run.server_checks.contains(&l.code)||run.local_checks.contains(&l.code)).count();
 policy::summary(&run.binding.key(),&slot,&server,checked,locations.len())
}
#[skyline::hook(offset=0x1e6ae10)]
fn ap_summary_write(proc:GameSaveData_ProcWrite,method:OptionalMethod){
 let key=address(proc);PENDING.lock().unwrap().remove(&key);
 let data=proc.m_save_data();let value=if !data.is_null()&&matches!(data.get_type().value,5|6){capture()}else{None};
 call_original!(proc,method);
 let Some(value)=value else{return;};let stream=proc.m_stream();if stream.is_null(){return;}
 let position=stream.get_position();let bytes=proc.m_data();if bytes.is_null()||position<=0||position as usize>CAPACITY{return;}
 let Some(body)=bytes.as_slice().get(..position as usize)else{return;};
 let mut pending=PENDING.lock().unwrap();if pending.len()>8{pending.clear();}pending.insert(key,(digest(body),value));
}
#[skyline::hook(offset=0x1e6af40)]
fn ap_summary_success(proc:GameSaveData_ProcWrite,method:OptionalMethod){
 call_original!(proc,method);
 let pending=PENDING.lock().unwrap().remove(&address(proc));
 if let Some((key,value))=pending{
  match publish(&key,value){Ok(())=>worker::log("ap_save_summary_published",json!({"file_sha256":key})),Err(e)=>worker::log("ap_save_summary_unavailable",json!({"reason":e.to_string()}))}
 }
}
#[skyline::hook(offset=0x1e6be80)]
fn ap_summary_header_read(proc:GameSaveDataHeaderReader_ProcRead,method:OptionalMethod){
 let handle=proc.m_handle();if handle.is_null(){call_original!(proc,method);return;}
 {let mut rows=ROWS.lock().unwrap();if rows.len()>256{rows.clear();}rows.insert(address(handle),(0,Value::Null));}
 // Unknown saves stay native; full bytes are read asynchronously only once summaries exist.
 if !matches!(handle.get_type().value,5|6)||!directory().is_dir(){call_original!(proc,method);return;}
 let Some(bytes)=Array::from_slice(&vec![0u8;CAPACITY])else{call_original!(proc,method);return;};
 let path=GameSaveData::get_file_path_2(handle.get_type(),handle.get_index());
 proc.set_m_save_data_handle(SaveData::read_async(path,0i64,bytes,CAPACITY as i64));
}
#[skyline::hook(offset=0x1e6c000)]
fn ap_summary_header_result(proc:GameSaveDataHeaderReader_ProcRead,method:OptionalMethod){
 call_original!(proc,method);
 let handle=proc.m_handle();if handle.is_null()||!handle.is_succeeded(){return;}
 let header=handle.get_header();let read=proc.m_save_data_handle();if header.is_null()||read.is_null()||header.get_game_version()!=0x130{return;}
 let data=read.get_data();let size=read.get_read_size();if data.is_null()||size<=0||size as usize>CAPACITY{return;}
 let Some(bytes)=data.as_slice().get(..size as usize)else{return;};let key=digest(bytes);
 let Some(value)=read_record(&key).filter(policy::valid)else{return;};
 let Some(binding)=value["binding"].as_str().and_then(|s|serde_json::from_str::<engage_ap_campaign_core::run::Binding>(s).ok())else{return;};
 if binding.validate().is_err(){return;}
 let mut rows=ROWS.lock().unwrap();if !rows.contains_key(&address(handle)){return;}rows.insert(address(handle),(address(header),value));drop(rows);
 worker::log("ap_save_summary_matched",json!({"type":handle.get_type().value,"index":handle.get_index(),"file_sha256":key}));
}
// Do not retain addresses after the native reader retires its header handles.
// Results arriving after retirement cannot repopulate the cleared map.
#[skyline::hook(offset=0x2284ff0)]
fn ap_summary_release(reader:GameSaveDataHeaderReader,method:OptionalMethod){
 ROWS.lock().unwrap().clear();
 call_original!(reader,method);
}
// Cobalt owns SetupByMenuItem. Do not hook that entry again: the chained
// row trampoline recursed on 0.8.48. Override header presentation and the final place/context helper only.
fn matched(header:GameSaveDataHeader)->Option<Value>{
 if header.is_null(){return None;}
 ROWS.lock().ok()?.values().find(|(h,_)|*h==address(header)).map(|(_,v)|v.clone())
}
#[skyline::hook(offset=0x2284770)]
fn ap_summary_prefix(header:GameSaveDataHeader,method:OptionalMethod)->Il2CppString{
 if let Some(v)=matched(header){return format!("Checks {}/{}",v["checked"],v["total"]).as_str().into();}
 call_original!(header,method)
}
#[skyline::hook(offset=0x22849e0)]
fn ap_summary_title(header:GameSaveDataHeader,method:OptionalMethod)->Il2CppString{
 if let Some(v)=matched(header){return v["slot"].as_str().unwrap_or("").into();}
 call_original!(header,method)
}
// Somniel's sequence branch bypasses GetPlaceName. Override the helper's
// final place output after native context selection, leaving sequence untouched.
#[skyline::hook(offset=0x1d67200)]
fn ap_summary_place_context(content:SaveDataMenu_MenuItemContent,header:GameSaveDataHeader,place:*mut Il2CppString,sequence:*mut Il2CppString,method:OptionalMethod){
 call_original!(content,header,place,sequence,method);
 if place.is_null(){return;}
 if let Some(v)=matched(header){
  let server=v["server"].as_str().unwrap_or("");
  if !server.is_empty(){unsafe{*place=server.into();}}
 }
}
pub fn install(){skyline::install_hooks!(ap_summary_write,ap_summary_success,ap_summary_header_read,ap_summary_header_result,ap_summary_release,ap_summary_prefix,ap_summary_title,ap_summary_place_context);}
