use crate::{run::Binding, Location};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, sync::OnceLock};

pub const JSON: &str = include_str!("../../worlds/fe_engage/firene_catalog.json");

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Kind { Chest, Village, Drop, Rescue }

#[derive(Debug, Deserialize)]
pub struct Source {
    pub pid: Option<String>,
    pub recovery_pid: Option<String>,
    pub iid: String,
    pub slot: Option<i32>,
    pub x: i32,
    pub z: i32,
}

#[derive(Deserialize)]
pub struct Check {
    #[serde(flatten)]
    pub location: Location,
    pub kind: Kind,
    pub source: Source,
    pub ambush_house: Option<(i32, i32)>,
    #[serde(default)]
    pub alternate_sources: Vec<Source>,
    #[serde(default)]
    pub sampled: bool,
}

impl Check {
    pub fn selected(&self, seed: &str) -> bool {
        use std::{cell::RefCell, collections::BTreeMap};
        use sha2::{Digest, Sha256};
        if !self.sampled { return true; }
        thread_local! { static CACHE: RefCell<Option<(String, BTreeSet<i64>)>> = RefCell::new(None); }
        CACHE.with(|cache| {
            let mut cache = cache.borrow_mut();
            if cache.as_ref().is_none_or(|(cached, _)| cached != seed) {
                let mut groups = BTreeMap::new();
                for row in catalogue().iter().filter(|row| row.sampled) {
                    let code = row.location.code;
                    let rank = Sha256::digest(format!("{seed}:{code}").as_bytes());
                    groups.entry(row.location.mission).or_insert_with(Vec::new).push((rank, code));
                }
                let mut selected = BTreeSet::new();
                for group in groups.values_mut() {
                    group.sort_unstable();
                    selected.extend(group.iter().take(3).map(|(_, code)| *code));
                }
                *cache = Some((seed.to_owned(), selected));
            }
            cache.as_ref().unwrap().1.contains(&self.location.code)
        })
    }

}

/// Save-local evidence for authored loot collected while the run store was
/// unavailable. The run journal still owns check idempotence.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PendingChecks {
    binding: String,
    codes: BTreeSet<i64>,
}

impl PendingChecks {
    pub fn read(body: Option<&str>, binding: &Binding) -> Result<Self, &'static str> {
        let id = binding.id();
        let pending = match body {
            Some(body) => serde_json::from_str::<Self>(body).map_err(|_| "AP loot recovery data is unreadable")?,
            None => Self { binding: id.clone(), codes: BTreeSet::new() },
        };
        if pending.binding != id {
            return Err("AP loot recovery belongs to a different campaign");
        }
        if pending.codes.is_empty() {
            return Ok(pending);
        }
        let locations = binding.contract.locations();
        for &code in &pending.codes {
            let check = Self::check(code)?;
            if !Self::contains(&locations, check) {
                return Err("AP loot recovery location is unavailable for this campaign");
            }
        }
        Ok(pending)
    }

    fn check(code: i64) -> Result<&'static Check, &'static str> {
        catalogue().iter().find(|check| check.location.code == code)
            .ok_or("AP loot recovery contains an unknown loot location")
    }

    fn contains(locations: &[Location], check: &Check) -> bool {
        let target = &check.location;
        locations.iter().any(|loc| loc.code == target.code && loc.mission == target.mission && loc.key == target.key)
    }

    pub fn add(&mut self, check: &Check, binding: &Binding) -> Result<(), &'static str> {
        if self.binding != binding.id() || !Self::contains(&binding.contract.locations(), check) {
            return Err("AP loot location is unavailable for this campaign");
        }
        self.codes.insert(check.location.code);
        Ok(())
    }

    pub fn locations(&self) -> impl Iterator<Item = Result<&'static Location, &'static str>> + '_ {
        self.codes.iter().map(|&code| Self::check(code).map(|check| &check.location))
    }
}

/// Resolve an item already marked as a native drop. Equipped weapons can
/// move ahead of staves, so a unique enemy/item identity takes precedence.
pub fn carried_check<'a>(rows: &'a [Check], mission: u8, pid: &str, iid: &str, slot: i32, spawn: (i32, i32)) -> Option<&'a Check> {
    let mut candidates = rows.iter().filter(|row| row.location.mission == mission).filter_map(|row| {
        if row.kind == Kind::Chest && std::iter::once(&row.source).chain(&row.alternate_sources)
            .any(|source| source.recovery_pid.as_deref() == Some(pid) && source.iid == iid) {
            return Some((row, false));
        }
        if row.kind != Kind::Drop {
            return None;
        }
        let mut sources = std::iter::once(&row.source).chain(&row.alternate_sources)
            .filter(|source| mission < 101 || (source.x, source.z) == spawn)
            .filter(|source| source.iid == iid && source.pid.as_deref() == Some(pid))
            .peekable();
        sources.peek()?;
        Some((row, sources.any(|source| source.slot == Some(slot))))
    });
    let first = candidates.next()?;
    let Some(second) = candidates.next() else {
        return Some(first.0);
    };
    let mut exact = [first, second].into_iter().chain(candidates)
        .filter_map(|(row, exact)| exact.then_some(row));
    let matched = exact.next()?;
    exact.next().is_none().then_some(matched)
}

#[cfg(test)]
mod tests {
    use super::{carried_check, catalogue, Check};

