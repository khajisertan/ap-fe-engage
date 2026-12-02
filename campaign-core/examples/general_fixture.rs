//! Local native adapter fixture, not an AP generation or production start policy.
use engage_ap_campaign_core::{catalogue::{catalogue,ClassOptions},run::{self,Binding,Contract,Run},NetworkItem};
fn main() {

    let binding=Binding{seed:"ph06-native-061".into(),team:0,slot:1,contract:Contract::current("ph06-native-061",ClassOptions::default()).unwrap()};
    let c=catalogue();
    // Existing Vander; mage; early prepromoted sword actor; special 40-level
    // dancer; early male flier fallback; duplicate new actor; two ordinary rings.
    let mut codes=vec![6300001,6300007,6300018,6300027,6300028,6300007,6300102,6300103,6300102,6300201];
    codes.extend(c.resources.iter().map(|r|r.code));
    codes.extend([6303001,6303002,6303002,6303002]);
    let mut run=Run::new(binding).unwrap();
    run.receive(0,&codes.into_iter().map(|item|NetworkItem{item,location:-1,player:1,flags:0}).collect::<Vec<_>>()).unwrap();
    run.validate().unwrap();println!("{}",serde_json::to_string_pretty(&run).unwrap());
}
