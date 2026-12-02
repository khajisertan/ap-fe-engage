use engage_ap_campaign_core::mission_rewards::*;
#[derive(Clone,Default)]struct Bank{body:Option<String>,gold:u32,writes:u32,fail_write:Option<u32>,fail_from:Option<u32>,fail_gold:bool}
impl Backend for Bank{
 fn read(&mut self)->Result<Option<String>,&'static str>{Ok(self.body.clone())}
 fn write(&mut self,s:&str)->Result<(),&'static str>{self.writes+=1;if self.fail_write==Some(self.writes)||self.fail_from.is_some_and(|v|self.writes>=v){return Err("write_failed");}self.body=Some(s.into());Ok(())}
 fn gold(&mut self)->Result<u32,&'static str>{Ok(self.gold)}
 fn set_gold(&mut self,n:u32)->Result<(),&'static str>{self.gold=n;if self.fail_gold{Err("setter_unverified")}else{Ok(())}}
}
fn start(b:&mut Bank,m:u8,l:u8,replay:bool){let mut s=load(b,"run").unwrap();s.begin(m,l,replay).unwrap();persist(b,&s).unwrap();}
fn complete(b:&mut Bank,m:u8){let mut s=load(b,"run").unwrap();s.complete(m).unwrap();persist(b,&s).unwrap();}
#[test]fn fixed_mission_curve_and_separate_story_amounts(){
 assert_eq!([replay_amount(1,1),replay_amount(2,2),replay_amount(3,3)],[Ok(500),Ok(750),Ok(1000)]);
 assert_eq!(replay_amount(25,38),Ok(9750));assert!(replay_amount(0,1).is_err());assert!(replay_amount(26,40).is_err());assert!(replay_amount(1,0).is_err());
 assert_eq!((1..=25).filter_map(story_amount).sum::<u32>(),140000);
}
#[test]fn first_clear_gets_no_replay_money_and_completion_is_idempotent(){
 let mut b=Bank{gold:2000,..Bank::default()};start(&mut b,1,1,false);complete(&mut b,1);
 assert_eq!(settle_one(&mut b,"run"),Ok(Settled::None));assert_eq!(b.gold,2000);
 start(&mut b,1,1,true);complete(&mut b,1);complete(&mut b,1);
 assert!(matches!(settle_one(&mut b,"run"),Ok(Settled::Paid(_))));assert_eq!(b.gold,2500);
 assert_eq!(settle_one(&mut b,"run"),Ok(Settled::None));assert_eq!(b.gold,2500);
}
#[test]fn restored_save_keeps_gold_and_paid_state_together(){
 let mut b=Bank{gold:1000,..Bank::default()};start(&mut b,2,2,true);let before=b.clone();complete(&mut b,2);settle_one(&mut b,"run").unwrap();
 let mut saved=b.clone();assert_eq!(settle_one(&mut saved,"run"),Ok(Settled::None));assert_eq!(saved.gold,1750);
 let mut restored=before;complete(&mut restored,2);settle_one(&mut restored,"run").unwrap();assert_eq!(restored.gold,1750);
}
#[test]fn capped_claim_waits_whole_and_survives_later_attempt(){
 let cap=9_999_999;let mut b=Bank{gold:cap-200,..Bank::default()};start(&mut b,1,1,true);complete(&mut b,1);let body=b.body.clone();
 assert_eq!(settle_one(&mut b,"run"),Ok(Settled::Deferred));assert_eq!(b.gold,cap-200);assert_eq!(b.body,body);
 start(&mut b,3,3,false);b.gold=cap-500;assert!(matches!(settle_one(&mut b,"run"),Ok(Settled::Paid(_))));assert_eq!(b.gold,cap);
}
#[test]fn uncertain_post_mutation_outcome_never_auto_regrants(){
 let mut b=Bank::default();start(&mut b,1,1,true);complete(&mut b,1);b.fail_from=Some(b.writes+2);
 assert!(settle_one(&mut b,"run").is_err());assert_eq!(b.gold,500);assert!(load(&mut b,"run").unwrap().pending.is_some());
 b.fail_from=None;assert!(settle_one(&mut b,"run").is_err());assert_eq!(b.gold,500);
 let mut s=load(&mut b,"run").unwrap();assert!(s.begin(1,1,true).is_err());
}
#[test]fn pre_mutation_journal_failure_is_retryable_without_cash_changes(){
 let mut b=Bank::default();start(&mut b,1,1,true);complete(&mut b,1);b.fail_write=Some(b.writes+1);
 assert!(settle_one(&mut b,"run").is_err());assert_eq!(b.gold,0);b.fail_write=None;settle_one(&mut b,"run").unwrap();assert_eq!(b.gold,500);
}
#[test]fn story_funding_is_first_clear_only_and_never_an_ap_check(){
 for (mission,amount) in [(4,10000),(5,10000),(8,30000),(14,40000),(20,50000)]{
  let mut b=Bank::default();start(&mut b,mission,4,false);let mut s=load(&mut b,"run").unwrap();
  assert!(s.story(mission).is_err());s.complete(mission).unwrap();assert_eq!(s.story(mission),Ok(true));
  persist(&mut b,&s).unwrap();settle_one(&mut b,"run").unwrap();assert_eq!(b.gold,amount);
  let mut s=load(&mut b,"run").unwrap();assert_eq!(s.story(mission),Ok(false));
  start(&mut b,mission,4,true);complete(&mut b,mission);let mut s=load(&mut b,"run").unwrap();
  assert_eq!(s.story(mission),Ok(false));settle_one(&mut b,"run").unwrap();assert_eq!(b.gold,amount+1250);
 }
}
#[test]fn incomplete_attempt_or_other_binding_cannot_pay(){
 let mut b=Bank::default();start(&mut b,1,1,true);assert_eq!(settle_one(&mut b,"run"),Ok(Settled::None));assert!(settle_one(&mut b,"other").is_err());assert_eq!(b.gold,0);
 b.body=Some("corrupt".into());assert!(settle_one(&mut b,"run").is_err());assert_eq!(b.gold,0);
}
#[test]fn failed_or_abandoned_attempt_never_earns_a_payment(){
 let mut b=Bank::default();start(&mut b,3,3,true);start(&mut b,1,1,true);
 assert!(load(&mut b,"run").unwrap().unpaid.is_empty());complete(&mut b,1);
 assert!(matches!(settle_one(&mut b,"run"),Ok(Settled::Paid(_))));assert_eq!(b.gold,500);
}
#[test]fn setter_failure_with_exact_immediate_readback_can_commit(){
 let mut b=Bank{fail_gold:true,..Bank::default()};start(&mut b,2,2,true);complete(&mut b,2);
 assert!(matches!(settle_one(&mut b,"run"),Ok(Settled::Paid(_))));assert_eq!(b.gold,750);b.fail_gold=false;
 assert_eq!(settle_one(&mut b,"run"),Ok(Settled::None));assert_eq!(b.gold,750);
}
#[test]fn malformed_and_excessive_backlogs_refuse_before_mutation(){
 let mut b=Bank::default();for _ in 0..64{start(&mut b,1,1,true);complete(&mut b,1);}
 assert!(load(&mut b,"run").unwrap().begin(1,1,true).is_err());
 let mut s=load(&mut b,"run").unwrap();s.unpaid[0].amount=999;
 b.body=Some(serde_json::to_string(&s).unwrap());assert!(settle_one(&mut b,"run").is_err());assert_eq!(b.gold,0);
}
#[test]
fn abandoning_an_attempt_preserves_prior_payments_and_rejects_stale_identity() {
    let mut ledger = engage_ap_campaign_core::mission_rewards::Ledger::new("test-binding".into());
    ledger.begin(4, 4, true).unwrap();
    ledger.complete(4).unwrap();
    assert!(ledger.abandon(4, 1).is_err());
    let prior_payments = ledger.unpaid.clone();

    ledger.begin(4, 4, true).unwrap();
    assert!(ledger.abandon(4, 1).is_err());
    assert!(ledger.abandon(5, 2).is_err());
    assert_eq!(ledger.current.as_ref().unwrap().id, 2);
    ledger.abandon(4, 2).unwrap();
    assert!(ledger.current.is_none());
    assert!(ledger.complete(4).is_err());
    assert_eq!(ledger.unpaid, prior_payments);
    ledger.begin(4, 4, true).unwrap();
    assert_eq!(ledger.current.unwrap().id, 3);
}

