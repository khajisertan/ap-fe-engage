use engage_ap_campaign_core::{catalogue::{catalogue,ClassOptions},run::*,NetworkItem};

fn binding()->Binding {
    Binding{seed:"v2-fixture".into(),team:0,slot:1,contract:engage_ap_campaign_core::run::Contract{contract_version:27,catalogue_version:2,catalogue_sha256:engage_ap_campaign_core::contract_digest::current(),scope:"campaign".into(),stat_policy:"personal-class-rounded-v1".into(),randomize_dlc_classes:false,..engage_ap_campaign_core::run::Contract::current(&("v2-slot-1"),ClassOptions::default()).unwrap()}}
}
fn item(code:i64)->NetworkItem {NetworkItem{item:code,location:-1,player:2,flags:0}}

#[test]
fn indexed_seed_exclusions_preserve_exact_receipts_and_packet_atomicity() {
    use engage_ap_campaign_core::{capabilities::ENGAGELINK_RING, dlc_routes};
    let mut run = Run::new(binding()).unwrap();
    let packet = [item(6300036), item(6303002), item(ENGAGELINK_RING), item(dlc_routes::bracelets()[0].0.code)];
    assert_eq!(run.receive(0, &packet), Ok(4));
    assert_eq!(run.items, packet);
    assert_eq!(run.eligible_count(), 1);
    assert_eq!(run.rejected, [(0, SeedExclusion::FellXenologue), (2, SeedExclusion::EngageLink),
        (3, SeedExclusion::DivineParalogues)].into_iter().collect());
    assert_eq!(run.ownership(4).unwrap(), run.ownership(0).unwrap());
    let saved = decode(&encode(&run).unwrap()).unwrap();
    assert_eq!(run.receive(0, &packet), Ok(0));
    for changed in [item(-1), NetworkItem { player: 9, ..packet[0].clone() },
        NetworkItem { flags: 4, ..packet[0].clone() }, NetworkItem { location: 17, ..packet[0].clone() }] {
        assert_eq!(run.receive(0, &[changed]), Err("campaign_receipt_conflict"));
    }
    for invalid in [item(-1), NetworkItem { flags: 8, ..packet[0].clone() }] {
        assert!(run.receive(4, &[packet[0].clone(), packet[1].clone(), invalid]).is_err());
    }
    assert_eq!(run, saved);
    for index in [0, 1, 4] {
        let mut corrupt = saved.clone();
        corrupt.rejected.insert(index, SeedExclusion::DivineParalogues);
        assert_eq!(corrupt.validate(), Err("campaign_receipt_disposition_invalid"));
    }
    run.rejected.clear();
    assert!(run.validate().is_err());
}

