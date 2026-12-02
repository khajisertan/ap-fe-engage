use serde_json::{json, Value};
use std::collections::BTreeSet;

#[derive(Clone)]
pub struct Fixture {
    pub id: String,
    pub characters: BTreeSet<String>,
    pub emblems: BTreeSet<String>,
}
impl Fixture {
    pub fn parse(body: &str) -> Result<Self, String> {
        let v: Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
        if v["schema"] == 2 {
            return receipt_fixture(&v);
        }
        if v["schema"] != 1 {
            return Err("unsupported fixture schema".into());
        }
        let id = v["fixture_id"].as_str().ok_or("missing fixture ID")?;
        if id.is_empty()
            || id.len() > 64
            || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return Err("invalid fixture ID".into());
        }
        fn ids(v: &Value, valid: impl Fn(&str) -> bool) -> Result<BTreeSet<String>, String> {
            let mut result = BTreeSet::new();
            for item in v.as_array().ok_or("missing ID array")? {
                let id = item.as_str().ok_or("non-string ID")?;
                if !valid(id) || !result.insert(id.to_owned()) {
                    return Err("unknown/duplicate fixture ID".into());
                }
            }
            Ok(result)
        }
        let characters = ids(&v["characters"], crate::ownership_policy::party_character)?;
        if !characters.contains(crate::ownership_policy::CHARACTERS[0]) {
            return Err("Alear must be owned".into());
        }
        let emblems = ids(&v["emblems"], |s| s == crate::ownership_policy::MARTH)?;
        Ok(Self {
            id: id.into(),
            characters,
            emblems,
        })
    }
}

/// Restart-loaded ownership snapshot, not native delivery acknowledgement.
/// A seed/slot binding is also the local check-journal namespace.
pub fn receipt_fixture(v: &Value) -> Result<Fixture, String> {
    let seed = v["seed_id"].as_str().ok_or("missing seed ID")?;
    if seed.is_empty()
        || seed.len() > 40
        || !seed.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
    {
        return Err("invalid seed ID".into());
    }
    let slot = v["slot"]
        .as_u64()
        .filter(|s| *s > 0 && *s <= u32::MAX as u64)
        .ok_or("invalid slot")?;
    let id = format!("ledger-{seed}-{slot}");
    let base = json!({"schema":1,"fixture_id":id,"characters":v["starting_characters"],"emblems":v["starting_emblems"]});
    let mut fixture = Fixture::parse(&base.to_string())?;
    let receipts = v["receipts"].as_array().ok_or("missing receipts")?;
    let mut seen: Vec<Value> = Vec::new();
    for receipt in receipts {
        let fields = receipt.as_object().ok_or("invalid receipt")?;
        if fields.len() != 3
            || !["index", "kind", "id"]
                .iter()
                .all(|key| fields.contains_key(*key))
        {
            return Err("receipt requires exactly index, kind, id; one item per receipt".into());
        }
        let index = receipt["index"].as_u64().ok_or("invalid receipt index")?;
        if index < seen.len() as u64 {
            if seen[index as usize] != *receipt {
                return Err("conflicting replayed receipt".into());
            }
            continue;
        }
        if index != seen.len() as u64 {
            return Err("receipt gap or reordered input".into());
        }
        let item = receipt["id"].as_str().ok_or("missing receipt item")?;
        match receipt["kind"].as_str() {
            Some("character") if crate::ownership_policy::party_character(item) => {
                fixture.characters.insert(item.into());
            }
            Some("emblem") if item == crate::ownership_policy::MARTH => {
                fixture.emblems.insert(item.into());
            }
            Some("item") if crate::delivery_data::item_allowed(item) => {}
            _ => return Err("unsupported receipt item".into()),
        }
        seen.push(receipt.clone());
    }
    Ok(fixture)
}

pub fn load_checks(
    path: impl AsRef<std::path::Path>,
    fixture: &str,
) -> Result<BTreeSet<String>, String> {
    // Horizon's missing-file result is not mapped to ErrorKind::NotFound
    // by this target. Create/open without truncation instead of inspecting
    // a platform-specific read error. Existing journal validation stays strict.
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .read(true)
        .append(true)
        .open(path)
        .map_err(|e| format!("opening check journal: {e}"))?;
    read_journal(&mut file, fixture)
}
fn read_journal(
    reader: &mut (impl std::io::Read + std::io::Seek),
    fixture: &str,
) -> Result<BTreeSet<String>, String> {
    reader
        .seek(std::io::SeekFrom::Start(0))
        .map_err(|e| format!("rewinding check journal: {e}"))?;
    let mut body = String::new();
    reader
        .read_to_string(&mut body)
        .map_err(|e| format!("reading check journal: {e}"))?;
    read_checks(&body, fixture)
}