#[test]
fn funded_clear_replays_only_when_the_loaded_save_has_claimed_it() {
 for (mission,level,amount) in [(4,4,10000),(5,5,10000),(8,8,30000),(14,17,40000),(20,28,50000)] {
    let mut pre_clear = Bank { gold: 2000, ..Bank::default() };
    let mut ledger = load(&mut pre_clear, "run").unwrap();
    ledger.initialize_story_claims([]);
    persist(&mut pre_clear, &ledger).unwrap();

    let mut saved_clear = pre_clear.clone();
    for bank in [&mut saved_clear, &mut pre_clear] {
        let mut ledger = load(bank, "run").unwrap();
        assert!(!ledger.story_claimed(mission));
        ledger.begin(mission, level, false).unwrap();
        ledger.complete(mission).unwrap();
        assert_eq!(ledger.story(mission), Ok(true));
        persist(bank, &ledger).unwrap();
        settle_one(bank, "run").unwrap();
        assert_eq!(bank.gold, 2000+amount);
    }
    let mut ledger = load(&mut saved_clear, "run").unwrap();
    assert!(ledger.story_claimed(mission));
    ledger.begin(mission, level, true).unwrap();
    ledger.complete(mission).unwrap();
    assert_eq!(ledger.story(mission), Ok(false));
    persist(&mut saved_clear, &ledger).unwrap();
    settle_one(&mut saved_clear, "run").unwrap();
    assert_eq!(saved_clear.gold, 2000+amount+replay_amount(mission,level).unwrap());
 }
}

#[test]fn immediate_payment_ack_recovery_never_repeats_gold(){
 let mut b=Bank::default();start(&mut b,1,1,true);complete(&mut b,1);
 b.fail_write=Some(b.writes+2);b.fail_gold=true;
 assert!(matches!(settle_one(&mut b,"run"),Ok(Settled::Paid(_))));
 assert_eq!(b.gold,500);assert_eq!(settle_one(&mut b,"run"),Ok(Settled::None));
 assert!(load(&mut b,"run").unwrap().pending.is_none());
}
