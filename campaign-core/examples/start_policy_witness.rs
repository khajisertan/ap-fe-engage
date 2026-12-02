use engage_ap_campaign_core::{catalogue::ClassOptions,start_policy,run::{Binding,Contract},fresh_start::Plan,goal::Goal};
use serde::Deserialize;
#[derive(Deserialize)]struct Request{seed:String,options:ClassOptions}
fn main(){let path=std::env::args().nth(1).unwrap();let requests:Vec<Request>=serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();let out=requests.into_iter().map(|r|{
 let selection=start_policy::generate(&r.seed,r.options).unwrap();let fallback=start_policy::fallback(&r.seed,r.options).unwrap();
 let contract=Contract::current(&r.seed,r.options).unwrap();
 let binding=Binding{seed:"production-witness".into(),team:0,slot:1,contract};let plan=Plan::new(binding.clone()).unwrap();plan.validate().unwrap();assert_eq!(plan.schema,2);assert_eq!(plan.characters,selection.characters);let mut bad=binding;bad.contract.starting_characters.swap(1,2);assert!(bad.validate().is_err());
 serde_json::json!({"seed":r.seed,"options":r.options,"selection":selection,"fallback":fallback})
 }).collect::<Vec<_>>();println!("{}",serde_json::to_string(&out).unwrap());}
