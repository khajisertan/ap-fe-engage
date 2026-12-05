//! PH-07 data/access boundary. Regional entitlement is receipt-acknowledged.
use crate::{catalogue::RegionalReceipts,run::{Run,Contract},Location};
use std::{collections::BTreeSet, sync::OnceLock};
pub const JSON:&str=include_str!("../../worlds/fe_engage/firene_catalog.json");
pub const BRODIA_JSON:&str=include_str!("../../worlds/fe_engage/brodia_catalog.json");
pub const ELUSIA_JSON:&str=include_str!("../../worlds/fe_engage/elusia_catalog.json");
pub const SOLM_JSON:&str=include_str!("../../worlds/fe_engage/solm_catalog.json");
pub const FIRENE_STAGE2_JSON:&str=include_str!("../../worlds/fe_engage/firene_stage2_catalog.json");
pub const ELUSIA_STAGE2_JSON:&str=include_str!("../../worlds/fe_engage/elusia_stage2_catalog.json");
pub const LYTHOS_RETURN_JSON:&str=include_str!("../../worlds/fe_engage/lythos_return_catalog.json");
pub const GRADLON_JSON:&str=include_str!("../../worlds/fe_engage/gradlon_catalog.json");
pub const RECRUITMENT_PARALOGUE_JSON: &str = include_str!("../../worlds/fe_engage/recruitment_paralogue_catalog.json");
const EMBLEM_PARALOGUE_JSON: &str = include_str!("../../worlds/fe_engage/emblem_paralogue_catalog.json");
fn firene_region() -> String { "Firene".into() }
fn one_key() -> usize { 1 }

#[derive(serde::Deserialize)]
pub struct Paralogue {
    pub mission: u8,
    pub chapter_id: String,
    pub name: String,
    pub story_clears: usize,
    #[serde(default = "firene_region")]
    pub region: String,
    #[serde(default = "one_key")]
    pub key_copies: usize,
    pub emblem: Option<String>,
}
#[derive(serde::Deserialize)]
struct ParalogueCatalogue {
    paralogues: Vec<Paralogue>,
    locations: Vec<Location>,
}
fn load_paralogues(body: &str) -> ParalogueCatalogue {
    let mut data: ParalogueCatalogue = serde_json::from_str(body).expect("paralogue catalogue");
    data.locations.sort_by_key(|row| row.authored_order.unwrap_or(usize::MAX));
    data
}

fn recruitment_catalogue() -> &'static ParalogueCatalogue {
    static DATA: OnceLock<ParalogueCatalogue> = OnceLock::new();
    DATA.get_or_init(|| load_paralogues(RECRUITMENT_PARALOGUE_JSON))
}
fn emblem_catalogue() -> &'static ParalogueCatalogue {
    static DATA: OnceLock<ParalogueCatalogue> = OnceLock::new();
    DATA.get_or_init(|| load_paralogues(EMBLEM_PARALOGUE_JSON))
}
pub fn paralogue(mission: u8) -> Option<&'static Paralogue> {
    recruitment_catalogue().paralogues.iter().chain(&emblem_catalogue().paralogues)
        .find(|row| row.mission == mission)
}
#[derive(serde::Deserialize)]struct Extra{locations:Vec<Location>}
pub fn locations(contract:&Contract)->Vec<Location>{
    if !contract.is_release_contract() { return Vec::new(); }
    let mut rows=crate::catalog().locations;
    for catalogue in [JSON, BRODIA_JSON, ELUSIA_JSON, SOLM_JSON, FIRENE_STAGE2_JSON,
        ELUSIA_STAGE2_JSON, LYTHOS_RETURN_JSON, GRADLON_JSON] {
        let mut data: Extra = serde_json::from_str(catalogue).expect("story location catalogue");
        data.locations.sort_by_key(|row| row.authored_order.unwrap_or(usize::MAX));
        rows.extend(data.locations);
    }
    rows.extend(recruitment_catalogue().locations.iter().cloned());
    rows.extend(emblem_catalogue().locations.iter().cloned());
    if contract.shopsanity() {
        rows.extend(crate::shops::catalogue().iter()
            .filter(|row| crate::mission::pre_goal_unlock(contract, row.story_clears))
            .map(|row| row.location.clone()));
    }
    if contract.divine_paralogues() {
        rows.extend(crate::dlc_routes::bracelets().iter()
            .filter(|(_, location)| location.mission != 0 || crate::mission::pre_goal_unlock(contract, 6))
            .map(|(_, location)| location.clone()));
    }
    if contract.fell_xenologue() { rows.extend_from_slice(crate::dlc_routes::xenologue_locations()); }
    rows.extend(crate::loot::catalogue().iter().filter(|row|
        row.selected(&contract.class_seed)
    ).map(|row| row.location.clone()));
    rows.retain(|row| row.mission == 0 || crate::mission::supported(contract, row.mission));
    rows
}
/// One read-only view of receipts applied to a particular native save.
pub struct MissionAccess<'a> {
    run: &'a Run,
    keys: RegionalReceipts,
    emblems: BTreeSet<String>,
    story_clears: std::cell::OnceCell<usize>,
}

