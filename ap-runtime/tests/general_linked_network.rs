use engage_ap_runtime::{general_network as net,general_delivery::{self,Backend,SaveState},general_store::{Store,PreparedReceipt}};
use engage_ap_campaign_core::{run::{self,Contract}};
use serde_json::json;
use std::fs;
#[derive(Default)]
struct NativeModel{body:Option<String>,owned:bool,mutations:usize,acks:usize,fail_after_mutation:bool}
impl Backend for NativeModel{
    fn read(&mut self)->Result<Option<String>,String>{Ok(self.body.clone())}
    fn write(&mut self,s:&SaveState)->Result<(),String>{self.body=Some(serde_json::to_string(s).unwrap());Ok(())}
    fn preflight(&mut self,r:&PreparedReceipt)->Result<(),String>{assert!(r.plan().is_none());assert!(matches!(r.reward(),run::Reward::Emblem{..}));Ok(())}
    fn grant(&mut self,_:&PreparedReceipt)->Result<(),String>{if !self.owned{self.owned=true;self.mutations+=1;}if self.fail_after_mutation{Err("after mutation".into())}else{Ok(())}}
    fn verify_owned(&mut self,r:&run::Run,s:&SaveState)->Result<(),String>{if self.owned!=(s.applied_indices().iter().any(|i|r.items[*i].item==6300113)){Err("missing/untracked linked object".into())}else{Ok(())}}
    fn committed(&mut self,_:&PreparedReceipt){self.acks+=1;}
}
#[test]
fn linked_packet_history_transaction_restart_and_old_save_preserve_all_previous_authorities(){
    let root=std::env::temp_dir().join(format!("engage-linked-net-{}",std::process::id()));assert!(!root.exists());fs::create_dir_all(root.join("network-v2")).unwrap();
    for i in (0..2){fs::write(root.join(format!("campaign.{i}.json")),b"legacy sentinel").unwrap();fs::write(root.join(format!("network-v2/campaign.{i}.json")),b"prior v2 sentinel").unwrap();}
    std::env::set_var("ENGAGE_DIAGNOSTIC_DIR",&root);fs::write(root.join("runtime.enabled"),"engage-ap-campaign\n").unwrap();
let c=engage_ap_campaign_core::run::Contract{contract_version:27,catalogue_version:2,catalogue_sha256:engage_ap_campaign_core::contract_digest::current(),scope:"campaign".into(),stat_policy:"personal-class-rounded-v1".into(),randomize_dlc_classes:false,..engage_ap_campaign_core::run::Contract::current(&("linked-packet-test"),Default::default()).unwrap()};
    let packet=json!({"team":0,"slot":1,"slot_data":c,"checked_locations":[],"players":[]});
    let mut old=packet.clone();old["slot_data"]["scope"]=json!("unknown");assert!(net::connected("linked",&old).is_err());assert!(!root.join("network-v2-linked").exists());
    net::connected("linked",&packet).unwrap();let receipt=json!({"class":"NetworkItem","item":6300113,"location":-1,"player":2,"flags":0});
    assert_eq!(net::receive(0,&[receipt.clone(),receipt.clone()]).unwrap(),2);assert_eq!(net::receive(0,&[receipt.clone(),receipt]).unwrap(),0);
    let mut b=NativeModel::default();net::with_store(|s|{for _ in 0..2{assert!(general_delivery::apply_one(s,&mut b).unwrap());}Ok(())}).unwrap();assert_eq!((b.mutations,b.acks),(1,2));
    let mut restart=Store::load(root.join("network/campaigns").join(net::snapshot().unwrap().unwrap().binding.id())).unwrap();assert!(!general_delivery::apply_one(&mut restart,&mut b).unwrap());
    let mut older=NativeModel::default();for _ in 0..2{general_delivery::apply_one(&mut restart,&mut older).unwrap();}assert_eq!((older.mutations,older.acks),(1,2));
    let mut uncertain=NativeModel{fail_after_mutation:true,..Default::default()};assert!(general_delivery::apply_one(&mut restart,&mut uncertain).is_err());
    let mut restart=Store::load(root.join("network/campaigns").join(net::snapshot().unwrap().unwrap().binding.id())).unwrap();assert_eq!(general_delivery::apply_one(&mut restart,&mut uncertain).unwrap_err(),"campaign_native_pending_recovery_required");assert_eq!(uncertain.mutations,1);
    b.owned=false;assert!(general_delivery::apply_one(&mut restart,&mut b).is_err());assert_eq!(b.mutations,1);
    for i in (0..2){assert_eq!(fs::read(root.join(format!("campaign.{i}.json"))).unwrap(),b"legacy sentinel");assert_eq!(fs::read(root.join(format!("network-v2/campaign.{i}.json"))).unwrap(),b"prior v2 sentinel");}
    fs::remove_dir_all(root).unwrap();
}
