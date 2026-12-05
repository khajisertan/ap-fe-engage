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
pub fn staged_conflict(path: &std::path::Path, read: impl Fn(&std::path::Path) -> Option<Value>) -> Option<Value> {
    read(&path.with_extension("tmp")).filter(|value| value["ambiguous"] == true)
}

pub fn read_published(path: &std::path::Path, read: impl Fn(&std::path::Path) -> Option<Value>) -> Option<Value> {
    if let Some(conflict) = staged_conflict(path, &read) { return Some(conflict); }
    if path.try_exists().ok()? { read(path) } else { read(&path.with_extension("bak")) }
}

/// Native save-success callbacks are serialized on the game thread. The SD
/// filesystem can refuse replacement by rename, so retain a readable fallback.
pub fn publish_file(path: &std::path::Path, bytes: &[u8], primary_valid: bool) -> std::io::Result<()> {
    use std::{fs, io::Write};
    let staging = path.with_extension("tmp");
    {
        let mut file = fs::File::create(&staging)?;
        file.write_all(bytes)?;
        file.sync_all()?;
    }
    finish_staged(path, primary_valid)
}

pub fn finish_staged(path: &std::path::Path, primary_valid: bool) -> std::io::Result<()> {
    use std::fs;
    let backup = path.with_extension("bak");
    if primary_valid {
        if backup.try_exists()? { fs::remove_file(&backup)?; }
        fs::rename(path, &backup)?;
    } else if path.try_exists()? {
        fs::remove_file(path)?;
    }
    fs::rename(path.with_extension("tmp"), path)
}

#[cfg(test)]mod tests{
 use super::*;
 #[test]
 fn failed_staging_preserves_previous_record_and_retry_keeps_backup() {
     use std::fs;
     let dir = std::env::temp_dir().join(format!("engage-sidecar-{}", std::process::id()));
     fs::create_dir_all(&dir).unwrap();
     let path = dir.join("save.json");
     publish_file(&path, b"original", false).unwrap();
     fs::create_dir(path.with_extension("tmp")).unwrap();
     assert!(publish_file(&path, b"replacement", true).is_err());
     assert_eq!(fs::read(&path).unwrap(), b"original");
     fs::remove_dir(path.with_extension("tmp")).unwrap();
     publish_file(&path, b"replacement", true).unwrap();
     assert_eq!(fs::read(&path).unwrap(), b"replacement");
     assert_eq!(fs::read(path.with_extension("bak")).unwrap(), b"original");
     fs::remove_dir_all(dir).unwrap();
 }
 #[test]
 fn staged_conflict_survives_interruption_between_renames_and_retry() {
     use std::fs;
     let dir = std::env::temp_dir().join(format!("engage-sidecar-conflict-{}", std::process::id()));
     fs::create_dir_all(&dir).unwrap();
     let path = dir.join("save.json");
     let original = summary("a", "Slot A", "host", 1, 10).unwrap();
     let conflict = merge(Some(&original), &summary("b", "Slot B", "host", 2, 10).unwrap());
     let read = |p: &std::path::Path| serde_json::from_slice(&fs::read(p).ok()?).ok();
     publish_file(&path, &serde_json::to_vec(&original).unwrap(), false).unwrap();
     fs::write(path.with_extension("tmp"), serde_json::to_vec(&conflict).unwrap()).unwrap();
     assert_eq!(read_published(&path, read).as_ref(), Some(&conflict));
     fs::rename(&path, path.with_extension("bak")).unwrap();
     assert_eq!(read_published(&path, read).as_ref(), Some(&conflict));
     finish_staged(&path, false).unwrap();
     assert_eq!(read_published(&path, read), Some(conflict));
     assert_eq!(read(&path.with_extension("bak")), Some(original));
     fs::remove_dir_all(dir).unwrap();
 }
 #[test]fn text_is_bounded_and_markup_inert(){let v=summary("binding","<b>Alear</b>\n","host",1,203).unwrap();assert_eq!(v["slot"]," b Alear /b ");assert!(valid(&v));assert_eq!(safe_text("Céline",3),"Cél");}
 #[test]fn invalid_and_unknown_records_fall_back(){assert!(summary("b","s","h",3,2).is_none());assert!(summary("b","s","h",0,0).is_none());let mut v=summary("b","s","h",2,203).unwrap();v["schema"]=json!(2);assert!(!valid(&v));assert!(!valid(&json!({})));}
 #[test]fn old_checkpoint_is_not_replaced_by_new_progress(){let old=summary("b","s","h",1,203).unwrap();let new=summary("b","s","h",5,203).unwrap();assert_eq!(merge(Some(&old),&old),old);assert!(!valid(&merge(Some(&old),&new)));assert_eq!(merge(None,&new),new);}
 #[test]fn conflicting_identity_or_endpoint_is_ambiguous(){let old=summary("a","slot","h",1,203).unwrap();for v in [summary("b","slot","h",1,203).unwrap(),summary("a","slot","other",1,203).unwrap()]{assert!(!valid(&merge(Some(&old),&v)));}}
}
