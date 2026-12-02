//! Host prediction for the held PH-07 fixture; not native placement evidence.
use engage_ap_campaign_core::{run::{Binding,Contract},guests::Plan};
use std::collections::BTreeSet;
fn main(){
 let file=std::env::args().nth(1).expect("PH-07 server record");let data:serde_json::Value=serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
 let contract:Contract=serde_json::from_value(data["contract"].clone()).unwrap();
 let binding=Binding{seed:data["seed"].as_str().unwrap().into(),team:0,slot:3,contract};
 let mut owned=binding.contract.starting_characters.iter().cloned().collect::<BTreeSet<_>>();owned.extend(["PID_ルイ".into(),"PID_セリーヌ".into()]);
 let deployed=owned.iter().filter(|p|p.as_str()!="PID_セリーヌ").cloned().collect();
 let plan=Plan::chapter4(&binding,&owned,&owned,&deployed,&["PID_セリーヌ".into()].into_iter().collect(),20).unwrap();
 println!("{}",serde_json::to_string_pretty(&plan).unwrap());
}
