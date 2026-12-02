//! Real v2 worker/authority/transaction with a durable SDK-free backend.
use engage_ap_runtime::{general_network as net,general_delivery::{self,Backend,SaveState},general_store::PreparedReceipt,campaign,worker};
use engage_ap_campaign_core::run::{Run,Reward};
use serde::{Serialize,Deserialize};
use serde_json::json;
use std::{fs,path::PathBuf,collections::{BTreeMap,BTreeSet},time::Duration};
#[derive(Default,Serialize,Deserialize)]
struct Model {state:Option<SaveState>,grants:usize,characters:BTreeSet<String>,emblems:BTreeSet<String>,resources:BTreeMap<String,u32>,convoy:usize}
struct Fake {root:PathBuf,model:Model}
impl Fake {
    fn mode(&self)->String {fs::read_to_string(self.root.join("fault-mode")).unwrap_or_default()}
    fn flush(&self){fs::write(self.root.join("fake-save.json"),serde_json::to_vec(&self.model).unwrap()).unwrap();}
}
impl Backend for Fake {
    fn read(&mut self)->Result<Option<String>,String>{Ok(self.model.state.as_ref().map(|s|serde_json::to_string(s).unwrap()))}
    fn write(&mut self,state:&SaveState)->Result<(),String>{
        if state.pending.is_none()&&self.mode()=="ack"{return Err("injected ack failure".into());}
        self.model.state=Some(state.clone());self.flush();
        if state.pending.is_some()&&self.mode()=="pending"{return Err("injected pending boundary".into());}Ok(())
    }
    fn verify_owned(&mut self,run:&Run,state:&SaveState)->Result<(),String>{
        let owned=state.ownership(run).map_err(str::to_owned)?;let chars=owned.characters;let gods=owned.emblems;
        if self.model.state.is_none()&&self.model.grants==0 {self.model.characters=chars.clone();self.model.emblems=gods.clone();}
        if self.model.characters!=chars||self.model.emblems!=gods{return Err("model permanent ownership differs".into());}Ok(())
    }
    fn preflight(&mut self,r:&PreparedReceipt)->Result<(),String>{
        if self.mode()=="hold"{return Err("hold".into());}
        if matches!(r.reward(),Reward::Equipment{..})&&matches!(self.mode().as_str(),"full"|"unavailable"){return Err("convoy full/unavailable".into());}
        if let Reward::Resource{id,quantity}=r.reward(){let limit=engage_ap_campaign_core::resources::cap_200(id).map_err(str::to_owned)?;let balance=if self.mode()=="cap"{limit}else{*self.model.resources.get(id).unwrap_or(&0)};
            engage_ap_campaign_core::catalogue::checked_resource_add(balance,*quantity,limit).map_err(str::to_owned)?;}
        Ok(())
    }
    fn grant(&mut self,r:&PreparedReceipt)->Result<(),String>{
        match r.reward(){Reward::Character{id}=>{self.model.characters.insert(id.clone());},Reward::Emblem{id}=>{self.model.emblems.insert(id.clone());},Reward::Resource{id,quantity}=>{*self.model.resources.entry(id.clone()).or_default()+=quantity;},Reward::Equipment{..}=>self.model.convoy+=1,_=>{}}
        self.model.grants+=1;self.flush();if self.mode()=="mutation"{return Err("injected mutation boundary".into());}Ok(())
    }
    fn committed(&mut self,r:&PreparedReceipt){campaign::general_receipt_token(r.binding(),r.index(),r.item(),true,false);}
}
fn main(){
    let root=PathBuf::from(worker::directory());fs::create_dir_all(&root).unwrap();
    let model=fs::read(root.join("fake-save.json")).ok().and_then(|b|serde_json::from_slice(&b).ok()).unwrap_or_default();
    let mut fake=Fake{root:root.clone(),model};std::thread::spawn(worker::run);
    let mut delivery_ticks = 0u64;
    loop {
        if let Ok(Some(run))=net::snapshot(){
            let final_witness = root.join("record-final-victory");
            if final_witness.exists() {
                net::record_final_victory(&run.binding).unwrap();
                fs::remove_file(final_witness).unwrap();
            }
            if root.join("emit-checks").exists(){for loc in engage_ap_campaign_core::catalog().locations{net::record_check(&run.binding,loc.mission,&loc.key).unwrap();}fs::remove_file(root.join("emit-checks")).unwrap();}
            let outcome=net::with_store(|s|general_delivery::apply_one(s,&mut fake).map_err(std::io::Error::other));
            delivery_ticks += 1;
            let status=json!({"delivery_ticks":delivery_ticks,"received":run.items.len(),"rejected":run.rejected,"acked":fake.model.state.as_ref().map(SaveState::applied_count).unwrap_or(0),"pending":fake.model.state.as_ref().and_then(|s|s.pending),
                "grants":fake.model.grants,"apply_error":outcome.err().map(|e|e.to_string()),"clear_count":run.distinct_story_clears(),"pending_checks":net::pending_checks().unwrap_or_default(),"toast_pending":campaign::pending_toasts()});
            fs::write(root.join("harness-status.json"),status.to_string()).unwrap();
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}
