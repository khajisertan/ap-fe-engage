#[path = "../src/lifecycle.rs"]
mod lifecycle;
use lifecycle::Lifecycle;
#[test]
fn disconnect_cannot_overlap_workers_or_leak_into_next_connection() {
    let state = Lifecycle::new();
    state.cancel();
    assert!(!state.active());
    assert!(state.begin());
    assert!(!state.begin());
    state.cancel();
    state.cancel();
    assert!(state.active());
    assert!(state.cancelled());
    assert!(!state.begin());
    state.finish();
    assert!(state.begin());
    assert!(!state.cancelled());
    state.finish();
    assert!(!state.active());
}
#[test]
fn concurrent_connect_requests_have_one_owner() {
    let state = std::sync::Arc::new(Lifecycle::new());
    let handles: Vec<_> = (0..16)
        .map(|_| {
            let state = state.clone();
            std::thread::spawn(move || state.begin())
        })
        .collect();
    assert_eq!(handles.into_iter().map(|h| h.join().unwrap()).filter(|won| *won).count(), 1);
}
