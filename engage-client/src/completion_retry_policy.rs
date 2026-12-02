//! Retry only context/check metadata, before any native gold settlement.
pub fn commit(mut attempt:impl FnMut(u8)->Result<(),String>)->Result<u8,String>{
 for number in 0..3 {
  match attempt(number){
   Ok(())=>return Ok(number+1),
   Err(error) if number<2&&matches!(error.as_str(),"Cannot persist mission context"|"Mission context readback failed"|"campaign_journal_write_uncertain")=>{},
   Err(error)=>return Err(error),
  }
 }
 unreachable!()
}
#[cfg(test)]
mod tests{
 use super::*;
 #[test]fn interrupted_clear_metadata_retries_before_settlement_and_commits_one_check(){
  let mut checks=std::collections::BTreeSet::new();let mut writes=0;
  let attempts=commit(|number|{writes+=1;if number==0{checks.insert(6310104);return Err("campaign_journal_write_uncertain".into());}checks.insert(6310104);Ok(())}).unwrap();
  assert_eq!(attempts,2);assert_eq!(writes,2);assert_eq!(checks.len(),1);
 }
 #[test]fn permanent_failure_is_bounded_and_native_uncertainty_is_never_retried(){
  let mut writes=0;assert!(commit(|_|{writes+=1;Err("Mission context readback failed".into())}).is_err());assert_eq!(writes,3);
  writes=0;assert!(commit(|_|{writes+=1;Err("campaign_native_pending_recovery_required".into())}).is_err());assert_eq!(writes,1);
 }
}
