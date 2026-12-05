use engage_ap_runtime::{tracker::*,general_delivery::SaveState};
use engage_ap_campaign_core::{run::{Run,Binding,Contract},catalogue::ClassOptions,NetworkItem};
use serde_json::json;
use std::collections::{BTreeMap,BTreeSet};
fn fixture()->(Run,SaveState,Metadata){
 let mut run=Run::new(Binding{seed:"tracker".into(),team:0,slot:1,contract:Contract::current("tracker",ClassOptions::default()).unwrap()}).unwrap();
 run.receive(0,&[NetworkItem{item:6304004,location:-2,player:0,flags:0},NetworkItem{item:6303002,location:90,player:2,flags:0}]).unwrap();
 let state=SaveState{schema:3,binding:run.binding.key(),acked:vec![],pending:None,completed:BTreeMap::from([(1,run.items[1].clone())])};
 let m=Metadata{identity:run.binding.key(),team:0,slot:1,players:BTreeMap::from([(1,"Me".into()),(2,"Friend".into())]),games:BTreeMap::from([(1,"Fire Emblem Engage".into()),(2,"Other Game".into())]),..Default::default()};(run,state,m)
}
#[test]fn carried_rewards_require_exact_run_and_own_world_location(){
 let (r,_,mut m)=fixture();
 m.hints=vec![Hint{receiving_player:1,finding_player:2,item:6303002,location:90,found:false,entrance:String::new()}];
 assert_eq!(m.carried_reward(&r.binding,90),None);
 m.names.insert("Other Game".into(),Names{items:BTreeMap::from([(99,"<b>Foreign Sword</b>".into())]),..Default::default()});
 m.hints.push(Hint{receiving_player:2,finding_player:1,item:99,location:90,found:false,entrance:String::new()});
 let reward=m.carried_reward(&r.binding,90).unwrap();assert_eq!(reward.recipient,"Friend");assert!(!reward.item.contains('<'));
 assert!(carried_description(Some(&reward)).contains("Sent after mission completion"));
 assert!(carried_description(None).contains("Reward unknown"));
 let mut other=r.binding.clone();other.seed.push('x');assert_eq!(m.carried_reward(&other,90),None);
 other=r.binding.clone();other.team+=1;assert_eq!(m.carried_reward(&other,90),None);
 assert_eq!(m.carried_reward(&r.binding,91),None);
}
#[test]fn existing_scout_replies_are_passive_persistent_and_conflicts_do_not_reveal(){
 let (r,_,mut m)=fixture();let old=serde_json::to_value(&m).unwrap();
 let mut old_without_scout=old.clone();old_without_scout.as_object_mut().unwrap().remove("scouted");
 assert!(serde_json::from_value::<Metadata>(old_without_scout).unwrap().scouted.is_empty());
 assert!(m.observe(&json!({"cmd":"LocationInfo","locations":[{"item":6303002,"location":90,"player":1,"flags":1}]})));
 assert!(m.carried_reward(&r.binding,90).unwrap().item.contains("Firene"));
 let cached:Metadata=serde_json::from_slice(&serde_json::to_vec(&m).unwrap()).unwrap();assert_eq!(cached.carried_reward(&r.binding,90),m.carried_reward(&r.binding,90));
 assert!(!m.observe(&json!({"cmd":"LocationInfo","locations":[{"item":1,"location":-1,"player":1}]})));assert_eq!(m.scouted.len(),1);
 m.hints.push(Hint{receiving_player:2,finding_player:1,item:99,location:90,found:false,entrance:String::new()});assert_eq!(m.carried_reward(&r.binding,90),None);
}
#[test]fn receipts_distinguish_arrival_and_sparse_application_without_mutation(){
 let (r,s,m)=fixture();let before=r.clone();let body=serde_json::to_string(&s).unwrap();let t=build(&r,&s,&BTreeSet::new(),&m,1,false);
 assert_eq!(t.rows.len(),2);assert_eq!(t.rows[0].status,"1");assert!(t.rows[0].detail.contains("Queued"));assert!(t.rows[1].detail.contains("Applied"));assert!(t.summary.contains("Offline"));assert_eq!(r,before);assert_eq!(body,serde_json::to_string(&s).unwrap());
}
#[test]fn staged_local_and_confirmed_locations_are_distinct(){
 let (mut r,s,m)=fixture();let codes:Vec<_>=r.binding.contract.locations().iter().take(4).map(|l|l.code).collect();
 r.server_checks.insert(codes[0]);r.local_checks.insert(codes[1]);let pending=BTreeSet::from([codes[2]]);
 let t=build(&r,&s,&pending,&m,2,true);assert_eq!(t.rows.iter().take(4).map(|r|r.status.as_str()).collect::<Vec<_>>(),["Yes","Pending","Staged","No"]);
 let t=build(&r,&s,&BTreeSet::new(),&m,2,true);assert_eq!(t.rows[2].status,"No");
}
#[test]fn hints_include_both_directions_filter_foreign_and_replace_found_state(){
 let (r,s,mut m)=fixture();let key=m.key();
 let incoming=json!({"receiving_player":1,"finding_player":2,"item":6303002,"location":90,"found":false,"class":"Hint"});
 let outgoing=json!({"receiving_player":2,"finding_player":1,"item":100,"location":r.binding.contract.locations()[0].code,"found":true});
 let foreign=json!({"receiving_player":2,"finding_player":3,"item":100,"location":90,"found":false});
 assert!(m.observe(&json!({"cmd":"Retrieved","keys":{key.clone():[incoming.clone(),outgoing.clone(),foreign]}})));
 assert_eq!(m.hints.len(),2);
 m.observe(&json!({"cmd":"DataPackage","data":{"games":{"Other Game":{"item_name_to_id":{"Foreign Sword":100},"location_name_to_id":{"Foreign Chest":90}}}}}));
 let t=build(&r,&s,&BTreeSet::new(),&m,3,true);assert!(t.rows.iter().any(|r|r.title=="Foreign Sword"&&r.detail.contains("Recipient: Friend")));assert!(t.rows.iter().any(|r|r.detail.contains("Foreign Chest")&&r.detail.contains("World: Friend")));
 let mut found=incoming;found["found"]=json!(true);m.observe(&json!({"cmd":"SetReply","key":key,"value":[found,outgoing]}));
 assert!(build(&r,&s,&BTreeSet::new(),&m,3,true).rows.iter().all(|r|r.status=="Yes"));
}
#[test]fn wrong_key_malformed_packets_and_cross_run_metadata_do_not_leak(){
 let (r,mut s,mut m)=fixture();assert!(!m.observe(&json!({"cmd":"SetReply","key":"_read_hints_0_2","value":[]})));assert!(!m.observe(&json!({"cmd":"Retrieved","keys":{m.key():"bad"}})));assert!(!m.hints_known);
 m.hints.push(Hint{receiving_player:1,finding_player:2,item:99,location:90,found:false,entrance:String::new()});m.identity="other run".into();assert!(build(&r,&s,&BTreeSet::new(),&m,3,true).rows.is_empty());
 s.binding="other run".into();assert!(build(&r,&s,&BTreeSet::new(),&m,1,true).rows.is_empty());
}
#[test]fn cached_hints_are_labeled_and_empty_live_list_replaces_them(){
 let (r,s,mut m)=fixture();m.hints_known=true;m.hints_live=true;
 let bytes=serde_json::to_vec(&m).unwrap();let mut cached:Metadata=serde_json::from_slice(&bytes).unwrap();assert!(!cached.hints_live);
 assert!(build(&r,&s,&BTreeSet::new(),&cached,3,false).summary.contains("cached hints"));
 cached.observe(&json!({"cmd":"Retrieved","keys":{cached.key():[]}}));assert!(cached.hints_live);assert!(cached.hints.is_empty());
}
#[test]fn selection_uses_identity_not_duplicate_hint_titles(){
 let (r,s,m)=fixture();let mut t=build(&r,&s,&BTreeSet::new(),&m,1,true);t.rows[1].title=t.rows[0].title.clone();
 let mut n=t.clone();n.rows.remove(0);assert_eq!(selection(&t,&n,1),0);n.identity="another run".into();assert_eq!(selection(&t,&n,1),0);
 assert!(!clean("<sprite>\n\u{0}abc").contains('<'));
}

