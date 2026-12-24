pub const JOB: &str = "JID_AP_FellScion";

/// Only entry into Fell Scion adds a requirement to the native class check.
/// None leaves both the native decision and the displayed level untouched.
pub fn promotion_requirement(current: &str, level: i32, master_seal: bool) -> Option<bool> {
    match current {
        JOB => None,
        "JID_邪竜ノ娘" => Some(level >= 25 && master_seal),
        _ => Some(false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_class_reset_defers_to_native_level_and_seal_checks() {
        for level in [1, 19, 20] {
            assert_eq!(promotion_requirement(JOB, level, false), None);
        }
    }

    #[test]
    fn entering_requires_level_25_fell_child_and_master_seal() {
        let child = "JID_邪竜ノ娘";
        assert_eq!(promotion_requirement(child, 24, true), Some(false));
        assert_eq!(promotion_requirement(child, 25, true), Some(true));
        assert_eq!(promotion_requirement(child, 40, true), Some(true));
        assert_eq!(promotion_requirement(child, 25, false), Some(false));
        assert_eq!(promotion_requirement("JID_ブレイブヒーロー", 20, false), Some(false));
        assert_eq!(promotion_requirement("JID_裏邪竜ノ娘", 25, true), Some(false));
    }
}
