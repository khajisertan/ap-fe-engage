//! Native guest reward preflight; no SDK or authority changes.
#[derive(Debug,Copy,Clone,PartialEq,Eq)]
pub enum Route{Counter,Convoy}
pub fn additions<'a,T:PartialEq>(before:&[T],after:&'a [T])->Result<Vec<&'a T>,&'static str>{
    let mut remaining=after.iter().collect::<Vec<_>>();
    for old in before{
        let at=remaining.iter().position(|r|*r==old).ok_or("Existing convoy equipment changed during loot")?;
        remaining.remove(at);
    }
    Ok(remaining)
}
pub fn preflight(valid:bool,loan:bool,kind:i32,inventory:bool,count:i32,stored:i32,can_add:bool)->Result<Route,&'static str>{
    if loan{return Err("loan_reward");}
    if !valid{return Err("invalid_reward");}
    if count<1{return Err("invalid_count");}
    if matches!(kind,17|18)||inventory{return Ok(Route::Counter);}
    if count>999||!(0..=999).contains(&stored)||stored>999-count||!can_add{return Err("storage_full");}
    Ok(Route::Convoy)
}
#[cfg(test)]mod tests{
 use super::*;
 #[test]fn entire_remaining_batch_must_fit(){
  assert_eq!(preflight(true,false,1,false,2,998,true),Err("storage_full"));
  assert_eq!(preflight(true,false,1,false,1,998,true),Ok(Route::Convoy));
  assert_eq!(preflight(true,false,1,false,1,999,false),Err("storage_full"));
 }
 #[test]fn late_capacity_change_is_rejected_by_same_gate(){
  assert_eq!(preflight(true,false,1,false,1,998,true),Ok(Route::Convoy));
  assert_eq!(preflight(true,false,1,false,1,999,false),Err("storage_full"));
 }
 #[test]fn native_counters_ignore_convoy_capacity(){
  for (kind,inventory) in [(14,true),(15,true),(16,true),(17,false),(18,false)]{
   assert_eq!(preflight(true,false,kind,inventory,10,999,false),Ok(Route::Counter));
  }
 }
 #[test]fn loan_identity_wins_over_counter_or_room(){
  assert_eq!(preflight(true,true,1,false,1,0,true),Err("loan_reward"));
  assert_eq!(preflight(true,true,17,false,1,999,false),Err("loan_reward"));
  // A separate ordinary reward of the same item type is not a loan instance.
  assert_eq!(preflight(true,false,1,false,1,0,true),Ok(Route::Convoy));
 }
 #[test]fn malformed_values_fail_before_native_insertion(){
  assert_eq!(preflight(false,false,-1,false,1,0,true),Err("invalid_reward"));
  assert_eq!(preflight(true,false,1,false,0,0,true),Err("invalid_count"));
  for n in [-1,1000]{assert_eq!(preflight(true,false,1,false,1,n,true),Err("storage_full"));}
  assert_eq!(preflight(true,false,1,false,1,0,false),Err("storage_full"));
 }
 #[test]fn convoy_readback_handles_reordering_and_duplicate_types(){
  assert_eq!(additions(&[1,1,2],&[2,1,3,1]).unwrap(),vec![&3]);
  assert_eq!(additions(&[1,1],&[1,1,1]).unwrap(),vec![&1]);
  assert_eq!(additions(&[1,1],&[1]),Err("Existing convoy equipment changed during loot"));
 }
 #[test]fn convoy_readback_rejects_changed_uses_or_attributes(){
  assert!(additions(&[(1,3,0)],&[(1,2,0),(2,3,0)]).is_err());
  assert!(additions(&[(1,3,0)],&[(1,3,1),(2,3,0)]).is_err());
 }
}
