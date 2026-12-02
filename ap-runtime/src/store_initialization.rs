//! Cache a store initialization failure until an explicit connection retry.
use std::io;

struct Failure {
    kind: io::ErrorKind,
    code: Option<&'static str>,
    message: String,
}

impl Failure {
    fn read(error: io::Error) -> Self {
        Self { kind: error.kind(), code: crate::worker::error_code(&error), message: error.to_string() }
    }
    fn error(&self) -> io::Error {
        self.code.map_or_else(
            || io::Error::new(self.kind, self.message.clone()),
            crate::worker::fail,
        )
    }
}

pub struct Initialization<T> { state: Option<Result<T, Failure>> }

impl<T> Initialization<T> {
    pub const fn new() -> Self { Self { state: None } }

    pub fn get(&mut self, load: impl FnOnce() -> io::Result<T>) -> io::Result<&mut T> {
        let state = self.state.get_or_insert_with(|| load().map_err(Failure::read));
        match state {
            Ok(store) => Ok(store),
            Err(failure) => Err(failure.error()),
        }
    }

    pub fn retry_failure(&mut self) {
        if matches!(self.state, Some(Err(_))) {
            self.state = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Initialization;

    #[test]
    fn polling_reads_failure_once_until_explicit_retry_and_retains_loaded_state() {
        let mut cache = Initialization::<usize>::new();
        let mut reads = 0;
        for _ in 0..10 {
            let error = cache.get(|| {
                reads += 1;
                Err(crate::worker::fail("campaign_journal_corrupt"))
            }).unwrap_err();
            assert_eq!(error.to_string(), "campaign_journal_corrupt");
            assert!(!crate::worker::should_retry(&error));
        }
        assert_eq!(reads, 1);
        cache.retry_failure();
        assert_eq!(*cache.get(|| { reads += 1; Ok(7) }).unwrap(), 7);
        cache.retry_failure();
        assert_eq!(*cache.get(|| panic!("loaded store must remain owned")).unwrap(), 7);
        assert_eq!(reads, 2);
    }
}
