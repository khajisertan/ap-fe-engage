//! Versioned campaign authority. No SDK, sockets, filesystem or managed objects.
pub mod contract_digest;
pub mod capabilities;
pub mod catalogue;
pub mod fresh_start;
pub mod contract;
pub mod run;
pub mod hair;
pub mod personal_skills;
pub mod recruit_stats;
pub mod resources;
pub mod reward_policy;
pub mod diagnostics;
pub mod mission;
pub mod dlc_routes;
pub mod goal;
pub mod locations;
pub mod shops;
pub mod loot;
pub mod mission_rewards;
pub mod guests;
use serde::{Deserialize, Serialize};

pub const GAME: &str = "Fire Emblem Engage";
pub use contract_digest::{MAX_RECEIPTS,MAX_JOURNAL_BYTES};
pub const CATALOG_JSON: &str = include_str!("../../worlds/fe_engage/opening_catalog.json");
pub type Result<T> = std::result::Result<T, &'static str>;

#[derive(Clone, Debug, Deserialize)]
pub struct Catalog {
    pub game: String,
    pub items: Vec<Item>,
    pub locations: Vec<Location>,
}
#[derive(Clone, Debug, Deserialize)]
pub struct Item {
    pub code: i64,
    pub name: String,
    pub kind: String,
    pub native: String,
}
#[derive(Clone, Debug, Deserialize)]
pub struct Location {
    pub code: i64,
    pub key: String,
    pub mission: u8,
    pub name: String,
    pub(crate) authored_order: Option<usize>,
}
pub fn catalog() -> Catalog {
    let mut data: Catalog = serde_json::from_str(CATALOG_JSON).expect("bundled campaign catalog");
    data.locations.sort_by_key(|row| row.authored_order.unwrap_or(usize::MAX));
    data
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NetworkItem {
    pub item: i64,
    pub location: i64,
    pub player: u32,
    pub flags: u8,
}
pub mod deployment;

pub mod start_policy;
pub mod recovery;
