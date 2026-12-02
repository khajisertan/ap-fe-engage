//! Presentation only. Dropping/resetting this queue never changes receipt authority.
use std::collections::{BTreeMap,BTreeSet,VecDeque};
pub const MAX_PENDING:usize=512;
pub const MIN_INTERVAL_MS:u64=4000;
const QUEUED_GRACE_MS: u64 = 750;
#[derive(Clone,Copy,Debug,PartialEq,Eq,PartialOrd,Ord)]
pub enum Stage { Queued, Applied, Rejected }
#[derive(Clone,Debug,PartialEq,Eq,PartialOrd,Ord)]
pub struct Key { pub binding:String,pub index:usize,pub stage:Stage }
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct Toast { pub key:Key,pub text:String }
#[derive(Default)]
pub struct Toasts {
    pending:VecDeque<Toast>,
    seen:BTreeSet<Key>,
    names:BTreeMap<u32,String>,
    last_shown:Option<u64>,
    queued_front: Option<(Key, u64)>,
}
fn plain(text:&str,max:usize)->String {
    text.chars().map(|c|match c {'<'=>'＜','>'=>'＞',c if c.is_control()=>' ',c=>c}).take(max).collect()
}
impl Toasts {
    pub fn names(&mut self,players:&serde_json::Value,team:u32) {
        let Some(players)=players.as_array() else {return};
        for player in players.iter().take(1024) {
            if player["team"].as_u64()!=Some(team as u64) {continue;}
            let Some(slot)=player["slot"].as_u64().and_then(|n|u32::try_from(n).ok()) else {continue};
            let Some(name)=player["alias"].as_str().or_else(||player["name"].as_str()) else {continue};
            if slot>0 && !name.is_empty() && (self.names.contains_key(&slot)||self.names.len()<1024) {
                self.names.insert(slot,plain(name,32));
            }
        }
    }
    pub fn enqueue(&mut self,binding:&str,index:usize,stage:Stage,item:&str,player:u32,already_owned:bool)->bool {
        if index>=crate::receipt_policy::max_receipts() {return false;}
        let key=Key{binding:binding.into(),index,stage};
        if self.seen.contains(&key) {return false;}
        if stage==Stage::Queued && self.seen.contains(&Key{stage:Stage::Applied,..key.clone()}) {return false;}
        // If application wins the race with presentation, show one applied notice.
        if stage==Stage::Applied {
            self.pending.retain(|p|p.key.binding!=binding || p.key.index!=index || p.key.stage!=Stage::Queued);
        }
        if self.pending.len()==MAX_PENDING {self.pending.pop_front();}
        let sender=self.names.get(&player).cloned().unwrap_or_else(||if player==0 {"server".into()}else{format!("slot {player}")});
        let verb=match stage {Stage::Queued=>"queued",Stage::Rejected=>"rejected by seed",Stage::Applied=>if already_owned {"available (already owned)"}else{"delivered"}};
        let text=format!("AP {verb}: {} from {sender}",plain(item,48).trim_end());
        self.seen.insert(key.clone());self.pending.push_back(Toast{key,text});true
    }
    pub fn candidate(&mut self, now_ms: u64, safe: bool) -> Option<Toast> {
        if !safe { return None; }
        let toast = self.pending.front()?;
        if toast.key.stage == Stage::Queued {
            // Give the next delivery ticks a chance to replace this notice.
            if !self.queued_front.as_ref().is_some_and(|(key, _)| key == &toast.key) {
                self.queued_front = Some((toast.key.clone(), now_ms));
                return None;
            }
            if self.queued_front.as_ref().is_some_and(|(_, since)| now_ms.saturating_sub(*since) < QUEUED_GRACE_MS) {
                return None;
            }
        }
        if self.last_shown.is_some_and(|last| now_ms.saturating_sub(last) < MIN_INTERVAL_MS) {
            return None;
        }
        Some(toast.clone())
    }
    pub fn shown(&mut self,key:&Key,now_ms:u64)->bool {
        if !self.pending.front().is_some_and(|p|&p.key==key) {return false;}
        self.pending.pop_front();self.last_shown=Some(now_ms);self.queued_front=None;true
    }
    pub fn begin_save(&mut self) {
        self.pending.clear();self.seen.clear();self.last_shown=None;self.queued_front=None;
    }
    pub fn pending(&self)->usize {self.pending.len()}
}