#[test]
fn xenologue_access_counts_only_distinct_story_clears_and_each_route_has_one_location() {
    use engage_ap_campaign_core::{dlc_routes, locations, goal::Goal, mission::Context, start_policy};

    let mut base = binding();
    base.contract.contract_version = 27;
    base.contract.scope = "campaign".into();
    base.contract.catalogue_sha256 = engage_ap_campaign_core::contract_digest::current();
    base.contract.goal = Some(Goal::StoryClears { required: 20 });
    let start = start_policy::generate(&base.contract.class_seed, base.contract.class_options).unwrap();
    base.contract.starting_characters = start.characters.into_iter().map(|plan| plan.pid).collect();
    base.contract.starting_emblems = start.emblems;

    let check = dlc_routes::fx3_location();
    assert!(!base.contract.locations().iter().any(|row| row.code == check.code));
    base.validate().unwrap();
    base.contract.contract_version = 27;
    base.contract.scope = "campaign-xenologue".into();
    base.contract.catalogue_sha256 = engage_ap_campaign_core::contract_digest::current();
    let mut run = Run::new(base).unwrap();
    let locations = run.binding.contract.locations();
    assert_eq!(locations.iter().filter(|row| row.mission == dlc_routes::FX3).count(), 1);
    let story: Vec<_> = (1..=10).map(|mission| {
        locations.iter().find(|row| row.mission == mission && row.key.ends_with(".clear")).unwrap().code
    }).collect();
    run.local_checks.extend(&story[..9]);
    run.server_checks.insert(story[0]);
    assert!(!dlc_routes::xenologue_access(&run, dlc_routes::FX3));
    run.server_checks.insert(story[9]);
    assert!(dlc_routes::xenologue_access(&run, dlc_routes::FX3));
    assert!(run.local_checks.insert(check.code));
    assert!(!run.local_checks.insert(check.code));
    assert_eq!(run.distinct_story_clears(), 10);
    run.validate().unwrap();

    let key = run.binding.key();
    let mut context = Context::start(key.clone(), &run.binding.contract, dlc_routes::FX3).unwrap();
    assert_eq!(context.resume("CID_E003", 3), Ok(dlc_routes::FX3));
    assert!(context.resume("CID_E004", 3).is_err());
    context.completed = true;
    let restored = Context::parse(&context.encode().unwrap(), &key).unwrap();
    assert_eq!(restored.resume("CID_E003", 4), Ok(0));

    let mut expanded = run.binding;
    for mission in [122, 123, 125, 126, 127] {
        assert!(expanded.contract.supports_xenologue(mission));
    }
    expanded.contract.contract_version = 27;
    expanded.contract.scope = "campaign-xenologue".into();
    expanded.contract.catalogue_sha256 = engage_ap_campaign_core::contract_digest::current();
    let mut run = Run::new(expanded).unwrap();
    let locations = run.binding.contract.locations();
    let side_checks: Vec<_> = locations.iter().filter(|row| dlc_routes::is_xenologue(row.mission)).collect();
    assert_eq!(side_checks.len(), 6);
    let story: Vec<_> = (1..=16).map(|mission| {
        locations.iter().find(|row| row.mission == mission && row.key.ends_with(".clear")).unwrap().code
    }).collect();
    let key = run.binding.key();
    for (mission, required) in (122..=127).zip([6, 8, 10, 12, 14, 16]) {
        run.local_checks = story[..required - 1].iter().copied().collect();
        assert!(!dlc_routes::xenologue_access(&run, mission));
        run.local_checks.insert(story[required - 1]);
        assert!(dlc_routes::xenologue_access(&run, mission));
        assert_eq!(side_checks.iter().filter(|row| row.mission == mission).count(), 1);
        let context = Context::start(key.clone(), &run.binding.contract, mission).unwrap();
        let cid = engage_ap_campaign_core::mission::chapter_id(mission);
        assert_eq!(context.resume(&cid, 3), Ok(mission));
        assert!(context.resume("CID_M001", 3).is_err());
    }
    run.local_checks.extend(side_checks.iter().map(|row| row.code));
    assert_eq!(run.distinct_story_clears(), 16);
    run.validate().unwrap();
}

