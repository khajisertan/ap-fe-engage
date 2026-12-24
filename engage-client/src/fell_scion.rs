pub const JOB: &str = "JID_AP_FellScion";

const CHILD: &str = "JID_邪竜ノ娘";

/// For the Scion row only, admit the current line to the menu and personal
/// class check. Leave other jobs to the game and all seal checks to CCCheck.
pub fn native_line_access(current: &str) -> Option<bool> {
    matches!(current, CHILD | JOB).then_some(true)
}

/// Only entry into Fell Scion adds a requirement to the native class check.
/// None leaves both the native decision and the displayed level untouched.
pub fn promotion_requirement(current: &str, level: i32, master_seal: bool) -> Option<bool> {
    match current {
        JOB => None,
        CHILD => Some(level >= 25 && master_seal),
        _ => Some(false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_pool_recognizes_the_current_line_for_promotion_and_reset() {
        assert_eq!(native_line_access("JID_邪竜ノ娘"), Some(true));
        assert_eq!(native_line_access(JOB), Some(true));
        assert_eq!(native_line_access("JID_裏邪竜ノ娘"), None);
        assert_eq!(native_line_access("JID_ブレイブヒーロー"), None);
    }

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
