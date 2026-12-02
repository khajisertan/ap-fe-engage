//! Presentation-only checkpoint metadata. Never used for admission or progression.
use serde_json::{Value,json};
pub fn safe_text(text:&str,limit:usize)->String{text.chars().filter(|c|!c.is_control()).map(|c|match c{'<'|'>'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'=>' ',_=>c}).take(limit).collect()}
pub fn summary(binding:&str,slot:&str,server:&str,checked:usize,total:usize)->Option<Value>{
 if binding.is_empty()||binding.len()>16384||total==0||checked>total{return None;}
 let slot=safe_text(slot,96);let server=safe_text(server,192);if slot.is_empty(){return None;}
 Some(json!({"schema":1,"binding":binding,"slot":slot,"server":server,"checked":checked,"total":total}))
}
pub fn valid(value:&Value)->bool{
 let Some(binding)=value["binding"].as_str()else{return false};let Some(slot)=value["slot"].as_str()else{return false};let Some(server)=value["server"].as_str()else{return false};
 let Some(checked)=value["checked"].as_u64()else{return false};let Some(total)=value["total"].as_u64()else{return false};
 value["schema"]==1&&total<=10000&&summary(binding,slot,server,checked as usize,total as usize).as_ref()==Some(value)
}
// Identical bytes must never acquire competing checkpoint summaries. Fail closed.
pub fn merge(existing:Option<&Value>,next:&Value)->Value{
 if !valid(next)||existing.is_some_and(|v|v!=next){json!({"ambiguous":true})}else{next.clone()}
}
#[cfg(test)]mod tests{
 use super::*;
 #[test]fn text_is_bounded_and_markup_inert(){let v=summary("binding","<b>Alear</b>\n","host",1,203).unwrap();assert_eq!(v["slot"]," b Alear /b ");assert!(valid(&v));assert_eq!(safe_text("Céline",3),"Cél");}
 #[test]fn invalid_and_unknown_records_fall_back(){assert!(summary("b","s","h",3,2).is_none());assert!(summary("b","s","h",0,0).is_none());let mut v=summary("b","s","h",2,203).unwrap();v["schema"]=json!(2);assert!(!valid(&v));assert!(!valid(&json!({})));}
 #[test]fn old_checkpoint_is_not_replaced_by_new_progress(){let old=summary("b","s","h",1,203).unwrap();let new=summary("b","s","h",5,203).unwrap();assert_eq!(merge(Some(&old),&old),old);assert!(!valid(&merge(Some(&old),&new)));assert_eq!(merge(None,&new),new);}
 #[test]fn conflicting_identity_or_endpoint_is_ambiguous(){let old=summary("a","slot","h",1,203).unwrap();for v in [summary("b","slot","h",1,203).unwrap(),summary("a","slot","other",1,203).unwrap()]{assert!(!valid(&merge(Some(&old),&v)));}}
}
