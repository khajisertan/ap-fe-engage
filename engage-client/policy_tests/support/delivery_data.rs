//! Save-bound, ordered receipt acknowledgements. No native pointers or host cursor.
use serde_json::{json, Value};

pub const ITEMS: &[&str] = &["IID_鉄の剣", "IID_傷薬", "IID_リベラシオン"];
pub fn item_allowed(id: &str) -> bool {
    ITEMS.contains(&id)
}

/// Opening deployment-table loadouts. Only for newly created, native-class recruits.
pub fn starting_loadout(pid: &str) -> Option<&'static [&'static str]> {
    match pid {
        "PID_ヴァンドレ" | "PID_ブシュロン" => Some(&["IID_鉄の斧", "IID_傷薬"]),
        "PID_クラン" => Some(&["IID_ファイアー", "IID_傷薬"]),
        "PID_フラン" => Some(&["IID_鉄身の法", "IID_ライブ", "IID_傷薬"]),
        "PID_アルフレッド" => Some(&["IID_鉄の槍", "IID_傷薬"]),
        "PID_エーティエ" => Some(&["IID_鉄の弓", "IID_傷薬"]),
        _ => None,
    }
}

#[derive(Clone)]
pub struct Ledger {
    pub fixture: crate::ownership_data::Fixture,
    pub starting: crate::ownership_data::Fixture,
    pub binding: String,
    pub receipts: Vec<Value>,
}
impl Ledger {
    pub fn parse(body: &str) -> Result<Self, String> {
        let v: Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
        if v["schema"] != 2 {
            return Err("delivery requires schema 2".into());
        }
        let fixture = crate::ownership_data::Fixture::parse(body)?;
        let starting = crate::ownership_data::Fixture::parse(
            &json!({"schema":1,
            "fixture_id":fixture.id,"characters":v["starting_characters"],
            "emblems":v["starting_emblems"]})
            .to_string(),
        )?;
        let binding = json!({"schema":1,"id":fixture.id,"characters":starting.characters,
            "emblems":starting.emblems})
        .to_string();
        let mut receipts = Vec::new();
        for r in v["receipts"].as_array().ok_or("missing receipts")? {
            if r["index"].as_u64() == Some(receipts.len() as u64) {
                receipts.push(r.clone());
            }
        }
        if receipts.len() > 256 {
            return Err("prototype receipt limit 256".into());
        }
        Ok(Self {
            fixture,
            starting,
            binding,
            receipts,
        })
    }
    pub fn reconcile(&self, saved: Option<&str>) -> Result<Value, String> {
        let state = match saved {
            None => json!({"schema":1,"binding":self.binding,"acked":[],"pending":null}),
            Some(body) => serde_json::from_str::<Value>(body).map_err(|e| e.to_string())?,
        };
        if state["schema"] != 1 || state["binding"] != self.binding {
            return Err("save belongs to another delivery binding".into());
        }
        if state.get("pending") != Some(&Value::Null) {
            return Err("uncertain pending grant; restore a pre-delivery save".into());
        }
        let acked = state["acked"]
            .as_array()
            .ok_or("invalid acknowledgements")?;
        if acked.len() > self.receipts.len() || acked != &self.receipts[..acked.len()] {
            return Err("ledger truncated or acknowledged receipts changed".into());
        }
        Ok(state)
    }
}

