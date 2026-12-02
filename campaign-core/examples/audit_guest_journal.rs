//! Reproduce journal size checks using the exact captured pre-crash payload.
use engage_ap_campaign_core::guests::{Journal,history_write_safe};
fn main(){
 let path=std::env::args().nth(1).unwrap();let raw=std::fs::read_to_string(path).unwrap();let value:serde_json::Value=serde_json::from_str(&raw).unwrap();let binding=value["plan"]["binding"].as_str().unwrap();
 let old=Journal::parse(&raw,binding).unwrap();let raw=serde_json::to_string(&old).unwrap();let wire=old.encode().unwrap();assert_eq!(Journal::parse(&wire,binding).unwrap(),old);assert!(history_write_safe(Some(&raw),&wire).is_err());
 let mut scoped=old.clone();let ids=scoped.plan.guests.iter().map(|g|format!("guest:{}",g.pid)).collect::<Vec<_>>();scoped.equipment.as_mut().unwrap().retain(|e|ids.contains(&e.owner));
 let next=scoped.encode().unwrap();assert!(history_write_safe(Some(&next),&next).is_ok());
 println!("{}",serde_json::to_string_pretty(&serde_json::json!({"legacy_json_bytes":raw.len(),"legacy_native_utf16_bytes":raw.encode_utf16().count()*2,"native_command_buffer_bytes":5120,"full_compact_ascii_bytes":wire.len(),"guest_only_compact_ascii_bytes":next.len(),"guest_only_native_utf16_bytes":next.len()*2,"legacy_guard_refuses_before_native_write":true,"legacy_parse_roundtrip":true,"guest_rows":scoped.equipment.as_ref().unwrap().len()})).unwrap());
}
