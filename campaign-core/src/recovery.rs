//! Bounded recovery within a single, uninterrupted native callback. These
//! proofs must never be retained across gameplay, save loads, or rewind.
/// Return only after recording, durable staging, or exhausting both. The caller
/// must not consume the pickup or grant fallback while these attempts run.
pub fn pickup<T,E>(mut record:impl FnMut(usize)->Result<T,E>,mut stage:impl FnMut()->Result<(),E>)->Result<Option<T>,Vec<(E,E)>>{
    let mut failures=Vec::new();
    for attempt in 1..=3 {
        match record(attempt){
            Ok(value)=>return Ok(Some(value)),
            Err(error)=>match stage(){Ok(())=>return Ok(None),Err(staging)=>failures.push((error,staging))},
        }
    }
    Err(failures)
}
pub fn balance<E>(before:u32,after:u32,mut access:impl FnMut(Option<u32>)->Result<u32,E>,conflict:E)->Result<(),E>{
    for _ in 0..3 {
        let current=access(None)?;
        if current==after{return Ok(());}
        if current!=before{return Err(conflict);}
        // Even an error may mean the setter mutated successfully.
        let _=access(Some(after));
        let observed=access(None)?;
        if observed==after{return Ok(());}
        if observed!=before{return Err(conflict);}
    }
    Err(conflict)
}

#[cfg(test)]
mod tests {
 use super::*;
 #[test] fn pickup_exhausted_once_recovers_before_returning_to_caller(){
  let mut stages=0;
  assert_eq!(pickup(|attempt|if attempt==1{Err("record")}else{Ok(attempt)},||{stages+=1;Err("stage")}),Ok(Some(2)));
  assert_eq!(stages,1);
 }
 #[test] fn durable_stage_stops_retry_and_persistent_failure_is_bounded(){
  let mut calls=0;
  assert_eq!(pickup(|_|{calls+=1;Err::<(),_>("record")},|| Ok(())),Ok(None));
  assert_eq!(calls,1);calls=0;
  assert_eq!(pickup(|_|{calls+=1;Err::<(),_>("record")},|| Err("stage")).unwrap_err().len(),3);
  assert_eq!(calls,3);
 }
 #[test] fn setter_error_after_mutation_is_not_repeated(){
  let(mut gold,mut writes)=(500,0);
  balance(500,1000,|value|{if let Some(v)=value{writes+=1;gold=v;return Err("setter");}Ok(gold)},"conflict").unwrap();
  assert_eq!((gold,writes),(1000,1));
 }
 #[test] fn unchanged_setter_can_retry_but_partial_value_cannot(){
  let(mut gold,mut writes)=(500,0);
  balance(500,1000,|value|{if let Some(v)=value{writes+=1;if writes==2{gold=v;}}Ok(gold)},"conflict").unwrap();
  assert_eq!((gold,writes),(1000,2));
  gold=500;writes=0;
  assert_eq!(balance(500,1000,|value|{if value.is_some(){writes+=1;gold=750;}Ok(gold)},"conflict"),Err("conflict"));
  assert_eq!((gold,writes),(750,1));
 }
 #[test] fn persistent_failure_is_bounded(){
  let mut writes=0;
  assert_eq!(balance(500,1000,|value|{if value.is_some(){writes+=1;}Ok(500)},"conflict"),Err("conflict"));
  assert_eq!(writes,3);
 }
}