    #[test]
    fn chapter9_monk_drop_matches_authored_and_equipped_order() {
        let monk = "PID_M009_イルシオン兵_モンク";
        let iid = "IID_鋼身の法";
        for slot in [0, 1] {
            assert_eq!(carried_check(catalogue(), 9, monk, iid, slot, (0, 0)).unwrap().location.code, 6310221);
        }
        assert!(carried_check(catalogue(), 8, monk, iid, 0, (0, 0)).is_none());
        assert!(carried_check(catalogue(), 9, monk, "IID_ライブ", 0, (0, 0)).is_none());
        assert!(carried_check(catalogue(), 9, "PID_M009_イルシオン兵_マージ", iid, 0, (0, 0)).is_none());
    }

    #[test]
    fn all_current_carried_checks_resolve_after_reordering() {
        for row in catalogue() {
            for source in std::iter::once(&row.source).chain(&row.alternate_sources) {
                let pid = match row.kind {
                    super::Kind::Drop => source.pid.as_deref(),
                    super::Kind::Chest => source.recovery_pid.as_deref(),
                    _ => None,
                };
                let Some(pid) = pid else { continue; };
                let found = carried_check(catalogue(), row.location.mission, pid, &source.iid, 7, (source.x, source.z));
                assert_eq!(found.map(|check| check.location.code), Some(row.location.code), "{}", row.location.key);
            }
        }
    }

    #[test]
    fn repeated_enemy_item_identity_requires_one_exact_slot_match() {
        let rows: Vec<Check> = serde_json::from_str(r#"[
          {"mission":9,"key":"a","name":"a","code":1,"kind":"drop",
           "source":{"pid":"enemy","iid":"reward","slot":0,"x":0,"z":0}},
          {"mission":9,"key":"b","name":"b","code":2,"kind":"drop",
           "source":{"pid":"enemy","iid":"reward","slot":1,"x":0,"z":0}},
          {"mission":9,"key":"c","name":"c","code":3,"kind":"drop",
           "source":{"pid":"enemy","iid":"reward","slot":1,"x":0,"z":0}}
        ]"#).unwrap();
        assert_eq!(carried_check(&rows, 9, "enemy", "reward", 0, (0, 0)).unwrap().location.code, 1);
        assert!(carried_check(&rows, 9, "enemy", "reward", 1, (0, 0)).is_none());
        assert!(carried_check(&rows, 9, "enemy", "reward", 2, (0, 0)).is_none());
    }
}

fn extend_in_authored_order(base: &mut Vec<Check>, mut rows: Vec<Check>) {
    rows.sort_by_key(|row| row.location.authored_order.unwrap_or(usize::MAX));
    base.extend(rows);
}

pub fn catalogue() -> &'static [Check] {
    #[derive(Deserialize)]
    struct Catalogue { loot: Vec<Check> }
    static CATALOGUE: OnceLock<Catalogue> = OnceLock::new();
    &CATALOGUE.get_or_init(|| {
        #[derive(Deserialize)]
        struct Brodia { loot: Vec<Check> }
        let trials: Brodia = serde_json::from_str(include_str!("../../worlds/fe_engage/emblem_paralogue_catalog.json")).expect("Emblem paralogue chests");
        let divine: Brodia = serde_json::from_str(include_str!("../../worlds/fe_engage/dlc_route_catalog.json")).expect("Divine Paralogue chests");
        let mut base: Catalogue = serde_json::from_str(JSON).expect("authored loot catalogue");
        base.loot.sort_by_key(|row| row.location.authored_order.unwrap_or(usize::MAX));
        let brodia: Brodia = serde_json::from_str(crate::locations::BRODIA_JSON).expect("authored Brodia drops");
        extend_in_authored_order(&mut base.loot, brodia.loot);
        extend_in_authored_order(&mut base.loot, trials.loot);
        extend_in_authored_order(&mut base.loot, divine.loot);
        let elusia: Brodia = serde_json::from_str(crate::locations::ELUSIA_JSON).expect("authored Elusia loot");
        extend_in_authored_order(&mut base.loot, elusia.loot);
        let solm: Brodia = serde_json::from_str(crate::locations::SOLM_JSON).expect("authored Solm rewards");
        extend_in_authored_order(&mut base.loot, solm.loot);
        let firene: Brodia = serde_json::from_str(crate::locations::FIRENE_STAGE2_JSON).expect("authored Firene stage 2 rewards");
        extend_in_authored_order(&mut base.loot, firene.loot);
        let elusia_stage2: Brodia = serde_json::from_str(crate::locations::ELUSIA_STAGE2_JSON).expect("authored Elusia stage 2 rewards");
        extend_in_authored_order(&mut base.loot, elusia_stage2.loot);
        let lythos: Brodia = serde_json::from_str(crate::locations::LYTHOS_RETURN_JSON).expect("authored Lythos return rewards");
        extend_in_authored_order(&mut base.loot, lythos.loot);
        let gradlon: Brodia = serde_json::from_str(crate::locations::GRADLON_JSON).expect("authored Gradlon rewards");
        extend_in_authored_order(&mut base.loot, gradlon.loot);
        let recruitment: Brodia = serde_json::from_str(crate::locations::RECRUITMENT_PARALOGUE_JSON)
            .expect("authored recruitment paralogue loot");
        extend_in_authored_order(&mut base.loot, recruitment.loot);
        base
    }).loot
}
