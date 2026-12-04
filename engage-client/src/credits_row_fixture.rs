use super::{Card, PlacedCard};

pub(super) fn cards(count: i32) -> Vec<PlacedCard> {
    [(0, "AP Test 1 - Opening"), (count / 2, "AP Test 2 - Midpoint"),
     (count, "AP Test 3 - Finale")].into_iter()
        .map(|(gap, title)| PlacedCard { gap, card: Card::Test(title) }).collect()
}
