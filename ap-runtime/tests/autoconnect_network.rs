use engage_ap_runtime::{general_network as net,campaign_protocol as protocol};
use engage_ap_campaign_core::run::Contract;
use serde_json::json;
#[test]fn save_switch_blocks_stale_worker_writes_and_wrong_room_without_replacing_cached_authority(){
 let root=std::env::temp_dir().join(format!("engage-autoload-{}",std::process::id()));assert!(!root.exists());std::fs::create_dir_all(&root).unwrap();
 std::env::set_var("ENGAGE_DIAGNOSTIC_DIR",&root);std::fs::write(root.join("runtime.enabled"),net::MARKER).unwrap();
 let packet=json!({"team":0,"slot":1,"slot_data":Contract::current("autoload",Default::default()).unwrap(),"checked_locations":[],"players":[]});
 protocol::connected("A",&packet).unwrap();let a=net::snapshot().unwrap().unwrap().binding;let epoch=net::worker_epoch().unwrap();
 protocol::connected("B",&packet).unwrap();let b=net::snapshot().unwrap().unwrap().binding;
 net::select_loaded_save(Some(&a)).unwrap();
 // Mirrors the observer called by native reward logging while the store lock is held.
 net::with_store(|_|{assert!(net::worker_is_current());Ok(())}).unwrap();
 let current=net::worker_epoch().unwrap();
 std::thread::spawn(move||{net::set_worker_epoch(current);net::with_store(|_|{assert!(net::worker_is_current());Ok(())}).unwrap();}).join().unwrap();
 std::thread::spawn(move||{net::set_worker_epoch(epoch);assert!(!net::worker_is_current());assert!(protocol::confirm(&json!({"checked_locations":[6310101]})).is_err());assert!(protocol::receive(0,&[]).is_err());}).join().unwrap();
 assert!(protocol::connected("B",&packet).is_err());assert_eq!(net::snapshot().unwrap().unwrap().binding,a);
 assert!(net::snapshot().unwrap().unwrap().local_checks.is_empty());protocol::connected("A",&packet).unwrap();
 net::select_loaded_save(None).unwrap();assert!(protocol::connected("A",&packet).is_err());
 net::select_loaded_save(Some(&b)).unwrap();assert_eq!(net::snapshot().unwrap().unwrap().binding,b);
 // Fresh AP startup clears the previous selection before authentication, then
 // pins the completed save without treating the intermediate blank save as a load.
 net::allow_new_game().unwrap();protocol::connected("A",&packet).unwrap();
 let startup_epoch=net::worker_epoch().unwrap();net::pin_connected_save(&a).unwrap();
 assert_eq!(net::worker_epoch().unwrap(),startup_epoch);
 protocol::connected("A",&packet).unwrap();assert!(protocol::connected("B",&packet).is_err());
 assert_eq!(net::snapshot().unwrap().unwrap().binding,a);
 std::fs::remove_dir_all(root).unwrap();
}
