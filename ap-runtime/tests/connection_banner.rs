#[path="../src/connection_banner.rs"] mod banner;
use banner::{State,Result::*};
#[test] fn loading_coalesces_result_and_retries_do_not_spam(){let mut s=State::new();s.report(Connected);assert_eq!(s.candidate(),None);s.begin(true);s.report(Failed);let old=s.candidate().unwrap();s.report(Connected);s.shown(old);assert_eq!(s.candidate().unwrap().1,Connected);s.shown(s.candidate().unwrap());s.report(Connected);assert_eq!(s.candidate(),None);s.report(Failed);s.shown(s.candidate().unwrap());s.report(Failed);assert_eq!(s.candidate(),None);s.report(Connected);assert!(s.candidate().is_some());}
#[test] fn save_switch_invalidates_old_result(){let mut s=State::new();s.begin(true);s.report(Failed);let old=s.candidate().unwrap();s.begin(true);assert_eq!(s.candidate(),None);s.report(Connected);s.shown(old);assert!(s.candidate().is_some());s.begin(false);s.report(Failed);assert_eq!(s.candidate(),None);}
#[test]
fn receipt_conflict_stays_visible_until_verified_or_the_save_changes() {
    let mut state = State::new();
    state.begin(true);
    state.report(ReceiptConflict);
    let warning = state.candidate().unwrap();
    state.shown(warning);
    state.report(Failed);
    state.report(Connected);
    assert_eq!(state.candidate(), Some(warning));
    state.history_verified();
    assert_eq!(state.candidate().unwrap().1, Connected);
    state.report(ReceiptConflict);
    state.begin(false);
    assert_eq!(state.candidate(), None);
}
