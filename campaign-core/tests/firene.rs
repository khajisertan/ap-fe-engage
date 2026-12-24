use engage_ap_campaign_core::{locations,run::{Binding,Contract,Run},catalogue::ClassOptions,NetworkItem,mission::Context,start_policy};
use std::collections::BTreeSet;
fn run()->Run{let seed="firene-offline";let options=ClassOptions::default();let start=start_policy::generate(seed,options).unwrap();Run::new(Binding{seed:seed.into(),team:0,slot:1,contract:engage_ap_campaign_core::run::Contract{contract_version:28,catalogue_version:2,catalogue_sha256:engage_ap_campaign_core::contract_digest::current(),scope:"campaign".into(),stat_policy:"personal-class-rounded-v1".into(),randomize_dlc_classes:false,..engage_ap_campaign_core::run::Contract::current(&(seed),options).unwrap()}}).unwrap()}
#[test]fn firene_requires_applied_keys_for_each_stage(){
 let mut r=run();let items=[6304001,6303002,6303002].map(|item|NetworkItem{item,location:-1,player:0,flags:1});r.receive(0,&items).unwrap();
 for m in 1..=3{assert!(locations::access(&r,&BTreeSet::new(),m).unwrap());}
 for m in 4..=6{assert!(!locations::access(&r,&BTreeSet::new(),m).unwrap());assert!(!locations::access(&r,&[0].into(),m).unwrap());assert!(locations::access(&r,&[1].into(),m).unwrap());assert!(locations::access(&r,&[1,2].into(),m).unwrap());}
 assert!(!locations::regional_entitlement(&r,&[1].into(),17).unwrap());
 assert!(locations::regional_entitlement(&r,&[1,2].into(),17).unwrap());
 assert!(!locations::regional_entitlement(&r,&[1,2].into(),7).unwrap());
 for m in [0,7,26]{assert!(!locations::access(&r,&[0,1,2].into(),m).unwrap());}assert!(locations::access(&r,&[3].into(),4).is_err());
 let mut old=r.clone();old.binding.contract.contract_version=0;old.binding.contract.scope="campaign".into();assert!(locations::access(&old,&[1].into(),4).is_err());
}
#[test]fn firene_catalogue_adds_ids_without_changing_opening_or_counting_replays(){
 let mut r=run();let all=r.binding.contract.locations();assert_eq!(all.len(), 253);assert_eq!(all.iter().map(|l|l.code).collect::<BTreeSet<_>>().len(), 253);
 let old=engage_ap_campaign_core::catalog().locations;assert_eq!(old.len(),11);for l in old{assert!(all.iter().any(|x|x.code==l.code&&x.key==l.key&&x.mission==l.mission));}
 r.local_checks.extend([6310104,6310010,6310013,6310009]);r.validate().unwrap();assert_eq!(r.distinct_story_clears(),1);r.server_checks.insert(6310104);assert_eq!(r.distinct_story_clears(),1);
 let mut legacy=r.clone();legacy.binding.contract.contract_version=0;legacy.binding.contract.scope="campaign".into();assert!(legacy.validate().is_err());
 assert!(all.iter().any(|l|l.key=="opening.chapter3.emblem.sigurd"));
}

#[test]
fn recruitment_paralogues_require_one_applied_firene_key_and_distinct_story_clears() {
    let mut r = run();
    let items = [6303002, 6303003].map(|item| NetworkItem {
        item, location: -1, player: 0, flags: 1,
    });
    r.receive(0, &items).unwrap();
    let owned = r.ownership_indices(&[0].into()).unwrap();
    assert!(!owned.characters.contains("PID_ジャン"));
    assert!(!owned.characters.contains("PID_アンナ"));
    let firene = [0].into();
    let brodia = [1].into();
    let none = BTreeSet::new();

    r.local_checks.extend([6310101, 6310001]);
    r.server_checks.insert(6310101);
    assert!(!locations::recruitment_paralogue_access(&r, &firene, "CID_S001").unwrap());
    r.server_checks.insert(6310102);
    assert!(!locations::recruitment_paralogue_access(&r, &none, "CID_S001").unwrap());
    assert!(locations::recruitment_paralogue_access(&r, &firene, "CID_S001").unwrap());
    assert!(!locations::recruitment_paralogue_access(&r, &firene, "CID_S002").unwrap());
    r.server_checks.insert(6310103);
    assert!(!locations::recruitment_paralogue_access(&r, &firene, "CID_S002").unwrap());
    r.local_checks.insert(6310104);
    assert!(!locations::recruitment_paralogue_access(&r, &brodia, "CID_S002").unwrap());
    assert!(locations::recruitment_paralogue_access(&r, &firene, "CID_S002").unwrap());
    assert!(locations::recruitment_paralogue_access(&r, &firene, "CID_S003").is_err());
}
#[test]fn firene_context_is_bound_to_the_current_mission(){
 let contract=engage_ap_campaign_core::contract::Contract::current("firene-context",Default::default()).unwrap();
 for mission in 1..=6 {
  let context=Context::start("bound".into(),&contract,mission).unwrap();
  let body=context.encode().unwrap();
  assert_eq!(Context::parse(&body,"bound").unwrap().resume(&format!("CID_M{mission:03}"),3),Ok(mission));
  assert!(Context::parse(&body,"foreign").is_err());
 }

}

