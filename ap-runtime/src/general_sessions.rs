//! Identity-selected campaign journals.
use crate::{general_store::Store,worker};
use engage_ap_campaign_core::run::Binding;
use std::{io,path::{Path,PathBuf},collections::BTreeMap};
pub struct Sessions{root:PathBuf,selected:Option<String>,stores:BTreeMap<String,Store>,epoch:u64,expected:Option<Option<Binding>>,save_error:Option<&'static str>}
impl Sessions{
 pub fn load(root:impl AsRef<Path>)->io::Result<Self>{let root=root.as_ref().to_path_buf();Ok(Self{root,selected:None,stores:BTreeMap::new(),epoch:0,expected:None,save_error:None})}
 pub fn epoch(&self)->u64{self.epoch}
 pub fn accepts_worker(&self,epoch:u64)->bool{self.epoch==epoch}
 pub fn save_selected(&mut self,binding:Option<&Binding>)->io::Result<()>{
  self.epoch=self.epoch.wrapping_add(1);
  if let Some(binding)=binding{return self.pin_connected_save(binding);}
  self.expected=Some(None);self.save_error=None;Ok(())
 }
 pub fn pin_connected_save(&mut self,binding:&Binding)->io::Result<()>{
  self.expected=Some(Some(binding.clone()));
  let result=self.resume(binding);
  self.save_error=result.as_ref().err().map(|e|worker::error_code(e).unwrap_or("campaign_journal_read_failed"));
  result
 }
 pub fn new_game(&mut self){self.epoch=self.epoch.wrapping_add(1);self.expected=None;self.save_error=None;}
 pub fn authorize_connection(&self,binding:&Binding)->io::Result<()>{
  if self.expected.as_ref().is_some_and(|expected|expected.as_ref()!=Some(binding)){return Err(worker::fail("campaign_save_binding_mismatch"));}Ok(())
 }
 pub fn current(&mut self)->io::Result<&mut Store>{
  if let Some(code)=self.save_error{return Err(worker::fail(code));}
  self.selected.as_ref().and_then(|key|self.stores.get_mut(key))
   .ok_or_else(||worker::fail("campaign_not_connected"))
 }
 pub fn snapshot(&self)->io::Result<Option<engage_ap_campaign_core::run::Run>> {
  if let Some(code)=self.save_error{return Err(worker::fail(code));}
  match self.selected.as_ref().and_then(|key|self.stores.get(key)) {
   Some(store)=>store.snapshot(),
   None=>Ok(None),
  }
 }
 pub fn resume(&mut self,binding:&Binding)->io::Result<()> { self.choose(binding, true) }
 pub fn select(&mut self,binding:&Binding)->io::Result<()> {
  self.authorize_connection(binding)?;
  if self.expected.is_some(){self.pin_connected_save(binding)}else{self.choose(binding,false)}
 }
 fn choose(&mut self,binding:&Binding,resume:bool)->io::Result<()> {
  binding.validate().map_err(worker::fail)?;
  let key=binding.id();
  if let Some(store)=self.stores.get(&key){
   if !resume || store.snapshot()?.is_some(){
    self.selected=Some(key);
    return Ok(());
   }
  }

  let path=self.root.join("campaigns").join(&key);
  match Store::inspect(&path)? {
   Some(run) if run.binding != *binding => return Err(worker::fail("campaign_identity_mismatch")),
   None if resume => return Err(worker::fail("campaign_save_journal_missing")),
   _=>{}
  }
  self.stores.insert(key.clone(),Store::load(path)?);
  self.selected=Some(key);
  Ok(())
 }
}
