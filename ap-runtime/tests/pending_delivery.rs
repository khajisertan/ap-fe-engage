use engage_ap_runtime::{pending_delivery::{View,Capacity,Cursor},general_delivery::SaveState};
use engage_ap_campaign_core::{run::{Run,Binding,Contract},catalogue::ClassOptions,NetworkItem,reward_policy::CachePlan};
use std::collections::BTreeMap;
fn fixture()->(Run,SaveState,Capacity){
 let mut run=Run::new(Binding{seed:"pending-view".into(),team:0,slot:1,contract:Contract::current("pending-view",ClassOptions::default()).unwrap()}).unwrap();
 run.receive(0,&[6304003,6304004,6303002].map(|item|NetworkItem{item,location:-2,player:0,flags:0})).unwrap();
 run.cache_plans.insert(0,CachePlan::for_code(6304003,25).unwrap());
 run.cache_plans.insert(1,CachePlan::for_code(6304004,1).unwrap());
 let save=SaveState{schema:3,binding:run.binding.key(),acked:vec![],pending:None,completed:BTreeMap::from([(2,run.items[2].clone())])};
 let cap=Capacity{balances:BTreeMap::from([("iron".into(),9900),("steel".into(),0),("silver".into(),0)]),seal_free:BTreeMap::from([("IID_チェンジプルフ".into(),1)]),convoy_free:Some(2),unit_slots:Some(10)};
 (run,save,cap)
}
fn body(s:&SaveState)->String{serde_json::to_string(s).unwrap()}
#[test]fn sparse_pending_view_is_read_only_and_explains_each_pinned_component(){
 let (run,s,c)=fixture();let before=run.clone();let serialized=body(&s);let v=View::build(&run,Some(&serialized),&c,true,true).unwrap();
 assert_eq!(v.queued,2);assert_eq!(run,before);assert_eq!(body(&s),serialized);
 let text=v.pages.iter().map(|p|p.text.clone()).collect::<Vec<_>>().join("\n");
 assert!(text.contains("451 iron"));assert!(text.contains("Free 2 convoy slots"));assert!(text.contains("Contents: 550 iron"));
 assert!(!v.pages.iter().any(|p|p.title.contains("#3 ")));
}
#[test]fn full_seal_stock_explains_pending_standalone_seal_even_with_convoy_space(){
 let (mut run,s,mut c)=fixture();run.cache_plans.remove(&1);run.items[1].item=6301202;c.convoy_free=Some(999);c.seal_free.insert("IID_チェンジプルフ".into(),0);
 let view=View::build(&run,Some(&body(&s)),&c,true,true).unwrap();
 assert!(view.pages[2].text.contains("Use 1 more Second Seal"));
 assert!(!view.pages[2].text.contains("Capacity available"));
}
#[test]fn refreshed_capacity_and_commits_remove_stale_explanations(){
 let (run,mut s,mut c)=fixture();c.balances.insert("iron".into(),0);c.convoy_free=Some(999);
 let v=View::build(&run,Some(&body(&s)),&c,true,true).unwrap();assert!(!v.pages.iter().any(|p|p.text.contains("Spend at least")||p.text.contains("convoy slot")));
 s.acked=run.items.clone();s.completed.clear();let v=View::build(&run,Some(&body(&s)),&c,true,true).unwrap();assert_eq!((v.queued,v.pages.len()),(0,1));
}
#[test]fn offline_battle_and_unprepared_receipts_are_not_reported_as_capacity_failures(){
 let (mut run,s,c)=fixture();run.cache_plans.clear();let v=View::build(&run,Some(&body(&s)),&c,false,false).unwrap();
 assert!(v.pages[0].text.contains("Disconnected"));assert!(v.pages.iter().any(|p|p.text.contains("will be fixed")));assert!(v.pages.iter().any(|p|p.text.contains("Return to idle Somniel")));
 assert!(!v.pages.iter().any(|p|p.text.contains("451 iron")));assert!(run.cache_plans.is_empty());
}
#[test]fn foreign_missing_and_uncertain_saves_never_expose_another_campaign_queue(){
 let (run,mut s,c)=fixture();assert!(View::build(&run,None,&c,true,true).is_err());
 s.binding="foreign".into();assert!(View::build(&run,Some(&body(&s)),&c,true,true).is_err());
 s.binding=run.binding.key();s.pending=Some(0);assert!(View::build(&run,Some(&body(&s)),&c,true,true).unwrap_err().contains("pending"));
}
#[test]fn cursor_rebuilds_for_shrinking_queue_and_resets_on_campaign_change(){
 let (run,mut s,c)=fixture();let v=View::build(&run,Some(&body(&s)),&c,true,true).unwrap();let mut cursor=Cursor::default();assert_eq!(cursor.page(&v,true).0,1);
 s.acked=run.items.clone();s.completed.clear();let empty=View::build(&run,Some(&body(&s)),&c,true,true).unwrap();assert_eq!(cursor.page(&empty,false).0,0);
 cursor.page(&v,true);let unavailable=View::unavailable("<bad>\nstate");assert_eq!(cursor.page(&unavailable,false).0,0);assert!(!unavailable.pages[0].text.contains('<'));
}

