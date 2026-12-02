use engage_client_policy_tests::fault_policy::{Mode,Point,Policy};
#[test]
fn preflight_holds_do_not_consume_mutation_faults_and_modes_reset() {
    let mut p=Policy::default();assert_eq!(p.mode,Mode::Normal);assert!(p.preflight("item",false).is_ok());
    p.set(Mode::Hold);assert!(p.preflight("item",false).is_err());assert!(p.preflight("character",false).is_err());
    p.set(Mode::Unavailable);assert!(p.preflight("item",false).is_err());assert!(p.preflight("character",false).is_ok());
    assert!(p.preflight("character",true).is_err());
    for (mode,point) in [(Mode::AfterPending,Point::AfterPending),(Mode::AfterMutation,Point::AfterMutation),(Mode::BeforeAck,Point::BeforeAck)] {
        p.set(mode);assert!(!p.fired);assert!(p.preflight("item",false).is_ok());assert!(p.hit(point));assert!(!p.hit(point));
    }
    p.set(Mode::Normal);assert!(!p.fired);assert!(!p.hit(Point::AfterPending));
}
