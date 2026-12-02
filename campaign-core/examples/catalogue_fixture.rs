//! All supported base rewards, with explicit duplicate-preservation probes.
use engage_ap_campaign_core::{catalogue::{catalogue,ClassOptions},run::{self,Binding,Contract,Run},NetworkItem};
fn main(){

    let mut run=Run::new(Binding{seed:"ph06-catalogue-066".into(),team:0,slot:1,contract:Contract::current("ph06-catalogue-066",ClassOptions::default()).unwrap()}).unwrap();
    let c=catalogue();let codes=c.characters.iter().filter_map(|r|r.code)
        .chain(c.emblems.iter().filter(|g|g.adapter=="god-pool").map(|g|g.code))
        .chain(c.equipment.iter().map(|r|r.code)).chain(c.resources.iter().map(|r|r.code)).chain(c.regional_keys.iter().map(|r|r.code))
        .chain([6300007,6300112,6300201]).collect::<Vec<_>>();assert_eq!(codes.len(),183);
    run.receive(0,&codes.into_iter().map(|item|NetworkItem{item,location:-1,player:1,flags:0}).collect::<Vec<_>>()).unwrap();
    run.validate().unwrap();println!("{}",serde_json::to_string_pretty(&run).unwrap());
}