#[test]
fn brodia_requires_its_own_applied_key_and_has_an_independent_context() {
    let mut binding = run().binding;
    binding.contract.contract_version = 28;
    binding.contract.scope = "campaign".into();
    binding.contract.catalogue_sha256 = engage_ap_campaign_core::contract_digest::current();
    let mut r = Run::new(binding).unwrap();
    let items = [6303002, 6303003].map(|item| NetworkItem { item, location: -1, player: 0, flags: 1 });
    r.receive(0, &items).unwrap();
    for mission in [7, 8] {
        assert!(!locations::access(&r, &BTreeSet::new(), mission).unwrap());
        assert!(!locations::access(&r, &[0].into(), mission).unwrap());
        assert!(locations::access(&r, &[1].into(), mission).unwrap());
        let context = Context::start(r.binding.key(), &r.binding.contract, mission).unwrap();
        let restored = Context::parse(&context.encode().unwrap(), &r.binding.key()).unwrap();
        assert_eq!(restored.resume(&format!("CID_M{mission:03}"), 2), Ok(mission));
        let deployed = r.binding.contract.starting_characters.iter().cloned().collect::<BTreeSet<_>>();
        let plan = engage_ap_campaign_core::guests::Plan::authored_wave(
            &r.binding, &deployed, &deployed, &deployed, &BTreeSet::new(), 3, mission
        ).unwrap();
        assert_eq!(plan.wave_len(), if mission == 7 { 3 } else { 2 });
        assert!(plan.guests.iter().all(|guest| guest.effective_level == mission + 3 && !deployed.contains(&guest.pid)));
        assert!(plan.validate_mission(if mission == 7 { 8 } else { 7 }).is_err());
    }
    assert!(!locations::access(&r, &[1].into(), 6).unwrap());
    assert!(locations::access(&r, &[1].into(), 9).unwrap());
    r.local_checks.extend([6310107, 6310108, 6310021, 6310213]);
    r.validate().unwrap();
    assert_eq!(r.distinct_story_clears(), 2);

    let mut legacy = r.binding.clone();
    legacy.contract.contract_version = 28;
    legacy.contract.scope = "campaign".into();
    legacy.contract.catalogue_sha256 = engage_ap_campaign_core::contract_digest::current();
    let legacy = Run::new(legacy).unwrap();
    assert_eq!(legacy.binding.contract.locations().len(), 253);
    assert!(!locations::access(&legacy, &BTreeSet::new(), 7).unwrap());
}

#[test]
fn pending_loot_is_bound_deduplicated_and_limited_to_authored_checks() {
    use engage_ap_campaign_core::loot::{catalogue, Kind, PendingChecks};
    let mut binding = run().binding;
    binding.contract.contract_version = 28;
    binding.contract.scope = "campaign".into();
    binding.contract.catalogue_sha256 = engage_ap_campaign_core::contract_digest::current();
    let mut run = Run::new(binding).unwrap();
    let mut pending = PendingChecks::read(None, &run.binding).unwrap();
    let mut expected = BTreeSet::new();
    for kind in [Kind::Chest, Kind::Village, Kind::Drop] {
        let check = catalogue().iter().find(|check| check.kind == kind && check.location.mission <= 6).unwrap();
        pending.add(check, &run.binding).unwrap();
        pending.add(check, &run.binding).unwrap();
        expected.insert(check.location.code);
    }
    let body = serde_json::to_string(&pending).unwrap();
    let first = PendingChecks::read(Some(&body), &run.binding).unwrap();
    let mut locations = first.locations();
    run.local_checks.insert(locations.next().unwrap().unwrap().code);
    // A second load after an interrupted flush submits all queued evidence.
    let restored = PendingChecks::read(Some(&body), &run.binding).unwrap();
    for location in restored.locations() {
        run.local_checks.insert(location.unwrap().code);
    }
    assert_eq!(run.local_checks, expected);
    run.validate().unwrap();

    let mut foreign = run.binding.clone();
    foreign.slot += 1;
    assert!(PendingChecks::read(Some(&body), &foreign).is_err());
    let mut non_loot = serde_json::from_str::<serde_json::Value>(&body).unwrap();
    non_loot["codes"] = serde_json::json!([6310104]);
    assert!(PendingChecks::read(Some(&non_loot.to_string()), &run.binding).is_err());
    let later = catalogue().iter().find(|check| check.location.mission > 6).unwrap();
    assert!(pending.add(later, &run.binding).is_ok());
}

