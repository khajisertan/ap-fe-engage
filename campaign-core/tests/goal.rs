use engage_ap_campaign_core::{
    goal::Goal,
    mission::{completion_location, supported, Context},
    run::{Binding, Contract, Run},
};

fn run(goal: Goal) -> Run {
    let seed = "campaign-goal-offline";
    let mut contract = Contract::current(seed, Default::default()).unwrap();
    contract.scope = "campaign-xenologue-divine-shopsanity".into();
    contract.goal = Some(goal);
    Run::new(Binding { seed: seed.into(), team: 0, slot: 1, contract }).unwrap()
}

fn complete(run: &mut Run, mission: u8) {
    let mut context = Context::start(run.binding.key(), &run.binding.contract, mission).unwrap();
    context.completed = true;
    context.commit_to(run).unwrap();
}

#[test]
fn sombron_unlock_counts_distinct_story_clears_and_victory_requires_the_final_battle() {
    let goal = Goal::StoryClears { required: 2 };
    let mut run = run(goal);
    complete(&mut run, 4);
    complete(&mut run, 101);
    run.server_checks.extend(run.local_checks.iter());
    let progress = goal.final_battle_progress(&run).unwrap();
    assert_eq!(progress.current, 1);
    assert!(!progress.final_battle_unlocked());
    complete(&mut run, 5);
    assert!(goal.final_battle_progress(&run).unwrap().final_battle_unlocked());
    assert!(!run.final_victory);
    complete(&mut run, 26);
    assert!(run.final_victory);
    assert_eq!(run.distinct_story_clears(), 2);
}

#[test]
fn chapter_eleven_requires_each_story_clear_and_persists_offline_victory() {
    let mut run = run(Goal::ClearThroughChapter { chapter: 11 });
    assert!(supported(&run.binding.contract, 101));
    assert!(supported(&run.binding.contract, 102));
    for excluded in [12, 26, 117, 122] {
        assert!(!supported(&run.binding.contract, excluded));
        assert!(completion_location(&run.binding.contract, excluded).is_none());
    }
    run.receive(0, &[engage_ap_campaign_core::NetworkItem {
        item: 6303005, location: -2, player: 0, flags: 0,
    }]).unwrap();
    assert!(engage_ap_campaign_core::locations::regional_entitlement(&run, &[0].into(), 12).unwrap());
    assert!(!engage_ap_campaign_core::locations::access(&run, &[0].into(), 12).unwrap());
    for chapter in (1..=9).chain([11, 101, 102, 11]) {
        complete(&mut run, chapter);
    }
    assert_eq!(run.distinct_story_clears(), 10);
    assert!(!run.final_victory);
    let before = run.clone();
    complete(&mut run, 10);
    assert!(run.final_victory);
    assert_eq!(run.distinct_story_clears(), 11);
    let old = engage_ap_campaign_core::run::encode(&before).unwrap();
    let new = engage_ap_campaign_core::run::encode(&run).unwrap();
    assert_eq!(engage_ap_campaign_core::run::select([Some(&new), Some(&old)]).unwrap(), Some(run));
}

#[test]
fn validates_goal_and_cutoff_bounds() {
    for invalid in [0, 26] {
        assert!(Goal::StoryClears { required: invalid }.validate().is_err());
        assert!(Goal::ClearThroughChapter { chapter: invalid }.validate().is_err());
    }
    let mut first = run(Goal::ClearThroughChapter { chapter: 1 });
    assert!(first.binding.contract.locations().iter().all(|row| row.mission <= 1));
    complete(&mut first, 1);
    assert!(first.final_victory);
    let last = run(Goal::ClearThroughChapter { chapter: 25 });
    assert!(supported(&last.binding.contract, 25));
    assert!(!supported(&last.binding.contract, 26));
    let mut binding = last.binding;
    binding.contract.goal = None;
    assert!(Run::new(binding).is_err());
}
