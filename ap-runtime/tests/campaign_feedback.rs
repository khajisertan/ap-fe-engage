#[path="../src/campaign_feedback.rs"] mod campaign_feedback;
use campaign_feedback::Feedback;
#[test]
fn progress_and_recent_events_are_bounded_and_do_not_erase_on_replay() {
    let mut f=Feedback::default();f.received=11;
    assert_eq!(f.items(),"11 received; save not verified");
    f.applied=Some(7);assert_eq!(f.items(),"7/11 applied; 4 queued");
    f.applied=Some(11);assert_eq!(f.items(),"11/11 applied; 0 queued");
    for i in 0..12 {f.notice(&format!("Delivered item {i}"));}
    f.notice("Delivered item 11");
    assert_eq!(f.history().lines().count(),8);assert_eq!(f.latest(),"Delivered item 11");
    assert!(!f.history().contains("item 3\n"));
    assert!(f.error("Convoy full; delivery queued"));
    assert!(!f.error("Convoy full; delivery queued"));
    f.clear_error();assert!(f.error("Convoy full; delivery queued"));
}