#[test]
fn chapter9_adds_five_checks_and_requires_an_applied_brodia_key() {
    let mut binding = run().binding;
    binding.contract.contract_version = 28;
    binding.contract.scope = "campaign".into();
    binding.contract.catalogue_sha256 = engage_ap_campaign_core::contract_digest::current();
    let mut run = Run::new(binding).unwrap();
    run.receive(0, &[NetworkItem { item: 6303003, location: -1, player: 0, flags: 1 }]).unwrap();
    assert!(!locations::access(&run, &BTreeSet::new(), 9).unwrap());
    assert!(locations::access(&run, &[0].into(), 9).unwrap());
    assert!(!locations::access(&run, &[0].into(), 10).unwrap());
    let locations = run.binding.contract.locations();
    assert_eq!(locations.len(), 253);
    assert_eq!(locations.iter().filter(|location| location.mission == 9).count(), 5);
    assert_eq!(locations.iter().map(|location| location.code).collect::<BTreeSet<_>>().len(), 253);
    let context = Context::start(run.binding.key(), &run.binding.contract, 9).unwrap();
    let encoded = context.encode().unwrap();
    assert_eq!(Context::parse(&encoded, &run.binding.key()).unwrap().resume("CID_M009", 3), Ok(9));
    assert!(Context::parse(&encoded.replace("\"schema\":1", "\"schema\":99"), &run.binding.key()).is_err());

    use engage_ap_campaign_core::guests::{Actor, JADE, Journal, Phase, Plan, resolve_cleanup};
    let owned = run.binding.contract.starting_characters.iter().filter(|pid| pid.as_str() != JADE).cloned().collect::<BTreeSet<_>>();
    let plan = Plan::chapter9_jade(&run.binding, &owned, owned.clone()).unwrap();
    let journal = Journal { plan, phase: Phase::Active, equipment: Some(Vec::new()) };
    assert_eq!(Journal::parse(&journal.encode().unwrap(), &run.binding.key()).unwrap(), journal);
    let mut jade = Actor { index: 9, pid: JADE.into(), class: "JID_アクスアーマー".into(), force: 2, guest: false };
    assert!(resolve_cleanup(&journal.plan, &owned, &[jade.clone()]).unwrap().is_empty());
    jade.force = 0;
    jade.guest = true;
    assert_eq!(resolve_cleanup(&journal.plan, &owned, &[jade.clone()]).unwrap(), vec![9]);
    let mut already_owned = owned.clone();
    already_owned.insert(JADE.into());
    assert!(resolve_cleanup(&journal.plan, &already_owned, &[jade]).is_err());
    assert!(Plan::chapter9_jade(&run.binding, &already_owned, owned).is_err());
}

#[test]
fn elusia_access_and_guest_plan_are_independent_of_chapter10_clear() {
    use engage_ap_campaign_core::guests::{Journal, Phase, Plan};
    let mut binding = run().binding;
    binding.contract.contract_version = 28;
    binding.contract.scope = "campaign".into();
    binding.contract.catalogue_sha256 = engage_ap_campaign_core::contract_digest::current();
    let mut run = Run::new(binding).unwrap();
    run.receive(0, &[NetworkItem { item: 6303004, location: -1, player: 0, flags: 1 }]).unwrap();
    assert_eq!(run.distinct_story_clears(), 0);
    for mission in [11, 10] {
        assert!(!locations::access(&run, &BTreeSet::new(), mission).unwrap());
        assert!(locations::access(&run, &[0].into(), mission).unwrap());
        let context = Context::start(run.binding.key(), &run.binding.contract, mission).unwrap();
        let body = context.encode().unwrap();
        let loaded = Context::parse(&body, &run.binding.key()).unwrap();
        assert_eq!(loaded.resume(&format!("CID_M{mission:03}"), 3), Ok(mission));
        assert!(loaded.resume(&format!("CID_M{:03}", 21 - mission), 3).is_err());
    }
    assert!(!locations::access(&run, &[0].into(), 9).unwrap());
    assert!(!locations::access(&run, &[0].into(), 12).unwrap());
    assert_eq!(run.binding.contract.locations().iter().map(|loc| loc.code).collect::<BTreeSet<_>>().len(), 253);

    let owned = run.binding.contract.starting_characters.iter().cloned().collect::<BTreeSet<_>>();
    let plan = Plan::authored_wave(&run.binding, &owned, &owned, &owned, &BTreeSet::new(), 3, 11).unwrap();
    assert_eq!(plan.guests.iter().map(|g| g.effective_level).collect::<Vec<_>>(), [17, 16, 17]);
    assert!(plan.guests.iter().all(|g| !owned.contains(&g.pid)));
    let journal = Journal { plan, phase: Phase::Planned, equipment: None };
    assert_eq!(Journal::parse(&journal.encode().unwrap(), &run.binding.key()).unwrap(), journal);
}

#[test]
fn solm_keys_open_their_stages_and_guest_slots_keep_authored_levels() {
    use engage_ap_campaign_core::guests::{Journal, Phase, Plan, authored_slots};
    let mut binding = run().binding;
    binding.contract.contract_version = 28;
    binding.contract.scope = "campaign".into();
    binding.contract.catalogue_sha256 = engage_ap_campaign_core::contract_digest::current();
    let mut run = Run::new(binding).unwrap();
    let keys = [6303004, 6303005, 6303005].map(|item| NetworkItem { item, location: -1, player: 0, flags: 1 });
    run.receive(0, &keys).unwrap();
    for mission in [14, 13, 12] {
        assert!(!locations::access(&run, &[0].into(), mission).unwrap());
        assert!(locations::access(&run, &[1].into(), mission).unwrap());
        let context = Context::start(run.binding.key(), &run.binding.contract, mission).unwrap();
        let body = context.encode().unwrap();
        let loaded = Context::parse(&body, &run.binding.key()).unwrap();
        assert_eq!(loaded.resume(&format!("CID_M{mission:03}"), 3), Ok(mission));
    }
    assert!(!locations::access(&run, &[1].into(), 11).unwrap());
    assert!(locations::access(&run, &[1, 2].into(), 15).unwrap());
    let v10 = run.binding.contract.locations().into_iter().map(|loc| loc.code).collect::<BTreeSet<_>>();
    assert_eq!(v10.len(), 253);
    let mut v11 = run.binding.contract.clone();
    v11.contract_version = 28;
    v11.catalogue_sha256 = engage_ap_campaign_core::contract_digest::current();
    v11.validate().unwrap();
    let v11 = v11.locations().into_iter().map(|loc| loc.code).collect::<BTreeSet<_>>();
    assert_eq!(v10, v11);
    assert!(v11.is_subset(&v10));

    let owned = run.binding.contract.starting_characters.iter().cloned().collect::<BTreeSet<_>>();
    for (mission, levels) in [(12, [17, 16, 16]), (13, [18, 16, 16])] {
        let plan = Plan::authored_wave(&run.binding, &owned, &owned, &owned, &BTreeSet::new(), 3, mission).unwrap();
        assert_eq!(plan.guests.iter().map(|g| g.effective_level).collect::<Vec<_>>(), levels);
        assert!(plan.guests.iter().all(|g| !owned.contains(&g.pid)));
        assert!(!authored_slots(mission).iter().any(|slot| slot.pid.contains("村人")));
        let journal = Journal { plan, phase: Phase::Planned, equipment: None };
        assert_eq!(Journal::parse(&journal.encode().unwrap(), &run.binding.key()).unwrap(), journal);
    }
}