/// Adapter persists pending BEFORE mutation, then commits only verified success.
/// A failed commit intentionally leaves a pending marker and blocks retry.
pub trait Backend {
    fn store(&mut self, state: &Value) -> Result<(), String>;
    fn preflight(&mut self, receipt: &Value) -> Result<(), String>;
    fn grant(&mut self, receipt: &Value) -> Result<(), String>;
    /// Presentation observes only a successfully stored acknowledgement.
    fn committed(&mut self, _receipt:&Value) {}
}
pub fn apply(
    ledger: &Ledger,
    state: &mut Value,
    backend: &mut impl Backend,
) -> Result<usize, String> {
    // Validate even when called outside the native adapter.
    ledger.reconcile(Some(&state.to_string()))?;
    let start = state["acked"]
        .as_array()
        .ok_or("invalid acknowledgements")?
        .len();
    for receipt in &ledger.receipts[start..] {
        backend.preflight(receipt)?;
        state["pending"] = receipt.clone();
        backend.store(state)?;
        backend.grant(receipt)?;
        state["acked"].as_array_mut().unwrap().push(receipt.clone());
        state["pending"] = Value::Null;
        backend.store(state)?;
        backend.committed(receipt);
    }
    Ok(ledger.receipts.len() - start)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ledger() -> Ledger {
        Ledger::parse(
            &json!({"schema":2,"seed_id":"delivery-test","slot":1,
        "starting_characters":[crate::ownership_policy::CHARACTERS[0]],"starting_emblems":[],
        "receipts":[{"index":0,"kind":"item","id":ITEMS[1]},
        {"index":1,"kind":"item","id":ITEMS[1]}]})
            .to_string(),
        )
        .unwrap()
    }
    #[derive(Default)]
    struct Fake {
        saved: Option<String>,
        grants: usize,
        writes: usize,
        fail_write: usize,
        fail_grant: bool,
        inventory: usize,
        capacity: Option<usize>,
    }
    impl Backend for Fake {
        fn store(&mut self, state: &Value) -> Result<(), String> {
            self.writes += 1;
            if self.writes == self.fail_write {
                return Err("write failed".into());
            }
            self.saved = Some(state.to_string());
            Ok(())
        }
        fn preflight(&mut self, _: &Value) -> Result<(), String> {
            if self.capacity == Some(self.inventory) {
                return Err("convoy full".into());
            }
            Ok(())
        }
        fn grant(&mut self, _: &Value) -> Result<(), String> {
            self.grants += 1;
            self.inventory += 1;
            if self.fail_grant {
                Err("uncertain grant".into())
            } else {
                Ok(())
            }
        }
    }
    #[test]
    fn repeat_reload_and_consumption_do_not_redeliver() {
        let l = ledger();
        let mut b = Fake::default();
        let mut s = l.reconcile(None).unwrap();
        assert_eq!(apply(&l, &mut s, &mut b).unwrap(), 2);
        b.inventory = 0; // Both consumables used/sold; receipts remain acknowledged.
        let mut reloaded = l.reconcile(b.saved.as_deref()).unwrap();
        assert_eq!(apply(&l, &mut reloaded, &mut b).unwrap(), 0);
        assert_eq!(b.grants, 2);
        assert_eq!(b.inventory, 0);
        // An older game save restores BOTH native inventory and acknowledgement state.
        let mut older = l.reconcile(None).unwrap();
        assert_eq!(apply(&l, &mut older, &mut b).unwrap(), 2);
    }
    #[test]
    fn uncertain_grant_and_failed_commit_block_replay() {
        for (fail_write, fail_grant) in [(2, false), (0, true)] {
            let l = ledger();
            let mut b = Fake {
                fail_write,
                fail_grant,
                ..Default::default()
            };
            let mut s = l.reconcile(None).unwrap();
            assert!(apply(&l, &mut s, &mut b).is_err());
            assert_eq!(b.grants, 1);
            assert!(l.reconcile(b.saved.as_deref()).is_err());
        }
    }
    #[test]
    fn failed_pending_write_never_grants() {
        let l = ledger();
        let mut b = Fake {
            fail_write: 1,
            ..Default::default()
        };
        assert!(apply(&l, &mut l.reconcile(None).unwrap(), &mut b).is_err());
        assert_eq!(b.grants, 0);
    }
    #[test]
    fn changed_binding_truncation_and_reordered_receipts_rejected() {
        let mut l = ledger();
        let mut b = Fake::default();
        apply(&l, &mut l.reconcile(None).unwrap(), &mut b).unwrap();
        let saved = b.saved.unwrap();
        l.binding.push('x');
        assert!(l.reconcile(Some(&saved)).is_err());
        let mut l = ledger();
        l.receipts.pop();
        assert!(l.reconcile(Some(&saved)).is_err());
        let mut l = ledger();
        l.receipts[0]["id"] = json!(ITEMS[0]);
        assert!(l.reconcile(Some(&saved)).is_err());
    }
    #[test]
    fn capacity_deferral_preserves_prefix_and_resumes_without_regranting() {
        let l = ledger();
        let mut b = Fake {
            capacity: Some(1),
            ..Default::default()
        };
        let mut s = l.reconcile(None).unwrap();
        assert!(apply(&l, &mut s, &mut b).is_err());
        assert_eq!(b.grants, 1);
        let mut s = l.reconcile(b.saved.as_deref()).unwrap();
        b.inventory = 0;
        assert_eq!(apply(&l, &mut s, &mut b).unwrap(), 1);
        assert_eq!(b.grants, 2);
    }
    #[test]
    fn appended_receipts_and_exact_replays_preserve_prefix() {
        let mut l = ledger();
        let last = l.receipts.pop().unwrap();
        let mut b = Fake::default();
        apply(&l, &mut l.reconcile(None).unwrap(), &mut b).unwrap();
        l.receipts.push(last);
        let mut s = l.reconcile(b.saved.as_deref()).unwrap();
        assert_eq!(apply(&l, &mut s, &mut b).unwrap(), 1);
        let mut v: Value = serde_json::from_str(
            &json!({"schema":2,"seed_id":"delivery-test","slot":1,
            "starting_characters":[crate::ownership_policy::CHARACTERS[0]],"starting_emblems":[],
            "receipts":l.receipts})
            .to_string(),
        )
        .unwrap();
        let duplicate = v["receipts"][0].clone();
        v["receipts"].as_array_mut().unwrap().push(duplicate);
        assert_eq!(Ledger::parse(&v.to_string()).unwrap().receipts.len(), 2);
        v["receipts"][0]["quantity"] = json!(2);
        assert!(Ledger::parse(&v.to_string()).is_err());
    }
}