impl<'a> MissionAccess<'a> {
    pub fn new(run: &'a Run, applied: &BTreeSet<usize>) -> Result<Self, &'static str> {
        run.validate()?;
        let mut keys = RegionalReceipts::default();
        let mut emblems: BTreeSet<_> = run.binding.contract.starting_emblems.iter().cloned().collect();
        for &index in applied {
            let item = run.items.get(index).ok_or("campaign_save_history_mismatch")?;
            match run.binding.contract.reward(item.item)? {
                crate::run::Reward::RegionalKey { id } => { keys.receive(index as u64, &id)?; }
                crate::run::Reward::Emblem { id } => { emblems.insert(id); }
                _ => {}
            }
        }
        Ok(Self { run, keys, emblems, story_clears: Default::default() })
    }

    pub fn run(&self) -> &'a Run { self.run }

    pub fn story_clears(&self) -> usize {
        *self.story_clears.get_or_init(|| self.run.distinct_story_clears())
    }

    pub fn story_access(&self, mission: u8) -> bool {
        (1..=25).contains(&mission) && self.keys.mission_unlocked(mission)
            && crate::mission::supported(&self.run.binding.contract, mission)
    }

    pub fn paralogue_access(&self, route: &Paralogue) -> Result<bool, &'static str> {
        let key_stage = crate::catalogue::catalogue().regional_keys.iter()
            .find(|key| key.id.eq_ignore_ascii_case(&route.region))
            .and_then(|key| route.key_copies.checked_sub(1).and_then(|stage| key.groups.get(stage)))
            .and_then(|missions| missions.first()).copied().ok_or("campaign_paralogue_key_invalid")?;
        Ok(self.keys.mission_unlocked(key_stage)
            && self.story_clears() >= route.story_clears
            && route.emblem.as_ref().is_none_or(|id| self.emblems.contains(id)))
    }

    pub fn final_progress(&self) -> Result<crate::goal::Progress, &'static str> {
        let goal = self.run.binding.contract.goal.ok_or("Chapter 26 requires a matching final-battle campaign")?;
        Ok(crate::goal::Progress { required: goal.story_threshold()?, current: self.story_clears() })
    }
}

pub fn regional_entitlement(run: &Run, applied: &BTreeSet<usize>, mission: u8) -> Result<bool, &'static str> {
    Ok(MissionAccess::new(run, applied)?.keys.mission_unlocked(mission))
}

pub fn access(run: &Run, applied: &BTreeSet<usize>, mission: u8) -> Result<bool, &'static str> {
    Ok((1..=25).contains(&mission) && MissionAccess::new(run, applied)?.story_access(mission))
}

/// Early Firene recruitment paralogues share the Chapter 4 key stage.
/// Readiness comes from base story checks and applied keys in the bound run.
pub fn recruitment_paralogue_access(
    run: &Run,
    applied: &BTreeSet<usize>,
    chapter_id: &str,
) -> Result<bool, &'static str> {
    let route = recruitment_catalogue().paralogues.iter().find(|row| row.chapter_id == chapter_id)
        .ok_or("campaign_recruitment_paralogue_unsupported")?;
    paralogue_access(run, applied, route)
}

pub fn paralogue_access(run: &Run, applied: &BTreeSet<usize>, route: &Paralogue) -> Result<bool, &'static str> {
    MissionAccess::new(run, applied)?.paralogue_access(route)
}

pub fn chapter4_authored_ally(mission:u8,force:i32,pid:&str)->bool{mission==4&&force==2&&matches!(pid,"PID_セリーヌ"|"PID_ルイ"|"PID_クロエ")}
