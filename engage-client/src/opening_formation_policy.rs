use std::collections::BTreeSet;

/// Preserve each starter's tile. Fill confirmed casualties in slot order,
/// using the same deterministic PID order as the reserve selector.
pub fn select(
    starters: &[String],
    casualties: &BTreeSet<String>,
    reserves: BTreeSet<String>,
) -> Option<[Option<String>; 4]> {
    let starters: &[String; 4] = starters.try_into().ok()?;
    if casualties.contains(&starters[0]) {
        return None;
    }
    let mut reserves = reserves.into_iter();
    Some(starters.each_ref().map(|starter| {
        if casualties.contains(starter) {
            reserves.next()
        } else {
            Some(starter.clone())
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_casualty_pattern_preserves_positions_with_zero_to_three_reserves() {
        let starters = ["Alear", "First", "Second", "Third"].map(String::from);
        for mask in 0..8 {
            let dead: BTreeSet<_> = (1..4)
                .filter(|slot| mask & (1 << (slot - 1)) != 0)
                .map(|slot| starters[slot].clone())
                .collect();
            for count in 0..=3 {
                let reserves: BTreeSet<_> = ["R3", "R2", "R1"][..count]
                    .iter().map(|id| id.to_string()).collect();
                let slots = select(&starters, &dead, reserves.clone()).unwrap();
                let mut expected_reserves = reserves.iter();
                for (starter, slot) in starters.iter().zip(&slots) {
                    let expected = if dead.contains(starter) {
                        expected_reserves.next()
                    } else {
                        Some(starter)
                    };
                    assert_eq!(slot.as_ref(), expected);
                }
            }
        }
    }
}
