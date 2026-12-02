use engage_ap_campaign_core::reward_policy::{CachePlan,CapacityNeed};
use std::collections::BTreeMap;

#[test]
fn capacity_audit_iron_sample_explains_exact_spending_needed(){
    let plan=CachePlan::for_code(6304003,25).unwrap();
    let balances=BTreeMap::from([("iron".into(),9900),("steel".into(),990),("silver".into(),234)]);
    let before=balances.clone();
    let needs=plan.capacity_needs(&balances,0).unwrap();
    assert_eq!(needs,vec![CapacityNeed::Resource{id:"iron".into(),quantity:550,available:99,spend:451}]);
    assert_eq!(needs[0].explanation(),"Spend at least 451 iron; this reward needs room for 550 (99 available).");
    assert_eq!(balances,before);
}

#[test]
fn mixed_reward_lists_all_blockers_and_refreshes_at_exact_fit(){
    let plan=CachePlan{clears:1,resources:vec![("gold".into(),500),("iron".into(),70)],equipment:vec![("a".into(),1),("b".into(),3)]};
    let mut balances=BTreeMap::from([("gold".into(),9_999_900),("iron".into(),9990)]);
    let needs=plan.capacity_needs(&balances,1).unwrap();
    assert_eq!(needs.len(),3);
    assert_eq!(needs[2],CapacityNeed::Convoy{quantity:4,available:1,free:3});
    balances.insert("gold".into(),9_999_499);balances.insert("iron".into(),9929);
    assert!(plan.capacity_needs(&balances,4).unwrap().is_empty());
    assert!(plan.check_capacity(&balances,4).is_ok());
}

#[test]
fn missing_or_invalid_snapshot_is_not_misrepresented_as_capacity(){
    let plan=CachePlan::for_code(6304001,1).unwrap();
    assert_eq!(plan.capacity_needs(&BTreeMap::new(),999),Err("campaign_resource_unavailable"));
    assert_eq!(plan.capacity_needs(&BTreeMap::from([("gold".into(),10_000_000)]),999),Err("campaign_resource_bounds_invalid"));
}

#[test]
fn supply_requirements_use_the_pinned_contents_and_sum_in_wide_arithmetic(){
    let early=CachePlan::for_code(6304004,1).unwrap();
    assert_eq!(early.capacity_needs(&BTreeMap::new(),3).unwrap(),vec![CapacityNeed::Convoy{quantity:4,available:3,free:1}]);
    let huge=CachePlan{clears:0,resources:vec![],equipment:vec![("a".into(),u32::MAX),("b".into(),u32::MAX)]};
    assert_eq!(huge.capacity_needs(&BTreeMap::new(),0).unwrap(),vec![CapacityNeed::Convoy{quantity:8_589_934_590,available:0,free:8_589_934_590}]);
}