#[test]fn receipt_rows_keep_all_contents_and_preserve_selection_through_delivery(){
 use engage_ap_runtime::pending_delivery::selection_after_refresh;
 let (run,mut s,c)=fixture();let old=View::build(&run,Some(&body(&s)),&c,true,true).unwrap();
 assert_eq!(old.pages.len(),3); // overview plus exactly two pending rewards
 assert!(old.pages[1].text.contains("550 iron"));assert!(old.pages[1].text.contains("451 iron"));
 assert!(!old.pages[2].text.contains("Second Seal"));assert!(old.pages[2].text.contains("Vulnerary"));assert!(old.pages[2].text.contains("Novice Book"));assert!(old.pages[2].text.contains("Free 2"));
 s.acked.push(run.items[0].clone());let next=View::build(&run,Some(&body(&s)),&c,true,true).unwrap();
 assert_eq!(selection_after_refresh(&old,&next,2),1); // selected receipt survives
 assert_eq!(selection_after_refresh(&old,&next,1),1); // selected receipt delivered: successor
 assert_eq!(selection_after_refresh(&old,&View::unavailable("Unavailable"),2),0);
}

#[test]fn delivery_selection_excludes_header_and_handles_empty_and_foreign_views(){
 use engage_ap_runtime::pending_delivery::delivery_selection_after_refresh as select;
 let (run,mut s,c)=fixture();let old=View::build(&run,Some(&body(&s)),&c,true,true).unwrap();
 s.acked.push(run.items[0].clone());let next=View::build(&run,Some(&body(&s)),&c,true,true).unwrap();
 assert_eq!(select(&old,&next,1),0); // surviving receipt, no overview offset
 assert_eq!(select(&old,&next,0),0); // delivered selection falls forward
 s.acked=run.items.clone();s.completed.clear();let empty=View::build(&run,Some(&body(&s)),&c,true,true).unwrap();
 assert_eq!(select(&next,&empty,0),-1);
 assert_eq!(select(&empty,&old,-1),0);
 assert_eq!(select(&old,&View::unavailable("Unavailable"),0),-1);
 let mut other=old.clone();other.identity="another run".into();assert_eq!(select(&old,&other,1),0);
}

#[test]fn text_only_refresh_keeps_rows_and_viewport_stays_anchored(){
 use engage_ap_runtime::pending_delivery::{delivery_rows_changed as changed,delivery_scroll_after_refresh as scroll};
 let (run,s,c)=fixture();let old=View::build(&run,Some(&body(&s)),&c,true,true).unwrap();
 let mut next=old.clone();next.pages[0].text="Disconnected".into();next.pages[1].text="New capacity explanation".into();assert!(!changed(&old,&next));
 next.pages.remove(1);assert!(changed(&old,&next));
 assert_eq!(scroll(8,5,7,14,6),4); // removal above selection preserves screen row
 assert_eq!(scroll(8,5,8,16,6),5); // appended receipts do not move viewport
 assert_eq!(scroll(12,8,9,10,6),4); // clamp when bottom contracts
 assert_eq!(scroll(2,0,-1,0,6),0); // empty has no scroll
 assert_eq!(scroll(0,0,0,14,6),0); // first receipt
}
