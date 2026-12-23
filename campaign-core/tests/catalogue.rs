use engage_ap_campaign_core::catalogue::*;
use std::collections::BTreeMap;

#[test]
fn base_membership_forms_and_nine_progressive_key_copies_are_explicit() {
    let c=catalogue();assert_eq!(c.characters.len(),36);assert_eq!(c.characters.iter().filter(|p|p.code.is_some()).count(),35);
    assert_eq!(c.emblems.len(),13);assert_eq!(c.emblems.iter().filter(|e|e.adapter=="god-pool").count(),12);
    assert_eq!(c.emblems.iter().filter(|e|e.forms.len()==2).count(),1);
    assert_eq!(c.regional_keys.len(),6);assert_eq!(c.regional_keys.iter().map(|k|k.copies as usize).sum::<usize>(),9);
}
#[test]
fn every_character_plans_at_early_and_late_progress_with_both_class_toggles() {
    let c=catalogue();
    for seed in ["fixed-a","fixed-b","fixed-c"] {
        for person in &c.characters {
            for randomize_characters in [false,true] {for randomize_alear in [false,true] {
                let options=ClassOptions{randomize_characters,randomize_alear,include_uniques:false};
                for progress in [0,3,9,10,25] {
                    let clears=(1..=progress).collect::<Vec<_>>();
                    let p=plan(seed,7,&person.id,options,&clears).unwrap_or_else(|e|panic!("{}: {progress}: {options:?}: {e}",person.name));
                    assert_eq!(p.effective_level,p.displayed_level+p.internal_level);
                    assert!(!p.kit.is_empty()&&p.kit.len()<=8);
                    assert!(p.selected_weapon_mask&!(1<<7)!=0);
                    assert_eq!(p,plan(seed,7,&person.id,options,&clears).unwrap());
                    if p.effective_level<=20 {assert_eq!(p.internal_level,0);}
                    if p.internal_level>0 {assert_eq!(p.internal_level,20);}
                }
            }}
        }
    }
}
#[test]
fn progress_excludes_replays_prologue_and_final_and_pins_before_replay() {
    assert_eq!(effective_level([0,1,1,2,26,99]),5);assert_eq!(effective_level(1..=25),40);
    let pid=&catalogue().characters[7].id;
    let first=plan("seed",5,pid,ClassOptions::default(),&[1,2,3]).unwrap();
    let mut pins=PinnedPlans{binding:"room-slot-1".into(),entries:BTreeMap::new()};
    assert_eq!(pins.pin("room-slot-1",first.clone()).unwrap(),first);
    let later=plan("seed",5,pid,ClassOptions::default(),&(1..=25).collect::<Vec<_>>()).unwrap();
    let serialized=serde_json::to_string(&pins).unwrap();let mut loaded: PinnedPlans=serde_json::from_str(&serialized).unwrap();
    assert_eq!(loaded.pin("room-slot-1",later).unwrap(),first);
    assert!(loaded.pin("another-slot",first.clone()).is_err());
    let other=plan("seed",5,&catalogue().characters[8].id,ClassOptions::default(),&[]).unwrap();
    assert!(loaded.pin("room-slot-1",other).is_err());
}
#[test]
fn regional_receipts_deduplicate_by_index_and_unlock_only_their_next_groups() {
    let mut state=RegionalReceipts::default();assert!(state.mission_unlocked(1));assert!(!state.mission_unlocked(4));
    assert!(state.receive(0,"firene").unwrap());assert!(!state.receive(0,"firene").unwrap());
    assert!(state.mission_unlocked(4));assert!(!state.mission_unlocked(17));assert!(!state.mission_unlocked(7));
    assert!(state.receive(0,"brodia").is_err());
    assert!(state.receive(1,"firene").unwrap());
    assert!(state.mission_unlocked(17));assert!(!state.mission_unlocked(7));
    let mut index=2;
    for key in &catalogue().regional_keys {
        let existing=if key.id=="firene" {2}else{0};
        for _ in existing..key.copies {state.receive(index,&key.id).unwrap();index+=1;}
    }
    for mission in 1..=25 {assert!(state.mission_unlocked(mission),"{mission}");}
    assert!(!state.mission_unlocked(0));assert!(!state.mission_unlocked(26));
    state.receive(index,"firene").unwrap();assert!(!state.mission_unlocked(26));
}
#[test]
fn resources_defer_without_silent_clamping_or_overflow() {
    assert_eq!(checked_resource_add(95,5,100).unwrap(),100);
    assert!(checked_resource_add(95,6,100).is_err());assert!(checked_resource_add(u32::MAX,1,u32::MAX).is_err());
    assert!(checked_resource_add(0,0,100).is_err());
}
#[test]
fn legacy_opening_numeric_ids_do_not_change() {
    let expanded=catalogue();let old=engage_ap_campaign_core::catalog();
    for item in old.items {
        let code=match item.kind.as_str() {
            "character"=>expanded.characters.iter().find(|p|p.id==item.native).and_then(|p|p.code),
            "emblem"=>expanded.emblems.iter().find(|p|p.id==item.native).map(|p|p.code),
            "item"=>expanded.equipment.iter().find(|p|p.id==item.native).map(|p|p.code),_=>None};
        assert_eq!(code,Some(item.code),"{}",item.name);
    }
}

#[test]
fn malformed_loaded_plans_and_independent_alear_toggle_are_checked() {
    let c=catalogue();let off=ClassOptions::default();
    for person in &c.characters {
        let general=ClassOptions{randomize_characters:true,randomize_alear:false, include_uniques: false};
        let alear=ClassOptions{randomize_characters:false,randomize_alear:true, include_uniques: false};
        if person.code.is_none() {assert_eq!(plan("seed",3,&person.id,off,&[]),plan("seed",3,&person.id,general,&[]));}
        else {assert_eq!(plan("seed",3,&person.id,off,&[]),plan("seed",3,&person.id,alear,&[]));}
    }
    let mut pins=PinnedPlans{binding:"valid".into(),entries:BTreeMap::new()};
    let mut bad=plan("seed",3,&c.characters[1].id,off,&[]).unwrap();bad.kit.clear();
    assert!(pins.pin("valid",bad).is_err());assert!(pins.entries.is_empty());
    let mut bad=plan("seed",3,&c.characters[1].id,off,&[]).unwrap();bad.displayed_level=99;
    pins.entries.insert(3,bad);assert!(pins.validate().is_err());
    assert!(plan("seed",engage_ap_campaign_core::MAX_RECEIPTS as u64,&c.characters[1].id,off,&[]).is_err());
}

#[test]
fn catalogue_class_coverage_includes_every_projected_base_game_class() {
    let c=catalogue();let mut covered=std::collections::BTreeSet::new();
    for seed in 0..32 {
        for character in &c.characters {
            for random in [false,true] {for clears in [vec![],(1..=10).collect::<Vec<_>>()] {
                let p=plan(&format!("coverage-{seed}"),0,&character.id,
                    ClassOptions{randomize_characters:random,randomize_alear:random, include_uniques: false},&clears).unwrap();
                covered.insert(p.class);
            }}
        }
    }
    let missing=c.classes.iter().filter(|j|!covered.contains(&j.id)).map(|j|j.id.clone()).collect::<Vec<_>>();
    assert_eq!(missing, ["JID_AP_FellScion"], "Only the manual promotion is excluded from recruitment");
}