#[test]
fn divine_receipts_are_contract_scoped_and_personas_resolve_to_one_bracelet() {
    use engage_ap_campaign_core::{dlc_routes, locations, goal::{enabled_emblems, Goal}, start_policy};

    let mut base = binding();
    let contract = &mut base.contract;
    contract.contract_version = 27;
    contract.scope = "campaign".into();
    contract.catalogue_sha256 = engage_ap_campaign_core::contract_digest::current();
    contract.goal = Some(Goal::StoryClears { required: 20 });
    let start = start_policy::generate(&contract.class_seed, contract.class_options).unwrap();
    contract.starting_characters = start.characters.into_iter().map(|plan| plan.pid).collect();
    contract.starting_emblems = start.emblems;
    base.validate().unwrap();

    let mut divine = base.clone();
    divine.contract.contract_version = 27;
    divine.contract.scope = "campaign-divine".into();
    divine.contract.catalogue_sha256 = engage_ap_campaign_core::contract_digest::current();
    divine.validate().unwrap();
    let enabled = enabled_emblems(&divine.contract);
    assert_eq!(enabled.len(), 20);
    let mut run = Run::new(divine).unwrap();
    let story: Vec<_> = (1..=14).map(|mission| {
        engage_ap_campaign_core::mission::completion_location(&run.binding.contract, mission).unwrap().code
    }).collect();
    let intro = dlc_routes::bracelets().iter().find(|(_, location)| location.mission == 0).unwrap().1.code;
    run.local_checks.extend(story.iter().copied().filter(|code| *code != story[5]));
    assert!(!dlc_routes::divine_intro_available(&run));
    run.server_checks.insert(story[5]);
    assert!(dlc_routes::divine_intro_available(&run));
    run.local_checks.insert(intro);
    assert!(!dlc_routes::divine_intro_available(&run));
    run.server_checks.clear();
    for (mission, required) in (116..=121).zip([6, 4, 6, 9, 14, 12]) {
        run.local_checks = story[..required - 1].iter().copied().collect();
        let location = engage_ap_campaign_core::mission::completion_location(&run.binding.contract, mission).unwrap();
        assert!(location.key.ends_with(".acquire"));
        run.local_checks.insert(location.code);
        assert!(!dlc_routes::divine_access(&run, mission));
        run.server_checks.insert(story[required - 1]);
        assert!(dlc_routes::divine_access(&run, mission));
        let key = run.binding.key();
        let context = engage_ap_campaign_core::mission::Context::start(key.clone(), &run.binding.contract, mission).unwrap();
        let context = engage_ap_campaign_core::mission::Context::parse(&context.encode().unwrap(), &key).unwrap();
        assert_eq!(context.resume(&engage_ap_campaign_core::mission::chapter_id(mission), 3), Ok(mission));
        run.server_checks.clear();
    }
    run.local_checks.clear();
    let mut receipts = Vec::new();
    for (bracelet, location) in dlc_routes::bracelets() {
        assert!(base.contract.reward(bracelet.code).is_err());
        assert!(!base.contract.locations().iter().any(|row| row.code == location.code));
        assert!(run.binding.contract.locations().iter().any(|row| row.code == location.code));
        for form in &bracelet.forms {
            assert_eq!(engage_ap_campaign_core::catalogue::emblem_identity(form).unwrap().id, bracelet.id);
        }
        receipts.push(item(bracelet.code));
    }
    receipts.push(receipts[0].clone());
    run.receive(0, &receipts).unwrap();
    assert_eq!(run.ownership_indices(&(0..receipts.len()).collect()).unwrap().emblems.len(), 8);
    assert_eq!(run.distinct_story_clears(), 0);
}

