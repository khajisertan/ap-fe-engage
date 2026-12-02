use engage_ap_runtime::{general_network as network,campaign_protocol as protocol,worker};
use engage_ap_campaign_core::{run::{self,Contract}};
use serde_json::json;
use std::fs;
#[test]
fn v2_handshake_receipts_checks_and_identity_preserve_legacy_and_reject_synthetic_scope(){
    let root=std::env::temp_dir().join(format!("engage-network-v2-{}",std::process::id()));assert!(!root.exists());fs::create_dir_all(&root).unwrap();
    std::env::set_var("ENGAGE_DIAGNOSTIC_DIR",&root);fs::write(root.join("runtime.enabled"),"engage-ap-campaign\n").unwrap();
    for i in (0..2){fs::write(root.join(format!("campaign.{i}.json")),b"legacy sentinel; must not decode").unwrap();}
    protocol::preload().unwrap();assert_eq!(protocol::received_count().unwrap(),0);

    let contract=engage_ap_campaign_core::run::Contract{contract_version:27,catalogue_version:2,catalogue_sha256:engage_ap_campaign_core::contract_digest::current(),scope:"campaign".into(),stat_policy:"personal-class-rounded-v1".into(),randomize_dlc_classes:false,..engage_ap_campaign_core::run::Contract::current(&("network-test"),Default::default()).unwrap()};
    let mut packet=json!({"team":0,"slot":1,"slot_data":contract,"checked_locations":[],"players":[]});
    let mut wrong=packet.clone();wrong["checked_locations"]=json!([999]);assert!(protocol::connected("network",&wrong).is_err());assert!(network::snapshot().unwrap().is_none());
    for scope in ["invalid", "campaign-unknown", ""] {wrong=packet.clone();wrong["slot_data"]["scope"]=json!(scope);assert!(protocol::connected("network",&wrong).is_err());assert!(network::snapshot().unwrap().is_none());}
    protocol::connected("network",&packet).unwrap();
    let receipt=json!({"class":"NetworkItem","item":6300018,"location":-1,"player":2,"flags":0});
    assert!(protocol::receive(0,&[receipt.clone(),json!({"class":"Other"})]).is_err());assert_eq!(protocol::received_count().unwrap(),0);
    assert_eq!(protocol::receive(0,&[receipt.clone()]).unwrap(),1);assert_eq!(protocol::receive(0,&[receipt.clone()]).unwrap(),0);
    let mut conflict=receipt.clone();conflict["player"]=json!(3);assert!(protocol::receive(0,&[conflict]).is_err());
    let before=network::snapshot().unwrap().unwrap();
    network::record_check(&before.binding,1,"opening.chapter1.clear").unwrap();assert_eq!(protocol::pending_checks().unwrap().len(),1);
    protocol::confirm(&json!({"checked_locations":[6310101]})).unwrap();assert!(protocol::pending_checks().unwrap().is_empty());
    assert_eq!(network::snapshot().unwrap().unwrap().distinct_story_clears(),1);
    let pinned=network::with_store(|s|s.prepare_receipt(0)).unwrap().plan().unwrap().clone();assert_eq!(pinned.effective_level,3);
    packet["slot"]=json!(2);protocol::connected("network",&packet).unwrap();
    assert_eq!(network::snapshot().unwrap().unwrap().binding.slot,2);
    assert!(network::snapshot().unwrap().unwrap().items.is_empty());
    packet["slot"]=json!(1);protocol::connected("network",&packet).unwrap();
    assert_eq!(network::snapshot().unwrap().unwrap().binding,before.binding);
    let retained=fs::read(root.join("network/campaigns").join(before.binding.id()).join("campaign.0.json")).unwrap();assert!(protocol::confirm(&json!({"checked_locations":[999]})).is_err());
    assert_eq!(fs::read(root.join("network/campaigns").join(before.binding.id()).join("campaign.0.json")).unwrap(),retained);
    for i in (0..2){assert_eq!(fs::read(root.join(format!("campaign.{i}.json"))).unwrap(),b"legacy sentinel; must not decode");}
    // A loaded save takes a different path from New Game even at the same endpoint.
    let mut missing=before.binding.clone();
    missing.slot=3;
    packet["slot"]=json!(3);
    assert!(network::select_loaded_save(Some(&missing)).is_err());
    let reconnect=protocol::connected("network",&packet);
    assert_eq!(reconnect.unwrap_err().to_string(),"campaign_save_journal_missing");
    assert_eq!(protocol::preload().unwrap_err().to_string(),"campaign_save_journal_missing");
    assert!(network::snapshot().is_err());
    assert!(!root.join("network/campaigns").join(missing.id()).exists());
    assert_eq!(fs::read(root.join("network/campaigns").join(before.binding.id()).join("campaign.0.json")).unwrap(),retained);
    network::select_loaded_save(Some(&before.binding)).unwrap();
    packet["slot"]=json!(1);
    protocol::connected("network",&packet).unwrap();
    assert_eq!(network::snapshot().unwrap().unwrap().recruit_plans[&0],pinned);
    fs::remove_dir_all(root).unwrap();
}
