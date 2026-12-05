use engage_ap_runtime::{general_sessions::Sessions};
use engage_ap_campaign_core::{catalogue::{catalogue,ClassOptions},run::{self,Binding,Contract},NetworkItem};
use std::{fs,path::PathBuf,sync::atomic::{AtomicU64,Ordering}};
fn binding()->Binding{Binding{seed:"fresh-store".into(),team:0,slot:1,contract:engage_ap_campaign_core::run::Contract{contract_version:27,catalogue_version:2,catalogue_sha256:engage_ap_campaign_core::contract_digest::current(),scope:"campaign".into(),stat_policy:"personal-class-rounded-v1".into(),randomize_dlc_classes:false,..engage_ap_campaign_core::run::Contract::current(&("fresh-store-1"),ClassOptions::default()).unwrap()}}}
struct Temp(PathBuf);
impl Temp{fn new()->Self{static N:AtomicU64=AtomicU64::new(0);let p=std::env::temp_dir().join(format!("engage-fresh-{}-{}",std::process::id(),N.fetch_add(1,Ordering::Relaxed)));fs::create_dir_all(&p).unwrap();Self(p)}}
impl Drop for Temp{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}

#[test]
fn authenticated_room_switch_preserves_both_histories() {
 let t=Temp::new();
 let first=binding();
 let mut second=first.clone();
 second.seed="other".into();
 let mut sessions=Sessions::load(&t.0).unwrap();
 assert!(sessions.snapshot().unwrap().is_none());
 sessions.select(&first).unwrap();
 sessions.current().unwrap().create(first.clone()).unwrap();
 sessions.current().unwrap().transact(|r|r.receive(0,&[NetworkItem{item:6304001,location:-1,player:1,flags:0}])).unwrap();
 sessions.select(&second).unwrap();
 sessions.current().unwrap().create(second.clone()).unwrap();
 assert!(sessions.snapshot().unwrap().unwrap().items.is_empty());
 sessions.select(&first).unwrap();
 assert_eq!(sessions.snapshot().unwrap().unwrap().items.len(),1);
 drop(sessions);
 let mut sessions=Sessions::load(&t.0).unwrap();
 sessions.resume(&second).unwrap();
 assert_eq!(sessions.snapshot().unwrap().unwrap().binding,second);
}

#[test]fn team_slot_and_contract_have_distinct_directories(){let t=Temp::new();let b=binding();let mut s=Sessions::load(&t.0).unwrap();let mut ids=std::collections::BTreeSet::new();for n in 0..4{let mut b=b.clone();if n==1{b.team=1;}if n==2{b.slot=2;}if n==3{b.contract=Contract::current("other",ClassOptions::default()).unwrap();}ids.insert(b.id());s.select(&b).unwrap();s.current().unwrap().create(b).unwrap();}assert_eq!(ids.len(),4);assert!(!t.0.join("campaign.0.json").exists());assert_eq!(fs::read_dir(t.0.join("campaigns")).unwrap().count(),4);}
#[test]
fn corrupt_room_history_refuses_selection_without_replacing_the_current_store() {
 let t=Temp::new();let first=binding();
 let mut sessions=Sessions::load(&t.0).unwrap();
 sessions.select(&first).unwrap();
 sessions.current().unwrap().create(first.clone()).unwrap();
 let mut other=first.clone();other.seed="other".into();
 let path=t.0.join("campaigns").join(other.id());
 fs::create_dir_all(&path).unwrap();fs::write(path.join("campaign.0.json"),b"corrupt").unwrap();
 assert!(sessions.select(&other).is_err());
 assert_eq!(sessions.snapshot().unwrap().unwrap().binding,first);
 assert_eq!(fs::read(path.join("campaign.0.json")).unwrap(),b"corrupt");
}

#[test]fn offline_resume_requires_existing_authority_and_keeps_previous_on_missing(){let t=Temp::new();let b=binding();let mut s=Sessions::load(&t.0).unwrap();s.select(&b).unwrap();s.current().unwrap().create(b.clone()).unwrap();let mut other=b.clone();other.seed="missing".into();assert!(s.resume(&other).is_err());assert_eq!(s.current().unwrap().snapshot().unwrap().unwrap().binding,b);assert!(!t.0.join("campaigns").join(other.id()).exists());drop(s);let mut s=Sessions::load(&t.0).unwrap();s.resume(&b).unwrap();assert_eq!(s.current().unwrap().snapshot().unwrap().unwrap().binding,b);}

#[test]fn loaded_save_pins_identity_and_retires_previous_worker_without_losing_offline_store(){
 let t=Temp::new();let b=binding();let mut s=Sessions::load(&t.0).unwrap();s.select(&b).unwrap();s.current().unwrap().create(b.clone()).unwrap();
 let epoch=s.epoch();s.save_selected(Some(&b)).unwrap();assert!(!s.accepts_worker(epoch));assert!(s.authorize_connection(&b).is_ok());
 let mut wrong=b.clone();wrong.seed="wrong".into();assert!(s.authorize_connection(&wrong).is_err());assert_eq!(s.current().unwrap().snapshot().unwrap().unwrap().binding,b);
 s.save_selected(None).unwrap();assert!(s.authorize_connection(&b).is_err());
 s.new_game();assert!(s.authorize_connection(&wrong).is_ok());
}


#[test]
fn cold_selection_refuses_foreign_intent_before_repair() {
    let temp = Temp::new();
    let owner = binding();
    let mut other = owner.clone();
    other.slot += 1;
    let mut sessions = Sessions::load(&temp.0).unwrap();
    sessions.select(&owner).unwrap();
    sessions.current().unwrap().create(owner.clone()).unwrap();
    let root = temp.0.join("campaigns");
    let foreign = root.join(other.id());
    fs::create_dir(&foreign).unwrap();
    fs::copy(root.join(owner.id()).join("campaign.pending.json"),
             foreign.join("campaign.pending.json")).unwrap();
    assert_eq!(sessions.resume(&other).unwrap_err().to_string(), "campaign_identity_mismatch");
    assert_eq!(sessions.snapshot().unwrap().unwrap().binding, owner);
    assert!(!foreign.join("campaign.0.json").exists());
    assert!(!foreign.join("campaign.1.json").exists());
}

#[test]
#[ignore = "offline timing sample, run explicitly with --ignored --nocapture"]
fn time_cold_session_selection() {
    use std::time::Instant;
    for count in [0, 250] {
        let temp = Temp::new();
        let b = binding();
        let mut sessions = Sessions::load(&temp.0).unwrap();
        sessions.select(&b).unwrap();
        let store = sessions.current().unwrap();
        store.create(b.clone()).unwrap();
        let receipts = vec![NetworkItem { item: 6304001, location: -1, player: 1, flags: 0 }; count];
        store.transact(|run| run.receive(0, &receipts)).unwrap();
        drop(sessions);

        let mut times = Vec::new();
        for _ in 0..31 {
            let mut fresh = Sessions::load(&temp.0).unwrap();
            let begin = Instant::now();
            fresh.resume(&b).unwrap();
            times.push(begin.elapsed().as_micros());
            assert_eq!(fresh.snapshot().unwrap().unwrap().items.len(), count);
        }
        times.sort_unstable();
        println!("{count} receipts: median {} us, p95 {} us", times[15], times[29]);
    }
}