#[test]
fn unique_lines_are_reserved_across_out_of_order_and_duplicate_pins() {
    use engage_ap_campaign_core::{catalogue::is_unique_line, goal::Goal, start_policy};
    use std::collections::BTreeSet;

    let options = ClassOptions { randomize_characters: true, include_uniques: true, ..Default::default() };
    let mut exercised = false;
    for seed in 0..8 {
        let mut binding = binding();
        let contract = &mut binding.contract;
        contract.contract_version = 27;
        contract.scope = "campaign-shopsanity".into();
        contract.catalogue_sha256 = engage_ap_campaign_core::contract_digest::current();
        contract.class_seed = format!("mixed-pins-{seed}");
        contract.class_options = options;
        contract.goal = Some(Goal::StoryClears { required: 20 });
        let selection = start_policy::generate(&contract.class_seed, options).unwrap();
        contract.starting_characters = selection.characters.iter().map(|plan| plan.pid.clone()).collect();
        contract.starting_emblems = selection.emblems;
        let mut used: BTreeSet<_> = selection.characters.into_iter().map(|plan| plan.base_class)
            .filter(|base| is_unique_line(base)).collect();
        let mut receipts: Vec<_> = catalogue().characters.iter().filter(|person| !contract.starting_characters.contains(&person.id))
            .filter_map(|person| person.code.map(item)).collect();
        receipts.push(receipts[0].clone());
        let mut run = Run::new(binding).unwrap();
        run.receive(0, &receipts).unwrap();
        for index in (0..receipts.len()).rev() {
            let plan = run.pin_recruit(index).unwrap();
            if index == 0 {
                let mut duplicate = run.recruit_plans[&(receipts.len() - 1)].clone();
                duplicate.receipt_index = 0;
                assert_eq!(plan, duplicate);
            } else if is_unique_line(&plan.base_class) {
                assert!(used.insert(plan.base_class));
                exercised = true;
            }
        }
        let restored: Run = serde_json::from_slice(&serde_json::to_vec(&run).unwrap()).unwrap();
        restored.validate().unwrap();
        assert_eq!(restored, run);
        let mut bad = restored;
        bad.recruit_pin_order.push(0);
        assert!(bad.validate().is_err());
    }
    assert!(exercised);
}
#[test]
fn contract_binds_exact_catalogue_options_seed_and_starting_ownership() {
    let good=binding();good.validate().unwrap();let key=good.key();
    let mut wrong=good.clone();wrong.contract.catalogue_sha256="bad".into();assert!(wrong.validate().is_err());
    let mut wrong=good.clone();wrong.contract.starting_characters.clear();assert!(wrong.validate().is_err());
    let mut wrong=good.clone();wrong.contract=Contract::current(&wrong.contract.class_seed,ClassOptions{randomize_characters:true,..Default::default()}).unwrap();wrong.validate().unwrap();assert_ne!(wrong.key(),key);
    let mut wrong=good.clone();wrong.slot=0;assert!(wrong.validate().is_err());

}
#[test]
fn general_history_is_atomic_replayable_and_preserves_network_metadata() {
    let mut run=Run::new(binding()).unwrap();let a=item(6300008);let b=item(6300102);
    assert!(run.receive(0,&[a.clone(),item(-100)]).is_err());assert!(run.items.is_empty());
    assert_eq!(run.receive(0,&[a.clone(),b.clone()]).unwrap(),2);
    assert_eq!(run.receive(0,&[a.clone(),b.clone()]).unwrap(),0);
    let mut wrong=a.clone();wrong.flags=2;assert!(run.receive(0,&[wrong]).is_err());
    assert!(run.receive(3,&[a.clone()]).is_err());run.validate_save_prefix(&[a]).unwrap();
    let mut wrong=b;wrong.player=3;assert!(run.validate_save_prefix(&[run.items[0].clone(),wrong]).is_err());
}
#[test]
fn supported_general_families_are_typed_and_linked_emblem_fails_before_mutation() {
    let c=catalogue();
    for (code,kind) in [(6300008,"character"),(6300102,"emblem"),(c.equipment[0].code,"equipment"),
        (c.resources[0].code,"resource"),(c.regional_keys[0].code,"regional")] {
        let r=reward(code).unwrap();assert!(match (kind,r){("character",Reward::Character{..})|("emblem",Reward::Emblem{..})|
            ("equipment",Reward::Equipment{..})|("resource",Reward::Resource{..})|("regional",Reward::RegionalKey{..})=>true,_=>false});
    }
    let linked=c.emblems.iter().find(|r|r.linked_person.is_some()).unwrap();
    assert_eq!(reward(linked.code).unwrap_err(),"campaign_linked_emblem_unqualified");
}
#[test]
fn first_pin_is_durable_serializable_and_never_rerolled_by_later_clears() {
    let mut run=Run::new(binding()).unwrap();run.receive(0,&[item(6300008)]).unwrap();
    let first=run.pin_recruit(0).unwrap();assert_eq!(first.effective_level,1);
    let original=encode(&run).unwrap();let mut loaded=select([Some(&original),Some(&original)]).unwrap().unwrap();
    loaded.local_checks.insert(6310101);loaded.local_checks.insert(6310102);
    assert_eq!(loaded.pin_recruit(0).unwrap(),first);
    let new=encode(&loaded).unwrap();assert_eq!(select([Some(&original),Some(&new)]).unwrap(),Some(loaded));
}
#[test]
fn twin_codec_refuses_incomplete_damage_binding_and_plan_conflicts() {
    let mut run=Run::new(binding()).unwrap();run.receive(0,&[item(6300008)]).unwrap();
    let no_plan=encode(&run).unwrap();run.pin_recruit(0).unwrap();let pinned=encode(&run).unwrap();
    assert!(select([Some(&pinned),None]).is_err());assert!(select([Some(&pinned),Some(b"interrupted")]).is_err());
    let mut other=run.clone();other.binding.slot=2;let other=encode(&other).unwrap();assert!(select([Some(&pinned),Some(&other)]).is_err());
    assert_eq!(select([Some(&no_plan),Some(&pinned)]).unwrap(),Some(run.clone()));
    let mut changed=run;changed.recruit_plans.get_mut(&0).unwrap().effective_level=99;assert!(encode(&changed).is_err());
}
#[test]
fn regional_stage_only_counts_acknowledged_receipts_and_caps_copies() {
    let mut run=Run::new(binding()).unwrap();let key=catalogue().regional_keys.iter().find(|k|k.id=="firene").unwrap();
    run.receive(0,&[item(key.code),item(key.code),item(key.code)]).unwrap();
    assert_eq!(run.regional_stage("firene",0).unwrap(),0);assert_eq!(run.regional_stage("firene",1).unwrap(),1);
    assert_eq!(run.regional_stage("firene",3).unwrap(),2);assert!(run.regional_stage("firene",4).is_err());
}

