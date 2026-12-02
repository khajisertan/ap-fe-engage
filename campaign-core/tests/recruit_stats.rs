use engage_ap_campaign_core::{catalogue::{self,ClassOptions},recruit_stats::capabilities};
#[test]
fn authored_join_inventory_requires_exact_membership_and_multiplicity() {
    use engage_ap_campaign_core::recruit_stats::validate_authored_inventory as check;
    let kit=vec!["sword".into(),"steel".into(),"vulnerary".into()];
    assert!(check(&kit,&kit).is_ok());
    assert!(check(&["steel".into(),"vulnerary".into(),"sword".into()],&kit).is_ok());
    assert!(check(&[],&[]).is_ok());assert!(check(&[],&kit).is_err());
    assert!(check(&["other".into()],&kit).is_err());
    assert!(check(&["sword".into(),"sword".into(),"vulnerary".into()],&kit).is_err());
}
#[test]
fn joining_stats_use_personal_and_class_growth_once_with_native_rounding() {
    let pid=&catalogue::catalogue().characters[2].id;
    let first=catalogue::plan("stats",0,pid,ClassOptions::default(),&[]).unwrap();
    let offset=[5;11];assert_eq!(capabilities(&first,offset,[50;11],[10;11],[20;11]).unwrap(),offset);
    let later=catalogue::plan("stats",0,pid,ClassOptions::default(),&[1,2,3]).unwrap();
    assert_eq!(capabilities(&later,offset,[50;11],[10;11],[20;11]).unwrap(),[9;11]);
}
#[test]
fn promotion_splits_base_and_promoted_growth_and_special_classes_keep_one_scale() {
    let c=catalogue::catalogue();let pid=&c.characters.iter().find(|p|p.name=="Vander").unwrap().id;
    let p=catalogue::plan("stats",0,pid,ClassOptions::default(),&(1..=10).collect::<Vec<_>>()).unwrap();
    assert_eq!(p.effective_level,21);
    assert_eq!(capabilities(&p,[5;11],[50;11],[10;11],[20;11]).unwrap(),[17;11]);
    let pid=&c.characters.iter().find(|p|p.name=="Seadall").unwrap().id;
    let p=catalogue::plan("stats",0,pid,ClassOptions::default(),&(1..=25).collect::<Vec<_>>()).unwrap();
    assert_eq!(p.internal_level,0);
    assert_eq!(capabilities(&p,[5;11],[50;11],[10;11],[100;11]).unwrap(),[28;11]);
}
#[test]
fn native_signed_capability_bounds_and_bad_inputs_are_explicit() {
    let p=catalogue::plan("stats",0,&catalogue::catalogue().characters[2].id,ClassOptions::default(),&[]).unwrap();
    let result=capabilities(&p,[-127;11],[0;11],[0;11],[0;11]).unwrap();assert_eq!(result[0],1);assert_eq!(result[1],0);
    assert!(capabilities(&p,[128;11],[50;11],[0;11],[0;11]).is_err());
}
#[test]
fn joining_sp_uses_pinned_progress_and_preserves_higher_native_sp() {
    use engage_ap_campaign_core::{catalogue, recruit_stats::joining_skill_points};
    for (clears, expected) in [(0, 300), (4, 700), (8, 1_100), (14, 1_700), (15, 1_800), (17, 2_000), (25, 2_000)] {
        let plan = catalogue::plan(
            "recruit-sp", 0, "PID_アイビー", Default::default(), &(1..=clears).collect::<Vec<_>>(),
        ).unwrap();
        assert_eq!(joining_skill_points(&plan, 0), expected);
        assert_eq!(joining_skill_points(&plan, 2_400), 2_400);
    }
}
