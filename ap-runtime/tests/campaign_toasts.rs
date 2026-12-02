#[path="../src/campaign_toasts.rs"] mod campaign_toasts;
#[path="../src/receipt_policy.rs"] mod receipt_policy;
use campaign_toasts::*;
use serde_json::json;
#[test]
fn unsafe_deferral_commit_coalescing_rate_limit_and_replay_dedup() {
    let mut t=Toasts::default();
    t.names(&json!([{"team":0,"slot":2,"alias":"EngageB"}]),0);
    assert!(t.enqueue("seed",0,Stage::Queued,"Vulnerary",2,false));
    assert!(t.candidate(0,false).is_none());assert_eq!(t.pending(),1);
    assert!(t.candidate(0,true).is_none());
    assert!(!t.enqueue("seed",0,Stage::Queued,"Vulnerary",2,false));
    assert!(t.enqueue("seed",0,Stage::Applied,"Vulnerary",2,false));
    assert_eq!(t.pending(),1);
    let a=t.candidate(102,true).unwrap();assert!(a.text.contains("delivered: Vulnerary"));assert!(a.text.contains("EngageB"));
    assert!(t.shown(&a.key,102));assert!(!t.enqueue("seed",0,Stage::Queued,"Vulnerary",2,false));
    assert!(!t.enqueue("seed",0,Stage::Applied,"Vulnerary",2,false));
    t.enqueue("seed",1,Stage::Queued,"Iron Sword",2,false);
    assert!(t.candidate(200,true).is_none());
    assert!(t.candidate(4101,true).is_none());
    let queued=t.candidate(4102,true).unwrap();
    assert!(queued.text.contains("queued"));
    assert!(t.shown(&queued.key,4102));
    assert!(t.enqueue("seed",1,Stage::Applied,"Iron Sword",2,false));
    assert_eq!(t.candidate(8102,true).unwrap().key.stage,Stage::Applied);
    // Loading an older save discards stale scene notices but permits a genuine
    // successful reapplication, unlike duplicate network replay.
    t.begin_save();assert_eq!(t.pending(),0);
    assert!(t.enqueue("seed",0,Stage::Applied,"Vulnerary",2,false));
}
#[test]
fn names_are_team_scoped_bounded_and_cannot_inject_native_text_tags() {
    let mut t=Toasts::default();
    t.names(&json!([{"team":1,"slot":2,"alias":"WrongTeam"},{"team":0,"slot":3,"alias":"<size=100>Test\nName"}]),0);
    t.enqueue("seed",0,Stage::Applied,"Marth",2,false);
    assert!(t.candidate(0,true).unwrap().text.ends_with("slot 2"));
    let a=t.candidate(0,true).unwrap();t.shown(&a.key,0);
    t.enqueue("seed",1,Stage::Applied,"Marth",3,true);
    let text=t.candidate(4000,true).unwrap().text;
    assert!(text.contains("already owned"));assert!(!text.contains('<'));assert!(!text.contains('\n'));
    assert!(t.enqueue("seed",1023,Stage::Queued,"Last",3,false));
    assert!(!t.enqueue("seed",1024,Stage::Queued,"Unknown",3,false));
}
#[test]
fn maximum_receipt_burst_stays_bounded_and_failed_show_does_not_consume() {
    let mut t=Toasts::default();
    for i in 0..256 {t.enqueue("seed",i,Stage::Queued,"Vulnerary",2,false);}
    assert_eq!(t.pending(),256);
    for i in 0..256 {t.enqueue("seed",i,Stage::Applied,"Vulnerary",2,false);}
    assert_eq!(t.pending(),256);
    let a=t.candidate(0,true).unwrap();assert_eq!(t.candidate(0,true).unwrap(),a);
    let wrong=Key{index:123,..a.key.clone()};assert!(!t.shown(&wrong,0));assert_eq!(t.pending(),256);
}
