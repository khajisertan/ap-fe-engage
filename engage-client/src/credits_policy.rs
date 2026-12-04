use std::collections::{BTreeMap, BTreeSet};

pub fn add_join(joins: &mut Vec<(usize, i32)>, receipt: usize, gap: i32) -> bool {
    if joins.iter().any(|&(recorded, _)| recorded == receipt) {
        return false;
    }
    joins.push((receipt, gap));
    true
}

pub fn is_check(slot: u32, location: i64) -> bool {
    slot != 0 && !matches!(location, -1 | -2)
}

// Keep native record indices, including battles with no named MVP.
pub fn mvp_wins(records: &[(String, String)], gap: usize, pid: &str) -> Option<(usize, String)> {
    let mut wins = records.iter().skip(gap).filter(|(winner, _)| winner == pid);
    let (_, first) = wins.next()?;
    Some((1 + wins.count(), first.clone()))
}

pub fn mvp_label(wins: usize, cid: &str) -> String {
    if wins > 1 { return format!("Battle MVP x{wins}"); }
    if let Some(number) = cid.strip_prefix("CID_M").and_then(|s| s.parse::<u32>().ok()) {
        return format!("Chapter {number} MVP");
    }
    "Battle MVP".into()
}

pub fn check_counts(sources: impl Iterator<Item = (u32, i64)>) -> BTreeMap<u32, usize> {
    let mut checks = BTreeMap::<u32, BTreeSet<i64>>::new();
    for (slot, location) in sources {
        // Archipelago reserves -1 for the cheat console and -2 for the server.
        if is_check(slot, location) {
            checks.entry(slot).or_default().insert(location);
        }
    }
    checks.into_iter().map(|(slot, locations)| (slot, locations.len())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_battles_after_arrival_credit_the_recruit() {
        let records = [("Yunaka", "CID_M001"), ("Alear", "CID_M003"), ("Yunaka", "CID_M026")]
            .map(|(pid, cid)| (pid.to_owned(), cid.to_owned()));
        let (wins, cid) = mvp_wins(&records, 1, "Yunaka").unwrap();
        assert_eq!(mvp_label(wins, &cid), "Chapter 26 MVP");
        assert_eq!(mvp_wins(&records, 2, "Alear"), None);
        assert_eq!(mvp_label(mvp_wins(&records, 0, "Yunaka").unwrap().0, ""), "Battle MVP x2");
    }

    #[test]
    fn join_order_is_delivery_order_even_with_deferred_receipts() {
        let mut joins = vec![];
        assert!(add_join(&mut joins, 7, 0));
        assert!(add_join(&mut joins, 12, 2));
        assert!(add_join(&mut joins, 9, 2));
        assert!(!add_join(&mut joins, 7, 4));
        assert_eq!(joins, [(7, 0), (12, 2), (9, 2)]);
    }

    #[test]
    fn counts_distinct_locations_within_each_world_and_omits_special_deliveries() {
        let receipts = [(1, 55), (1, 55), (2, 55), (2, 0), (2, -3),
                        (1, -2), (2, -1), (0, 99), (3, -2)];
        assert_eq!(check_counts(receipts.into_iter()), BTreeMap::from([(1, 1), (2, 3)]));
    }
}
