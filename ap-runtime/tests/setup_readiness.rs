use engage_ap_runtime::setup_readiness::after;
#[test]fn authentication_alone_is_insufficient_but_validated_empty_prefix_is_ready(){
 assert!(!after(false,"ap_authenticated",None));
 assert!(after(false,"campaign_empty_history_ready",Some(0)));
 assert!(after(true,"room_info",None));
}
#[test]fn cached_nonempty_or_missing_count_cannot_take_empty_path(){
 assert!(!after(false,"campaign_empty_history_ready",Some(1)));
 assert!(!after(false,"campaign_empty_history_ready",None));
 assert!(after(false,"campaign_receipts",None));
}
#[test]fn reconnect_and_failure_clear_previous_readiness(){
 for stage in ["connection_attempt","connection_ended","diagnostic_stopped","attempt_limit_reached"]{
  assert!(!after(true,stage,Some(0)));
 }
 assert!(!after(false,"ap_authenticated",None));
}
