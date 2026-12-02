use engage_ap_runtime::general_store::Store;
use engage_ap_campaign_core::{catalogue::{catalogue,ClassOptions},run::{self,Binding,Contract},NetworkItem};
use std::{fs,path::PathBuf,sync::atomic::{AtomicU64,Ordering}};
fn binding()->Binding {Binding{seed:"v2-store".into(),team:0,slot:1,contract:engage_ap_campaign_core::run::Contract{contract_version:27,catalogue_version:2,catalogue_sha256:engage_ap_campaign_core::contract_digest::current(),scope:"campaign".into(),stat_policy:"personal-class-rounded-v1".into(),randomize_dlc_classes:false,..engage_ap_campaign_core::run::Contract::current(&("v2-store-slot1"),ClassOptions::default()).unwrap()}}}
fn item()->NetworkItem {NetworkItem{item:6300008,location:-1,player:2,flags:0}}
struct Temp(PathBuf);
impl Temp {fn new()->Self {static NEXT:AtomicU64=AtomicU64::new(0);let path=std::env::temp_dir().join(format!("engage-v2-store-{}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));assert!(!path.exists());Self(path)}}
impl Drop for Temp {fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
#[test]
fn prepared_token_requires_two_durable_plan_copies_and_survives_restart() {
    let root=Temp::new();let mut store=Store::load(&root.0).unwrap();store.create(binding()).unwrap();
    store.transact(|r|r.receive(0,&[item()])).unwrap();let token=store.prepare_receipt(0).unwrap();
    assert_eq!(token.plan().unwrap().effective_level,1);
    assert_eq!(fs::read(root.0.join("campaign.0.json")).unwrap(),fs::read(root.0.join("campaign.1.json")).unwrap());
    let mut reloaded=Store::load(&root.0).unwrap();reloaded.transact(|r|{r.local_checks.insert(6310101);Ok(())}).unwrap();
    assert_eq!(reloaded.prepare_receipt(0).unwrap().plan(),token.plan());
}
#[test]
fn partial_pin_failure_yields_no_token_and_latches_until_restart() {
    let root=Temp::new();let mut store=Store::load(&root.0).unwrap();store.create(binding()).unwrap();
    store.transact(|r|r.receive(0,&[item()])).unwrap();
    // The store writes copy 1 first; make the later copy 0 fail after pinning one.
    fs::remove_file(root.0.join("campaign.0.json")).unwrap();fs::create_dir(root.0.join("campaign.0.json")).unwrap();
    assert!(store.prepare_receipt(0).is_err());assert!(store.snapshot().is_err());assert!(store.prepare_receipt(0).is_err());
    assert!(Store::load(&root.0).is_err());
}
#[test]
fn transaction_cannot_truncate_history_rebind_or_overwrite_v1_files() {
    let root=Temp::new();let mut store=Store::load(&root.0).unwrap();store.create(binding()).unwrap();
    store.transact(|r|r.receive(0,&[item()])).unwrap();let before=fs::read(root.0.join("campaign.0.json")).unwrap();
    assert!(store.transact(|r|{r.items.clear();Ok(())}).is_err());
    assert!(store.transact(|r|{r.binding.slot=2;Ok(())}).is_err());assert_eq!(fs::read(root.0.join("campaign.0.json")).unwrap(),before);
    let foreign = br#"{"schema":1,"data":"","sha256":""}"#;
    fs::write(root.0.join("campaign.0.json"),foreign).unwrap();assert!(Store::load(&root.0).is_err());
    assert_eq!(fs::read(root.0.join("campaign.0.json")).unwrap(), foreign);
}

#[test]
fn restart_repairs_valid_older_twin_before_issuing_a_pinned_token() {
    let root=Temp::new();let mut store=Store::load(&root.0).unwrap();store.create(binding()).unwrap();
    store.transact(|r|r.receive(0,&[item()])).unwrap();
    let older=fs::read(root.0.join("campaign.0.json")).unwrap();
    let pinned=store.prepare_receipt(0).unwrap().plan().unwrap().clone();drop(store);
    fs::write(root.0.join("campaign.0.json"),older).unwrap();
    let mut restored=Store::load(&root.0).unwrap();
    assert_eq!(fs::read(root.0.join("campaign.0.json")).unwrap(),fs::read(root.0.join("campaign.1.json")).unwrap());
    assert_eq!(restored.prepare_receipt(0).unwrap().plan(),Some(&pinned));
}

#[test]
fn intent_repairs_missing_or_torn_twins_but_preserves_foreign_evidence() {
    for case in 0..4 {
        let root=Temp::new();let mut store=Store::load(&root.0).unwrap();store.create(binding()).unwrap();
        store.transact(|r|r.receive(0,&[item()])).unwrap();drop(store);
        let path=root.0.join("campaign.0.json");
        match case {
            0=>fs::remove_file(&path).unwrap(),
            1=>fs::write(&path,b"{truncated").unwrap(),
            2=>{
                let mut envelope:serde_json::Value=serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
                envelope["sha256"]="0".repeat(64).into();fs::write(&path,envelope.to_string()).unwrap();
            },
            _=>{
                let mut foreign=run::Run::new(binding()).unwrap();foreign.binding.seed="another-seed".into();
                fs::write(&path,run::encode(&foreign).unwrap()).unwrap();
            }
        }
        let before:[Option<Vec<u8>>;2]=std::array::from_fn(|i|fs::read(root.0.join(format!("campaign.{i}.json"))).ok());
        if case < 3 {
            let expected = fs::read(root.0.join("campaign.pending.json")).unwrap();
            Store::load(&root.0).unwrap();
            for index in 0..2 {
                assert_eq!(fs::read(root.0.join(format!("campaign.{index}.json"))).unwrap(), expected);
            }
            continue;
        }
        assert!(Store::load(&root.0).is_err());
        let after:[Option<Vec<u8>>;2]=std::array::from_fn(|i|fs::read(root.0.join(format!("campaign.{i}.json"))).ok());
        assert_eq!(before,after,"rejection must preserve both available copies, case {case}");
    }
}

#[test]
fn divergent_valid_receipts_and_incomparable_pins_are_not_merged() {
    for conflicting_pins in [false,true] {
        let root=Temp::new();let mut store=Store::load(&root.0).unwrap();store.create(binding()).unwrap();
        store.transact(|r|r.receive(0,&[item(),item()])).unwrap();
        let mut left=store.snapshot().unwrap().unwrap();let mut right=left.clone();drop(store);
        if conflicting_pins {left.pin_recruit(0).unwrap();right.pin_recruit(1).unwrap();}
        else {right.items[0].player+=1;}
        let copies=[run::encode(&left).unwrap(),run::encode(&right).unwrap()];
        for (i,body) in copies.iter().enumerate(){fs::write(root.0.join(format!("campaign.{i}.json")),body).unwrap();}
        assert!(Store::load(&root.0).is_err());
        for (i,body) in copies.iter().enumerate(){assert_eq!(&fs::read(root.0.join(format!("campaign.{i}.json"))).unwrap(),body);}
    }
}

#[test]
fn mission_batch_survives_uncertain_journal_write_and_reconnect_without_partial_history(){
 use engage_ap_campaign_core::mission::Context;
 let root=Temp::new();let mut store=Store::load(&root.0).unwrap();let b=binding();store.create(b.clone()).unwrap();
 let mut c=Context::start(b.key(), &b.contract, 4).unwrap();
 for loc in b.contract.locations().into_iter().filter(|l|l.mission==4){c.stage(&b.contract,4,&loc.key).unwrap();}
 assert!(store.snapshot().unwrap().unwrap().local_checks.is_empty());c.completed=true;
 fs::remove_file(root.0.join("campaign.0.json")).unwrap();fs::create_dir(root.0.join("campaign.0.json")).unwrap();
 assert!(store.transact(|run|c.commit_to(run)).is_err());assert!(store.snapshot().is_err());
 fs::remove_dir(root.0.join("campaign.0.json")).unwrap();
 let mut restored=Store::load(&root.0).unwrap();assert_eq!(restored.snapshot().unwrap().unwrap().local_checks,c.pending_checks);
 assert_eq!(restored.transact(|run|c.commit_to(run)).unwrap(),0);
}
