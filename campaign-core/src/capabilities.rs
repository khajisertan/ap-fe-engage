//! Permanent AP capabilities. Native charge limits and history remain native.
pub const ENGAGELINK_RING:i64=6305002;
pub const TIME_CRYSTAL:i64=6305001;
pub fn time_crystal_owned(items:impl IntoIterator<Item=i64>)->bool{items.into_iter().any(|code|code==TIME_CRYSTAL)}
pub fn saved_time_crystal(binding:&crate::run::Binding,schema:u8,pending:Option<usize>,items:impl IntoIterator<Item=i64>)->bool{
 schema==3&&pending.is_none()&&binding.validate().is_ok()&&time_crystal_owned(items)
}
#[cfg(test)]
mod tests{
 use super::*;
 #[test]fn capability_is_boolean_and_replayed_from_the_save_local_applied_receipts(){
  assert!(!time_crystal_owned([]));assert!(time_crystal_owned([TIME_CRYSTAL]));
  assert!(time_crystal_owned([TIME_CRYSTAL,TIME_CRYSTAL]));assert!(!time_crystal_owned([6303002]));
 }
 #[test]fn only_a_valid_acknowledged_current_save_unlocks_the_crystal(){
  let mut b=crate::run::Binding{seed:"crystal".into(),team:0,slot:1,contract:crate::run::Contract::current("crystal",Default::default()).unwrap()};
  assert!(!saved_time_crystal(&b,3,None,[]));
  assert!(saved_time_crystal(&b,3,None,[TIME_CRYSTAL]));
  assert!(!saved_time_crystal(&b,3,Some(0),[TIME_CRYSTAL]));
  assert!(!saved_time_crystal(&b,2,None,[TIME_CRYSTAL]));
  b.contract.catalogue_sha256="mismatch".into();assert!(!saved_time_crystal(&b,3,None,[TIME_CRYSTAL]));
 }
 #[test]fn capability_catalogue_matches_native_code(){
  let data:serde_json::Value=serde_json::from_str(include_str!("../../worlds/fe_engage/capability_items.json")).unwrap();
  assert_eq!(data["time_crystal"]["code"],TIME_CRYSTAL);
  assert_eq!(data["time_crystal"]["classification"],"useful");
 }
}
