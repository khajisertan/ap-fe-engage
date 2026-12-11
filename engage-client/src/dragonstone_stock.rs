//! Extra ordinary armory stock. The game owns purchases, prices and remaining quantities.
use engage_ap_campaign_core::start_policy::shop_unlocked;

pub struct Stone {
    pub iid: &'static str,
    first: &'static str,
    restock_key: Option<&'static str>,
}

pub const STONES: [Stone; 5] = [
    Stone {
        iid: "IID_邪竜石",
        first: "M004",
        restock_key: None,
    },
    Stone {
        iid: "IID_邪竜石_騎馬特効",
        first: "M008",
        restock_key: Some("AP_FellSlayRestock"),
    },
    Stone {
        iid: "IID_邪竜石_飛行特効",
        first: "M008",
        restock_key: Some("AP_FellWeightRestock"),
    },
    Stone {
        iid: "IID_邪竜石_魔法攻撃",
        first: "M011",
        restock_key: Some("AP_FellMagicRestock"),
    },
    Stone {
        iid: "IID_真邪竜石",
        first: "M017",
        restock_key: Some("AP_FellRuinRestock"),
    },
];

pub trait Stock {
    fn read(&self, key: &str) -> Option<i32>;
    fn write(&mut self, key: &str, value: i32) -> bool;
}

pub fn available(fell_xenologue: bool, installed: bool) -> bool {
    fell_xenologue && installed
}

impl Stone {
    /// Zero is a sold-out item. Only a missing counter gets the initial copy.
    pub fn quantity(&self, save: &mut impl Stock, key: &str, clears: usize) -> Option<i32> {
        let unlocked = |condition| shop_unlocked(2, condition, clears);
        if !unlocked(self.first) {
            return None;
        }
        let current = save.read(key);
        let mut target = current.unwrap_or(1);
        if let Some(marker) = self.restock_key {
            if unlocked("M020") && target != -1 {
                // Record the absolute target before crediting it. Retrying a partial
                // update must never add a second copy or refill a later purchase.
                const DONE: i32 = 3;
                match save.read(marker) {
                    Some(DONE) => return current,
                    Some(pending @ 1..=2) => target = pending,
                    None => {
                        target = match target {
                            0 => 1,
                            1 | 2 => 2,
                            _ => return None,
                        };
                        if !save.write(marker, target) {
                            return None;
                        }
                    }
                    _ => return None,
                }
                if current != Some(target) && !save.write(key, target) {
                    return None;
                }
                return save.write(marker, DONE).then_some(target);
            }
        } else if unlocked("M014") {
            target = -1; // Native unlimited stock.
        }
        if current != Some(target) && !save.write(key, target) {
            return None;
        }
        Some(target)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[derive(Clone, Default)]
    struct Save {
        vars: HashMap<String, i32>,
        fail: Option<(String, i32)>,
    }

    impl Stock for Save {
        fn read(&self, key: &str) -> Option<i32> {
            self.vars.get(key).copied()
        }

        fn write(&mut self, key: &str, value: i32) -> bool {
            if self
                .fail
                .as_ref()
                .is_some_and(|(k, v)| k == key && *v == value)
            {
                return false;
            }
            self.vars.insert(key.into(), value);
            true
        }
    }

    fn visit(save: &mut Save, clears: usize) -> [i32; 5] {
        STONES
            .each_ref()
            .map(|s| s.quantity(save, s.iid, clears).unwrap_or(0))
    }

    #[test]
    fn requires_both_campaign_and_installed_content() {
        assert!(available(true, true));
        assert!(!available(true, false));
        assert!(!available(false, true));
        assert!(!available(false, false));
    }

    #[test]
    fn visiting_every_tier_or_first_visiting_late_gives_the_same_stock() {
        let mut save = Save::default();
        for (clears, expected) in [
            (0, [1, 0, 0, 0, 0]),
            (3, [1, 0, 0, 0, 0]),
            (4, [1, 1, 1, 0, 0]),
            (6, [1, 1, 1, 0, 0]),
            (7, [1, 1, 1, 1, 0]),
            (9, [1, 1, 1, 1, 0]),
            (10, [-1, 1, 1, 1, 0]),
            (12, [-1, 1, 1, 1, 0]),
            (13, [-1, 1, 1, 1, 1]),
            (15, [-1, 1, 1, 1, 1]),
            (16, [-1, 2, 2, 2, 2]),
            (26, [-1, 2, 2, 2, 2]),
        ] {
            assert_eq!(visit(&mut save, clears), expected);
            assert_eq!(visit(&mut Save::default(), clears), expected);
        }
    }

    #[test]
    fn sold_out_stock_stays_empty_until_the_next_shipment() {
        let mut save = Save::default();
        visit(&mut save, 7);
        for s in &STONES[..3] {
            save.write(s.iid, 0);
        }
        assert_eq!(visit(&mut save, 9), [0, 0, 0, 1, 0]);
        assert_eq!(visit(&mut save, 10), [-1, 0, 0, 1, 0]);
        assert_eq!(visit(&mut save, 16), [-1, 1, 1, 2, 2]);
        for s in &STONES[1..] {
            save.write(s.iid, 0);
        }
        let mut reloaded = save.clone();
        assert_eq!(visit(&mut reloaded, 16), [-1, 0, 0, 0, 0]);
        assert_eq!(visit(&mut reloaded, 26), [-1, 0, 0, 0, 0]);
        assert_eq!(visit(&mut Save::default(), 16), [-1, 2, 2, 2, 2]);
    }

    #[test]
    fn failed_restock_writes_can_retry_without_double_credit() {
        let s = &STONES[1];
        let marker = s.restock_key.unwrap();
        for (key, value) in [(marker, 1), (s.iid, 1), (marker, 3)] {
            let mut save = Save::default();
            save.write(s.iid, 0);
            save.fail = Some((key.into(), value));
            assert_eq!(s.quantity(&mut save, s.iid, 16), None);
            save.fail = None;
            assert_eq!(s.quantity(&mut save, s.iid, 16), Some(1));
            save.write(s.iid, 0);
            assert_eq!(s.quantity(&mut save, s.iid, 17), Some(0));
        }
    }
}
