//! Physical slots in Alear's inventory at a Time Crystal preview boundary.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Other,
    Stock,
    Loan { flags: i32, equipped: bool },
}

// Preflight every destination before writing any tags. A loan may have
// already reappeared in another reserve slot during the preview. Never move
// carried items or treat a matching item ID as evidence of a loan.
pub fn changes(before: [Slot; 8], current: [Slot; 8]) -> Result<[Option<Slot>; 8], &'static str> {
    let mut changes = [None; 8];
    for (pos, (target, actual)) in before.into_iter().zip(current).enumerate() {
        if target == actual { continue; }
        match (target, actual) {
            (Slot::Other, _) | (_, Slot::Other) => {
                return Err("EngageLink reserve slots changed during rewind cancellation");
            }
            _ => changes[pos] = Some(target),
        }
    }
    Ok(changes)
}

#[cfg(test)]
mod tests {
    use super::{changes, Slot::*};

    #[test]
    fn cancelled_preview_uses_the_previews_slot_even_if_an_earlier_slot_is_free() {
        let loan = Loan { flags: 1, equipped: false };
        let before = [Other, Stock, Stock, Other, loan, Other, Other, Other];
        let mut now = before;
        now[4] = Stock;
        let plan = changes(before, now).unwrap();
        assert_eq!(plan[4], Some(loan));
        assert_eq!(plan.iter().flatten().count(), 1);
        now[1] = loan;
        assert_eq!(changes(before, now).unwrap()[1], Some(Stock));
        assert_eq!(changes(before, before).unwrap(), [None; 8]);
    }

    #[test]
    fn distinct_loan_tags_and_equipped_state_survive_reordering() {
        let first = Loan { flags: 21, equipped: false };
        let fifth = Loan { flags: 45, equipped: true };
        let before = [fifth, Other, first, Other, Stock, Other, Other, Other];
        let mut now = before;
        now.swap(0, 2);
        let plan = changes(before, now).unwrap();
        assert_eq!(plan[0], Some(fifth));
        assert_eq!(plan[2], Some(first));
        now = before;
        now[0] = Loan { flags: 45, equipped: false };
        assert_eq!(changes(before, now).unwrap()[0], Some(fifth));
    }

    #[test]
    fn cannot_overwrite_a_carried_item_or_manufacture_a_reserve_slot() {
        let mut before = [Other; 8];
        before[1] = Loan { flags: 1, equipped: false };
        before[4] = Stock;
        let mut now = before;
        now[1] = Stock;
        now[4] = Other;
        assert!(changes(before, now).is_err());
        assert!(changes(now, before).is_err());
        now[1] = Other;
        assert!(changes(before, now).is_err());
    }
}
