use engage_ap_campaign_core::loot::catalogue;

#[test]
fn hector_carriers_match_room_generation_across_seed_changes() {
    for (seed, expected) in [("hector-a", [6315681, 6315684, 6315685]), ("hector-b", [6315682, 6315683, 6315684]), ("hector-a", [6315681, 6315684, 6315685])] {
        let selected: Vec<_> = catalogue().iter()
            .filter(|row| row.location.mission == 117 && row.selected(seed))
            .map(|row| row.location.code).filter(|code| *code >= 6315000).collect();
        assert_eq!(selected, expected);
    }
}
