//! Campaign journal persistence with one mutex owner.
//! Each campaign identity owns its journal files.
use engage_ap_campaign_core::{run::{self,Binding,Run,Reward},NetworkItem,catalogue::RecruitPlan};
use std::{fs,io::{self,Write},path::{Path,PathBuf}};
fn error(code:&'static str)->io::Error {crate::worker::fail(code)}
const INTENT: &str = "campaign.pending.json";

pub(crate) fn read_snapshot(path: &Path) -> io::Result<Option<Vec<u8>>> {
    // Skyline maps a missing file to NotFound during stat, but not when
    // directly opening it. Keep other filesystem errors visible.
    if !path.try_exists()? {
        return Ok(None);
    }
    fs::read(path).map(Some)
}

fn write_snapshot(path: &Path, body: &[u8]) -> io::Result<()> {
    let mut file = fs::OpenOptions::new().create(true).write(true).truncate(true).open(path)?;
    file.write_all(body)?;
    file.sync_all()
}

// Incomplete JSON and a checksum mismatch can result from an interrupted
// write. Semantic validation failures still need explicit recovery.
fn recoverable_snapshot(body: Option<&[u8]>) -> io::Result<Option<Run>> {
    match body.map(run::decode) {
        None | Some(Err("campaign_journal_corrupt" | "campaign_journal_checksum")) => Ok(None),
        Some(result) => result.map(Some).map_err(error),
    }
}

pub struct Store {root:PathBuf,run:Option<Run>,uncertain:bool,delivery_cursor:usize,delivery_halted:bool}
pub struct PreparedReceipt {binding:String,index:usize,item:NetworkItem,reward:Reward,plan:Option<RecruitPlan>,cache:Option<engage_ap_campaign_core::reward_policy::CachePlan>}
impl PreparedReceipt {
    pub fn binding(&self)->&str {&self.binding}
    pub fn index(&self)->usize {self.index}
    pub fn item(&self)->&NetworkItem {&self.item}
    pub fn reward(&self)->&Reward {&self.reward}
    pub fn cache(&self)->Option<&engage_ap_campaign_core::reward_policy::CachePlan>{self.cache.as_ref()}
    pub fn plan(&self)->Option<&RecruitPlan> {self.plan.as_ref()}
}
impl Store {
    pub fn load(root:impl AsRef<Path>)->io::Result<Self> {
        Self::open(root.as_ref(), None)
    }
    pub(crate) fn open(root: &Path, expected: Option<&Binding>) -> io::Result<Self> {
        let root = root.to_path_buf();
        let copies = [root.join("campaign.0.json"), root.join("campaign.1.json")];
        let bodies = [read_snapshot(&copies[0])?, read_snapshot(&copies[1])?];
        let intent_path = root.join(INTENT);
        let intent_body = read_snapshot(&intent_path)?;
        let intent = recoverable_snapshot(intent_body.as_deref())?;
        let valid_intent = intent.as_ref().and(intent_body.as_deref());
        let run = if let (Some(body), Some(intent)) = (valid_intent, intent) {
            for copy in &bodies {
                if copy.as_deref() == Some(body) {
                    continue;
                }
                if let Some(previous) = recoverable_snapshot(copy.as_deref())? {
                    if !run::extends(&intent, &previous) {
                        return Err(error("campaign_journal_conflict"));
                    }
                }
            }
            Some(intent)
        } else {
            run::select([bodies[0].as_deref(), bodies[1].as_deref()]).map_err(error)?
        };
        if let (Some(binding), Some(selected)) = (expected, &run) {
            if selected.binding != *binding {
                return Err(error("campaign_identity_mismatch"));
            }
        }
        if let Some(body) = valid_intent {
            if bodies.iter().any(|copy| copy.as_deref() != Some(body)) {
                // The intent can be the only intact file during repair. Sync
                // it again without truncating before touching either copy.
                fs::OpenOptions::new().write(true).open(&intent_path)?.sync_all()?;
                for (path, previous) in copies.iter().zip(&bodies).rev() {
                    if previous.as_deref() != Some(body) {
                        write_snapshot(path, body).map_err(|_| error("campaign_journal_write_uncertain"))?;
                    }
                }
            }
        }
        let mut store = Self {root,run,uncertain:false,delivery_cursor:0,delivery_halted:false};
        // Interrupted writes can leave two valid copies at different revisions.
        // Persist the selected extension using the same intent as new writes.
        if valid_intent.is_none() && bodies[0] != bodies[1] {
            if let Some(selected) = store.run.clone() {
                store.persist(selected)?;
            }
        }
        Ok(store)
    }
    pub fn next_delivery_index(&mut self,len:usize)->usize {let i=self.delivery_cursor%len;self.delivery_cursor=(i+1)%len;i}
    pub fn halt_delivery(&mut self){self.delivery_halted=true;}
    pub fn delivery_halted(&self)->bool{self.delivery_halted}
    /// Repair only the monotonic filesystem authority. Never resume an uncertain
    /// native grant, reset delivery state, or accept another run/history.
    pub fn recover_journal(&mut self)->io::Result<()> {
        if self.delivery_halted{return Err(error("campaign_native_pending_recovery_required"));}
        if !self.uncertain{return Ok(());}
        // Validate every intact witness before load() is allowed to repair files.
        // A foreign/divergent intent must not rewrite even missing mirrors.
        if let Some(old)=&self.run {
            for name in ["campaign.0.json","campaign.1.json",INTENT] {
                if let Some(body)=read_snapshot(&self.root.join(name))? {
                    if let Some(candidate)=recoverable_snapshot(Some(&body))? {
                        if candidate.binding!=old.binding
                            || !(run::extends(&candidate,old)||run::extends(old,&candidate)) {
                            return Err(error("campaign_journal_conflict"));
                        }
                    }
                }
            }
        }
        let recovered=Self::load(&self.root)?;
        match (&self.run,&recovered.run) {
            (Some(old),Some(new)) if run::extends(new,old)=>{},
            (None,Some(_))|(None,None)=>{},
            _=>return Err(error("campaign_journal_conflict")),
        }
        let cursor=self.delivery_cursor;
        *self=recovered;self.delivery_cursor=cursor;
        Ok(())
    }
    pub(crate) fn current_run(&self)->io::Result<Option<&Run>> {
        if self.uncertain{return Err(error("campaign_journal_write_uncertain"));}
        if self.delivery_halted{return Err(error("campaign_native_pending_recovery_required"));}Ok(self.run.as_ref())
    }
    pub fn snapshot(&self)->io::Result<Option<Run>> {
        Ok(self.current_run()?.cloned())
    }
    pub fn completed_locations(&self, binding: &Binding) -> Option<std::collections::BTreeSet<i64>> {
        let run = self.run.as_ref()?;
        if self.uncertain || &run.binding != binding {
            return None;
        }
        Some(run.local_checks.union(&run.server_checks).copied().collect())
    }
    fn persist(&mut self,next:Run)->io::Result<()> {
        if self.uncertain{return Err(error("campaign_journal_write_uncertain"));}
        let body=run::encode(&next).map_err(error)?;
        let result=(||->io::Result<()>{
            fs::create_dir_all(&self.root)?;
            // The current twins stay intact until the new revision has a
            // synced witness. This also handles a torn first-time creation.
            write_snapshot(&self.root.join(INTENT), &body)?;
            for i in (0..2).rev() {
                write_snapshot(&self.root.join(format!("campaign.{i}.json")), &body)?;
            }Ok(())
        })();
        if result.is_err(){self.uncertain=true;return Err(error("campaign_journal_write_uncertain"));}
        self.run=Some(next);Ok(())
    }
    pub fn create(&mut self,binding:Binding)->io::Result<()> {
        if let Some(old)=self.snapshot()? {
            return if old.binding==binding {Ok(())}else{Err(error("campaign_identity_mismatch"))};
        }
        self.persist(Run::new(binding).map_err(error)?)
    }
    pub fn transact<T>(&mut self,action:impl FnOnce(&mut Run)->run::Result<T>)->io::Result<T> {
        let old=self.snapshot()?.ok_or_else(||error("campaign_not_connected"))?;
        let mut next=old.clone();let result=action(&mut next).map_err(error)?;
        next.validate().map_err(error)?;
        if next.binding!=old.binding{return Err(error("campaign_identity_mismatch"));}
        if !run::extends(&next,&old){return Err(error("campaign_journal_conflict"));}
        if next!=old {
            let checks:Vec<_>=next.local_checks.difference(&old.local_checks).copied().collect();
            let binding=next.binding.clone();self.persist(next)?;
            if !checks.is_empty(){let names=crate::tracker::snapshot(&binding);for location in checks{
                crate::ap_log::event(&binding.key(),&format!("Check committed: {}",names.location(binding.slot,location)));
            }}
        }Ok(result)
    }
    /// A successful result exists only after any newly pinned character plan is
    /// synced to BOTH authority copies. Native pending/mutation must follow it.
    /// Independent immutable startup plans; never indexed as a received item.
    pub fn prepare_fresh_start(&mut self)->io::Result<engage_ap_campaign_core::fresh_start::Plan>{
        let run=self.snapshot()?.ok_or_else(||error("campaign_not_connected"))?;
        let plan=engage_ap_campaign_core::fresh_start::Plan::new(run.binding).map_err(error)?;
        let body=serde_json::to_vec(&plan).map_err(io::Error::other)?;
        let path=self.root.join("fresh-start");
        let files=[path.join("plan.0.json"),path.join("plan.1.json")];
        let existing = [read_snapshot(&files[0])?, read_snapshot(&files[1])?];
        for (file, copy) in files.iter().zip(&existing) {
            if copy.as_ref().is_some_and(|bytes| bytes != &body) {
                return Err(io::Error::other(format!("fresh_start_plan_recovery_required: {}", file.display())));
            }
        }
        fs::create_dir_all(&path)?;
        for (file, copy) in files.iter().zip(&existing) {
            if copy.is_some() { continue; }
            // Skyline needs create as well as create_new for a missing file.
            match fs::OpenOptions::new().create(true).create_new(true).write(true).open(file) {
                Ok(mut f) => { f.write_all(&body)?; f.sync_all()?; }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e),
            }
        }
        for file in &files {
            if fs::read(file)? != body { return Err(error("fresh_start_plan_recovery_required")); }
        }
        Ok(plan)
    }
    pub fn prepare_receipt(&mut self,index:usize)->io::Result<PreparedReceipt> {
        self.transact(|run| {
            let item=run.items.get(index).ok_or("campaign_receipt_gap")?.clone();let reward=run.binding.contract.reward(item.item)?;
            let plan=if matches!(reward,Reward::Character{..}) {Some(run.pin_recruit(index)?)}else{None};
            let cache=if matches!(reward,Reward::Cache{..}){Some(run.pin_cache(index)?)}else{None};
            Ok(PreparedReceipt{binding:run.binding.key(),index,item,reward,plan,cache})
        })
    }
}
