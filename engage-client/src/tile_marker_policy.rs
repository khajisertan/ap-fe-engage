use engage_ap_campaign_core::{
    run::Contract,
    loot::{catalogue, Kind},
};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Tile {
    pub kind: Kind,
    pub x: i32,
    pub z: i32,
}

pub fn available(
    contract: &Contract, mission: u8, local: &BTreeSet<i64>, server: &BTreeSet<i64>, pending: &BTreeSet<i64>,
) -> Vec<Tile> {
    let enabled = contract.locations();
    catalogue().iter().filter(|row| {
        row.location.mission == mission
            && !local.contains(&row.location.code) && !server.contains(&row.location.code) && !pending.contains(&row.location.code)
            && enabled.iter().any(|loc| loc.code == row.location.code && loc.key == row.location.key)
    }).filter_map(|row| match row.kind {
        Kind::Village | Kind::Chest => Some(Tile { kind: row.kind, x: row.source.x, z: row.source.z }),
        Kind::Drop => row.ambush_house.map(|(x, z)| Tile { kind: Kind::Village, x, z }),
        Kind::Rescue => None,
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_unclaimed_enabled_tiles_in_this_mission() {
        let contract = Contract::current("markers", Default::default()).unwrap();
        for (mission, kind) in [(4, Kind::Village), (5, Kind::Chest)] {
            let rows: Vec<_> = catalogue().iter().filter(|r| r.location.mission == mission && r.kind == kind).collect();
            assert_eq!(rows.len(), 2);
            let first = rows[0];
            let codes = BTreeSet::from([first.location.code]);
            let empty = BTreeSet::new();
            let other = rows[1];
            let remaining = vec![Tile { kind, x: other.source.x, z: other.source.z }];
            assert_eq!(available(&contract, mission, &empty, &empty, &empty).len(), 2);
            assert_eq!(available(&contract, mission, &codes, &empty, &empty), remaining);
            assert_eq!(available(&contract, mission, &empty, &codes, &empty), remaining);
            assert_eq!(available(&contract, mission, &empty, &empty, &codes), remaining);
            assert_eq!(available(&contract, mission, &codes, &codes, &codes), remaining);
        }
        let empty = BTreeSet::new();
        let all = catalogue().iter().map(|row| row.location.code).collect();
        assert!(available(&contract, 5, &all, &empty, &empty).is_empty());
        assert_eq!(available(&contract, 13, &empty, &empty, &empty).iter().filter(|t| t.kind == Kind::Village).count(), 2);
        let warrior = Tile { kind: Kind::Village, x: 10, z: 6 };
        let berserker = Tile { kind: Kind::Village, x: 15, z: 20 };
        assert_eq!(available(&contract, 19, &empty, &empty, &empty), [warrior, berserker]);
        assert_eq!(available(&contract, 19, &[6310260].into(), &empty, &empty), [berserker]);
        assert_eq!(available(&contract, 19, &empty, &empty, &[6310261].into()), [warrior]);
    }
}
