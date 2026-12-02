//! Shared route metadata for the two independent Expansion Pass options.
use serde::Deserialize;
use std::sync::OnceLock;
use crate::{catalogue::Emblem, run::Run, Location};

const JSON: &str = include_str!("../../worlds/fe_engage/dlc_route_catalog.json");
const XENOLOGUE_LOCATIONS: &str = include_str!("../../worlds/fe_engage/xenologue_locations.json");
pub const FX3: u8 = 124;

pub fn fx3_location() -> &'static Location {
    xenologue_locations().iter().find(|location| location.mission == FX3)
        .expect("FX3 location")
}

pub fn xenologue_locations() -> &'static [Location] {
    static LOCATIONS: OnceLock<Vec<Location>> = OnceLock::new();
    LOCATIONS.get_or_init(|| {
        let mut locations: Vec<Location> = serde_json::from_str(XENOLOGUE_LOCATIONS).expect("Xenologue locations");
        // AP generation places FX3 first. Preserve the native catalogue's prior order.
        locations.rotate_left(1);
        locations
    })
}

pub fn is_xenologue(mission: u8) -> bool {
    matches!(mission, 122..=127)
}

pub fn is_divine(mission: u8) -> bool {
    matches!(mission, 116..=121)
}

pub fn divine_access(run: &Run, mission: u8) -> bool {
    run.binding.contract.divine_paralogues() && is_divine(mission)
        && route(mission).is_some_and(|route| run.distinct_story_clears() >= route.story_clears)
}

pub fn divine_intro_available(run: &Run) -> bool {
    let checked = |code| run.local_checks.contains(&code) || run.server_checks.contains(&code);
    run.binding.contract.divine_paralogues()
        && crate::mission::pre_goal_unlock(&run.binding.contract, 6)
        && run.binding.contract.locations().iter().any(|location| {
            location.mission == 6 && location.key.ends_with(".clear") && checked(location.code)
        })
        && bracelets().iter().any(|(_, location)| location.mission == 0 && !checked(location.code))
}

pub fn xenologue_access(run: &Run, mission: u8) -> bool {
    run.binding.contract.supports_xenologue(mission)
        && route(mission).is_some_and(|route| run.distinct_story_clears() >= route.story_clears)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    Divine,
    Xenologue,
}

#[derive(Debug, Deserialize)]
pub struct Route {
    pub mission: u8,
    pub chapter_id: String,
    pub name: String,
    pub story_clears: usize,
    pub recommended_level: u8,
    pub hold_level: u8,
}

#[derive(Debug, Deserialize)]
struct Catalogue {
    divine: Vec<Route>,
    xenologue: Vec<Route>,
}

#[derive(Deserialize)]
struct BraceletRow {
    name: String,
    emblem: String,
    forms: Vec<String>,
    item_code: i64,
    location_code: i64,
    acquisition_key: String,
    #[serde(default)]
    mission: u8,
}

pub fn bracelets() -> &'static [(Emblem, Location)] {
    #[derive(Deserialize)]
    struct Rows { divine: Vec<BraceletRow>, divine_intro: BraceletRow }
    static BRACELETS: OnceLock<Vec<(Emblem, Location)>> = OnceLock::new();
    BRACELETS.get_or_init(|| {
        let rows: Rows = serde_json::from_str(JSON).expect("DLC bracelet catalogue");
        rows.divine.into_iter().chain([rows.divine_intro]).map(|row| {
            let location = Location {
                authored_order: None,
                code: row.location_code, key: row.acquisition_key, mission: row.mission,
                name: format!("Divine Bracelet - {}", row.name),
            };
            let emblem = Emblem {
                id: row.emblem, name: row.name, code: row.item_code, forms: row.forms,
                linked_person: None, adapter: "dlc-god-pool".into(),
            };
            (emblem, location)
        }).collect()
    })
}

pub fn routes(kind: Kind) -> &'static [Route] {
    static CATALOGUE: OnceLock<Catalogue> = OnceLock::new();
    let catalogue = CATALOGUE.get_or_init(|| serde_json::from_str(JSON).expect("DLC route catalogue"));
    match kind {
        Kind::Divine => &catalogue.divine,
        Kind::Xenologue => &catalogue.xenologue,
    }
}

pub fn route(mission: u8) -> Option<&'static Route> {
    let kind = match mission {
        116..=121 => Kind::Divine,
        122..=127 => Kind::Xenologue,
        _ => return None,
    };
    routes(kind).iter().find(|route| route.mission == mission)
}
