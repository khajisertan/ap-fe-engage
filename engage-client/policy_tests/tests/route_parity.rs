#![cfg(feature = "campaign")]

use engage_ap_campaign_core::{dlc_routes::{self, Kind}, loot, mission};
use engage_client_policy_tests::routing_policy as policy;
use std::collections::BTreeSet;

fn authored_routes() -> BTreeSet<u8> {
    let mut routes: BTreeSet<_> = (1..=26).collect();
    for text in [
        include_str!("../../../worlds/fe_engage/recruitment_paralogue_catalog.json"),
        include_str!("../../../worlds/fe_engage/emblem_paralogue_catalog.json"),
    ] {
        let data: serde_json::Value = serde_json::from_str(text).unwrap();
        routes.extend(data["paralogues"].as_array().unwrap().iter()
            .map(|row| u8::try_from(row["mission"].as_u64().unwrap()).unwrap()));
    }
    for kind in [Kind::Divine, Kind::Xenologue] {
        routes.extend(dlc_routes::routes(kind).iter().map(|route| route.mission));
    }
    routes
}

#[test]
fn authored_routes_have_matching_launch_exit_and_death_link_boundary() {
    let routes = authored_routes();
    let depart_routes: BTreeSet<_> = engage_client_policy_tests::depart_policy::GROUPS.iter()
        .flat_map(|(_, missions)| missions.iter().copied()).collect();
    assert_eq!(depart_routes, routes);
    assert!(include_str!("../../src/depart_menu.rs").contains("crate::routing::launch_menu(id,row)"));
    for mission in 0..=u8::MAX {
        let supported = routes.contains(&mission);
        assert_eq!(policy::supported_battle(mission), supported, "mission {mission}");
        assert_eq!(policy::expanded_launch_allowed(mission, 4, 0, false), supported);
        assert!(!policy::expanded_launch_allowed(mission, 3, 0, false));
        assert!(!policy::expanded_launch_allowed(mission, 4, 1, false));
        assert!(!policy::expanded_launch_allowed(mission, 4, 0, true));
        if supported {
            assert_eq!(policy::chapter_id(mission), mission::chapter_id(mission));
        }
    }
    // These are the native bridge callers. A range copied back into either
    // bridge would bypass the catalog-derived route boundary above.
    for bridge in [
        include_str!("../../src/death_link.rs"),
        include_str!("../../src/mission_exit.rs"),
    ] {
        assert!(bridge.contains("!crate::routing_policy::supported_battle(mission)"));
    }
}

#[test]
fn carried_loot_boundary_covers_drops_and_stolen_chests_without_extra_routes() {
    let routes = authored_routes();
    let expected: BTreeSet<_> = loot::catalogue().iter().filter(|row| {
        row.kind == loot::Kind::Drop
            || std::iter::once(&row.source).chain(&row.alternate_sources)
                .any(|source| source.recovery_pid.is_some())
    }).map(|row| row.location.mission).collect();
    assert!(expected.is_subset(&routes));
    for mission in 0..=u8::MAX {
        assert_eq!(policy::carried_loot_supported(mission), expected.contains(&mission));
    }
    assert!(include_str!("../../src/loot_checks.rs")
        .contains("!crate::routing_policy::carried_loot_supported(mission)"));
}

#[test]
fn side_routes_use_authored_chapter_ids_and_completed_return_paths() {
    for mission in authored_routes().into_iter().filter(|mission| *mission >= 101) {
        let cid = policy::chapter_id(mission);
        assert!(!cid.starts_with("CID_M"), "side route {mission} uses story fallback");
        if dlc_routes::is_xenologue(mission) {
            #[cfg(feature = "mission-runtime")]
            {
                assert!(policy::xenologue_return_allowed(mission, &cid, true, false, 8, 1));
                assert!(!policy::xenologue_return_allowed(mission, &cid, true, true, 8, 1));
                assert!(!policy::xenologue_return_allowed(mission, &cid, false, false, 8, 1));
            }
        } else {
            assert!(policy::direct_clear_exit(mission, &cid, true, 8));
            assert!(!policy::direct_clear_exit(mission, &cid, false, 8));
            assert!(!policy::direct_clear_exit(mission, "CID_M001", true, 8));
        }
    }
}
