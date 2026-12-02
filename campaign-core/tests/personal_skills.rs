use engage_ap_campaign_core::{
    catalogue::{catalogue, ClassOptions},
    personal_skills::{assignment, owned_assignments},
    run::Contract,
    NetworkItem,
};

#[test]
fn assignment_covers_playable_characters_and_is_stable_by_seed_and_pid() {
    let mut contract = Contract::current("personal-skill-test", ClassOptions::default()).unwrap();
    assert!(owned_assignments(&contract, []).is_empty());
    contract.randomize_personal_skills = true;
    assert!(catalogue().dlc_characters.iter().all(|person| assignment(&contract, &person.id).is_none()));
    contract.scope = "campaign-xenologue".into();
    let mut other = contract.clone();
    other.class_seed = "another-personal-skill-test".into();
    let mut different = 0;
    for person in catalogue().characters.iter().chain(&catalogue().dlc_characters) {
        let swap = assignment(&contract, &person.id).unwrap();
        assert_ne!(swap.original, swap.replacement, "{}", person.name);
        assert_eq!(swap, assignment(&contract, &person.id).unwrap());
        different += usize::from(Some(swap) != assignment(&other, &person.id));
    }
    assert!(different > 1);
}

#[test]
fn the_full_pool_is_available_except_for_alears_adjacency_exclusion() {
    let mut contract = Contract::current("personal-skill-pool", ClassOptions::default()).unwrap();
    contract.randomize_personal_skills = true;
    let alear = "PID_リュール";
    let anna = "PID_アンナ";
    let base_pool: std::collections::BTreeSet<_> = catalogue().characters.iter()
        .map(|person| assignment(&contract, &person.id).unwrap().original)
        .collect();
    let adjacency = ["SID_白の忠誠", "SID_碧の信仰", "SID_緋い声援"];
    let mut alear_rolls = std::collections::BTreeSet::new();
    let mut anna_rolls = std::collections::BTreeSet::new();
    for seed in 0..2048 {
        contract.class_seed = format!("pool-{seed}");
        alear_rolls.insert(assignment(&contract, alear).unwrap().replacement);
        anna_rolls.insert(assignment(&contract, anna).unwrap().replacement);
    }
    let alear_original = assignment(&contract, alear).unwrap().original;
    let anna_original = assignment(&contract, anna).unwrap().original;
    assert_eq!(alear_rolls, base_pool.iter().copied()
        .filter(|sid| *sid != alear_original && !adjacency.contains(sid)).collect());
    assert_eq!(anna_rolls, base_pool.iter().copied().filter(|sid| *sid != anna_original).collect());
}

#[test]
fn a_temporary_contact_gains_an_assignment_only_after_permanent_ownership() {
    let mut contract = Contract::current("personal-skill-ownership", ClassOptions::default()).unwrap();
    contract.randomize_personal_skills = true;
    let jade = catalogue().characters.iter().find(|person| person.name == "Jade").unwrap();
    let guest = engage_ap_campaign_core::guests::JADE;
    let starter_assignments = owned_assignments(&contract, []);
    assert_eq!(starter_assignments.len(), contract.starting_characters.len());
    assert!(!starter_assignments.contains_key(guest));
    let first = NetworkItem { item: jade.code.unwrap(), location: -1, player: 0, flags: 0 };
    let duplicate = NetworkItem { location: -2, ..first.clone() };
    let promoted = owned_assignments(&contract, [&first]);
    assert_eq!(promoted.len(), starter_assignments.len() + 1);
    assert!(promoted.contains_key(guest));
    assert_eq!(promoted, owned_assignments(&contract, [&duplicate, &first]));
}