#[test]
fn entire_supported_catalogue_roundtrips_without_activating_legacy_rewards() {
    let c=catalogue();
    let codes=c.characters.iter().filter_map(|r|r.code)
        .chain(c.emblems.iter().filter(|r|r.adapter=="god-pool").map(|r|r.code))
        .chain(c.equipment.iter().filter(|r|binding().contract.reward(r.code).is_ok()).map(|r|r.code))
        .chain([6304001,6304002,6304003,6304004])
        .chain(c.regional_keys.iter().map(|r|r.code)).collect::<Vec<_>>();
    assert!(!codes.is_empty());
    for randomize in [false,true] {
        let mut b=binding();b.contract=Contract::current(&b.contract.class_seed,ClassOptions{randomize_characters:randomize,..Default::default()}).unwrap();
        let mut run=Run::new(b).unwrap();
        let packets=codes.iter().map(|code|item(*code)).collect::<Vec<_>>();
        assert_eq!(run.receive(0,&packets).unwrap(),codes.len());
        for location in engage_ap_campaign_core::catalog().locations {
            run.local_checks.insert(location.code);
        }
        assert_eq!(run.distinct_story_clears(),3);
        for index in 0..35 {assert_eq!(run.pin_recruit(index).unwrap().effective_level,7);}
        let body=encode(&run).unwrap();
        let mut restored=select([Some(&body),Some(&body)]).unwrap().unwrap();
        assert_eq!(restored.receive(0,&packets).unwrap(),0);
        assert_eq!(restored,run);

    }
}

#[test]
fn synthetic_joining_counts_are_no_longer_a_contract_field(){
 let mut body=serde_json::to_value(binding().contract).unwrap();
 body["diagnostic_joining_clears"]=serde_json::json!({"0":25});
 assert!(serde_json::from_value::<Contract>(body).is_err());
}

#[test]
fn catalogue_scope_excludes_synthetic_clears_and_personas_share_one_identity(){
    let mut b=binding();b.contract.scope="campaign".into();b.validate().unwrap();
    let paired=catalogue().emblems.iter().find(|g|g.forms.len()==2).unwrap();
    assert_eq!(engage_ap_campaign_core::catalogue::emblem_identity(&paired.forms[1]).unwrap().id,paired.id);
    assert_eq!(engage_ap_campaign_core::catalogue::emblem_identity(&paired.forms[0]).unwrap().code,paired.code);
    assert!(engage_ap_campaign_core::catalogue::emblem_identity("not-an-emblem").is_none());
}

