use engage_ap_runtime::{general_store::Store,general_delivery::SaveState};
use engage_ap_campaign_core::{run::{Binding,Contract},mission::Context,NetworkItem};
use std::fs;
#[test]
fn saved_mission_prefix_ignores_queued_unlock_and_clear_is_counted_once_before_next_delivery(){
    let root=std::env::temp_dir().join(format!("engage-mission-prefix-{}",std::process::id()));assert!(!root.exists());
let mut store=Store::load(&root).unwrap();
    store.create(Binding{seed:"mission-prefix".into(),team:0,slot:1,contract:engage_ap_campaign_core::run::Contract{contract_version:27,catalogue_version:2,catalogue_sha256:engage_ap_campaign_core::contract_digest::current(),scope:"campaign".into(),stat_policy:"personal-class-rounded-v1".into(),randomize_dlc_classes:false,..engage_ap_campaign_core::run::Contract::current(&("mission-prefix"),Default::default()).unwrap()}}).unwrap();
    let item=|item|NetworkItem{item,location:-1,player:2,flags:0};store.transact(|r|r.receive(0,&[item(6300007),item(6300113)])).unwrap();
    store.prepare_receipt(0).unwrap();
    let run=store.snapshot().unwrap().unwrap();let state=SaveState{schema:3,binding:run.binding.key(),acked:run.items.clone(),pending:None,completed:Default::default()};
    let saved=serde_json::to_string(&state).unwrap();let attempt=Context::start(run.binding.key(), &run.binding.contract, 2).unwrap().encode().unwrap();
    let owned=run.ownership(2).unwrap();store.transact(|r|r.receive(2,&[item(6300018)])).unwrap();drop(store);
    let mut restored=Store::load(&root).unwrap();let run=restored.snapshot().unwrap().unwrap();
    let saved=SaveState::reconcile(&run,Some(&saved)).unwrap();assert_eq!(run.ownership(saved.acked.len()).unwrap(),owned);
    let mut context=Context::parse(&attempt,&run.binding.key()).unwrap();assert_eq!(context.resume("CID_M002",3),Ok(2));
    for _ in 0..2{restored.transact(|r|{r.local_checks.insert(6310102);Ok(())}).unwrap();}
    assert_eq!(restored.snapshot().unwrap().unwrap().distinct_story_clears(),1);
    context.completed=true;let body=context.encode().unwrap();let context=Context::parse(&body,&run.binding.key()).unwrap();
    assert_eq!(context.resume("CID_M002",5),Ok(2));assert_eq!(context.resume("CID_M002",4),Ok(0));
    assert_eq!(restored.prepare_receipt(2).unwrap().plan().unwrap().effective_level,3);
    assert_eq!(restored.snapshot().unwrap().unwrap().ownership(2).unwrap(),owned);
    fs::remove_dir_all(root).unwrap();
}
