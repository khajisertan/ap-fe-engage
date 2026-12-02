use engage_ap_campaign_core::catalogue::{catalogue, reclass_bit, Eligibility};

fn has(mask:u64, id:&str)->bool { mask & reclass_bit(id).unwrap() != 0 }

#[test]
fn zero_extra_preserves_only_the_seeded_branch() {
    let mask=Eligibility::Restricted(0).mask("test","Veyle","JID_アクスファイター",2,false).unwrap().unwrap();
    assert_eq!(mask.count_ones(),3);
    for id in ["JID_アクスファイター","JID_ベルセルク","JID_ウォーリアー"] { assert!(has(mask,id)); }
}

#[test]
fn draws_are_distinct_stable_and_gender_compatible() {
    let roll=|n,gender| Eligibility::Restricted(n).mask("seed","avatar","JID_ソードファイター",gender,true).unwrap().unwrap();
    for gender in [1,2] {
        let mask=roll(5,gender);
        assert_eq!(mask,roll(5,gender));
        let c=catalogue();
        assert_eq!(c.classes.iter().chain(&c.dlc_personal_classes).filter(|j|j.tier==0 && has(mask,&j.id)).count(),6);
        let full=roll(99,gender);
        assert_eq!(full,Eligibility::Unrestricted.mask("seed","avatar","JID_ソードファイター",gender,true).unwrap().unwrap());
        assert!(has(full,"JID_ダンサー"));
        assert_eq!(has(full,"JID_スレイプニル下級"),gender==2);
        assert_eq!(has(full,"JID_スレイプニル"),gender==2);
        assert_eq!(has(full,"JID_裏邪竜ノ娘"),gender==2);
        assert_eq!(has(full,"JID_裏邪竜ノ子"),gender==1);
    }
    assert!(!has(Eligibility::Unrestricted.mask("seed","avatar","JID_ソードファイター",2,false).unwrap().unwrap(),"JID_裏邪竜ノ娘"));
    assert_eq!(Eligibility::Native.mask("seed","avatar","unused",2,false).unwrap(),None);
}