#[test]fn repeated_items_group_by_identity_and_keep_selection_when_counts_change(){
 let (mut r,s,m)=fixture();let old=build(&r,&s,&BTreeSet::new(),&m,1,true);
 let item=r.items[0].clone();r.receive(2,&[item.clone(),item]).unwrap();
 let t=build(&r,&s,&BTreeSet::new(),&m,1,true);
 assert_eq!(t.rows.len(),2);assert_eq!(t.rows[0].title,"Supply Cache");assert_eq!(t.rows[0].status,"3");
 assert!(t.rows[0].detail.contains("Applied: 0\nQueued: 3"));assert!(t.rows[1].detail.contains("Applied: 1\nQueued: 0"));
 assert!(t.summary.contains("4 received"));assert_eq!(selection(&old,&t,1),1);
}

#[test]
fn campaign_order_groups_missions_and_puts_clear_after_their_loot() {
    let (mut run, mut state, metadata) = fixture();
    run.binding.contract.scope = "campaign-shopsanity".into();
    state.binding = run.binding.key();
    let table = build(&run, &state, &BTreeSet::new(), &metadata, 2, true);
    let rows = apply_view(table, 2, ViewOptions::default(), 1).rows;
    let position = |name| rows.iter().position(|row| row.title == name).unwrap();
    assert!(position("Chapter 7 - Clear") < position("Chapter 8 - Amber Recruitment"));
    let chapter8: Vec<_> = rows.iter().filter(|row| row.meta.mission == 8).collect();
    assert_eq!(chapter8.last().unwrap().title, "Chapter 8 - Clear");
    assert!(chapter8.iter().any(|row| row.title.contains("Drop")));
    assert!(rows.iter().position(|row| row.meta.mission == 101).unwrap() < rows.iter().position(|row| row.meta.mission == 0).unwrap());
}

