use engage_ap_campaign_core::{reward_policy::CachePlan,contract::Contract,catalogue::ClassOptions};
use std::collections::BTreeMap;
fn contract()->Contract{Contract::current("policy-tests",ClassOptions::default()).unwrap()}
#[test]
fn all_progress_points_use_adopted_curves_and_supply_thresholds(){
 for c in 0..=25{
  assert_eq!(CachePlan::for_code(6304001,c).unwrap().resources,vec![("gold".into(),3000+200*c as u32)]);
  assert_eq!(CachePlan::for_code(6304002,c).unwrap().resources[0].1,500+100*c as u32);
  assert_eq!(CachePlan::for_code(6304003,c).unwrap().resources.iter().map(|(_,n)|*n).collect::<Vec<_>>(),vec![50+20*c as u32,5+2*c as u32,1+c as u32/2]);
  let expected = match c {
   0..=4 => [("IID_傷薬", 3), ("IID_スキルの書・守", 1)],
   5..=14 => [("IID_特効薬", 2), ("IID_スキルの書・破", 1)],
   _ => [("IID_特効薬", 3), ("IID_スキルの書・離", 1)],
  };
  assert_eq!(CachePlan::for_code(6304004,c).unwrap().equipment, expected.map(|(id, qty)| (id.to_owned(), qty)));
 }
 assert!(CachePlan::for_code(6304001,26).is_err());assert!(CachePlan::for_code(6302001,0).is_err());
}
#[test]
fn capacity_uses_every_component_accepts_exact_fit_and_never_clamps(){
 let p=CachePlan::for_code(6304003,25).unwrap();let mut balances=BTreeMap::new();for (id,n) in &p.resources{balances.insert(id.clone(),9999-n);}
 p.check_capacity(&balances,0).unwrap();*balances.get_mut("silver").unwrap()+=1;assert_eq!(p.check_capacity(&balances,0).unwrap_err(),"campaign_capacity_deferred");
 let p=CachePlan::for_code(6304004,15).unwrap();assert!(p.check_capacity(&BTreeMap::new(),3).is_err());p.check_capacity(&BTreeMap::new(),4).unwrap();
}
#[test]
fn explicit_contract_rejects_legacy_denominations_and_nonordinary_equipment(){
 let c=contract();c.validate().unwrap();for code in [6304001,6304002,6304003,6304004,6300113,6300203]{c.reward(code).unwrap();}
 for code in [6302001,6302002,6301483,6300201]{assert!(c.reward(code).is_err());}
 let mut incompatible=c.clone();incompatible.catalogue_sha256="mismatch".into();assert!(incompatible.validate().is_err());incompatible=c.clone();incompatible.contract_version=0;assert!(incompatible.validate().is_err());
}

#[test]
fn invalid_bindings_are_refused_and_pinned_supply_checks_contents() {
    use engage_ap_campaign_core::{run::{Binding, Run}, NetworkItem};
    use engage_ap_campaign_core::reward_policy::CLASS_CHANGE_SEALS;

    let make_run = |contract| {
        let mut run = Run::new(Binding { seed: "cache-policy".into(), team: 0, slot: 1, contract }).unwrap();
        run.receive(0, &[NetworkItem { item: 6304004, location: -1, player: 2, flags: 0 }]).unwrap();
        run
    };
    let mut original = contract();
    original.catalogue_sha256 = "0".repeat(64);
    assert_eq!(original.validate(), Err("campaign_version_unsupported"));

    let mut run = make_run(contract());
    assert_eq!(run.pin_cache(0).unwrap(), CachePlan::for_code(6304004, 0).unwrap());
    run.validate().unwrap();
    run.cache_plans.get_mut(&0).unwrap().equipment.push((CLASS_CHANGE_SEALS[1].into(), 1));
    assert_eq!(run.validate(), Err("campaign_cache_plan_invalid"));
}
