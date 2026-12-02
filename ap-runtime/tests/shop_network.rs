use engage_ap_campaign_core::{
    catalogue::ClassOptions,
    run::Contract,
    goal::Goal,
    shops,
    start_policy,
};
use engage_ap_runtime::general_network as net;
use serde_json::json;
use std::fs;

#[test]
fn shop_commit_requires_matching_campaign_and_exhausts_stock_run_wide() {
    let root = std::env::temp_dir().join(format!("engage-shop-test-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    std::env::set_var("ENGAGE_DIAGNOSTIC_DIR", &root);
    fs::write(root.join("runtime.enabled"), "engage-ap-campaign\n").unwrap();

    let options = ClassOptions::default();
    let seed = "shop-network";
    let starters = start_policy::generate(seed, options).unwrap();
    let contract = engage_ap_campaign_core::run::Contract{contract_version:27,catalogue_version: 2,catalogue_sha256: engage_ap_campaign_core::contract_digest::current(),scope: "campaign-shopsanity".into(),stat_policy: "personal-class-rounded-v1".into(),randomize_dlc_classes: false,goal: Some(Goal::StoryClears { required: 20 }),..engage_ap_campaign_core::run::Contract::current(&(seed),options).unwrap()};
    net::connected(seed, &json!({
        "team": 0, "slot": 1, "slot_data": contract, "checked_locations": [], "players": []
    })).unwrap();
    let binding = net::snapshot().unwrap().unwrap().binding;
    let first = &shops::catalogue()[0];
    let code = first.location.code;
    assert!(net::record_check(&binding, 0, &first.location.key).is_err());
    assert!(net::record_shop_purchase(&binding, 6310101).is_err());
    assert!(net::record_shop_purchase(&binding, -1).is_err());
    let mut wrong = binding.clone();
    wrong.slot = 2;
    assert!(net::record_shop_purchase(&wrong, code).is_err());
    assert!(net::pending_checks().unwrap().is_empty());

    assert!(net::record_shop_purchase(&binding, code).unwrap());
    assert!(!net::record_shop_purchase(&binding, code).unwrap());
    assert_eq!(net::pending_checks().unwrap(), vec![code]);
    net::confirm(&json!({"checked_locations": [code]})).unwrap();
    assert!(!net::record_shop_purchase(&binding, code).unwrap());
    assert!(net::pending_checks().unwrap().is_empty());
    let run = net::snapshot().unwrap().unwrap();
    assert_eq!(run.distinct_story_clears(), 0);
    assert_eq!(first.availability(&run), Some(shops::Availability::SoldOut));
    assert_eq!(run.shop_purchases.get(&code), Some(&500));

    let mut checked: Vec<_> = run.binding.contract.locations().iter()
        .filter(|loc| (1..=25).contains(&loc.mission) && loc.key.ends_with(".clear"))
        .take(13).map(|loc| loc.code).collect();
    let price_code = shops::catalogue().iter().find(|stock| stock.price == 2000).unwrap().location.code;
    let remote_code = shops::catalogue()[1].location.code;
    checked.push(remote_code);
    net::confirm(&json!({ "checked_locations": checked })).unwrap();
    let pre_purchase = net::snapshot().unwrap().unwrap();
    let mut post_purchase = shops::Account::load(None, &pre_purchase).unwrap();
    assert!(post_purchase.stage_settlement(&pre_purchase, 500).unwrap());
    assert_eq!(post_purchase.resolve_pending(&pre_purchase, 500), Ok(Some(0)));
    let saved = serde_json::to_string(&post_purchase).unwrap();

    // A failed debit without a committed purchase restores the before balance.
    let debit = shops::Debit { code: price_code, before: 2500, after: 500 };
    post_purchase.stage_purchase(debit).unwrap();
    let staged = serde_json::to_string(&post_purchase).unwrap();
    let mut interrupted = shops::Account::load(Some(&staged), &pre_purchase).unwrap();
    assert_eq!(interrupted.resolve_pending(&pre_purchase, 500), Ok(Some(2500)));
    assert!(net::record_shop_purchase(&binding, price_code).unwrap());
    let run = net::snapshot().unwrap().unwrap();
    assert_eq!(run.shop_purchases.get(&price_code), Some(&2000));
    assert!(!run.shop_purchases.contains_key(&remote_code));
    assert_eq!(post_purchase.resolve_pending(&run, 500), Ok(Some(500)));
    assert_eq!(post_purchase.outstanding(&run), 0);
    assert_eq!(post_purchase.stage_settlement(&run, 500), Ok(false));

    // Reload the earlier save. Recover from a failure after debiting but
    // before acknowledging the partial payment, then settle from later income.
    let mut old = shops::Account::load(Some(&saved), &run).unwrap();
    assert_eq!(old.outstanding(&run), 2000);
    assert_eq!(old.stage_settlement(&run, 500), Ok(true));
    let staged = serde_json::to_string(&old).unwrap();
    let mut old = shops::Account::load(Some(&staged), &run).unwrap();
    assert_eq!(old.resolve_pending(&run, 0), Ok(Some(0)));
    assert_eq!(old.outstanding(&run), 1500);
    let partial = serde_json::to_string(&old).unwrap();
    let mut reloaded = shops::Account::load(Some(&partial), &run).unwrap();
    assert_eq!(reloaded.stage_settlement(&run, 0), Ok(false));
    assert_eq!(reloaded.stage_settlement(&run, 1800), Ok(true));
    assert_eq!(reloaded.resolve_pending(&run, 1800), Ok(Some(300)));
    assert_eq!(reloaded.outstanding(&run), 0);
    let settled = serde_json::to_string(&reloaded).unwrap();
    assert_eq!(shops::Account::load(Some(&settled), &run).unwrap().stage_settlement(&run, 300), Ok(false));
    fs::remove_dir_all(root).unwrap();
}