#[test]fn location_filters_keep_uncommitted_checks_visible_and_selection_stable(){
 let (mut r,s,m)=fixture();let codes:Vec<_>=r.binding.contract.locations().iter().take(4).map(|l|l.code).collect();
 r.server_checks.insert(codes[0]);r.local_checks.insert(codes[1]);
 let mut all=build(&r,&s,&BTreeSet::from([codes[2]]),&m,2,true);all.rows.truncate(4);
 all.rows[2].meta.mission=4;all.rows[2].meta.available=true;
 let before=all.clone();let unchecked=apply_view(all.clone(),2,ViewOptions{filter:1,sort:0},1);
 assert_eq!(unchecked.rows.iter().map(|r|r.status.as_str()).collect::<Vec<_>>(),["Pending","No","Staged"]);
 assert_eq!(selection(&all,&unchecked,2),2);
 let staged=apply_view(all.clone(),2,ViewOptions{filter:3,sort:0},1);assert_eq!(staged.rows.len(),2);
 let available=apply_view(all.clone(),2,ViewOptions{filter:4,sort:0},1);assert_eq!(available.rows.len(),1);assert_eq!(available.rows[0].key,all.rows[2].key);
 let checked=apply_view(all.clone(),2,ViewOptions{filter:2,sort:0},1);assert_eq!(checked.rows.len(),1);
 assert_eq!(all,before);
}
#[test]fn item_sorts_use_numeric_counts_and_latest_receipt_preserving_identity(){
 let (mut r,s,m)=fixture();let repeated=r.items[0].clone();r.receive(2,&vec![repeated;11]).unwrap();
 let all=build(&r,&s,&BTreeSet::new(),&m,1,true);
 let count=apply_view(all.clone(),1,ViewOptions{filter:0,sort:3},1);assert_eq!(count.rows[0].status,"12");
 let newest=apply_view(all.clone(),1,ViewOptions{filter:0,sort:2},1);assert_eq!(newest.rows[0].key,all.rows[0].key);
 let named=apply_view(all.clone(),1,ViewOptions{filter:0,sort:1},1);assert!(named.rows.windows(2).all(|p|p[0].title.to_lowercase()<=p[1].title.to_lowercase()));
 assert_eq!(named.rows[selection(&all,&named,0) as usize].key,all.rows[0].key);
 assert_eq!(apply_view(all.clone(),0,ViewOptions{filter:9,sort:9},1),all);
}
#[test]fn hint_filters_overlap_and_empty_views_recover_after_updates(){
 let (r,s,mut m)=fixture();m.hints=vec![
 Hint{receiving_player:1,finding_player:1,item:6303002,location:10,found:false,entrance:String::new()},
 Hint{receiving_player:1,finding_player:2,item:6303002,location:20,found:false,entrance:String::new()},
 Hint{receiving_player:2,finding_player:1,item:99,location:30,found:false,entrance:String::new()}];
 let all=build(&r,&s,&BTreeSet::new(),&m,3,true);
 let mine=apply_view(all.clone(),3,ViewOptions{filter:3,sort:0},1);let world=apply_view(all.clone(),3,ViewOptions{filter:4,sort:0},1);
 assert_eq!(mine.rows.len(),2);assert_eq!(world.rows.len(),2);assert_eq!(mine.rows.iter().filter(|r|world.rows.iter().any(|w|w.key==r.key)).count(),1);
 let options=ViewOptions{filter:2,sort:2};let empty=apply_view(all.clone(),3,options,1);assert!(empty.rows.is_empty());assert_eq!(selection(&all,&empty,2),0);
 m.hints[1].found=true;let updated=apply_view(build(&r,&s,&BTreeSet::new(),&m,3,true),3,options,1);assert_eq!(updated.rows.len(),1);assert_eq!(updated.rows[0].meta.world,2);
}

