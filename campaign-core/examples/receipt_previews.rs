//! Read-only host reference for a raw fixture or an existing encoded authority.
use engage_ap_campaign_core::run::{self,Run,Reward};
fn main() {
    let path=std::env::args().nth(1).expect("fixture/authority path");
    let bytes=std::fs::read(path).unwrap();
    let body=std::str::from_utf8(&bytes).unwrap().trim_start_matches('\u{feff}');
    let mut run=match serde_json::from_str::<Run>(body) {
        Ok(run)=>run,Err(_)=>run::select([Some(body.as_bytes()),Some(body.as_bytes())]).unwrap().expect("nonempty authority"),
    };
    run.validate().unwrap();let binding=run.binding.key();let clears=run.distinct_story_clears();let mut plans=Vec::new();
    for index in 0..run.items.len() {if matches!(run::reward(run.items[index].item).unwrap(),Reward::Character{..}) {plans.push(run.pin_recruit(index).unwrap());}}
    println!("{}",serde_json::to_string_pretty(&serde_json::json!({"binding_key":binding,"story_clears":clears,"plans":plans})).unwrap());
}
