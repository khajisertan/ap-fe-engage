#[path = "../src/transport_policy.rs"]
mod policy;
use std::{io::ErrorKind, time::Duration};
#[test]
fn only_async_or_interrupted_connects_continue() {
    for e in [4, 11, 114, 115] {
        assert!(policy::pending(Some(e)));
    }
    for e in [0, 1, 9, 22, 111] {
        assert!(!policy::pending(Some(e)));
    }
    assert!(!policy::pending(None));
    assert!(!policy::retry_io(Some(115)));
    assert!(policy::retry_io(Some(11)));
}
#[test]
fn deadlines_never_become_infinite_poll() {
    assert_eq!(
        policy::poll_timeout(Duration::ZERO).unwrap_err().kind(),
        ErrorKind::TimedOut
    );
    assert_eq!(policy::poll_timeout(Duration::from_nanos(1)).unwrap(), 1);
    assert_eq!(policy::poll_timeout(Duration::MAX).unwrap(), i32::MAX);
}
#[test]
fn invalid_handles_fail_and_hangup_can_reach_eof() {
    assert!(policy::ready(32 | 4, 4).is_err());
    assert!(policy::ready(16, 1).unwrap());
    assert!(policy::ready(8, 4).unwrap());
    assert!(!policy::ready(1, 4).unwrap());
    assert!(policy::ready(4, 4).unwrap());
}
