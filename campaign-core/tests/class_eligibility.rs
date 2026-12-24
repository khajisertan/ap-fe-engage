use engage_ap_campaign_core::catalogue::{catalogue, reclass_bit, Eligibility};

fn has(mask:u64, id:&str)->bool { mask & reclass_bit(id).unwrap() != 0 }

#[test]
fn five_extras_match_the_fixed_seed_family_comparison() {
    let seed = "87bef01a4f9fab989169e22dff91cac2";
    for (pid, base, expected) in [
        ("PID_ヴェイル", "JID_モンク", 0x84c940e0002884),
        ("PID_アイビー", "JID_アクスペガサス", 0x2000f216290090a),
    ] {
        assert_eq!(Eligibility::Restricted(5).mask(seed, pid, base, 2, true).unwrap(), Some(expected));
    }
}

#[test]
fn larger_counts_cover_every_family_before_adding_variants() {
    use std::collections::BTreeSet;
    for gender in [1, 2] {
        for dlc in [false, true] {
            let roll = |policy: Eligibility| policy.mask("family-boundary", "avatar", "JID_ソードナイト", gender, dlc).unwrap().unwrap();
            let full = roll(Eligibility::Unrestricted);
            let cat = catalogue();
            let eligible: Vec<_> = cat.classes.iter().chain(&cat.dlc_personal_classes)
                .filter(|job| job.tier == 0 && has(full, &job.id)).collect();
            let families = |mask| eligible.iter().filter(|job| has(mask, &job.id)).map(|job| {
                let mut ids = job.promotions.clone();
                if ids.is_empty() { ids.push(job.id.clone()); }
                ids.sort();
                ids
            }).collect::<BTreeSet<_>>().len();
            let family_count = families(full);
            let mut previous = 0;
            for n in 0..=99 {
                let mask = roll(Eligibility::Restricted(n));
                let count = 1 + usize::from(n);
                assert_eq!(eligible.iter().filter(|job| has(mask, &job.id)).count(), count.min(eligible.len()));
                assert_eq!(families(mask), count.min(family_count));
                assert_eq!(mask & previous, previous);
                previous = mask;
            }
            assert_eq!(previous, full);
        }
    }
}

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

#[test]
fn fell_scion_follows_fell_child_without_an_extra_draw() {
    let eligible = Eligibility::Restricted(0).mask("test", "Anna", "JID_邪竜ノ娘", 2, false).unwrap().unwrap();
    assert_eq!(eligible.count_ones(), 2);
    assert!(has(eligible, "JID_AP_FellScion"));
    let other = Eligibility::Restricted(0).mask("test", "Anna", "JID_モンク", 2, false).unwrap().unwrap();
    assert!(!has(other, "JID_AP_FellScion"));
}
