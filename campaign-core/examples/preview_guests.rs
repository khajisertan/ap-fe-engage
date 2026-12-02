use engage_ap_campaign_core::{run::{Binding,Contract}};
use std::collections::BTreeSet;
fn main(){
 let path=std::env::args().nth(1).expect("slot contract JSON");
 let contract:Contract=serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
 let owned=contract.starting_characters.iter().cloned().collect();
 let binding=Binding{seed:"13380014992331094936".into(),team:0,slot:3,contract};
 let p=engage_ap_campaign_core::guests::Plan::production(&binding,&owned,&BTreeSet::new(),3).unwrap();println!("{}",serde_json::to_string_pretty(&p).unwrap());
}
