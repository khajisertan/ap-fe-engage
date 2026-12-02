//! Campaign save-ledger transaction, shared by native adapters and host fault tests.
//! Filesystem plans are durable before native pending; no implicit recovery.
use crate::general_store::{PreparedReceipt,Store};
use engage_ap_campaign_core::{run,NetworkItem};
use serde::{Deserialize,Serialize};
use std::collections::{BTreeMap,BTreeSet};

#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SaveState {
    pub schema:u8,pub binding:String,pub acked:Vec<NetworkItem>,pub pending:Option<usize>,
    #[serde(default,skip_serializing_if="BTreeMap::is_empty")]
    pub completed:BTreeMap<usize,NetworkItem>,
}
impl SaveState {
    /// Unlock only from this save's acknowledged history, including out-of-order grants.
    pub fn engagelink_partners(&self) -> Option<Vec<run::StartingPartner>> {
        use engage_ap_campaign_core::capabilities::ENGAGELINK_RING;
        if self.schema != 3 || self.pending.is_some() ||
            !self.acked.iter().chain(self.completed.values()).any(|item| item.item == ENGAGELINK_RING) {
            return None;
        }
        let binding: run::Binding = serde_json::from_str(&self.binding).ok()?;
        binding.validate().ok()?;
        Some(binding.contract.engagelink_partners).filter(|partners| !partners.is_empty())
    }

    pub fn applied_count(&self)->usize{self.acked.len()+self.completed.len()}
    pub fn applied_indices(&self)->BTreeSet<usize>{(0..self.acked.len()).chain(self.completed.keys().copied()).collect()}
    pub fn ownership(&self,run:&run::Run)->run::Result<run::Ownership>{run.ownership_indices(&self.applied_indices())}
    fn complete(&mut self,index:usize,item:NetworkItem){
        self.completed.insert(index,item);
        while let Some(item)=self.completed.remove(&self.acked.len()){self.acked.push(item);}
    }
    pub fn reconcile(run:&run::Run,body:Option<&str>)->Result<Self,String> {
        let state=match body {
            Some(body)=>serde_json::from_str::<Self>(body).map_err(|_|"campaign_save_corrupt")?,
            None=>Self{schema:3,binding:run.binding.key(),acked:Vec::new(),pending:None,completed:BTreeMap::new()},
        };
        if state.schema!=3||state.binding!=run.binding.key(){return Err("campaign_save_identity_mismatch".into());}
        run.validate_save_prefix(&state.acked).map_err(str::to_owned)?;
        if state.completed.iter().any(|(i,item)|*i<=state.acked.len()||run.items.get(*i)!=Some(item)){return Err("campaign_save_history_mismatch".into());}
        if run.rejected.keys().any(|i| *i < state.acked.len() || state.completed.contains_key(i)) {
            return Err("campaign_save_history_mismatch".into());
        }
        for i in state.applied_indices(){
            match run.binding.contract.reward(run.items[i].item).map_err(str::to_owned)?{
                run::Reward::Cache{..} if !run.cache_plans.contains_key(&i)=>return Err("campaign_cache_plan_missing".into()),
                run::Reward::Character{..} if !run.recruit_plans.contains_key(&i)=>return Err("campaign_plan_missing".into()),
                _=>{}
            }
        }
        if state.pending.is_some(){return Err("campaign_native_pending_recovery_required".into());}
        Ok(state)
    }
}
pub trait Backend {
    fn read(&mut self)->Result<Option<String>,String>;
    fn write(&mut self,state:&SaveState)->Result<(),String>;
    fn preflight(&mut self,receipt:&PreparedReceipt)->Result<(),String>;
    fn grant(&mut self,receipt:&PreparedReceipt)->Result<(),String>;
    fn verify_owned(&mut self,run:&run::Run,state:&SaveState)->Result<(),String>;
    fn committed(&mut self,_receipt:&PreparedReceipt){}
}
/// One bounded receipt per call. Caller must own the store lock and game thread.
pub fn apply_one(store:&mut Store,backend:&mut impl Backend)->Result<bool,String> {
    if store.delivery_halted(){return Err("campaign_native_pending_recovery_required".into());}
    let run=store.snapshot().map_err(|e|e.to_string())?.ok_or("campaign_not_connected")?;
    let body=backend.read()?;
    let mut state=SaveState::reconcile(&run,body.as_deref())?;
    backend.verify_owned(&run,&state)?;
    if state.applied_count()==run.eligible_count(){return Ok(false);}
    // Skip applied entries while bounding capacity deferrals to four receipts.
    let scan_limit = run.items.len();
    let mut deferrals = 0;
    for _ in 0..scan_limit {
        let index=store.next_delivery_index(run.items.len());
        if index<state.acked.len()||state.completed.contains_key(&index)||run.rejected.contains_key(&index){continue;}
        let receipt=store.prepare_receipt(index).map_err(|e|e.to_string())?;
        if let Err(e)=backend.preflight(&receipt){
            if e == "campaign_capacity_deferred" {
                deferrals += 1;
                if deferrals == 4 { break; }
                continue;
            }
            return Err(e);
        }
        state.pending=Some(index);backend.write(&state)?;
        if let Err(e)=backend.grant(&receipt){store.halt_delivery();return Err(e);}
        let pending=state.clone();
        state.complete(index,receipt.item().clone());state.pending=None;
        if let Err(e)=acknowledge(backend,&pending,&state){store.halt_delivery();return Err(e);}
        backend.committed(&receipt);return Ok(true);
    }
    Ok(false)
}

/// Only called immediately after a successful grant, under the same game-thread
/// transaction. Never reconstruct this proof from a loaded pending marker.
fn acknowledge(backend:&mut impl Backend,pending:&SaveState,completed:&SaveState)->Result<(),String>{
    for _ in 0..3 {
        let current=backend.read()?.ok_or("campaign_ack_missing")?;
        let current:SaveState=serde_json::from_str(&current).map_err(|_|"campaign_ack_corrupt")?;
        if &current==completed{return Ok(());}
        if &current!=pending{return Err("campaign_ack_conflict".into());}
        // A setter can report failure after writing. Readback, not its return
        // value, determines whether this exact acknowledgement committed.
        let _=backend.write(completed);
        if let Ok(Some(body))=backend.read(){
            let observed:SaveState=serde_json::from_str(&body).map_err(|_|"campaign_ack_corrupt")?;
            if &observed==completed{return Ok(());}
            if &observed!=pending{return Err("campaign_ack_conflict".into());}
        }
    }
    Err("campaign_ack_retry_exhausted".into())
}
