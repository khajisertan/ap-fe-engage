//! Validate generated APWorld slot data with the actual native-shared contract.
fn main(){
    let mut count=0;
    for path in std::env::args().skip(1){
        let body=std::fs::read_to_string(&path).expect("read slot data");
        let c:engage_ap_campaign_core::run::Contract=serde_json::from_str(&body).expect("typed slot contract");
        c.validate().unwrap_or_else(|e|panic!("{path}: {e}"));
        println!("validated contract {}: {path}",c.contract_version);count+=1;
    }
    assert!(count>0,"Supply explicit generated slot-data files");
}
