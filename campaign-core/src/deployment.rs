//! Explicit diagnostic squad, independent of persistent ownership/acquisition.
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub const ALEAR: &str = "PID_リュール";
pub const REPLACED: [&str; 3] = ["PID_ヴァンドレ", "PID_クラン", "PID_フラン"];

/// Save-local starting roster for one Classic attempt. Native rewind, saves and
/// Retry carry this alongside the corresponding mission reward attempt.
#[derive(Serialize, Deserialize)]
pub struct RetreatBaseline {
    pub binding: String,
    pub mission: u8,
    pub attempt: u64,
    pub living: BTreeSet<String>,
}

/// Common_E disables these permanent identities on all six Xenologue maps.
pub fn permanent_slot_eligible(mission: u8, pid: &str) -> bool {
    !crate::dlc_routes::is_xenologue(mission)
        || !matches!(pid, "PID_エル" | "PID_ラファール" | "PID_セレスティア" | "PID_グレゴリー" | "PID_マデリーン")
}

pub fn intended_size(mission: u8) -> Option<usize> {
    use std::collections::BTreeMap;
    use std::sync::OnceLock;
    static CAPACITIES: OnceLock<BTreeMap<u8, usize>> = OnceLock::new();
    CAPACITIES.get_or_init(|| serde_json::from_str(include_str!(
        "../../worlds/fe_engage/deployment_capacity.json"
    )).expect("invalid deployment capacities")).get(&mission).copied()
}

/// Count the full eligible roster, including benched units. The shared capacity
/// describes party slots. Arrivals outside those slots do not fill a prep slot.
/// Only confirmed, otherwise eligible, permanent casualties can earn a slot.
pub fn fabrication_count(
    backfill_enabled: bool,
    intended_size: usize,
    living_eligible: usize,
    eligible_casualties: usize,
) -> usize {
    if !backfill_enabled {
        return 0;
    }
    let roster_floor = intended_size.saturating_sub(2);
    eligible_casualties.min(roster_floor.saturating_sub(living_eligible))
}

#[cfg(test)]
mod fabrication_tests {
    use super::fabrication_count;

    #[test]
    fn chapter_five_with_seadalls_post_clear_roster() {
        // Alear, Saphir, Ivy, and Pandreo survive. Only Seadall was lost.
        assert_eq!(fabrication_count(true, 10, 4, 1), 1);
        assert_eq!(fabrication_count(false, 10, 4, 1), 0);
        assert_eq!(fabrication_count(true, 10, 4, 0), 0);
    }

    #[test]
    fn deaths_only_fill_a_shortfall_below_the_mission_floor() {
        assert_eq!(fabrication_count(true, 10, 8, 1), 0);
        assert_eq!(fabrication_count(true, 10, 7, 3), 1);
        assert_eq!(fabrication_count(true, 10, 4, 5), 4);
        assert_eq!(fabrication_count(true, 1, 0, 1), 0);
    }

    #[test]
    fn xenologue_restrictions_apply_to_living_units_and_casualties() {
        for mission in 122..=127 {
            assert!(super::permanent_slot_eligible(mission, super::ALEAR));
            for id in ["PID_エル", "PID_ラファール", "PID_セレスティア", "PID_グレゴリー", "PID_マデリーン"] {
                assert!(!super::permanent_slot_eligible(mission, id));
                assert!(super::permanent_slot_eligible(6, id));
            }
        }
    }

    #[test]
    fn chapter_six_thief_is_additional_to_the_ten_party_slots() {
        let intended = super::intended_size(6).unwrap();
        assert_eq!(intended, 10);
        assert_eq!(crate::guests::wave_capacity(6, 7), Some(1));
        assert_eq!(fabrication_count(true, intended, 7, 1), 1);
        assert_eq!(fabrication_count(true, intended, 8, 1), 0);
    }
}

/// Explicit PID selection requires Must/Fix; difficulty-only rows are filled
/// in roster order. Do not preserve an unexpected create/guest/sortie flag.
pub fn placement_flags(flags:i32)->Result<i32,&'static str>{
    if flags&!7!=0 || flags&7==0{return Err("campaign_squad_row_flags_invalid");}
    Ok(flags|0x100)
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Squad {
    pub schema: u8,
    pub binding: String,
    pub mission: u8,
    pub members: [String; 3],
}
impl Squad {
    pub fn parse(body: &str, binding: &str, owned: &BTreeSet<String>) -> Result<Self, &'static str> {
        let squad: Self = serde_json::from_str(body).map_err(|_| "campaign_squad_corrupt")?;
        if squad.schema != 1 || squad.binding != binding || squad.mission != 2 {
            return Err("campaign_squad_scope_mismatch");
        }
        let mut unique = BTreeSet::from([ALEAR.to_string()]);
        if !owned.contains(ALEAR) || squad.members.iter().any(|p|
            !owned.contains(p) || !unique.insert(p.clone()) ||
            !crate::catalogue::catalogue().playable().any(|c| c.id == *p)) {
            return Err("campaign_squad_members_invalid");
        }
        Ok(squad)
    }
    /// Authored NPC/enemy/reinforcement rows are never substituted.
    pub fn replacement(&self, mission: u8, force: i32, authored: &str) -> Option<&str> {
        if mission != 2 || self.mission != mission || force != 0 { return None; }
        if authored == ALEAR { return Some(ALEAR); }
        REPLACED.iter().position(|p| *p == authored).map(|i| self.members[i].as_str())
    }
}