#[test]
fn current_contract_supports_linked_delivery_and_roundtrips_binding(){
    let old=binding();let old_key=old.key();let mut legacy=Run::new(old.clone()).unwrap();
    legacy.receive(0,&[item(6300113)]).unwrap();assert_eq!(legacy.items.len(),1);
    let mut linked=old.clone();linked.contract.scope="campaign".into();linked.validate().unwrap();
    assert_eq!(linked.key(),old_key);assert_eq!(old.key(),old_key);
    let mut run=Run::new(linked).unwrap();run.receive(0,&[item(6300113),item(6300113)]).unwrap();
    assert!(matches!(run.binding.contract.reward(6300113),Ok(Reward::Emblem{..})));
    assert_eq!(run.receive(0,&run.items.clone()).unwrap(),0);
    assert!(run.pin_recruit(0).is_err());assert!(run.recruit_plans.is_empty());
    let encoded=encode(&run).unwrap();assert_eq!(select([Some(&encoded),Some(&encoded)]).unwrap(),Some(run));
    assert_eq!(reward(6300113).unwrap_err(),"campaign_linked_emblem_unqualified");
}

#[test]
fn xenologue_recruits_can_join_before_clears_and_survive_reload() {
    let people = &catalogue().dlc_characters;
    assert_eq!(people.len(), 5);
    let packets: Vec<_> = people.iter().map(|p| item(p.code.unwrap())).collect();
    for randomize in [false, true] {
        let mut b = binding();
        b.contract = Contract::current("xenologue-recruits", ClassOptions {
            randomize_characters: randomize, ..Default::default()
        }).unwrap();
        let mut disabled = Run::new(b.clone()).unwrap();
        assert_eq!(disabled.receive(0, &packets).unwrap(), 5);
        assert_eq!(disabled.eligible_count(), 0);
        for index in 0..5 {
            assert_eq!(disabled.rejected.get(&index), Some(&SeedExclusion::FellXenologue));
            assert!(disabled.pin_recruit(index).is_err());
        }
        b.contract.scope = "campaign-xenologue".into();
        let mut run = Run::new(b).unwrap();
        assert_eq!(run.receive(0, &packets).unwrap(), 5);
        for (index, person) in people.iter().enumerate() {
            let plan = run.pin_recruit(index).unwrap();
            assert_eq!(plan.pid, person.id);
            assert_eq!(plan.effective_level, 1);
            assert!(plan.kit.len() >= 2);
        }
        let saved = encode(&run).unwrap();
        let mut restored = select([Some(&saved), Some(&saved)]).unwrap().unwrap();
        assert_eq!(restored.receive(0, &packets).unwrap(), 0);
        assert_eq!(restored, run);
    }
}
#[test]
fn optional_hair_serializes_current_binding_and_resolves_channels() {
    use engage_ap_campaign_core::hair::{seeded_palette, HairColor, HairColors, HairSource};

    let mut binding = binding();
    binding.contract.catalogue_sha256 = "0".repeat(64);
    assert!(binding.validate().is_err());
    assert!(!binding.key().contains("alear_hair"));

    let colors: HairColors = serde_json::from_str(r#"{"primary":"random","secondary":0}"#).unwrap();
    binding.contract.alear_hair = colors;
    assert!(binding.validate().is_err());
    binding.contract.catalogue_sha256 = engage_ap_campaign_core::contract_digest::current();
    assert!(binding.validate().is_ok());

    let random = seeded_palette("hair-test", 0, 2);
    let native = [0x61b8e7, 0xff336b];
    assert_eq!(colors.resolve(random, native, false), [Some(random[0]), Some(0)]);
    assert_eq!(colors.resolve(random, native, true), [Some(random[0]), Some(0)]);
    assert_eq!(HairColors::default().resolve(random, native, false), [None, None]);
    let native_secondary = HairColors { primary: None, secondary: Some(HairColor::Source(HairSource::Native)) };
    assert_eq!(native_secondary.resolve(random, native, true), [Some(random[0]), Some(native[1])]);
    binding.contract.alear_hair.primary = Some(HairColor::Rgb(0x100_0000));
    assert!(binding.validate().is_err());
}
