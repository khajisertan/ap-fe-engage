use engage_ap_campaign_core::{run::{Run,Binding,Contract},mission::{Context,completion_location}};
fn run()->Run{Run::new(Binding{seed:"staging".into(),team:0,slot:1,contract:Contract::current("staging",Default::default()).unwrap()}).unwrap()}
#[test]fn save_reload_retains_only_saved_pending_and_retreat_discards(){
 let mut run=run();let mut c=Context::start(run.binding.key(), &run.binding.contract, 4).unwrap();
 let locations:Vec<_>=run.binding.contract.locations().into_iter().filter(|l|l.mission==4).collect();assert!(locations.len()>2);
 c.stage(&run.binding.contract,4,&locations[0].key).unwrap();let saved=c.encode().unwrap();
 c.stage(&run.binding.contract,4,&locations[1].key).unwrap();assert_eq!(c.pending_checks.len(),2);
 assert!(c.commit_to(&mut run).is_err());assert!(run.local_checks.is_empty());
 let restored=Context::parse(&saved,&run.binding.key()).unwrap();assert_eq!(restored.pending_checks.len(),1);
 let abandoned=Context::idle(run.binding.key());assert!(abandoned.pending_checks.is_empty());
 let next=Context::start(run.binding.key(), &run.binding.contract, 4).unwrap();assert!(next.pending_checks.is_empty());assert!(run.local_checks.is_empty());
}
#[test]fn completion_commits_all_and_retries_are_idempotent_even_after_old_save(){
 let mut run=run();let mut c=Context::start(run.binding.key(), &run.binding.contract, 4).unwrap();
 for l in run.binding.contract.locations().into_iter().filter(|l|l.mission==4){c.stage(&run.binding.contract,4,&l.key).unwrap();}
 let saved=c.encode().unwrap();c.completed=true;let count=c.pending_checks.len();assert_eq!(c.commit_to(&mut run).unwrap(),count);
 assert!(run.local_checks.contains(&completion_location(&run.binding.contract,4).unwrap().code));assert_eq!(c.commit_to(&mut run).unwrap(),0);
 let mut older=Context::parse(&saved,&run.binding.key()).unwrap();older.completed=true;assert_eq!(older.commit_to(&mut run).unwrap(),0);
}
#[test]fn invalid_batch_is_atomic_and_hub_checks_cannot_be_staged(){
 let mut run=run();let mut c=Context::start(run.binding.key(), &run.binding.contract, 4).unwrap();
 assert!(c.stage(&run.binding.contract,0,"shop").is_err());assert!(c.stage(&run.binding.contract,5,"clear").is_err());
 c.pending_checks.insert(-1);c.completed=true;assert!(c.commit_to(&mut run).is_err());assert!(run.local_checks.is_empty());
 c.pending_checks.clear();c.binding="foreign".into();assert!(c.commit_to(&mut run).is_err());
}
#[test]fn final_victory_and_its_batch_commit_together(){let mut run=run();let mut c=Context::start(run.binding.key(), &run.binding.contract, 26).unwrap();c.completed=true;assert!(c.commit_to(&mut run).is_ok());assert!(run.final_victory);}

#[test]
fn post_battle_acquisitions_join_an_already_committed_chapter_exactly_once() {
    for (mission, key, code) in [
        (2, "opening.chapter2.item.liberation", 6310005),
        (3, "opening.chapter3.emblem.sigurd", 6310009),
    ] {
        let mut run = run();
        let binding = run.binding.clone();
        let mut context = Context::start(binding.key(), &binding.contract, mission).unwrap();
        assert!(context.commit_to(&mut run).is_err());
        assert!(run.local_checks.is_empty());

        context.completed = true;
        assert_eq!(context.commit_to(&mut run), Ok(1));
        assert!(!run.local_checks.contains(&code));
        context.completed = false;
        assert!(context.stage(&binding.contract, mission, key).unwrap());
        context.completed = true;
        let saved = Context::parse(&context.encode().unwrap(), &binding.key()).unwrap();
        assert_eq!(context.commit_to(&mut run), Ok(1));
        assert!(run.local_checks.contains(&code));
        assert_eq!(context.commit_to(&mut run), Ok(0));
        assert_eq!(saved.commit_to(&mut run), Ok(0));
    }
}
