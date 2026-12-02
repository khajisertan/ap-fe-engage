//! Exercise the actual handshake router, not only Contract::validate.
use engage_ap_runtime::{general_network as net,worker};
use engage_ap_campaign_core::{catalogue::{catalogue,ClassOptions},run::{Binding,Contract},start_policy};
use serde_json::json;
#[test]fn production_auth_selects_separate_history_and_refuses_forged_starters(){
 let root=std::env::temp_dir().join(format!("engage-production-auth-{}",std::process::id()));std::fs::create_dir_all(&root).unwrap();std::env::set_var("ENGAGE_DIAGNOSTIC_DIR",&root);
 for (name,body) in [("runtime.enabled","engage-ap-campaign\n"),("network-sessions.enabled","isolated-ph05-session-stores-v1\n")]{std::fs::write(root.join(name),body).unwrap();}
 let seed="network-production";let selection=start_policy::generate(seed,ClassOptions::default()).unwrap();
 let contract=engage_ap_campaign_core::run::Contract{contract_version:27,catalogue_version:2,catalogue_sha256:engage_ap_campaign_core::contract_digest::current(),scope:"campaign".into(),stat_policy:"personal-class-rounded-v1".into(),randomize_dlc_classes:false,..engage_ap_campaign_core::run::Contract::current(&(seed),Default::default()).unwrap()};
 let binding=Binding{seed:"room".into(),team:0,slot:1,contract:contract.clone()};
 let packet=json!({"team":0,"slot":1,"slot_data":contract,"checked_locations":[],"players":[]});net::connected("room",&packet).unwrap();assert_eq!(net::snapshot().unwrap().unwrap().binding,binding);
 for (field,value) in [("contract_version",json!(0)),("catalogue_sha256",json!("mismatch")),("scope",json!("unknown"))] {
  let before=net::snapshot().unwrap();let mut mismatch=packet.clone();mismatch["slot_data"][field]=value;
  assert_eq!(net::connected("room",&mismatch).unwrap_err().to_string(),"campaign_version_unsupported");
  assert_eq!(net::snapshot().unwrap(),before);
 }
 let plan=net::with_store(|s|s.prepare_fresh_start()).unwrap();assert_eq!(plan.schema,2);assert_eq!(plan.characters.len(),4);
 let mut bad=packet.clone();bad["slot_data"]["starting_characters"][1]=json!(catalogue().characters[1].id);assert!(net::connected("room",&bad).is_err());assert_eq!(net::snapshot().unwrap().unwrap().binding,binding);
 assert!(root.join("network/campaigns").join(binding.id()).exists());
 assert_eq!(worker::directory(),root.to_string_lossy());std::fs::remove_dir_all(root).unwrap();
}