#[test]
fn solm_stage_two_requires_two_applied_keys_and_pins_native_guest_roles() {
    use engage_ap_campaign_core::guests::{resolve_cleanup, Actor, Journal, Phase, Plan, SEADALL};

    let mut binding = run().binding;
    binding.contract.contract_version = 28;
    binding.contract.scope = "campaign".into();
    binding.contract.catalogue_sha256 = engage_ap_campaign_core::contract_digest::current();
    let mut run = Run::new(binding).unwrap();
    let keys = [6303005; 2].map(|item| NetworkItem { item, location: -1, player: 0, flags: 1 });
    run.receive(0, &keys).unwrap();
    assert_eq!(run.distinct_story_clears(), 0);
    for mission in [16, 15] {
        assert!(!locations::access(&run, &BTreeSet::new(), mission).unwrap());
        assert!(!locations::access(&run, &[0].into(), mission).unwrap());
        assert!(locations::access(&run, &[0, 1].into(), mission).unwrap());
        let context = Context::start(run.binding.key(), &run.binding.contract, mission).unwrap();
        let body = context.encode().unwrap();
        assert_eq!(Context::parse(&body, &run.binding.key()).unwrap(), context);
        assert!(Context::parse(&body.replace("\"schema\":1", "\"schema\":99"), &run.binding.key()).is_err());
    }
    assert!(locations::access(&run, &[0].into(), 14).unwrap());
    assert!(!locations::access(&run, &[0, 1].into(), 17).unwrap());
    let checks = run.binding.contract.locations().into_iter().map(|l| l.code).collect::<BTreeSet<_>>();
    assert_eq!(checks.len(), 253);

    let owned = run.binding.contract.starting_characters.iter()
        .filter(|pid| pid.as_str() != SEADALL).cloned().collect::<BTreeSet<_>>();
    let plan = Plan::chapter15_seadall(&run.binding, &owned, owned.clone()).unwrap();
    assert_eq!(plan.guests[0].displayed_level, 15);
    let journal = Journal { plan, phase: Phase::Planned, equipment: None };
    assert_eq!(Journal::parse(&journal.encode().unwrap(), &run.binding.key()).unwrap(), journal);
    let mut actor = Actor { index: 9, pid: SEADALL.into(), class: "JID_ダンサー".into(), force: 2, guest: false };
    assert!(resolve_cleanup(&journal.plan, &owned, &[actor.clone()]).unwrap().is_empty());
    actor.force = 0;
    actor.guest = true;
    assert_eq!(resolve_cleanup(&journal.plan, &owned, &[actor]).unwrap(), vec![9]);
    let mut with_seadall = owned.clone();
    with_seadall.insert(SEADALL.into());
    assert!(Plan::chapter15_seadall(&run.binding, &with_seadall, owned.clone()).is_err());

    let mut observed_promoted_guest = false;
    for i in 0..12 {
        let contract = &mut run.binding.contract;
        contract.class_seed = format!("solm-wave-{i}");
        contract.class_options.randomize_characters = i % 2 == 1;
        let start = start_policy::generate(&contract.class_seed, contract.class_options).unwrap();
        contract.starting_characters = start.characters.into_iter().map(|p| p.pid).collect();
        contract.starting_emblems = start.emblems;
        let owned: BTreeSet<_> = contract.starting_characters.iter().cloned().collect();
        let plan = Plan::authored_wave(&run.binding, &owned, &owned, &owned, &BTreeSet::new(), 2, 16).unwrap();
        assert_eq!(plan.guests.len(), 2);
        for g in plan.guests {
            assert_eq!(g.effective_level, 20);
            assert!(!owned.contains(&g.pid));
            if g.internal_level > 0 {
                assert_eq!((g.displayed_level, g.internal_level), (3, 17));
                observed_promoted_guest = true;
            }
        }
    }
    assert!(observed_promoted_guest);
}

