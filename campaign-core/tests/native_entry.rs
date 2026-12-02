#[path="../../engage-client/src/native_entry_policy.rs"]mod policy;
use policy::{permits,Entry::*};
#[test]fn native_routes_stay_available_to_unbound_saves(){
 for kind in [WorldMapDialog,Story,Encounter,Recollection,HubNextChapter]{assert!(permits(false,kind,None,"CID_M005",false));}
}
#[test]fn every_guarded_native_world_map_route_refuses_even_with_a_hub_permit(){
 for kind in [WorldMapDialog,Story,Encounter,Recollection]{
  assert!(!permits(true,kind,None,"CID_M005",false));assert!(!permits(true,kind,Some(4),"CID_M004",false));
 }
}
#[test]fn only_exact_supported_validated_hub_call_is_permitted(){
 for mission in 1..=26{assert!(permits(true,HubNextChapter,Some(mission),&format!("CID_M{mission:03}"),false));}
 for (permit,cid) in [(None,"CID_M004"),(None,"CID_M011"),(Some(4),"CID_M005"),(Some(10),"CID_M011"),(Some(27),"CID_M027"),(Some(25),"CID_M026"),(Some(7),"CID_M008"),(Some(6),"CID_M005"),(Some(0),"CID_M000"),(Some(4),""),(Some(4),"CID_M004 "),(Some(4),"CID_G007")]{assert!(!permits(true,HubNextChapter,permit,cid,false));}
}

#[test]fn completion_only_allows_native_empty_cid_exploration_exit(){
 assert!(permits(true,HubNextChapter,None,"",true));
 assert!(!permits(true,HubNextChapter,None,"CID_M005",true));
 assert!(!permits(true,Story,None,"",true));
}
