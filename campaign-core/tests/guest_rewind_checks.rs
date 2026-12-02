use engage_ap_campaign_core::{run::{Binding, Contract}, mission::Context};
#[path = "../../engage-client/src/rewind_mission_checks.rs"]
mod rewind_mission_checks;

#[test]
fn only_uncommitted_checks_from_the_rewound_mission_can_disappear() {
    let binding = Binding {
        seed: "rewind".into(), team: 0, slot: 1,
        contract: Contract::current("rewind", Default::default()).unwrap(),
    };
    let mut latest = Context::start(binding.key(), &binding.contract, 3).unwrap();
    let recruits: Vec<_> = binding.contract.locations().into_iter()
        .filter(|l| l.mission == 3 && l.key.contains(".recruit.")).collect();
    assert_eq!(recruits.len(), 3);
    for loc in &recruits { latest.stage(&binding.contract, 3, &loc.key).unwrap(); }
    let check = |a: &Context, b: &Context| rewind_mission_checks::removed_checks(
        &a.encode().unwrap(), &b.encode().unwrap(), &binding, 3);
    let mut selected = latest.clone();
    selected.pending_checks.clear();
    assert_eq!(check(&latest, &selected), Ok(3));
    selected.stage(&binding.contract, 3, &recruits[0].key).unwrap();
    assert_eq!(check(&latest, &selected), Ok(2));
    assert_eq!(check(&latest, &latest), Ok(0));
    assert!(check(&selected, &latest).is_err());
    let mut invalid = latest.clone();
    invalid.pending_checks.insert(-1);
    assert!(check(&invalid, &selected).is_err());
    for (field, value) in [("mission", serde_json::json!(2)), ("binding", serde_json::json!("other")),
        ("completed", serde_json::json!(true)), ("schema", serde_json::json!(2))] {
        let mut changed = serde_json::to_value(&selected).unwrap();
        changed[field] = value;
        assert!(check(&latest, &serde_json::from_value(changed).unwrap()).is_err());
    }
}
