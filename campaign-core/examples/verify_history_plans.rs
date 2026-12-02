//! Read-only validation of real, previously accepted v2 plan histories.
fn main(){
    let mut count=0;
    for path in std::env::args().skip(1){
        let body=std::fs::read_to_string(&path).expect("read history");
        let envelope:serde_json::Value=serde_json::from_str(&body).expect("history envelope");
        let run:engage_ap_campaign_core::run::Run=serde_json::from_str(envelope["data"].as_str().expect("envelope data")).expect("typed history");
        run.validate().unwrap_or_else(|e|panic!("{path}: {e}"));
        println!("validated {} items, {} plans: {path}",run.items.len(),run.recruit_plans.len());count+=1;
    }
    assert!(count>0,"Supply explicit history files; none are modified");
}
