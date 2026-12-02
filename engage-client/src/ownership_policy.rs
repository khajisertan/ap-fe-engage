//! Fixture policy only: no native objects, inferred ownership, or AP networking.
pub const CHARACTERS: [&str; 7] = [
    "PID_リュール",
    "PID_ヴァンドレ",
    "PID_クラン",
    "PID_フラン",
    "PID_アルフレッド",
    "PID_エーティエ",
    "PID_ブシュロン",
];
pub const MARTH: &str = "GID_マルス";
pub fn opening(mission: u8) -> bool {
    (1..=25).contains(&mission) || matches!(mission, 101 | 102)
}
pub fn party_character(pid: &str) -> bool {
    CHARACTERS.contains(&pid)
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placement {
    Native,
    Reuse,
    Suppress,
}
// Authored NPC role, not a party grant or an AP-owned character loan.
pub fn native_temporary_ally(mission: u8, pid: &str, target: i32, owned: bool) -> bool {
    mission == 1 && target == 2 && !owned && matches!(pid, "PID_クラン" | "PID_フラン")
}
pub fn placement(
    mission: u8,
    pid: &str,
    target: i32,
    owned: bool,
    original_found: bool,
) -> Placement {
    if !opening(mission)
        || !party_character(pid)
        || !matches!(target, 0 | 2)
        || native_temporary_ally(mission, pid, target, owned)
    {
        Placement::Native
    } else if owned && original_found {
        Placement::Reuse
    } else {
        // An absent original is not permission to recreate an owned character.
        Placement::Suppress
    }
}
pub fn check_allowed(mission: u8, key: &str) -> bool {
    match mission {
        1 => matches!(
            key,
            "opening.chapter1.recruit.vander" | "opening.chapter1.emblem.marth"
        ),
        2 => matches!(
            key,
            "opening.chapter2.recruit.clanne"
                | "opening.chapter2.recruit.framme"
                | "opening.chapter2.item.liberation"
        ),
        3 => matches!(
            key,
            "opening.chapter3.recruit.alfred"
                | "opening.chapter3.recruit.etie"
                | "opening.chapter3.recruit.boucheron"
        ),
        _ => false,
    }
}
pub fn initial_check(mission: u8, pid: &str) -> Option<&'static str> {
    match (mission, pid) {
        (1, "PID_ヴァンドレ") => Some("opening.chapter1.recruit.vander"),
        (2, "PID_クラン") => Some("opening.chapter2.recruit.clanne"),
        (2, "PID_フラン") => Some("opening.chapter2.recruit.framme"),
        _ => None,
    }
}
pub fn reuse(
    mission: u8,
    owned: bool,
    baseline: i32,
    actual: i32,
    force: i32,
    target: i32,
) -> bool {
    opening(mission)
        && owned
        && baseline >= 0
        && baseline == actual
        && matches!(force, 0 | 2 | 3)
        && matches!(target, 0 | 2)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn temporary_twins_keep_only_their_authored_npc_role() {
        for pid in ["PID_クラン", "PID_フラン"] {
            for mission in 1..=3 {
                for target in [0, 2] {
                    assert_eq!(
                        placement(mission, pid, target, false, false),
                        if mission == 1 && target == 2 {
                            Placement::Native
                        } else {
                            Placement::Suppress
                        }
                    );
                    assert_eq!(
                        placement(mission, pid, target, true, true),
                        Placement::Reuse
                    );
                    assert_eq!(
                        placement(mission, pid, target, true, false),
                        Placement::Suppress
                    );
                }
            }
        }
    }
    #[test]
    fn placement_never_grants_unowned_or_recreates_missing_originals() {
        for mission in 0..=26 {
            for target in 0..=7 {
                for owned in [false, true] {
                    for found in [false, true] {
                        let scoped = (1..=25).contains(&mission) && matches!(target, 0 | 2);
                        let got = placement(mission, CHARACTERS[1], target, owned, found);
                        if scoped {
                            assert_ne!(got, Placement::Native);
                            assert_eq!(got == Placement::Reuse, owned && found);
                        } else {
                            assert_eq!(got, Placement::Native);
                        }
                        assert_eq!(
                            placement(mission, "PID_M002_ルミエル", target, owned, found),
                            Placement::Native
                        );
                    }
                }
            }
        }
    }
    #[test]
    fn ownership_and_identity_required_and_enemy_placements_excluded() {
        for mission in 0..=26 {
            for owned in [false, true] {
                for force in 0..=7 {
                    for target in 0..=7 {
                        assert_eq!(
                            reuse(mission, owned, 3, 3, force, target),
                            (1..=25).contains(&mission)
                                && owned
                                && [0, 2, 3].contains(&force)
                                && [0, 2].contains(&target)
                        );
                    }
                }
            }
        }
        assert!(!reuse(1, true, 3, 20, 3, 2));
        assert!(!party_character("PID_M002_ルミエル"));
    }
    #[test]
    fn checks_are_acquisition_events_and_scoped_to_their_mission() {
        assert!(check_allowed(1, "opening.chapter1.emblem.marth"));
        assert!(!check_allowed(2, "opening.chapter1.emblem.marth"));
        assert!(!check_allowed(1, "G_Cleared_M001"));
        assert_eq!(
            initial_check(2, "PID_クラン"),
            Some("opening.chapter2.recruit.clanne")
        );
        assert_eq!(initial_check(3, "PID_クラン"), None);
    }
}
