//! Bounded retries for already durable loot checks; never repeat native grants.
#[derive(Default)]
pub struct Retry {identity:Option<String>,attempts:u8,next_ms:u64}
impl Retry {
 pub const fn new()->Self{Self{identity:None,attempts:0,next_ms:0}}
 pub fn clear(&mut self){*self=Self::default();}
 pub fn due(&mut self,identity:&str,now_ms:u64)->bool{
  if self.identity.as_deref()!=Some(identity){self.identity=Some(identity.into());self.attempts=0;self.next_ms=now_ms+500;}
  if self.attempts>=3||now_ms<self.next_ms{return false;}
  self.attempts+=1;self.next_ms=now_ms+500*(1u64<<self.attempts);true
 }
}
#[cfg(test)]
mod tests{
 use super::*;
 #[test]fn retries_are_bounded_per_durable_queue_and_new_work_rearms(){
  let mut r=Retry::default();assert!(!r.due("run:queue",0));
  assert!(!r.due("run:queue",499));assert!(r.due("run:queue",500));
  assert!(!r.due("run:queue",1499));assert!(r.due("run:queue",1500));
  assert!(r.due("run:queue",3500));assert!(!r.due("run:queue",100000));
  assert!(!r.due("other-run:queue",100000));assert!(r.due("other-run:queue",100500));
  r.clear();assert!(!r.due("run:queue",100501));
 }
}
