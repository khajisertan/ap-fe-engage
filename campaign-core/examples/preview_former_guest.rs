//! Host-only expected AP joining plan from the copied room's real check set.
use engage_ap_campaign_core::{run::{Binding,Contract,Run},NetworkItem};
fn main(){
 let file=std::env::args().nth(1).expect("fixture source snapshot");
 let data:serde_json::Value=serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
 let contract:Contract=serde_json::from_value(data["slot_data"].clone()).unwrap();
 let binding=Binding{seed:data["seed"].as_str().unwrap().into(),team:0,slot:3,contract};
 let mut run=Run::new(binding).unwrap();
 run.server_checks=data["check_events"].as_array().unwrap().last().unwrap()["3"].as_array().unwrap().iter().map(|v|v.as_i64().unwrap()).collect();
 run.receive(0,&[NetworkItem{item:6300009,location:-1,player:1,flags:0}]).unwrap();
 let clears=run.distinct_story_clears();let plan=run.pin_recruit(0).unwrap();
 println!("{}",serde_json::to_string_pretty(&serde_json::json!({"distinct_story_clears":clears,"plan":plan,"limits":"Expected pure AP joining plan at the copied check prefix; native first-delivery snapshot remains authoritative."})).unwrap());
}
