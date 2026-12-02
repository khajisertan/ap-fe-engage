//! Current-contract scaling witness using actual story-clear checks.
use engage_ap_campaign_core::{catalogue::ClassOptions,run::{Binding,Contract,Run},mission,NetworkItem};
fn main(){
 let contract=Contract::current("scaling-current",ClassOptions{randomize_characters:true,..Default::default()}).unwrap();
 let mut run=Run::new(Binding{seed:"scaling-current".into(),team:0,slot:1,contract}).unwrap();
 run.receive(0,&[6300007,6300018,6300032].map(|item|NetworkItem{item,location:-1,player:1,flags:0})).unwrap();
 for (index,count) in [9,10,25].into_iter().enumerate(){
  run.local_checks.extend((1..=count).map(|m|mission::completion_location(&run.binding.contract,m).unwrap().code));
  run.pin_recruit(index).unwrap();
 }
 run.validate().unwrap();println!("{}",serde_json::to_string_pretty(&run).unwrap());
}
