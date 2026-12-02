//! Host reference for the exact pure previews emitted by the native read-only gate.
use engage_ap_campaign_core::catalogue::{catalogue,plan,ClassOptions};
use serde_json::json;
fn main() {
    let mut result=Vec::new();
    for person in &catalogue().characters {
        for clears in [vec![],(1..=10).collect::<Vec<_>>()] {
            let preview=plan("ph06-read-only-audit",0,&person.id,ClassOptions::default(),&clears);
            result.push(json!({"pid":person.id,"clears":clears.len(),"plan":preview.as_ref().ok(),"error":preview.as_ref().err()}));
        }
    }
    println!("{}",serde_json::to_string(&result).unwrap());
}