#[test]fn access_is_evaluated_once_per_mission_and_refreshed_with_each_snapshot(){
 let (r,s,m)=fixture();let mut table=build(&r,&s,&BTreeSet::new(),&m,2,true);table.rows.truncate(5);
 for (row,mission) in table.rows.iter_mut().zip([0,4,4,5,5]){row.meta.mission=mission;}
 let original=table.clone();let mut calls=vec![];
 assert_eq!(annotate_access(&mut table,|mission|{calls.push(mission);if mission==4{Ok(())}else{Err("Requires key".into())}}),2);
 assert_eq!(calls,[4,5]);assert_eq!(table.rows.iter().map(|r|r.meta.available).collect::<Vec<_>>(),[false,true,true,false,false]);
 assert_eq!(table.rows[0].detail,original.rows[0].detail);assert!(table.rows[3].detail.ends_with("Requires key"));assert!(table.rows[4].detail.ends_with("Requires key"));
 let mut next=original;assert_eq!(annotate_access(&mut next,|_|Ok(())),2);assert!(next.rows[3].meta.available);assert!(next.rows[3].detail.ends_with("Mission available"));
}

#[test]
fn shop_scouts_reconnect_resolve_and_survive_an_offline_reload() {
    use engage_ap_runtime::tracker;
    let dir = std::env::temp_dir().join(format!("engage-scout-{}", std::process::id()));
    std::env::set_var("ENGAGE_DIAGNOSTIC_DIR", &dir);
    let mut binding = fixture().0.binding;
    let packet = json!({"players":[{"team":0,"slot":1,"name":"Buyer"},
                                   {"team":0,"slot":2,"alias":"Friend"}],
                        "slot_info":{"1":{"game":"Fire Emblem Engage","name":"Buyer"},
                                     "2":{"game":"Other Game","name":"Friend"}}});
    let requests = tracker::connected(&binding, &packet);
    assert!(!requests.as_array().unwrap().iter().any(|v|v["cmd"]=="LocationScouts"));
    binding.contract.scope = "campaign-shopsanity".into();
    let codes:Vec<_> = engage_ap_campaign_core::shops::catalogue().iter().map(|s|s.location.code).collect();
    let scout = json!({"cmd":"LocationScouts","locations":codes,"create_as_hint":0});
    let requests = tracker::connected(&binding,&packet);
    assert!(requests.as_array().unwrap().contains(&scout));
    let before_scout = tracker::snapshot(&binding);
    for unrelated in [json!({"cmd":"SetReply","key":"lender_build","value":[]}),
                      json!({"cmd":"Retrieved","keys":{"lender_build":[]}})] {
        tracker::observe(&binding, &unrelated);
        assert!(std::sync::Arc::ptr_eq(&before_scout, &tracker::snapshot(&binding)));
    }
    assert!(std::sync::Arc::ptr_eq(&before_scout, &tracker::snapshot(&binding)));
    assert!(tracker::shop_reward(&binding,codes[0]).is_none());
    let reply = json!({"cmd":"LocationInfo","locations":[{"item":42,"location":codes[0],"player":2}]});
    tracker::observe(&binding,&reply);
    assert!(tracker::shop_reward(&binding,codes[0]).is_none());
    tracker::observe(&binding,&json!({"cmd":"DataPackage","data":{"games":{
        "Fire Emblem Engage":{"item_name_to_id":{"Wrong game":42}},
        "Other Game":{"item_name_to_id":{"Hookshot":42}}}}}));
    let reward = CarriedReward{item:"Hookshot".into(),recipient:"Friend".into()};
    assert!(before_scout.scouted.is_empty());
    assert!(before_scout.shop_reward(&binding, codes[0]).is_none());
    assert_eq!(tracker::shop_reward(&binding,codes[0]),Some(reward.clone()));
    assert!(tracker::shop_reward(&binding,codes[1]).is_none());
    let mut other=binding.clone();other.seed.push('x');
    assert!(tracker::shop_reward(&other,codes[0]).is_none());
    assert_eq!(tracker::shop_reward(&binding,codes[0]),Some(reward.clone()));
    assert!(tracker::connected(&binding,&packet).as_array().unwrap().contains(&scout));
    tracker::observe(&binding,&reply);
    assert_eq!(tracker::shop_reward(&binding,codes[0]),Some(reward));
    tracker::observe(&binding,&json!({"cmd":"LocationInfo","locations":[{"location":codes[0],"player":1,"item":42}]}));
    assert!(tracker::shop_reward(&binding,codes[0]).is_none());
    std::fs::remove_dir_all(dir).unwrap();
}