#[test]
fn chapter17_uses_firenes_second_applied_key_and_its_own_save_context() {
    let mut binding = run().binding;
    binding.contract.contract_version = 28;
    binding.contract.scope = "campaign".into();
    binding.contract.catalogue_sha256 = engage_ap_campaign_core::contract_digest::current();
    let mut run = Run::new(binding).unwrap();
    let keys = [6303002, 6303005, 6303005, 6303002].map(|item| NetworkItem {
        item, location: -1, player: 0, flags: 1,
    });
    run.receive(0, &keys).unwrap();
    assert_eq!(run.distinct_story_clears(), 0);
    assert!(locations::access(&run, &[0].into(), 4).unwrap());
    assert!(!locations::access(&run, &[0, 1, 2].into(), 17).unwrap());
    assert!(locations::access(&run, &[0, 3].into(), 17).unwrap());
    assert!(!locations::access(&run, &[0, 3].into(), 16).unwrap());
    assert!(!locations::access(&run, &[0, 1, 2, 3].into(), 18).unwrap());

    let context = Context::start(run.binding.key(), &run.binding.contract, 17).unwrap();
    let body = context.encode().unwrap();
    assert_eq!(Context::parse(&body, &run.binding.key()).unwrap().resume("CID_M017", 5), Ok(17));
    assert!(Context::parse(&body.replace("\"schema\":1", "\"schema\":99"), &run.binding.key()).is_err());

    let checks: BTreeSet<_> = run.binding.contract.locations().into_iter().map(|l| l.code).collect();
    let mut old_binding = run.binding.clone();
    old_binding.contract.contract_version = 28;
    old_binding.contract.scope = "campaign".into();
    old_binding.contract.catalogue_sha256 = engage_ap_campaign_core::contract_digest::current();
    let mut old = Run::new(old_binding).unwrap();
    old.receive(0, &keys).unwrap();
    assert!(locations::access(&old, &[0, 3].into(), 17).unwrap());
    let old_checks = old.binding.contract.locations().into_iter().map(|l| l.code).collect();
    assert_eq!(checks.len(), 253);
    assert_eq!(
        checks.difference(&old_checks).copied().collect::<Vec<_>>(),
        Vec::<i64>::new()
    );
    assert!(old_checks.is_subset(&checks));
}

#[test]
fn elusia_second_stage_requires_its_own_keys_and_preserves_contact_actor_roles() {
    use engage_ap_campaign_core::guests::{resolve_cleanup, Actor, Journal, Phase, Plan, LINDEN, SAPHIR};

    let mut binding = run().binding;
    binding.contract.contract_version = 28;
    binding.contract.scope = "campaign".into();
    binding.contract.catalogue_sha256 = engage_ap_campaign_core::contract_digest::current();
    let mut run = Run::new(binding).unwrap();
    let keys = [6303004, 6303002, 6303002, 6303004].map(|item| NetworkItem {
        item, location: -1, player: 0, flags: 1,
    });
    run.receive(0, &keys).unwrap();
    assert_eq!(run.distinct_story_clears(), 0);
    assert!(locations::access(&run, &[0].into(), 11).unwrap());
    for mission in [20, 19, 18] {
        assert!(!locations::access(&run, &[0, 1, 2].into(), mission).unwrap());
        assert!(locations::access(&run, &[0, 3].into(), mission).unwrap());
        let context = Context::start(run.binding.key(), &run.binding.contract, mission).unwrap();
        let body = context.encode().unwrap();
        assert_eq!(Context::parse(&body, &run.binding.key()).unwrap().resume(&format!("CID_M{mission:03}"), 5), Ok(mission));
    }
    assert!(!locations::access(&run, &[0, 3].into(), 21).unwrap());
    assert_eq!(run.binding.contract.locations().iter().map(|row| row.code).collect::<BTreeSet<_>>().len(), 253);

    let owned: BTreeSet<_> = run.binding.contract.starting_characters.iter()
        .filter(|pid| ![LINDEN, SAPHIR].contains(&pid.as_str())).cloned().collect();
    for (mission, pid, force, displayed, internal) in [
        (18, LINDEN, 1, 5, 18),
        (19, SAPHIR, 2, 7, 19),
    ] {
        let plan = Plan::elusia_contact(&run.binding, &owned, owned.clone(), mission).unwrap();
        let guest = &plan.guests[0];
        assert_eq!((guest.pid.as_str(), guest.displayed_level, guest.internal_level), (pid, displayed, internal));
        let mut actor = Actor { index: 7, pid: pid.into(), class: guest.class.clone(), force, guest: false };
        assert!(resolve_cleanup(&plan, &owned, &[actor.clone()]).unwrap().is_empty());
        actor.force = 0;
        actor.guest = true;
        assert_eq!(resolve_cleanup(&plan, &owned, &[actor]).unwrap(), vec![7]);
        let journal = Journal { plan, phase: Phase::Active, equipment: Some(Vec::new()) };
        assert_eq!(Journal::parse(&journal.encode().unwrap(), &run.binding.key()).unwrap(), journal);
        let mut already_owned = owned.clone();
        already_owned.insert(pid.into());
        assert!(Plan::elusia_contact(&run.binding, &already_owned, owned.clone(), mission).is_err());
    }
}

