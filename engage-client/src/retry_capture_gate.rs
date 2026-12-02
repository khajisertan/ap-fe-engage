//! A validated capture belongs to one run, attempt and mission, and one load.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identity {
    pub binding: String,
    pub attempt: u64,
    pub mission: u8,
}

pub struct Gate<T> { capture: Option<(Identity,T)> }
impl<T> Gate<T> {
    pub const fn new()->Self { Self{capture:None} }
    pub fn clear(&mut self) { self.capture=None; }
    pub fn authorize(&mut self,identity:Identity,capture:T) { self.capture=Some((identity,capture)); }
    pub fn matches(&self,identity:&Identity)->bool { self.capture.as_ref().is_some_and(|(saved,_)|saved==identity) }
    pub fn take(&mut self,identity:&Identity)->Result<T,&'static str> {
        let (saved,capture)=self.capture.take().ok_or("Retry has no authorized retention capture")?;
        if &saved!=identity { return Err("Retry retention capture belongs to another run or attempt"); }
        Ok(capture)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn id()->Identity { Identity{binding:"run-a".into(),attempt:7,mission:4} }
    #[test] fn capture_is_consumed_once(){let mut gate=Gate::new();gate.authorize(id(),123);assert_eq!(gate.take(&id()),Ok(123));assert!(gate.take(&id()).is_err());}
    #[test] fn foreign_binding_cannot_load(){let mut gate=Gate::new();gate.authorize(id(),123);let mut foreign=id();foreign.binding="run-b".into();assert!(gate.take(&foreign).is_err());assert!(gate.take(&id()).is_err());}
    #[test] fn another_attempt_or_mission_cannot_load(){for other in [Identity{attempt:8,..id()},Identity{mission:5,..id()}]{let mut gate=Gate::new();gate.authorize(id(),123);assert!(!gate.matches(&other));assert!(gate.take(&other).is_err());}}
    #[test] fn clean_load_revokes_authorization(){let mut gate=Gate::new();gate.authorize(id(),123);gate.clear();assert!(!gate.matches(&id()));assert!(gate.take(&id()).is_err());}
    #[test] fn new_confirmation_replaces_old_image(){let mut gate=Gate::new();gate.authorize(id(),123);gate.authorize(id(),456);assert_eq!(gate.take(&id()),Ok(456));}
}
