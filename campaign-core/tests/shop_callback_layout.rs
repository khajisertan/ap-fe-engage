use engage_ap_campaign_core::shops::{self, Stock};

fn stock() -> Vec<Stock> {
    serde_json::from_str::<serde_json::Value>(include_str!("../../worlds/fe_engage/shop_catalog.json"))
        .unwrap()["locations"].as_array().unwrap().iter()
        .map(|row| serde_json::from_value(row.clone()).unwrap()).collect()
}

#[test]
fn fixed_callbacks_reject_reordered_extra_and_retargeted_rows() {
    assert!(shops::validate_callback_layout(shops::catalogue()).is_ok());
    let mut rows = stock();
    rows.swap(0, 2);
    assert!(shops::validate_callback_layout(&rows).is_err());
    rows = stock();
    rows.push(stock().remove(0));
    assert!(shops::validate_callback_layout(&rows).is_err());
    rows = stock();
    rows[0].location.key = "shop.weapon.2".into();
    assert!(shops::validate_callback_layout(&rows).is_err());
}
