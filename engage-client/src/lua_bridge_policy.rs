//! A failed script adapter stays unavailable for this process.
use std::sync::atomic::{AtomicBool, Ordering};

pub const UNAVAILABLE: &str = "AP script adapter unavailable. Quit without saving and restart with the supported game and plugin.";

pub struct RegistrationState(AtomicBool);

impl RegistrationState {
    pub const fn new() -> Self { Self(AtomicBool::new(false)) }
    pub fn fail(&self) { self.0.store(true, Ordering::Release); }
    pub fn available(&self) -> bool { !self.0.load(Ordering::Acquire) }
    pub fn allows_transition(&self, bound_save: bool, destination: i32) -> bool {
        !bound_save || self.available() || matches!(destination, 2..=4 | 17..=23 | 28 | 29)
    }
}

#[cfg(test)]
mod tests {
    use super::RegistrationState;

    #[test]
    fn failed_registration_blocks_bound_play_and_saving_but_keeps_recovery_routes() {
        let state = RegistrationState::new();
        assert!(state.available());
        assert!(state.allows_transition(true, 15));
        state.fail();
        state.fail();
        assert!(!state.available());
        for destination in [0, 5, 6, 8, 9, 12, 13, 14, 15, 16] {
            assert!(!state.allows_transition(true, destination));
            assert!(state.allows_transition(false, destination));
        }
        for destination in [2, 3, 4, 17, 18, 19, 20, 21, 22, 23, 28, 29] {
            assert!(state.allows_transition(true, destination));
        }
    }
}