#[test]
fn lythos_key_opens_both_routes_without_a_clear_and_guest_levels_follow_the_slots() {
    use engage_ap_campaign_core::guests::{authored_slots, Journal, Phase, Plan};

    let mut binding = run().binding;
    binding.contract.contract_version = 28;
    binding.contract.scope = "campaign".into();
    binding.contract.catalogue_sha256 = engage_ap_campaign_core::contract_digest::current();
    let mut run = Run::new(binding).unwrap();
    let key = NetworkItem { item: 6303001, location: -1, player: 0, flags: 1 };
    run.receive(0, &[key]).unwrap();
    assert_eq!(run.distinct_story_clears(), 0);
    for (mission, level, position) in [(22, 35, [12, 25]), (21, 12, [13, 6])] {
        assert!(!locations::access(&run, &BTreeSet::new(), mission).unwrap());
        assert!(locations::access(&run, &[0].into(), mission).unwrap());
        assert_eq!(authored_slots(mission)[0].destination, position);
        let context = Context::start(run.binding.key(), &run.binding.contract, mission).unwrap();
        let encoded = context.encode().unwrap();
        assert_eq!(Context::parse(&encoded, &run.binding.key()).unwrap().resume(&format!("CID_M{mission:03}"), 3), Ok(mission));

        let owned: BTreeSet<_> = run.binding.contract.starting_characters.iter().cloned().collect();
        let plan = Plan::authored_wave(&run.binding, &owned, &owned, &owned, &BTreeSet::new(), 1, mission).unwrap();
        assert_eq!(plan.guests.len(), 1);
        let guest = &plan.guests[0];
        assert_eq!(guest.effective_level, level);
        assert!(!owned.contains(&guest.pid));
        assert_eq!(guest.displayed_level + guest.internal_level, level);
        let journal = Journal { plan, phase: Phase::Planned, equipment: None };
        assert_eq!(Journal::parse(&journal.encode().unwrap(), &run.binding.key()).unwrap(), journal);
    }
    assert!(!locations::access(&run, &[0].into(), 20).unwrap());
    assert!(!locations::access(&run, &[0].into(), 23).unwrap());
    let checks = run.binding.contract.locations();
    assert_eq!(checks.iter().map(|row| row.code).collect::<BTreeSet<_>>().len(), 253);
    assert_eq!(checks.iter().filter(|row| row.mission==21).count(), 6);
    assert_eq!(checks.iter().filter(|row| row.mission==22).count(), 17);
    assert_eq!(checks.iter().filter(|row| row.mission==22 && row.key.contains(".emblem.")).count(), 12);
}

#[test]
fn gradlon_routes_require_only_its_key_and_stop_before_the_final_battle() {
    let mut binding = run().binding;
    binding.contract.contract_version = 28;
    binding.contract.scope = "campaign".into();
    binding.contract.catalogue_sha256 = engage_ap_campaign_core::contract_digest::current();
    let mut run = Run::new(binding).unwrap();
    let items = [6303001, 6303006].map(|item| NetworkItem {
        item, location: -1, player: 0, flags: 1,
    });
    run.receive(0, &items).unwrap();
    assert_eq!(run.distinct_story_clears(), 0);
    for mission in [25, 24, 23] {
        assert!(!locations::access(&run, &[0].into(), mission).unwrap());
        assert!(locations::access(&run, &[1].into(), mission).unwrap());
        let context = Context::start(run.binding.key(), &run.binding.contract, mission).unwrap();
        let body = context.encode().unwrap();
        assert_eq!(Context::parse(&body, &run.binding.key()).unwrap().resume(&format!("CID_M{mission:03}"), 5), Ok(mission));
    }
    assert!(!locations::access(&run, &[1].into(), 22).unwrap());
    assert!(!locations::access(&run, &[0, 1].into(), 26).unwrap());
    let locations = run.binding.contract.locations();
    assert_eq!(locations.iter().map(|r| r.code).collect::<BTreeSet<_>>().len(), 253);
    assert!(locations.iter().all(|r| r.mission <= 115));
    assert_eq!(locations.iter().filter(|r| (23..=25).contains(&r.mission)).count(), 12);

    let mut old = run.binding.contract.clone();
    old.contract_version = 28;
    old.scope = "campaign".into();
    old.catalogue_sha256 = engage_ap_campaign_core::contract_digest::current();
    assert!(old.validate().is_ok());
    assert_eq!(old.locations().len(), 253);
}

