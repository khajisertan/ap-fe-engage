use engage_client_policy_tests::completion_loot_policy::{Mode,Point};
#[test]
fn transient_completion_fault_fires_only_before_the_first_check_commit(){
 let mode=Mode::parse("completion_check_once").unwrap();
 assert!(mode.rejects(Point::CompletionCheck,false));
 assert!(!mode.rejects(Point::CompletionCheck,true));
 assert!(!mode.rejects(Point::CompletionContext,false));
 assert!(!mode.rejects(Point::DeliveryAfterMutation,false));
 assert_eq!(mode.name(),"completion_check_once");
}

#[test]
fn queued_loot_fault_stages_once_and_does_not_block_the_retry_flush(){
 let mode=Mode::parse("loot_record_once").unwrap();
 assert!(mode.rejects(Point::LootRecord,false));
 assert!(!mode.rejects(Point::LootRecord,true));
 assert!(!mode.rejects(Point::LootStage,false));
 assert!(!mode.rejects(Point::LootFlush,false));
}