pub fn read_checks(body: &str, fixture: &str) -> Result<BTreeSet<String>, String> {
    if !body.is_empty() && !body.ends_with('\n') {
        return Err("incomplete check journal; refusing to append".into());
    }
    let mut keys = BTreeSet::new();
    for line in body.lines().filter(|l| !l.is_empty()) {
        let v: Value = serde_json::from_str(line).map_err(|e| e.to_string())?;
        let mission = v["mission"]
            .as_u64()
            .filter(|m| *m <= 255)
            .ok_or("invalid mission")? as u8;
        let key = v["key"].as_str().ok_or("missing check key")?;
        if v["schema"] != 1
            || v["fixture_id"] != fixture
            || !crate::ownership_policy::check_allowed(mission, key)
        {
            return Err("check journal does not match fixture/policy".into());
        }
        keys.insert(key.into());
    }
    Ok(keys)
}
pub fn check_line(fixture: &str, mission: u8, key: &str) -> String {
    json!({"schema":1,"fixture_id":fixture,"mission":mission,"key":key}).to_string() + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ledger_replays_exact_receipts_and_rejects_gaps_conflicts_and_foreign_checks() {
        let receipt =
            json!({"index":0,"kind":"character","id":crate::ownership_policy::CHARACTERS[1]});
        let mut ledger = json!({"schema":2,"seed_id":"test-seed","slot":2,
            "starting_characters":[crate::ownership_policy::CHARACTERS[0]],"starting_emblems":[],
            "receipts":[receipt.clone(),receipt.clone()]});
        let f = Fixture::parse(&ledger.to_string()).unwrap();
        assert_eq!(f.characters.len(), 2);
        assert_eq!(f.id, "ledger-test-seed-2");
        assert!(read_checks(
            &check_line("ledger-test-seed-1", 1, "opening.chapter1.recruit.vander"),
            &f.id
        )
        .is_err());
        ledger["receipts"][1]["id"] = json!(crate::ownership_policy::CHARACTERS[2]);
        assert!(Fixture::parse(&ledger.to_string()).is_err());
        ledger["receipts"] =
            json!([{"index":1,"kind":"emblem","id":crate::ownership_policy::MARTH}]);
        assert!(Fixture::parse(&ledger.to_string()).is_err());
        ledger["receipts"] = json!([{"index":0,"kind":"item","id":"sword"}]);
        assert!(Fixture::parse(&ledger.to_string()).is_err());
        ledger["slot"] = json!(0);
        assert!(Fixture::parse(&ledger.to_string()).is_err());
    }
    #[test]
    fn liberation_check_is_scoped_and_survives_journal_reload() {
        let line = check_line("fixture", 2, "opening.chapter2.item.liberation");
        let mut reader = std::io::Cursor::new(line.clone() + &line);
        let keys = read_journal(&mut reader, "fixture").unwrap();
        assert_eq!(keys.len(), 1);
        assert!(keys.contains("opening.chapter2.item.liberation"));
        assert!(!crate::ownership_policy::check_allowed(
            1,
            "opening.chapter2.item.liberation"
        ));
        assert!(!crate::ownership_policy::check_allowed(
            3,
            "opening.chapter2.item.liberation"
        ));
    }
    #[test]
    fn journal_reader_rewinds_an_append_position_and_deduplicates() {
        let line = check_line("fixture", 1, "opening.chapter1.recruit.vander");
        let bytes = (line.clone() + &line).into_bytes();
        let mut reader = std::io::Cursor::new(bytes.clone());
        reader.set_position(bytes.len() as u64);
        assert_eq!(read_journal(&mut reader, "fixture").unwrap().len(), 1);
        assert_eq!(reader.into_inner(), bytes);
    }
    #[test]
    fn first_boot_creates_journal_and_existing_records_are_never_truncated() {
        let path = std::env::temp_dir().join(format!(
            "engage-journal-{}-{}.jsonl",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        assert!(!path.exists());
        assert!(load_checks(&path, "fixture").unwrap().is_empty());
        let line = check_line("fixture", 1, "opening.chapter1.emblem.marth");
        std::fs::write(&path, &line).unwrap();
        assert_eq!(load_checks(&path, "fixture").unwrap().len(), 1);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), line);
        std::fs::write(&path, "partial").unwrap();
        assert!(load_checks(&path, "fixture").is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "partial");
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn fixture_is_explicit_and_validated() {
        let good = include_str!("../../fixtures/opening-owned-party.json");
        let fixture = Fixture::parse(good).unwrap();
        assert_eq!(fixture.characters.len(), 7);
        assert_eq!(fixture.emblems.len(), 1);
        assert!(Fixture::parse(&good.replace("opening-owned-party-v1", "../bad")).is_err());
        assert!(Fixture::parse(&good.replace("\"schema\": 1", "\"schema\": 2")).is_err());
        let empty = json!({"schema":1,"fixture_id":"test","characters":[],"emblems":[]});
        assert!(Fixture::parse(&empty.to_string()).is_err());
    }
    #[test]
    fn journal_dedup_survives_replay_and_old_save_load() {
        let line = check_line("fixture", 3, "opening.chapter3.recruit.etie");
        let keys = read_checks(&(line.clone() + &line), "fixture").unwrap();
        assert_eq!(keys.len(), 1); // Native save rollback does not erase this journal.
        assert!(read_checks(&line, "other-fixture").is_err());
        assert!(read_checks(line.trim_end(), "fixture").is_err());
        assert!(read_checks(&check_line("fixture", 1, "G_Cleared_M001"), "fixture").is_err());
    }
}