#[test]
fn trials_require_applied_receipts_and_exclude_side_clears_from_readiness() {
    use engage_ap_campaign_core::goal::Goal;
    let mut binding = run().binding;
    binding.contract.contract_version = 28;
    binding.contract.scope = "campaign".into();
    binding.contract.catalogue_sha256 = engage_ap_campaign_core::contract_digest::current();
    binding.contract.goal = Some(Goal::StoryClears { required: 20 });
    binding.contract.validate().unwrap();
    assert_eq!(binding.contract.locations().len(), 253);
    assert!(engage_ap_campaign_core::mission::supported(&binding.contract, 107));

    binding.contract.contract_version = 28;
    binding.contract.scope = "campaign".into();
    binding.contract.catalogue_sha256 = engage_ap_campaign_core::contract_digest::current();
    let mut run = Run::new(binding).unwrap();
    let locations = run.binding.contract.locations();
    assert_eq!(locations.len(), 253);
    let story: Vec<_> = locations.iter().filter(|location| {
        (1..=25).contains(&location.mission) && location.key.ends_with(".clear")
    }).map(|location| location.code).collect();

    let corrin = locations::paralogue(107).unwrap();
    let emblem = corrin.emblem.as_ref().unwrap();
    let emblem_code = engage_ap_campaign_core::catalogue::catalogue().emblems.iter()
        .find(|entry| &entry.id == emblem).unwrap().code;
    run.receive(0, &[6303002, 6303002, emblem_code, 6303001].map(|item| NetworkItem {
        item, location: -1, player: 0, flags: 1,
    })).unwrap();
    run.server_checks.extend(story[..12].iter().copied());
    run.local_checks.insert(6310309);
    assert!(!locations::paralogue_access(&run, &[0, 1, 2].into(), corrin).unwrap());
    run.local_checks.insert(story[12]);
    assert!(!locations::paralogue_access(&run, &[0, 2].into(), corrin).unwrap());
    assert_eq!(locations::paralogue_access(&run, &[0, 1].into(), corrin).unwrap(),
        run.binding.contract.starting_emblems.contains(emblem));
    assert!(locations::paralogue_access(&run, &[0, 1, 2].into(), corrin).unwrap());

    let connector = locations::paralogue(115).unwrap();
    run.server_checks.extend(story[13..17].iter().copied());
    assert!(locations::paralogue_access(&run, &[3].into(), connector).unwrap());
    assert!(!locations::paralogue_access(&run, &[0, 1, 2].into(), connector).unwrap());
    for mission in 103..=115 {
        let route = locations::paralogue(mission).unwrap();
        assert!(engage_ap_campaign_core::mission::supported(&run.binding.contract, mission));
        let chests = match mission { 108 => 2, 114 => 4, _ => 0 };
        assert_eq!(locations.iter().filter(|location| location.mission == mission).count(), 1 + chests + if mission == 106 { 2 } else { 0 } + [3, 4, 4, 3, 3, 3, 3, 7, 3, 3, 3, 4, 3][usize::from(mission - 103)]);
        let ctx = Context::start(run.binding.key(), &run.binding.contract, mission).unwrap();
        let restored = Context::parse(&ctx.encode().unwrap(), &run.binding.key()).unwrap();
        assert_eq!(restored.resume(&route.chapter_id, 3), Ok(mission));
        assert!(restored.resume("CID_S002", 3).is_err());
    }
}

#[test]
fn current_shop_stock_is_price_gated_and_exhausted_run_wide() {
    use engage_ap_campaign_core::{goal::Goal, shops::{self, Availability}};
    let mut binding = run().binding;
    binding.contract.contract_version = 28;
    binding.contract.scope = "campaign".into();
    binding.contract.catalogue_sha256 = engage_ap_campaign_core::contract_digest::current();
    binding.contract.goal = Some(Goal::StoryClears { required: 20 });
    let off = Run::new(binding.clone()).unwrap();
    assert_eq!(off.binding.contract.locations().len(), 253);
    assert!(shops::catalogue().iter().all(|stock| stock.availability(&off).is_none()));

    binding.contract.contract_version = 28;
    binding.contract.scope = "campaign-shopsanity".into();
    binding.contract.catalogue_sha256 = engage_ap_campaign_core::contract_digest::current();
    let mut legacy = Run::new(binding.clone()).unwrap();
    binding.contract.catalogue_sha256 = "mismatch".into();
    assert!(Run::new(binding.clone()).is_err());
    binding.contract.catalogue_sha256 = engage_ap_campaign_core::contract_digest::current();
    let mut run = Run::new(binding).unwrap();
    let locations = run.binding.contract.locations();
    assert_eq!(locations.len(), 263);
    assert_eq!(legacy.binding.contract.locations().iter().map(|l| l.code).collect::<Vec<_>>(),
        locations.iter().map(|l| l.code).collect::<Vec<_>>());
    let expensive = shops::catalogue().last().unwrap();
    assert_eq!(expensive.availability(&run), Some(Availability::Available));
    assert_eq!(shops::quote(&run, expensive, 2000), Err("Not enough gold."));
    assert_eq!(shops::quote(&run, expensive, 2500), Ok(0));
    assert_eq!(locations.iter().map(|location| location.code).collect::<BTreeSet<_>>().len(), 263);
    assert_eq!(shops::catalogue().iter().map(|stock| stock.price).sum::<u32>(), 15_000);
    let story: Vec<_> = locations.iter().filter(|location| {
        (1..=25).contains(&location.mission) && location.key.ends_with(".clear")
    }).map(|location| location.code).collect();
    for (clears, code) in story.into_iter().take(20).enumerate() {
        for stock in shops::catalogue() {
            assert_eq!(stock.availability(&legacy), Some(Availability::Available));
            assert_eq!(stock.availability(&run), Some(Availability::Available));
        }
        legacy.server_checks.insert(code);
        run.server_checks.insert(code);
    }
    let first = &shops::catalogue()[0];
    let second = &shops::catalogue()[1];
    run.local_checks.insert(first.location.code);
    run.server_checks.insert(second.location.code);
    assert_eq!(first.availability(&run), Some(Availability::SoldOut));
    assert_eq!(second.availability(&run), Some(Availability::SoldOut));
    assert_eq!(run.distinct_story_clears(), 20);
    run.validate().unwrap();
}


