//! Optional EngageLink data storage. The campaign binding supplies all identities.
use engage_ap_campaign_core::run::Binding;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Equipment {
    pub iid: String,
    pub refine: u8,
    pub engraving: Option<String>,
    pub uses: u16,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Build {
    pub gender: u8,
    pub job: String,
    pub level: u8,
    pub equipment: Vec<Equipment>,
}

impl Build {
    pub fn valid(&self) -> bool {
        fn id(s: &str, prefix: &str) -> bool {
            s.starts_with(prefix)
                && s.len() > prefix.len()
                && s.len() <= 160
                && !s.chars().any(|c| c.is_control() || matches!(c, '<' | '>'))
        }
        matches!(self.gender, 1 | 2)
            && self.level > 0
            && id(&self.job, "JID_")
            && self.equipment.len() <= 8
            && self.equipment.iter().all(|e| {
                id(&e.iid, "IID_")
                    && e.refine <= 5
                    && e.engraving.as_deref().is_none_or(|s| id(s, "GID_"))
            })
    }
}

pub type Roster = BTreeMap<u32, Build>;

#[derive(Serialize, Deserialize)]
pub struct Deployment {
    pub binding: String,
    pub attempt: u64,
    pub mission: u8,
    pub builds: Roster,
}

impl Deployment {
    pub fn restore(self, b: &Binding, id: (u64, u8)) -> Option<Roster> {
        (self.binding == b.id()
            && (self.attempt, self.mission) == id
            && self.builds.iter().all(|(slot, build)| {
                b.contract
                    .engagelink_partners
                    .iter()
                    .any(|p| p.slot == *slot)
                    && build.valid()
            }))
        .then_some(self.builds)
    }
}

fn key(b: &Binding, slot: u32) -> String {
    format!("FEEngage:EngageLink:v1:{}:{}:{}", b.seed, b.team, slot)
}

fn cache_directory(b: &Binding) -> PathBuf {
    PathBuf::from(crate::worker::directory())
        .join("engagelink-v1")
        .join(b.id())
}

static CACHE: Mutex<()> = Mutex::new(());

fn read_build(path: &Path) -> std::io::Result<Option<Build>> {
    let size = match std::fs::metadata(path) {
        Ok(meta) => meta.len(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    if size > 8192 { return Ok(None); }
    let bytes = std::fs::read(path)?;
    Ok(serde_json::from_slice::<Build>(&bytes).ok().filter(Build::valid))
}

fn remove_if_present(path: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

fn update_cache(path: &Path, build: Option<&Build>) -> std::io::Result<()> {
    let backup = path.with_extension("bak");
    let Some(build) = build else {
        remove_if_present(&backup)?;
        return remove_if_present(path);
    };
    if read_build(path).ok().flatten().as_ref() == Some(build) {
        return Ok(());
    }
    std::fs::create_dir_all(path.parent().unwrap())?;
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_vec(build)?)?;
    // Eden's SD filesystem can reject a rename onto an existing file.
    // Keep the previous snapshot readable until the staged file takes its place.
    if path.try_exists()? {
        remove_if_present(&backup)?;
        std::fs::rename(path, &backup)?;
    }
    std::fs::rename(&tmp, path)?;
    remove_if_present(&backup)
}

struct Prefetch {
    binding: Option<Arc<Binding>>,
    builds: Option<Roster>,
    worker_running: bool,
}

static PREFETCH: Mutex<Prefetch> = Mutex::new(Prefetch {
    binding: None, builds: None, worker_running: false,
});

/// The caller holds CACHE so the scan sees a coherent set of files.
fn read_roster(b: &Binding) -> (Roster, bool) {
    let directory = cache_directory(b);
    let mut complete = true;
    let mut read = |path: &Path| read_build(path).unwrap_or_else(|_| {
        complete = false;
        None
    });
    let mut builds = Roster::new();
    for peer in &b.contract.engagelink_partners {
        let file = directory.join(format!("{}.json", peer.slot));
        if let Some(build) = read(&file).or_else(|| read(&file.with_extension("bak"))) {
            builds.insert(peer.slot, build);
        }
    }
    (builds, complete)
}

fn ready_roster(b: &Binding) -> Option<Roster> {
    let state = PREFETCH.lock().unwrap();
    if state.binding.as_deref() == Some(b) { state.builds.clone() } else { None }
}

// Always take CACHE before PREFETCH when both are needed. Warm reads never take CACHE.
fn read_and_publish(b: &Binding) -> Roster {
    let (builds, complete) = read_roster(b);
    let mut state = PREFETCH.lock().unwrap();
    if complete && state.binding.as_deref() == Some(b) {
        state.builds = Some(builds.clone());
    }
    builds
}

fn prefetch_worker() {
    loop {
        let binding = {
            let mut state = PREFETCH.lock().unwrap();
            match &state.binding {
                Some(binding) if state.builds.is_none() => Arc::clone(binding),
                _ => { state.worker_running = false; return; }
            }
        };
        let _disk = CACHE.lock().unwrap();
        let still_needed = {
            let state = PREFETCH.lock().unwrap();
            state.binding.as_deref() == Some(&binding) && state.builds.is_none()
        };
        if still_needed { read_and_publish(&binding); }
        let mut state = PREFETCH.lock().unwrap();
        if state.binding.as_deref() == Some(&binding) {
            // A failed optional read is retried at deployment.
            state.worker_running = false;
            return;
        }
    }
}

/// Queue the selected save's builds. Rapid save changes share one background worker.
pub fn prefetch(binding: Option<&Binding>) {
    let binding = binding.filter(|b| !b.contract.engagelink_partners.is_empty());
    let mut state = PREFETCH.lock().unwrap();
    if state.binding.as_deref() != binding {
        state.binding = binding.cloned().map(Arc::new);
        state.builds = None;
    }
    if binding.is_some() && state.builds.is_none() && !state.worker_running {
        state.worker_running = std::thread::Builder::new().name("engagelink-roster".into())
            .spawn(prefetch_worker).is_ok();
    }
}

pub fn roster(b: &Binding) -> Roster {
    if b.contract.engagelink_partners.is_empty() { return Roster::new(); }
    ready_roster(b).unwrap_or_else(|| {
        let _disk = CACHE.lock().unwrap();
        ready_roster(b).unwrap_or_else(|| read_and_publish(b))
    })
}

fn store_observed(b: &Binding, slot: u32, path: &Path, build: Option<&Build>) -> std::io::Result<()> {
    let _disk = CACHE.lock().unwrap();
    let result = update_cache(path, build);
    let mut state = PREFETCH.lock().unwrap();
    if state.binding.as_deref() == Some(b) {
        if result.is_err() {
            // An interrupted replacement can leave the backup as the readable copy.
            state.builds = None;
        } else if let Some(builds) = &mut state.builds {
            match build {
                Some(build) => { builds.insert(slot, build.clone()); }
                None => { builds.remove(&slot); }
            }
        }
    }
    result
}


struct Publisher {
    identity: String,
    generation: u64,
    build: Option<Build>,
    notices: Vec<Value>,
}
static PUBLISHER: Mutex<Option<Publisher>> = Mutex::new(None);
static GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static REQUEST: AtomicBool = AtomicBool::new(false);
pub fn requested() -> bool {
    REQUEST.load(Ordering::Acquire)
}
pub fn is_lending(b: &Binding) -> bool {
    PUBLISHER.lock().unwrap().as_ref().is_some_and(|p| p.identity == b.id())
}

pub fn publish(b: &Binding, build: Build) {
    if !build.valid() {
        return;
    }
    let mut guard = PUBLISHER.lock().unwrap();
    if let Some(p) = guard.as_mut().filter(|p| p.identity == b.id()) {
        p.build = Some(build);
        REQUEST.store(false, Ordering::Release);
    }
}

// Notifications are best-effort, addressed to one slot on the current connection.
// Never persist or retry one after a socket write or a save switch.
pub fn notify_commit(b: &Binding, lender: u32, attempt: u64, mission: u8) {
    if attempt == 0 || !b.contract.engagelink_partners.iter().any(|p| p.slot == lender) { return; }
    let mut state = PUBLISHER.lock().unwrap();
    if let Some(p) = state.as_mut().filter(|p| p.identity == b.id()) {
        p.notices.push(json!({"cmd":"Bounce","slots":[lender],"data":{"type":"FEEngageLinkCommitV1",
            "team":b.team,"seed":b.seed,"borrower":b.slot,"lender":lender,"attempt":attempt,"mission":mission}}));
    }
}

fn received_notice(b: &Binding, packet: &Value) -> Option<(u32, u64, u8, String)> {
    let d = &packet["data"];
    if packet["cmd"] != "Bounced" || d["type"] != "FEEngageLinkCommitV1" ||
        d["team"] != b.team || d["seed"] != b.seed || d["lender"] != b.slot { return None; }
    let borrower = u32::try_from(d["borrower"].as_u64()?).ok()?;
    let peer = b.contract.engagelink_partners.iter().find(|p| p.slot == borrower)?;
    let attempt = d["attempt"].as_u64().filter(|n| *n > 0)?;
    let mission = u8::try_from(d["mission"].as_u64()?).ok()?;
    let name = match mission {
        1..=26 => format!("Chapter {mission}"),
        m => engage_ap_campaign_core::locations::paralogue(m).map(|p| p.name.clone())
            .or_else(|| engage_ap_campaign_core::dlc_routes::route(m).map(|p| p.name.clone()))?,
    };
    Some((borrower, attempt, mission, format!("{} linked with your Alear in {name}.", peer.name)))
}

pub(crate) struct LinkSession {
    binding: Binding,
    generation: u64,
    subscribe: bool,
}
impl LinkSession {
    pub fn open(binding: Binding) -> Self {
        let generation = GENERATION.fetch_add(1, Ordering::Relaxed);
        *PUBLISHER.lock().unwrap() = Some(Publisher {
            identity: binding.id(),
            generation,
            build: None,
            notices: Vec::new(),
        });
        REQUEST.store(true, Ordering::Release);
        Self {
            binding,
            generation,
            subscribe: true,
        }
    }
    pub fn packets(&mut self) -> Vec<Value> {
        let b = &self.binding;
        let mut packets = Vec::new();
        if self.subscribe {
            self.subscribe = false;
            let keys: Vec<_> = b
                .contract
                .engagelink_partners
                .iter()
                .map(|p| key(b, p.slot))
                .collect();
            if !keys.is_empty() {
                packets.push(json!({"cmd":"SetNotify","keys":keys}));
                packets.push(json!({"cmd":"Get","keys":keys}));
            }
        }
        let outgoing = PUBLISHER.lock().unwrap().as_mut()
            .filter(|p| p.generation == self.generation)
            .and_then(|p| { packets.append(&mut p.notices); p.build.take() });
        if let Some(build) = outgoing {
            crate::worker::log("engagelink_publication_prepared",json!({"slot":b.slot,"job":build.job,
                "level":build.level,"equipment":build.equipment.len()}));
            packets.push(json!({"cmd":"Set","key":key(b,b.slot),"default":null,
                "want_reply":false,"operations":[{"operation":"replace","value":build}]}));
        }
        packets
    }
    pub fn observe(&self, packet: &Value) {
        let b = &self.binding;
        if let Some((borrower, attempt, mission, text)) = received_notice(b, packet) {
            crate::ap_log::link_notice(&b.key(), borrower, attempt, mission, &text);
            return;
        }
        let cmd = packet["cmd"].as_str();
        if !matches!(cmd, Some("Retrieved" | "SetReply")) {
            return;
        }
        let mut directory = None;
        for peer in &b.contract.engagelink_partners {
            let k = key(b, peer.slot);
            let value = match cmd {
                Some("Retrieved") => packet["keys"].get(&k),
                Some("SetReply") if packet["key"] == k => packet.get("value"),
                _ => None,
            };
            let Some(value) = value else {
                continue;
            };
            let build = if value.is_null() {
                None
            } else {
                let Ok(build) = serde_json::from_value::<Build>(value.clone()) else { continue };
                if !build.valid() { continue; }
                Some(build)
            };
            let path = directory.get_or_insert_with(|| cache_directory(b)).join(format!("{}.json", peer.slot));
            if let Err(error) = store_observed(b, peer.slot, &path, build.as_ref()) {
                crate::worker::log("engagelink_cache_write_failed", json!({"slot":peer.slot,"error":error.to_string()}));
            } else {
                crate::worker::log("engagelink_cache_observed", json!({"slot":peer.slot,"equipment":build.as_ref().map(|kit| kit.equipment.len())}));
            }
        }
    }
}
impl Drop for LinkSession {
    fn drop(&mut self) {
        let mut guard = PUBLISHER.lock().unwrap();
        if guard
            .as_ref()
            .is_some_and(|p| p.generation == self.generation)
        {
            *guard = None;
            REQUEST.store(false, Ordering::Release);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engage_ap_campaign_core::{
        catalogue::ClassOptions,
        run::{Contract, StartingPartner},
    };
    #[test]
    #[ignore = "host timing comparison"]
    fn time_lender_roster_load() {
        let _serial = crate::campaign::TEST_DIRECTORY.lock().unwrap();
        for lenders in [1, 64] {
            let mut b = Binding {
                seed: format!("roster-timing-{:?}", std::time::SystemTime::now()),
                team: 0, slot: 1,
                contract: Contract::current("roster-timing", ClassOptions::default()).unwrap(),
            };
            for slot in 2..2 + lenders {
                b.contract.engagelink_partners.push(StartingPartner {
                    slot, name: format!("Lender{slot}"), job: "JID_Test".into(),
                    weapons: vec![], hair: Default::default(),
                });
            }
            let dir = cache_directory(&b);
            std::fs::create_dir_all(&dir).unwrap();
            let build = Build { gender: 1, job: "JID_Test".into(), level: 7, equipment: vec![] };
            for cached in [false, true] {
                if cached {
                    for peer in &b.contract.engagelink_partners {
                        update_cache(&dir.join(format!("{}.json", peer.slot)), Some(&build)).unwrap();
                    }
                }
                let measure = |mode: &str| {
                    let mut times = Vec::new();
                    for _ in 0..31 {
                        let start = std::time::Instant::now();
                        let result = roster(&b);
                        times.push(start.elapsed().as_nanos());
                        assert_eq!(result.len(), if cached { lenders as usize } else { 0 });
                    }
                    times.sort_unstable();
                    eprintln!("{lenders} lenders, files={cached}, {mode}: median {} ns, p95 {} ns", times[15], times[29]);
                };
                assert!(ready_roster(&b).is_none());
                measure("disk");
                prefetch(Some(&b));
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
                while ready_roster(&b).is_none() {
                    assert!(std::time::Instant::now() < deadline, "lender prefetch timed out");
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
                measure("prefetched");
                prefetch(None);
            }
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
    #[test]
    fn committed_notice_targets_lender_and_survives_duplicate_delivery_once() {
        let _serial = crate::campaign::TEST_DIRECTORY.lock().unwrap();
        let peer = |slot, name: &str| StartingPartner { slot, name: name.into(),
            job: "JID_Test".into(), weapons: vec![], hair: Default::default() };
        let mut b = Binding { seed: "notice-test".into(), team: 1, slot: 1,
            contract: Contract::current("notice", ClassOptions::default()).unwrap() };
        b.contract.engagelink_partners.push(peer(2, "Lender"));
        let mut tx = LinkSession::open(b.clone());
        tx.packets();
        notify_commit(&b, 3, 42, 5);
        assert!(tx.packets().is_empty());
        notify_commit(&b, 2, 42, 5);
        let mut packets = tx.packets();
        assert_eq!(packets.len(), 1);
        let mut bounced = packets.pop().unwrap();
        assert_eq!(bounced["slots"], json!([2]));
        assert!(tx.packets().is_empty());
        bounced["cmd"] = json!("Bounced");
        assert!(received_notice(&b,&bounced).is_none());
        let mut lender = b.clone();
        lender.slot = 2;
        lender.contract.engagelink_partners.clear();
        assert!(received_notice(&lender,&bounced).is_none());
        lender.contract.engagelink_partners.push(peer(1, "Borrower"));
        let rx = LinkSession::open(lender.clone());
        rx.observe(&bounced);
        drop(rx);
        LinkSession::open(lender.clone()).observe(&bounced);
        let entries = crate::ap_log::state().lock().unwrap().entries(&lender.key());
        assert_eq!(entries.iter().filter(|e|e.text=="Borrower linked with your Alear in Chapter 5.").count(),1);
        lender.team = 2;
        assert!(received_notice(&lender,&bounced).is_none());
    }
    #[test]
    fn lender_updates_are_bound_and_deployment_survives_reconnect_and_rollback() {
        let _directory = crate::campaign::TEST_DIRECTORY.lock().unwrap();
        let contract = Contract::current("engagelink-sync", ClassOptions::default()).unwrap();
        let seed = format!(
            "engagelink-test-{}-{:?}",
            std::process::id(),
            std::time::SystemTime::now()
        );
        let lender = Binding {
            seed,
            team: 0,
            slot: 2,
            contract,
        };
        let mut borrower = lender.clone();
        borrower.slot = 1;
        borrower.contract.engagelink_partners.push(StartingPartner {
            slot: 2,
            name: "Peer".into(),
            job: "JID_Default".into(),
            weapons: vec![],
            hair: Default::default(),
        });
        let full = Build {
            gender: 2,
            job: "JID_Sage".into(),
            level: 9,
            equipment: vec![
                Equipment {
                    iid: "IID_Mend".into(),
                    refine: 0,
                    engraving: None,
                    uses: 3,
                },
                Equipment {
                    iid: "IID_Thunder".into(),
                    refine: 2,
                    engraving: Some("GID_Test".into()),
                    uses: 0,
                },
            ],
        };
        let empty = Build {
            level: 1,
            equipment: vec![],
            ..full.clone()
        };
        let mut publisher = LinkSession::open(lender.clone());
        publish(&borrower, full.clone());
        assert!(publisher.packets().is_empty());
        publish(&lender, full.clone());
        let packets = publisher.packets();
        assert_eq!(packets.len(), 1);
        let k = key(&lender, 2);
        assert_eq!(packets[0]["key"], k);
        let v = packets[0]["operations"][0]["value"].clone();
        drop(publisher);
        let mut reader = LinkSession::open(borrower.clone());
        let get = reader.packets();
        assert_eq!(get[0]["keys"], json!([k]));
        reader.observe(&json!({"cmd":"Retrieved","keys":{k.clone():v}}));
        let locked = Deployment {
            binding: borrower.id(),
            mission: 4,
            attempt: 1,
            builds: roster(&borrower),
        };
        assert_eq!(locked.builds.get(&2), Some(&full));
        let save = serde_json::to_vec(&locked).unwrap();
        let restore = || serde_json::from_slice::<Deployment>(&save).unwrap();
        let path = cache_directory(&borrower).join("2.json");
        std::fs::rename(&path, path.with_extension("bak")).unwrap();
        let mut other = borrower.clone();
        other.team += 1;
        {
            let _disk = CACHE.lock().unwrap();
            prefetch(Some(&other));
            prefetch(Some(&borrower));
        }
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while ready_roster(&borrower).is_none() {
            assert!(std::time::Instant::now() < deadline, "prefetch did not finish");
            std::thread::yield_now();
        }
        {
            let _disk = CACHE.lock().unwrap();
            assert_eq!(roster(&borrower).get(&2), Some(&full));
            assert!(ready_roster(&other).is_none());
        }
        std::fs::create_dir(path.with_extension("tmp")).unwrap();
        reader.observe(&json!({"cmd":"SetReply","key":k,"value":empty}));
        assert!(ready_roster(&borrower).is_none());
        assert_eq!(roster(&borrower).get(&2), Some(&full));
        std::fs::remove_dir(path.with_extension("tmp")).unwrap();
        reader.observe(&json!({"cmd":"SetReply","key":k,"value":empty}));
        reader.observe(&json!({"cmd":"SetReply","key":k,"value":full}));
        reader.observe(&json!({"cmd":"SetReply","key":k,"value":empty}));
        reader.observe(&json!({"cmd":"SetReply","key":k,"value":{"level":99}}));
        drop(reader);
        assert_eq!(roster(&borrower).get(&2), Some(&empty));
        assert_eq!(
            restore().restore(&borrower, (1, 4)).unwrap().get(&2),
            Some(&full)
        );
        assert!(restore().restore(&borrower, (2, 4)).is_none());
        for different in [
            Binding {
                team: 1,
                ..borrower.clone()
            },
            Binding {
                slot: 7,
                ..borrower.clone()
            },
            Binding {
                seed: "other".into(),
                ..borrower.clone()
            },
        ] {
            assert!(restore().restore(&different, (1, 4)).is_none());
            assert!(roster(&different).is_empty());
        }
        let reader = LinkSession::open(borrower.clone());
        reader.observe(&json!({"cmd":"Retrieved","keys":{k:null}}));
        assert!(roster(&borrower).is_empty());
        let empty_save = Deployment {
            builds: roster(&borrower),
            ..restore()
        };
        assert_eq!(empty_save.restore(&borrower, (1, 4)), Some(Roster::new()));
        prefetch(None);
        assert!(ready_roster(&borrower).is_none());
    }
}
