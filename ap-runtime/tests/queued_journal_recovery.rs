use engage_ap_campaign_core::run::{Binding,Contract};
use engage_ap_runtime::general_store::Store;
use std::{fs,path::PathBuf};
struct Temp(PathBuf);
#[test]
fn final_victory_recovers_after_interrupted_mirror_write() {
    use engage_ap_campaign_core::mission::Context;
    const REOPEN: &str = "ENGAGE_QA_FINAL_JOURNAL_TO_REOPEN";
    if let Some(path) = std::env::var_os(REOPEN) {
        let mut recovered = Store::load(PathBuf::from(path)).unwrap();
        let committed = recovered.snapshot().unwrap().unwrap();
        assert!(committed.final_victory);
        assert_eq!(committed.binding.seed, "final-victory");
        let mut replay = Context::start(committed.binding.key(), &committed.binding.contract, 26).unwrap();
        replay.completed = true;
        assert_eq!(recovered.transact(|r| replay.commit_to(r)).unwrap(), 0);
        assert_eq!(recovered.snapshot().unwrap().unwrap(), committed);
        return;
    }
    let (dir, mut store) = fixture("final-victory");
    let run = store.snapshot().unwrap().unwrap();
    let mut context = Context::start(run.binding.key(), &run.binding.contract, 26).unwrap();
    assert!(store.transact(|r| context.commit_to(r)).is_err());
    assert!(!store.snapshot().unwrap().unwrap().final_victory);

    context.completed = true;
    let saved_context = context.encode().unwrap();
    drop(store);
    let mut store = Store::load(&dir.0).unwrap();
    assert!(!store.snapshot().unwrap().unwrap().final_victory);
    let restored = Context::parse(&saved_context, &run.binding.key()).unwrap();
    let mirror = dir.0.join("campaign.1.json");
    fs::remove_file(&mirror).unwrap();
    fs::create_dir(&mirror).unwrap();
    assert!(store.transact(|r| restored.commit_to(r)).is_err());
    drop(store);

    fs::remove_dir(&mirror).unwrap();
    let child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "final_victory_recovers_after_interrupted_mirror_write"])
        .env(REOPEN, &dir.0)
        .status().unwrap();
    assert!(child.success());
}
impl Drop for Temp{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
fn fixture(name:&str)->(Temp,Store){
 let t=Temp(std::env::temp_dir().join(format!("ap-queued-{name}-{}",std::process::id())));
 let mut s=Store::load(&t.0).unwrap();
 s.create(Binding{seed:name.into(),team:0,slot:1,contract:Contract::current(name,Default::default()).unwrap()}).unwrap();(t,s)
}
#[test]
fn staged_check_recovers_monotonic_uncertain_journal_in_place_without_repeating_native_work(){
 let (t,mut s)=fixture("repair");let previous=s.snapshot().unwrap().unwrap();
 let mirror=t.0.join("campaign.1.json");fs::remove_file(&mirror).unwrap();fs::create_dir(&mirror).unwrap();
 assert!(s.transact(|r|Ok(r.local_checks.insert(6310101))).is_err());
 assert!(s.snapshot().is_err());
 // The disposable filesystem fault is removed. The durable intent owns the check.
 fs::remove_dir(&mirror).unwrap();s.recover_journal().unwrap();
 let recovered=s.snapshot().unwrap().unwrap();assert_eq!(recovered.binding,previous.binding);
 assert!(recovered.local_checks.contains(&6310101));assert_eq!(recovered.items,previous.items);
 assert!(!s.transact(|r|Ok(r.local_checks.insert(6310101))).unwrap());
 assert_eq!(fs::read(t.0.join("campaign.0.json")).unwrap(),fs::read(mirror).unwrap());
}
#[test]
fn journal_retry_cannot_clear_an_uncertain_native_delivery(){
 let (_t,mut s)=fixture("halt");s.halt_delivery();
 assert_eq!(s.recover_journal().unwrap_err().to_string(),"campaign_native_pending_recovery_required");
 assert!(s.delivery_halted());
}
#[test]
fn foreign_intent_cannot_repair_missing_mirrors_before_binding_is_checked(){
 let (t,mut s)=fixture("foreign");let mut foreign=s.snapshot().unwrap().unwrap();foreign.binding.slot=2;
 let mirror=t.0.join("campaign.1.json");fs::remove_file(&mirror).unwrap();fs::create_dir(&mirror).unwrap();
 assert!(s.transact(|r|Ok(r.local_checks.insert(6310101))).is_err());
 fs::remove_dir(&mirror).unwrap();fs::remove_file(t.0.join("campaign.0.json")).unwrap();
 let body=engage_ap_campaign_core::run::encode(&foreign).unwrap();
 fs::write(t.0.join("campaign.pending.json"),&body).unwrap();
 assert_eq!(s.recover_journal().unwrap_err().to_string(),"campaign_journal_conflict");
 assert!(!mirror.exists()&&!t.0.join("campaign.0.json").exists());
 assert_eq!(fs::read(t.0.join("campaign.pending.json")).unwrap(),body);
}