#[test]
fn shop_purchases_verify_debit_before_recording_and_fail_closed() {
    use engage_ap_campaign_core::{goal::Goal, shops::{self, Debit, Purchase, PurchaseBackend}};
    #[derive(Default)]
    struct Wallet {
        gold: u32,
        pending: Option<Debit>,
        receipt: Option<i64>,
        fail_write: bool,
        fail_debit: bool,
        fail_clear: bool,
        concurrent_check: bool,
    }

    impl PurchaseBackend for Wallet {
        fn gold(&mut self) -> Result<u32, &'static str> { Ok(self.gold) }
        fn set_gold(&mut self, amount: u32) -> Result<(), &'static str> {
            assert!(self.pending.is_some());
            if !self.fail_debit { self.gold = amount; }
            Ok(())
        }
        fn begin_debit(&mut self, debit: Debit) -> Result<(), &'static str> {
            if self.pending.is_some() { return Err(shops::RECOVERY); }
            self.pending = Some(debit);
            Ok(())
        }
        fn clear_debit(&mut self) -> Result<(), &'static str> {
            if self.fail_clear { return Err("native clear failed"); }
            self.pending = None;
            Ok(())
        }
        fn record_check(&mut self, code: i64) -> Result<bool, &'static str> {
            let debit = self.pending.unwrap();
            assert_eq!((debit.code, debit.after), (code, self.gold));
            if self.fail_write { return Err("journal write failed"); }
            if self.concurrent_check { return Ok(false); }
            self.receipt = Some(code);
            Ok(true)
        }
    }

    let mut binding = run().binding;
    binding.contract.contract_version = 28;
    binding.contract.scope = "campaign-shopsanity".into();
    binding.contract.catalogue_sha256 = engage_ap_campaign_core::contract_digest::current();
    binding.contract.goal = Some(Goal::StoryClears { required: 20 });
    let mut run = Run::new(binding).unwrap();
    let stock = &shops::catalogue()[0];
    let mut wallet = Wallet { gold: 499, ..Wallet::default() };
    assert_eq!(shops::purchase(&run, stock, &mut wallet), Err("Not enough gold."));
    assert_eq!((wallet.gold, wallet.pending, wallet.receipt), (499, None, None));
    wallet.gold = 2000;
    let mut other_wallet = Wallet { gold: 2000, ..Wallet::default() };
    assert!(matches!(shops::purchase(&run, &shops::catalogue()[2], &mut other_wallet), Ok(Purchase::Bought(_))));

    let debit = Debit { code: stock.location.code, before: 2000, after: 1500 };
    assert_eq!(shops::purchase(&run, stock, &mut wallet), Ok(Purchase::Bought(debit)));
    assert_eq!((wallet.gold, wallet.pending, wallet.receipt), (1500, None, Some(debit.code)));

    let mut old_save = Wallet { gold: 2000, ..Wallet::default() };
    let mut sold_out = run.clone();
    sold_out.local_checks.insert(debit.code);
    assert_eq!(shops::purchase(&sold_out, stock, &mut old_save), Err("This AP stock is sold out."));
    sold_out.local_checks.clear();
    sold_out.server_checks.insert(debit.code);
    assert_eq!(shops::purchase(&sold_out, stock, &mut old_save), Err("This AP stock is sold out."));
    assert_eq!((old_save.gold, old_save.pending, old_save.receipt), (2000, None, None));

    let mut raced = Wallet { gold: 2000, concurrent_check: true, ..Wallet::default() };
    assert_eq!(shops::purchase(&run, stock, &mut raced), Ok(Purchase::SoldOut));
    assert_eq!((raced.gold, raced.pending, raced.receipt), (2000, None, None));

    let mut unreadable_debit = Wallet { gold: 2000, fail_debit: true, ..Wallet::default() };
    assert_eq!(shops::purchase(&run, stock, &mut unreadable_debit), Err(shops::RECOVERY));
    assert_eq!((unreadable_debit.gold, unreadable_debit.pending, unreadable_debit.receipt),
        (2000, Some(debit), None));

    let mut failed = Wallet { gold: 2000, fail_write: true, ..Wallet::default() };
    assert_eq!(shops::purchase(&run, stock, &mut failed), Err(shops::RECOVERY));
    assert_eq!((failed.gold, failed.pending, failed.receipt), (1500, Some(debit), None));
    assert_eq!(shops::purchase(&run, stock, &mut failed), Err(shops::RECOVERY));
    assert_eq!(failed.gold, 1500);

    let mut cleanup_failed = Wallet { gold: 2000, fail_clear: true, ..Wallet::default() };
    assert_eq!(shops::purchase(&run, stock, &mut cleanup_failed), Err(shops::RECOVERY));
    assert_eq!((cleanup_failed.gold, cleanup_failed.pending, cleanup_failed.receipt),
        (1500, Some(debit), Some(debit.code)));
    run.local_checks.insert(debit.code);
    assert_eq!(shops::purchase(&run, stock, &mut cleanup_failed), Err("This AP stock is sold out."));
    assert_eq!(cleanup_failed.gold, 1500);
}

#[test]
fn both_secret_book_carriers_resolve_to_one_check() {
    use engage_ap_campaign_core::loot::{carried_check, catalogue};
    let rows = catalogue();
    for (pid, spawn) in [("PID_M008_異形兵_アクスファイター", (14, 7)), ("PID_M008_イルシオン兵_マージ", (5, 2))] {
        let book = carried_check(rows, 8, pid, "IID_秘伝の書", 1, spawn).unwrap();
        assert_eq!(book.location.code, 6310216);
    }
    assert!(rows.iter().all(|row| row.location.code != 6310218));
    assert_eq!(carried_check(rows, 8, "PID_M008_イルシオン兵_マージ", "IID_ウィンド", 0, (14, 4)).unwrap().location.code, 6310217);
}
