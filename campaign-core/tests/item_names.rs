use engage_ap_campaign_core::{catalogue, reward_policy};

#[test]
fn every_generated_equipment_reward_has_an_english_name() {
    for item in &catalogue::catalogue().equipment {
        if reward_policy::reward(item.code).is_err() { continue; }
        let name = catalogue::item_name(item.code).expect("generated equipment has an audited name");
        assert!(!name.is_empty());
        assert!(!name.starts_with("MIID_"));
    }
}

#[test]
fn internal_keys_are_resolved_to_their_localized_names() {
    for (code, expected) in [
        (6301089, "Elfire"), (6301115, "Illume"),
        (6301010, "Wo Dao"), (6301016, "Caladbolg"),
        (6301040, "Représailles"), (6301125, "Treat"),
        (6301202, "Second Seal"), (6300203, "Libération"),
        (6300007, "Céline"), (6300008, "Chloé"),
    ] {
        assert_eq!(catalogue::item_name(code), Some(expected));
    }
}
