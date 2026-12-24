use engage_ap_campaign_core::{run::{Binding,Contract},catalogue::ClassOptions,goal::Goal,guests::*};
use std::collections::BTreeSet;
use sha2::{Digest,Sha256};
fn binding(random: bool) -> Binding {
 let options = ClassOptions { randomize_characters: random, ..Default::default() };
 let selection = engage_ap_campaign_core::start_policy::generate("guest-tests", options).unwrap();
 let (version, hash, scope, goal) = (engage_ap_campaign_core::contract_digest::VERSION, engage_ap_campaign_core::contract_digest::current(), "campaign", Some(Goal::StoryClears { required: 20 }));
 Binding {
  seed: "guest-test-room".into(), team: 0, slot: 1,
  contract: engage_ap_campaign_core::run::Contract{contract_version: version,catalogue_version: 2,catalogue_sha256: hash,scope: scope.into(),stat_policy: "personal-class-rounded-v1".into(),randomize_dlc_classes: false,goal,..engage_ap_campaign_core::run::Contract::current(&("guest-tests"),options).unwrap()},
 }
}
fn plan()->Plan{let b=binding(true);Plan::production(&b,&b.contract.starting_characters.iter().cloned().collect(),&BTreeSet::new(),3).unwrap()}
#[test]
fn prep_fabrication_survives_guest_journal_roundtrip_and_resolves_in_reserve() {
 let b=binding(false);
 let plan=Plan::fabrication_team(&b,5,1,4,&BTreeSet::new(),[0;9]).unwrap();
 let actor=Actor{index:8,pid:plan.guests[0].pid.clone(),class:plan.guests[0].class.clone(),force:3,guest:true};
 let j=Journal{plan,phase:Phase::Active,equipment:Some(vec![])};
 let loaded=Journal::parse(&j.encode().unwrap(),&b.key()).unwrap();
 assert_eq!(loaded,j);
 assert_eq!(restored(Some(&loaded),&j.plan.excluded,std::slice::from_ref(&actor)),Ok(RestoreState::Active));
 assert_eq!(resolve_cleanup(&loaded.plan,&j.plan.excluded,&[actor]).unwrap(),vec![8]);
}
#[test]fn production_guests_have_bow_priority_stable_classes_and_bounded_capacity(){
 for random in [false,true]{let mut b=binding(random);let owned=b.contract.starting_characters.iter().cloned().collect();
  for seed in 0..32{b.seed=format!("guest-production-{seed}");
   let full=Plan::production(&b,&owned,&BTreeSet::new(),3).unwrap();assert_eq!(full.schema,2);assert_eq!(full.guests.len(),3);assert!(bow_user(&full.guests[0]));
   assert_eq!(full,Plan::production(&b,&owned,&BTreeSet::new(),99).unwrap());
   for count in 0..=3{let p=Plan::production(&b,&owned,&BTreeSet::new(),count).unwrap();assert_eq!(p.guests.len(),count);assert_eq!(&full.guests[..count],p.guests.as_slice());
    for g in &p.guests{assert_eq!((g.effective_level,g.displayed_level,g.internal_level),(3,3,0));assert!(!owned.contains(&g.pid));g.validate().unwrap();}
   }
  }
 }
 assert_eq!((chapter3_capacity(4,20),chapter3_capacity(6,20),chapter3_capacity(7,20),chapter3_capacity(99,20),chapter3_capacity(4,1)),(3,1,0,0,1));
}
#[test]fn production_pool_exhaustion_never_clones_owned_characters_or_injects_generic_archer(){
 let b=binding(false);let c=engage_ap_campaign_core::catalogue::catalogue();
 let all=c.characters.iter().map(|p|p.id.clone()).collect::<BTreeSet<_>>();
 assert!(Plan::production(&b,&all,&BTreeSet::new(),3).unwrap().guests.is_empty());
 let remaining=c.characters.iter().find(|p|p.name=="Jean").unwrap().id.clone();let mut owned=all.clone();owned.remove(&remaining);
 let p=Plan::production(&b,&owned,&BTreeSet::new(),3).unwrap();assert_eq!(p.guests.len(),1);assert_eq!(p.guests[0].pid,remaining);assert!(!bow_user(&p.guests[0]));
 assert!(Plan::production(&b,&owned,&[remaining].into_iter().collect(),3).unwrap().guests.is_empty());
}
#[test]fn production_journals_and_legacy_pinned_attempts_parse_without_migration(){
 let b=binding(true);let owned=b.contract.starting_characters.iter().cloned().collect();
 for p in [plan(),Plan::production(&b,&owned,&BTreeSet::new(),2).unwrap(),Plan::production(&b,&owned,&BTreeSet::new(),0).unwrap()]{
  let j=Journal{plan:p,phase:Phase::Planned,equipment:None};let body=j.encode().unwrap();assert_eq!(Journal::parse(&body,&b.key()).unwrap(),j);
 }
}
#[test]fn exhausted_loan_staff_can_disappear_but_legacy_baseline_stays_conservative(){
 let staff=Equipment{owner:"guest:A".into(),slot:0,catalogue_index:103,uses:25,refine:0,flags:0,engrave:None,consumable:true};
 let owners=[staff.owner.clone()].into_iter().collect();assert!(check_wave_equipment(&[staff.clone()],&[],&owners).is_ok());
 let mut legacy=staff.clone();legacy.consumable=false;
 assert!(check_wave_equipment(&[legacy.clone()],&[staff],&owners).is_ok());
 assert!(check_wave_equipment(&[legacy],&[],&owners).is_err());
}
fn actor(p:&Plan,n:usize,index:i32,force:i32,guest:bool)->Actor{Actor{index,force,guest,pid:p.guests[n].pid.clone(),class:p.guests[n].class.clone()}}
#[test]fn cleanup_reindexes_and_allows_missing_or_dead_guests(){
 let p=plan();assert_eq!(resolve_cleanup(&p,&BTreeSet::new(),&[actor(&p,0,42,0,true),actor(&p,1,7,4,true)]).unwrap(),vec![42,7]);
 assert!(resolve_cleanup(&p,&BTreeSet::new(),&[]).unwrap().is_empty());
}
#[test]fn cleanup_never_deletes_owned_untagged_enemy_or_duplicate_actor(){
 let p=plan();assert!(resolve_cleanup(&p,&[p.guests[0].pid.clone()].into_iter().collect(),&[actor(&p,0,1,0,true)]).is_err());
 for (force,tag) in [(0,false),(1,true)]{assert!(resolve_cleanup(&p,&BTreeSet::new(),&[actor(&p,0,1,force,tag)]).is_err());}
 assert!(resolve_cleanup(&p,&BTreeSet::new(),&[actor(&p,0,1,0,true),actor(&p,0,2,3,true)]).is_err());
}
#[test]fn journal_preserves_phase_and_plan_but_refuses_other_campaign_or_damage(){
 let j=Journal{plan:plan(),phase:Phase::Active,equipment:Some(vec![])};let body=j.encode().unwrap();assert_eq!(Journal::parse(&body,&j.plan.binding).unwrap(),j);assert!(Journal::parse(&body,"other").is_err());assert!(Journal::parse("{}",&j.plan.binding).is_err());
 let mut bad=j.clone();bad.plan.guests[1]=bad.plan.guests[0].clone();assert!(Journal::parse(&serde_json::to_string(&bad).unwrap(),&j.plan.binding).is_err());
}

#[test]fn equipment_allows_shared_catalogue_types_but_blocks_inventory_changes(){
 let row=Equipment{owner:"unit:1".into(),slot:0,catalogue_index:42,uses:3,refine:0,flags:0,engrave:None,consumable:false};
 let mut second=row.clone();second.owner="unit:17".into();
 let baseline=vec![row,second];assert!(check_equipment(&baseline,&baseline).is_ok());
 for change in 0..5{let mut changed=baseline.clone();match change{0=>changed[1].owner="convoy".into(),1=>changed[1].uses-=1,2=>changed[1].catalogue_index+=1,3=>changed[1].refine+=1,_=>changed[1].engrave=Some("GID_test".into())};assert!(check_equipment(&baseline,&changed).is_err());}
 assert!(check_equipment(&baseline,&baseline[..1]).is_err());
 let mut duplicate=baseline.clone();duplicate[1]=duplicate[0].clone();assert!(check_equipment(&duplicate,&duplicate).is_err());
}

#[test]fn wave_equipment_allows_combat_and_consumption_without_touching_ordinary_inventories(){
 let weapon=Equipment{owner:"guest:Louis".into(),slot:0,catalogue_index:26,uses:255,refine:0,flags:1,engrave:None,consumable:false};
 let potion=Equipment{owner:"guest:Louis".into(),slot:4,catalogue_index:176,uses:3,refine:0,flags:0,engrave:None,consumable:true};
 let mut staff=weapon.clone();staff.catalogue_index=103;staff.slot=5;staff.uses=25;
 let expected=vec![weapon.clone(),potion.clone(),staff.clone()];let owners=[weapon.owner.clone()].into_iter().collect();
 let mut current=expected.clone();current[0].slot=3;current[0].flags=0;current[1].uses=1;current[2].uses=23;
 let mut ordinary=weapon.clone();ordinary.owner="unit:1".into();ordinary.catalogue_index=4;current.push(ordinary);
 assert!(check_wave_equipment(&expected,&current,&owners).is_ok());
 current.remove(1);assert!(check_wave_equipment(&expected,&current,&owners).is_ok());
 current[0].refine=1;assert!(check_wave_equipment(&expected,&current,&owners).is_err());
 current[0].refine=0;current[1].uses=26;assert!(check_wave_equipment(&expected,&current,&owners).is_err());
 current[1].uses=23;current.remove(0);assert!(check_wave_equipment(&expected,&current,&owners).is_err());
}
#[test]fn wave_equipment_rejects_external_gear_and_duplicate_items_even_with_shared_types(){
 let a=Equipment{owner:"guest:A".into(),slot:0,catalogue_index:26,uses:255,refine:0,flags:1,engrave:None,consumable:false};
 let mut b=a.clone();b.owner="guest:B".into();let expected=vec![a.clone(),b];let owners=["guest:A".into(),"guest:B".into()].into_iter().collect();
 assert!(check_wave_equipment(&expected,&expected,&owners).is_ok());
 let mut duplicate=expected.clone();let mut extra=a.clone();extra.slot=1;duplicate.push(extra);assert!(check_wave_equipment(&expected,&duplicate,&owners).is_err());
 let mut external=expected.clone();external[0].catalogue_index=40;assert!(check_wave_equipment(&expected,&external,&owners).is_err());
}

#[test]fn authored_filene_source_fixture_is_allied_and_selects_unique_native_rows(){
 let fixture:serde_json::Value=serde_json::from_str(include_str!("../fixtures/filene-arrival.json")).unwrap();
 let rows=fixture["rows"].as_array().unwrap().iter().map(|v|ArrivalSource{pid:v["pid"].as_str().unwrap().into(),force:v["force"].as_i64().unwrap() as i32}).collect::<Vec<_>>();
 assert_eq!(filene_sources(&rows).unwrap(),[0,1,2]);
 let reversed=rows.iter().cloned().rev().collect::<Vec<_>>();assert_eq!(filene_sources(&reversed).unwrap(),[2,1,0]);
 let mut wrong=rows.clone();wrong[0].force=0;assert!(filene_sources(&wrong).is_err());
 let mut duplicate=rows.clone();duplicate.push(rows[0].clone());assert!(filene_sources(&duplicate).is_err());
 assert!(filene_sources(&rows[..2]).is_err());
}

#[test]fn restore_accepts_complete_reindexed_guest_pool_without_granting_or_resetting(){
 let p=plan();let j=Journal{plan:p.clone(),phase:Phase::Active,equipment:Some(vec![])};
 let actors=vec![actor(&p,0,100,0,true),actor(&p,1,111,0,true),actor(&p,2,120,0,true)];
 assert_eq!(restored(Some(&j),&BTreeSet::new(),&actors).unwrap(),RestoreState::Active);
 assert_eq!(restored(None,&BTreeSet::new(),&[]).unwrap(),RestoreState::Dormant);
 for phase in [Phase::Planned,Phase::Closed]{let mut k=j.clone();k.phase=phase.clone();assert_eq!(restored(Some(&k),&BTreeSet::new(),&[]).unwrap(),if phase==Phase::Closed{RestoreState::Closed}else{RestoreState::Planned});}
}
#[test]fn restore_refuses_orphans_partial_state_missing_owned_or_changed_guest(){
 let p=plan();let j=Journal{plan:p.clone(),phase:Phase::Active,equipment:Some(vec![])};
 let actors=vec![actor(&p,0,17,0,true),actor(&p,1,18,0,true),actor(&p,2,19,0,true)];
 assert!(restored(None,&BTreeSet::new(),&actors).is_err());
 assert!(restored(Some(&j),&BTreeSet::new(),&actors[..2]).is_err());
 for phase in [Phase::Spawning,Phase::Cleaning,Phase::Closed,Phase::Planned]{let mut k=j.clone();k.phase=phase;assert!(restored(Some(&k),&BTreeSet::new(),&actors).is_err());}
 let owned=[p.guests[0].pid.clone()].into_iter().collect();assert!(restored(Some(&j),&owned,&actors).is_err());
 let mut changed=actors.clone();changed[0].guest=false;assert!(restored(Some(&j),&BTreeSet::new(),&changed).is_err());
 changed=actors.clone();changed[0].class="JID_wrong".into();assert!(restored(Some(&j),&BTreeSet::new(),&changed).is_err());
 changed=actors.clone();changed.push(actors[0].clone());assert!(restored(Some(&j),&BTreeSet::new(),&changed).is_err());
}
#[test]fn native_map_load_and_retry_transitions_preserve_guests_but_exits_clean(){
 for n in [12,14,17,18,19,20,21,22,23]{assert_eq!(transition(n),Transition::Preserve);}
 for n in [2,4,5,7,8,10,11,13,15,16,28,29]{assert_eq!(transition(n),Transition::Cleanup);}
 for n in [-1,30,99]{assert_eq!(transition(n),Transition::Refuse);}
}

#[test]fn restored_closed_guest_may_later_be_ordinary_owned_but_never_orphaned(){
 let p=plan();let j=Journal{plan:p.clone(),phase:Phase::Closed,equipment:Some(vec![])};
 let ordinary=actor(&p,0,99,0,false);let owned=[p.guests[0].pid.clone()].into_iter().collect();
 assert_eq!(restored(Some(&j),&owned,&[ordinary.clone()]).unwrap(),RestoreState::Closed);
 assert!(restored(Some(&j),&BTreeSet::new(),&[ordinary.clone()]).is_err());
 assert!(restored(None,&BTreeSet::new(),&[ordinary]).is_err());
 let mut foreign=actor(&p,0,101,0,false);foreign.pid=engage_ap_campaign_core::catalogue::catalogue().characters.iter().find(|c|!p.guests.iter().any(|g|g.pid==c.id)).unwrap().id.clone();
 let mut active=j.clone();active.phase=Phase::Active;
 let mut actors=(0..3).map(|n|actor(&p,n,n as i32,0,true)).collect::<Vec<_>>();actors.push(foreign);
 assert!(restored(Some(&active),&BTreeSet::new(),&actors).is_err());
}

#[test]fn pending_native_retry_defers_actor_validation_until_actual_restore(){
 for target in [0,1]{assert!(defer_restore_validation(12,target));}
 for target in [-1,2,99]{assert!(!defer_restore_validation(12,target));}
 for destination in 17..=23{assert!(defer_restore_validation(destination,-1));}
 assert!(defer_restore_validation(14,-1));
 for destination in [8,15,28,99]{assert!(!defer_restore_validation(destination,1));}
}

fn retry_context()->RetryContext{RetryContext{success:true,target:1,completed:false,mission:3,sequence:2}}
#[test]fn native_title_discard_is_not_a_restored_battle_or_cleanup(){
 let p=plan();
 assert!(title_discarded(2,0,-1,&[]));
 let mut empty=actor(&p,0,17,7,true);
 assert!(title_discarded(2,0,-1,&[empty.clone()]));
 for force in [0,2,3,4]{empty.force=force;assert!(!title_discarded(2,0,-1,&[empty.clone()]));}
 for destination in [3,8,12,14,15,17,28,99]{assert!(!title_discarded(destination,0,-1,&[]));}
 for sequence in [2,3,5,6]{assert!(!title_discarded(2,sequence,-1,&[]));}
 for pending in [0,1,2]{assert!(!title_discarded(2,0,pending,&[]));}
}
#[test]fn native_pre_wave_retry_rearms_only_guest_attempt_and_keeps_pinned_plan(){
 let p=plan();let j=Journal{plan:p.clone(),phase:Phase::Active,equipment:Some(vec![])};
 let own=Actor{index:4,pid:"PID_リュール".into(),class:"JID_神竜ノ子".into(),force:0,guest:false};let owned=[own.pid.clone()].into_iter().collect();
 assert_eq!(retry_action(Some(&j),&owned,&[own.clone()],retry_context()).unwrap(),RetryAction::Rearm);
 let mut rearmed=j.clone();rearmed.phase=Phase::Planned;rearmed.equipment=None;
 assert_eq!(rearmed.plan,j.plan);assert_eq!(restored(Some(&rearmed),&owned,&[own.clone()]).unwrap(),RestoreState::Planned);
 assert_eq!(retry_action(Some(&rearmed),&owned,&[own],retry_context()).unwrap(),RetryAction::Rearm);
}
#[test]fn retry_does_not_rearm_failed_foreign_completed_or_post_wave_restoration(){
 let p=plan();let j=Journal{plan:p.clone(),phase:Phase::Active,equipment:Some(vec![])};
 let mut actors=(0..3).map(|n|actor(&p,n,n as i32,0,true)).collect::<Vec<_>>();
 let own=Actor{index:4,pid:"PID_リュール".into(),class:"JID_神竜ノ子".into(),force:0,guest:false};let owned=[own.pid.clone()].into_iter().collect();
 actors.push(own);assert_eq!(retry_action(Some(&j),&owned,&actors,retry_context()).unwrap(),RetryAction::Keep);
 for field in 0..5{let mut c=retry_context();match field{0=>c.success=false,1=>c.target=0,2=>c.completed=true,3=>c.mission=0,_=>c.sequence=3};assert_eq!(retry_action(Some(&j),&BTreeSet::new(),&[],c).unwrap(),RetryAction::Keep);}
 assert!(retry_action(Some(&j),&BTreeSet::new(),&actors[..1],retry_context()).is_err());
 assert!(retry_action(Some(&j),&BTreeSet::new(),&[],retry_context()).is_err());
 let mut partial=j.clone();partial.phase=Phase::Spawning;assert!(retry_action(Some(&partial),&BTreeSet::new(),&[],retry_context()).is_err());
}

#[test]fn native_retry_rearm_refuses_missing_dead_or_duplicate_owned_actors(){
 let p=plan();let j=Journal{plan:p,phase:Phase::Active,equipment:Some(vec![])};
 let own=Actor{index:4,pid:"PID_リュール".into(),class:"JID_神竜ノ子".into(),force:0,guest:false};let owned=[own.pid.clone()].into_iter().collect();
 assert!(retry_action(Some(&j),&owned,&[],retry_context()).is_err());
 let mut dead=own.clone();dead.force=4;assert!(retry_action(Some(&j),&owned,&[dead],retry_context()).is_err());
 assert!(retry_action(Some(&j),&owned,&[own.clone(),own],retry_context()).is_err());
}

fn reserve_fixture(unowned:usize,free:usize)->(Binding,BTreeSet<String>,Plan){
 let b=binding(false);let deployed=b.contract.starting_characters.iter().cloned().collect::<BTreeSet<_>>();
 let all=engage_ap_campaign_core::catalogue::catalogue().characters.iter().filter(|c|c.code.is_some()).map(|c|c.id.clone()).collect::<BTreeSet<_>>();
 let remaining=all.difference(&deployed).take(unowned).cloned().collect::<BTreeSet<_>>();
 let owned=all.difference(&remaining).chain(deployed.iter()).cloned().collect::<BTreeSet<_>>();
 let eligible=owned.difference(&deployed).cloned().collect();
 let p=Plan::backfill(&b,&owned,&BTreeSet::new(),&deployed,&eligible,3,free).unwrap();(b,owned,p)
}
#[test]fn reserve_backfill_prioritizes_guests_and_ignores_empty_pool_for_existing_units(){
 for (remaining,free,g,r) in [(10,20,3,0),(2,20,2,1),(1,20,1,2),(0,20,0,3),(10,0,0,3),(10,1,1,2)]{
  let (b,owned,p)=reserve_fixture(remaining,free);assert_eq!((p.guests.len(),p.reserves.len()),(g,r));assert_eq!(p.schema,3);
  assert!(p.guests.iter().all(|g|!owned.contains(&g.pid)));assert!(p.reserves.iter().all(|id|owned.contains(id)&&!p.deployed.contains(id)));
  let eligible=owned.difference(&p.deployed).cloned().collect();assert_eq!(p,Plan::backfill(&b,&owned,&BTreeSet::new(),&p.deployed,&eligible,3,free).unwrap());
  let j=Journal{plan:p,phase:Phase::Planned,equipment:None};assert_eq!(j,Journal::parse(&j.encode().unwrap(),&b.key()).unwrap());
 }
}
#[test]fn guest_only_plan_rejects_reserve_fields(){
 let p=plan();let body=serde_json::to_string(&p).unwrap();assert!(!body.contains("reserves"));assert!(!body.contains("deployed"));
 let mut bad=p;bad.reserves.push("PID_invalid".into());assert!(bad.validate(&bad.binding).is_err());
}
fn reserve_actors(p:&Plan,owned:&BTreeSet<String>,arrived:bool)->Vec<Actor>{
 owned.iter().enumerate().map(|(i,id)|Actor{index:i as i32,pid:id.clone(),class:"existing-class".into(),force:if p.deployed.contains(id)||(arrived&&p.reserves.contains(id)){0}else{3},guest:false}).collect()
}
#[test]fn reserves_only_and_mixed_retry_rearm_without_regranting_owned_records(){
 for n in [0,1,2]{let (_,owned,p)=reserve_fixture(n,20);let before=reserve_actors(&p,&owned,false);
  let j=Journal{plan:p.clone(),phase:Phase::Active,equipment:Some(vec![])};
  let context=RetryContext{success:true,target:1,completed:false,mission:3,sequence:2};
  assert_eq!(retry_action(Some(&j),&owned,&before,context).unwrap(),RetryAction::Rearm);
  let mut active=reserve_actors(&p,&owned,true);active.extend(p.guests.iter().enumerate().map(|(i,g)|Actor{index:100+i as i32,pid:g.pid.clone(),class:g.class.clone(),force:0,guest:true}));
  assert_eq!(retry_action(Some(&j),&owned,&active,context).unwrap(),RetryAction::Keep);
  assert_eq!(resolve_cleanup(&p,&owned,&active).unwrap().len(),n);
  assert_eq!(resolve_reserves(&p,&owned,&active).unwrap().len(),3-n);
  if !p.reserves.is_empty(){let id=&p.reserves[0];let a=active.iter_mut().find(|a|&a.pid==id).unwrap();a.force=3;assert!(restored(Some(&j),&owned,&active).is_err());}
 }
}
#[test]fn reserve_resolution_rejects_guest_duplicate_enemy_and_missing_records(){
 let (_,owned,p)=reserve_fixture(0,0);let baseline=reserve_actors(&p,&owned,false);
 for mode in 0..4{let mut actors=baseline.clone();let at=actors.iter().position(|a|a.pid==p.reserves[0]).unwrap();match mode{0=>actors[at].guest=true,1=>actors[at].force=1,2=>{actors.remove(at);},_=>actors.push(actors[at].clone())};assert!(resolve_reserves(&p,&owned,&actors).is_err());}
 let mut bad=p.clone();bad.reserves[0]=bad.deployed.iter().next().unwrap().clone();assert!(bad.validate(&bad.binding).is_err());
}

#[test]fn mixed_casualty_restore_reindexes_without_disposing_fallen_owned_reserves(){
 let (_,owned,p)=reserve_fixture(1,20);let mut actors=reserve_actors(&p,&owned,true);
 for a in &mut actors{a.index+=50;if p.reserves.contains(&a.pid){a.force=4;}}
 let guest=Actor{index:300,pid:p.guests[0].pid.clone(),class:p.guests[0].class.clone(),force:4,guest:true};actors.push(guest);
 let mut j=Journal{plan:p.clone(),phase:Phase::Active,equipment:Some(vec![])};
 assert_eq!(restored(Some(&j),&owned,&actors).unwrap(),RestoreState::Active);
 assert_eq!(resolve_cleanup(&p,&owned,&actors).unwrap(),vec![300]);
 let reserve_indices=resolve_reserves(&p,&owned,&actors).unwrap();assert_eq!(reserve_indices.len(),2);assert!(!reserve_indices.contains(&300));
 let before=actors.iter().filter(|a|owned.contains(&a.pid)).map(|a|(a.pid.clone(),a.index,a.force,a.guest)).collect::<Vec<_>>();
 actors.retain(|a|a.index!=300);j.phase=Phase::Closed;
 assert_eq!(restored(Some(&j),&owned,&actors).unwrap(),RestoreState::Closed);
 assert_eq!(before,actors.iter().filter(|a|owned.contains(&a.pid)).map(|a|(a.pid.clone(),a.index,a.force,a.guest)).collect::<Vec<_>>());
 j.phase=Phase::Planned;assert!(restored(Some(&j),&owned,&actors).is_err());
}


#[test]fn confirmed_pre_wave_rewind_rearms_exact_mixed_plan_and_disposes_only_ghost_guests(){
 let (b,owned,p)=reserve_fixture(1,20);let pin=Journal{plan:p.clone(),phase:Phase::Active,equipment:Some(vec![])};
 let mut pool=reserve_actors(&p,&owned,false);pool.push(actor(&p,0,300,0,true));
 assert_eq!(rewind_action(&b.key(),Some(&pin),None,&owned,&pool).unwrap(),RewindAction::Rearm);
 let disposable=resolve_cleanup(&p,&owned,&pool).unwrap();assert_eq!(disposable,vec![300]);
 pool.retain(|a|!disposable.contains(&a.index));let planned=Journal{plan:p.clone(),phase:Phase::Planned,equipment:None};
 assert_eq!(restored(Some(&planned),&owned,&pool).unwrap(),RestoreState::Planned);
 assert_eq!(rewind_action(&b.key(),Some(&pin),Some(&planned),&owned,&pool).unwrap(),RewindAction::Rearm);
 assert_eq!(serde_json::from_str::<Plan>(&serde_json::to_string(&planned.plan).unwrap()).unwrap(),p);
}
#[test]fn confirmed_post_wave_rewind_keeps_guests_and_reserves_and_never_regrants(){
 let (b,owned,p)=reserve_fixture(1,20);let pin=Journal{plan:p.clone(),phase:Phase::Active,equipment:Some(vec![])};let mut pool=reserve_actors(&p,&owned,true);pool.push(actor(&p,0,300,4,true));
 assert_eq!(rewind_action(&b.key(),Some(&pin),Some(&pin),&owned,&pool).unwrap(),RewindAction::Keep);
 let mut missing=pool.clone();missing.retain(|a|a.index!=300);assert!(rewind_action(&b.key(),Some(&pin),Some(&pin),&owned,&missing).is_err());
}
#[test]fn confirmed_rewind_refuses_unknown_actors_owned_guest_tags_and_wrong_reserve_phase(){
 let (b,owned,p)=reserve_fixture(1,20);let pin=Journal{plan:p.clone(),phase:Phase::Active,equipment:Some(vec![])};let mut pool=reserve_actors(&p,&owned,false);pool.push(actor(&p,0,300,0,true));
 let mut bad=pool.clone();bad.push(bad[0].clone());assert!(rewind_action(&b.key(),Some(&pin),None,&owned,&bad).is_err());
 let mut bad=pool.clone();bad[0].guest=true;assert!(rewind_action(&b.key(),Some(&pin),None,&owned,&bad).is_err());
 let mut bad=pool.clone();bad.iter_mut().find(|a|a.pid==p.reserves[0]).unwrap().force=0;assert!(rewind_action(&b.key(),Some(&pin),None,&owned,&bad).is_err());
 let mut bad=pool.clone();bad.last_mut().unwrap().guest=false;assert!(rewind_action(&b.key(),Some(&pin),None,&owned,&bad).is_err());
 let mut other=pin.clone();other.plan.binding="foreign".into();assert!(rewind_action(&b.key(),Some(&pin),Some(&other),&owned,&pool).is_err());
 assert!(rewind_action("foreign",Some(&pin),None,&owned,&pool).is_err());
 for phase in [Phase::Spawning,Phase::Cleaning,Phase::Closed]{let mut other=pin.clone();other.phase=phase;assert!(rewind_action(&b.key(),Some(&pin),Some(&other),&owned,&pool).is_err());assert!(rewind_action(&b.key(),Some(&other),None,&owned,&pool).is_err());}
}
#[test]fn confirmed_rewind_accepts_no_wave_empty_pools_and_legacy_pinned_plans(){
 let b=binding(false);let owned=b.contract.starting_characters.iter().cloned().collect::<BTreeSet<_>>();
 let base=Plan::production(&b,&owned,&BTreeSet::new(),0).unwrap();let pool=reserve_actors(&base,&owned,false);
 assert_eq!(rewind_action(&b.key(),None,None,&owned,&pool).unwrap(),RewindAction::Keep);
 {let plan=Plan::production(&b,&owned,&BTreeSet::new(),0).unwrap();let pin=Journal{plan,phase:Phase::Active,equipment:Some(vec![])};assert_eq!(rewind_action(&b.key(),Some(&pin),None,&owned,&pool).unwrap(),RewindAction::Rearm);}
 let (b,owned,p)=reserve_fixture(0,0);let pool=reserve_actors(&p,&owned,false);let pin=Journal{plan:p,phase:Phase::Active,equipment:Some(vec![])};assert_eq!(rewind_action(&b.key(),Some(&pin),None,&owned,&pool).unwrap(),RewindAction::Rearm);
}

// PH-07: preserve the already-qualified Chapter 3 planner and old serialized plans.
fn firene_binding(random:bool)->Binding{
 let mut b = binding(random);
 if !cfg!(feature = "release-profile") {
  b.contract.contract_version = 28;
  b.contract.scope = "campaign".into();
 }
 b
}
fn chapter4_plan(random:bool)->(Binding,BTreeSet<String>,Plan){
 let b=firene_binding(random);let owned=b.contract.starting_characters.iter().cloned().collect::<BTreeSet<_>>();
 // Native prep may leave a starter undeployed: never force all four into M4.
 let deployed=["PID_リュール".into()].into_iter().collect();
 let p=Plan::chapter4(&b,&owned,&BTreeSet::new(),&deployed,&BTreeSet::new(),20).unwrap();(b,owned,p)
}
#[test]fn chapter6_has_one_pinned_level_six_thief_under_either_class_setting(){
 for random in [false,true]{
  let b=firene_binding(random);
  let owned=b.contract.starting_characters.iter().cloned().collect::<BTreeSet<_>>();
  let occupied=BTreeSet::new();
  let deployed=["PID_リュール".into()].into_iter().collect();
  let wave=Plan::chapter6(&b,&owned,&occupied,&deployed,&BTreeSet::new(),20).unwrap();
  assert_eq!(wave.mission(),6);
  assert_eq!(wave.wave_len(),1);
  let guest=&wave.guests[0];
  assert_eq!(guest.class,engage_ap_campaign_core::catalogue::CHAPTER6_THIEF);
  assert_eq!(guest.effective_level,6);
  assert!(!owned.contains(&guest.pid));
  assert_eq!(wave,Plan::chapter6(&b,&owned,&occupied,&deployed,&BTreeSet::new(),20).unwrap());
  assert!(wave.validate_mission(4).is_err());
  let journal=Journal{plan:wave,phase:Phase::Planned,equipment:None};
  assert_eq!(Journal::parse(&journal.encode().unwrap(),&b.key()).unwrap(),journal);
 }
}
#[test]fn chapter4_slot_levels_are_stable_distinct_and_respect_options(){
 for random in [false,true]{let (b,owned,p)=chapter4_plan(random);
  assert_eq!(p.schema,4);assert_eq!(p.mission(),4);assert_eq!(p.guests.len(),3);
  assert_eq!(p,Plan::chapter4(&b,&owned,&BTreeSet::new(),&p.deployed,&BTreeSet::new(),20).unwrap());
  assert_eq!(p.guests.iter().map(|g|g.effective_level).collect::<Vec<_>>(),vec![6,6,5]);
  for (n,g) in p.guests.iter().enumerate(){assert!(!owned.contains(&g.pid));g.validate_guest().unwrap();
   if n<2{assert!(g.validate().is_err());}
   if !random {
    use engage_ap_campaign_core::catalogue::{catalogue, class};
    let person = catalogue().characters.iter().find(|person| person.id == g.pid).unwrap();
    let native = class(&person.native_class).unwrap();
    if native.tier == 0 {
     assert_eq!(g.base_class, native.id);
    } else {
     // A promoted native class can demote to different weapon variants
     // depending on the plan seed.
     assert_eq!(g.promoted_class.as_deref(), Some(native.id.as_str()));
    }
   }
  }
  let j=Journal{plan:p.clone(),phase:Phase::Planned,equipment:None};assert_eq!(Journal::parse(&j.encode().unwrap(),&b.key()).unwrap(),j);
  assert!(p.validate_mission(3).is_err());assert!(Plan::production(&b,&owned,&BTreeSet::new(),3).unwrap().validate_mission(4).is_err());
 }
}
#[test]fn chapter4_guest_stats_allow_six_without_relaxing_receipts(){
 let (_,_,p)=chapter4_plan(true);let g=&p.guests[0];let input=([5;11],[40;11],[20;11],[0;11]);
 assert!(engage_ap_campaign_core::recruit_stats::capabilities(g,input.0,input.1,input.2,input.3).is_err());
 assert_eq!(engage_ap_campaign_core::recruit_stats::guest_capabilities(g,input.0,input.1,input.2,input.3).unwrap(),[8;11]);
 let mut bad=g.clone();bad.class="not-a-class".into();assert!(bad.validate_guest().is_err());
}
#[test]fn chapter4_backfill_excludes_selected_and_uses_existing_reserve_identities(){
 let (b,_,_)=chapter4_plan(true);let all=engage_ap_campaign_core::catalogue::catalogue().characters.iter().map(|p|p.id.clone()).collect::<BTreeSet<_>>();
 let deployed=["PID_リュール".into()].into_iter().collect();
 let eligible=all.difference(&deployed).take(3).cloned().collect();
 let p=Plan::chapter4(&b,&all,&BTreeSet::new(),&deployed,&eligible,0).unwrap();assert_eq!(p.wave_len(),3);assert!(p.guests.is_empty());assert_eq!(p.reserves.iter().cloned().collect::<BTreeSet<_>>(),eligible);
 let mut owned=all.clone();let unowned=all.difference(&deployed).find(|id|!eligible.contains(*id)).unwrap().clone();owned.remove(&unowned);
 let p=Plan::chapter4(&b,&owned,&BTreeSet::new(),&deployed,&eligible,1).unwrap();assert_eq!(p.guests.len(),1);assert_eq!(p.guests[0].pid,unowned);assert_eq!(p.reserves.len(),2);
 assert!(p.reserves.iter().all(|id|!deployed.contains(id)&&owned.contains(id)));
 let mut wrong=p.clone();wrong.wave=Some("M003.arrival.v1".into());assert!(wrong.validate(&b.key()).is_err());
 let mut wrong=p.clone();wrong.guests[0].effective_level=5;wrong.guests[0].displayed_level=5;assert!(wrong.validate(&b.key()).is_err());
 assert_eq!((chapter4_capacity(7),chapter4_capacity(9),chapter4_capacity(10),chapter4_capacity(99)),(3,1,0,0));
}
#[test]fn chapter4_restore_cleanup_and_retry_keep_the_pinned_plan(){
 let (_,owned,p)=chapter4_plan(true);let guests=p.guests.iter().enumerate().map(|(i,_)|actor(&p,i,20+i as i32,0,true)).collect::<Vec<_>>();
 let own=owned.iter().enumerate().map(|(i,pid)|Actor{index:i as i32,pid:pid.clone(),class:"owned-class".into(),force:if p.deployed.contains(pid){0}else{3},guest:false}).collect::<Vec<_>>();
 let mut active=own.clone();active.extend(guests);let j=Journal{plan:p.clone(),phase:Phase::Active,equipment:Some(vec![])};
 assert_eq!(restored(Some(&j),&owned,&active).unwrap(),RestoreState::Active);
 assert_eq!(resolve_cleanup(&p,&owned,&active).unwrap(),vec![20,21,22]);
 assert_eq!(retry_action(Some(&j),&owned,&own,RetryContext{success:true,target:1,completed:false,mission:4,sequence:2}).unwrap(),RetryAction::Rearm);
 assert!(retry_action(Some(&j),&owned,&own,RetryContext{success:true,target:1,completed:false,mission:3,sequence:2}).is_err());
 assert_eq!(rewind_action(&p.binding,Some(&j),None,&owned,&own).unwrap(),RewindAction::Rearm);
 let mut partial=own.clone();partial.push(actor(&p,0,20,0,true));assert!(retry_action(Some(&j),&owned,&partial,RetryContext{success:true,target:1,completed:false,mission:4,sequence:2}).is_err());
}

#[test]fn compact_journal_roundtrip_preserves_plans_and_phase_equipment(){
 for p in [plan(),chapter4_plan(true).2]{
  let owner=format!("guest:{}",p.guests[0].pid);let j=Journal{plan:p.clone(),phase:Phase::Active,equipment:Some(vec![Equipment{owner,slot:0,catalogue_index:26,uses:255,refine:0,flags:1,engrave:None,consumable:false}])};
  
  let wire=j.encode().unwrap();assert!(wire.starts_with("APGZ2:")&&wire.is_ascii()&&wire.len()<=MAX_HISTORY_JOURNAL);assert_eq!(Journal::parse(&wire,&p.binding).unwrap(),j);
  assert_eq!(serde_json::from_str::<serde_json::Value>(&journal_body(&wire).unwrap()).unwrap()["plan"]["schema"],p.schema);
 }
}
#[test]fn history_guard_rejects_oversized_old_values_before_native_recording(){
 let small="a".repeat(MAX_HISTORY_JOURNAL);assert!(history_write_safe(Some(&small),&small).is_ok());
 assert!(history_write_safe(Some(&"a".repeat(MAX_HISTORY_JOURNAL+1)),"new").is_err());
 assert!(history_write_safe(None,&"a".repeat(MAX_HISTORY_JOURNAL+1)).is_err());
 assert!(history_write_safe(None,"非ASCII").is_err());
 // The stream writes two bytes per UTF-16 unit, including surrogate pairs.
 assert!(history_write_safe(Some(&"猫".repeat(MAX_HISTORY_JOURNAL)),"new").is_ok());
 assert!(history_write_safe(Some(&"🐾".repeat(MAX_HISTORY_JOURNAL)),"new").is_err());
}
#[test]fn journal_decoder_rejects_damage_trailing_data_and_decompression_bombs(){
 use base64::Engine;use std::io::Write;
 for body in ["APGZ2:invalid!","APGZ2:","APGZ2:eA=="]{assert!(journal_body(body).is_err());}
 let mut z=flate2::write::ZlibEncoder::new(Vec::new(),flate2::Compression::best());z.write_all(&vec![b'x';65537]).unwrap();let bytes=z.finish().unwrap();
 let bomb=format!("APGZ2:{}",base64::engine::general_purpose::STANDARD.encode(bytes));assert!(journal_body(&bomb).is_err());
 let j=Journal{plan:plan(),phase:Phase::Planned,equipment:None};let wire=j.encode().unwrap();let suffix=wire.strip_prefix("APGZ2:").unwrap();let mut bytes=base64::engine::general_purpose::STANDARD.decode(suffix).unwrap();bytes.extend([1,2,3]);
 let trailing=format!("APGZ2:{}",base64::engine::general_purpose::STANDARD.encode(bytes));assert!(journal_body(&trailing).is_err());
 assert!(Journal::parse(&wire,"wrong-campaign").is_err());
}

#[test]
fn large_room_wave_identity_fits_history_and_checks_the_selected_campaign(){
 use base64::Engine;
 use std::io::Write;
 use engage_ap_campaign_core::{run::StartingPartner,mission::Context};
 for count in [0,32,48,128]{
  let mut b=firene_binding(false);
  let job=engage_ap_campaign_core::catalogue::catalogue().classes.iter().find(|c|c.tier==0 && c.randomizable).unwrap();
  for i in 0..count {
   b.contract.engagelink_partners.push(StartingPartner{slot:i+2,name:format!("Partner{:08x}",(i+3).wrapping_mul(2246822519)),job:job.id.clone(),weapons:vec!["IID_鉄の剣".into()],hair:Default::default()});
  }
  b.validate().unwrap();
  let deployed=b.contract.starting_characters.iter().cloned().collect();
  let mut owned:BTreeSet<_>=b.contract.starting_characters.iter().cloned().collect();
  for full in [false,true]{
   if full {owned.extend(engage_ap_campaign_core::catalogue::catalogue().characters.iter().map(|p|p.id.clone()));}
   let reserves=owned.difference(&deployed).cloned().collect();
   for mission in [3,4,6,7,8,11,12,13,16,21,22]{
    let wave=if mission==3{Plan::backfill(&b,&owned,&BTreeSet::new(),&deployed,&reserves,3,20)}else{Plan::authored_wave(&b,&owned,&BTreeSet::new(),&deployed,&reserves,20,mission)}.unwrap();
    let j=Journal{plan:wave,phase:Phase::Active,equipment:Some(vec![])};
    let wire=j.encode().unwrap();
    assert_eq!(Journal::parse(&wire,&b.key()).unwrap(),j);
   }
  }
  let c=Context::start(b.key(), &b.contract, 4).unwrap();
  let wire=c.encode().unwrap();
  assert!(wire.len()<256);
  assert_eq!(Context::parse(&wire,&b.key()).unwrap(),c);
  assert!(Context::parse(&wire,"foreign").is_err());
 }
}

#[test]
fn native_chapter_four_closed_journal_restores_after_reload() {
    let fixture: serde_json::Value =
        serde_json::from_str(include_str!("fixtures/chapter4-closed-wave.json")).unwrap();
    let binding = fixture["binding"].as_str().unwrap();
    let wire = fixture["wire"].as_str().unwrap();
    assert_eq!(Journal::parse(wire, binding).unwrap_err(), "campaign_version_unsupported");
    // Keep the native capture intact. Exercise its Closed state with the
    // current contract without teaching the game to migrate an older save.
    let mut current: Binding = serde_json::from_str(binding).unwrap();
    current.contract.contract_version = engage_ap_campaign_core::contract_digest::VERSION;
    current.contract.catalogue_sha256 = engage_ap_campaign_core::contract_digest::current();
    let binding = current.key();
    let body = engage_ap_campaign_core::guests::journal_body(wire).unwrap();
    let mut journal: Journal = serde_json::from_str(&body).unwrap();
    journal.plan.binding = binding.clone();
    assert_eq!(journal.phase, Phase::Closed);
    assert_eq!(journal.plan.mission(), 4);
    let owned = journal.plan.deployed.clone();
    assert_eq!(restored(Some(&journal), &owned, &[]).unwrap(), RestoreState::Closed);
    assert_eq!(Journal::parse(&journal.encode().unwrap(), &binding).unwrap(), journal);
    assert!(Journal::parse(wire, "different campaign").is_err());
}

#[test]
fn mission_backfill_with_full_kits_fits_history_and_resolves_each_guest() {
 let b=binding(false);
 for mission in (1..=26).chain(101..=127) {
  let count=engage_ap_campaign_core::deployment::intended_size(mission).unwrap()-2;
  let team=Plan::fabrication_team(&b,mission,count,25,&BTreeSet::new(),[0;9]).unwrap();
  assert_eq!(team.mission(),mission);
  assert_eq!(team.guests.len(),count);
  let actors:Vec<_>=team.guests.iter().enumerate().map(|(i,g)|Actor{
   pid:g.pid.clone(),class:g.class.clone(),index:i as i32,force:[0,3,4][i%3],guest:true
  }).collect();
  assert_eq!(resolve_cleanup(&team,&BTreeSet::new(),&actors).unwrap().len(),count);
  let mut gear=vec![];
  for g in &team.guests { for (slot,id) in g.kit.iter().enumerate() {
   let data=engage_ap_campaign_core::catalogue::catalogue().equipment.iter().find(|e|e.id==*id);
   gear.push(Equipment{owner:format!("guest:{}",g.pid),slot:slot as i32,catalogue_index:data.map_or(20,|e|e.code as i32),
    flags:0,refine:0,uses:20,engrave:None,consumable:slot!=0});
  }}
  let journal=Journal{plan:team,phase:Phase::Active,equipment:Some(gear)};
  let wire=journal.encode().unwrap();
  assert_eq!(Journal::parse(&wire,&b.key()).unwrap(),journal);
 }
}

#[test]
fn backfill_accounts_for_benched_staff_and_skips_occupied_identities() {
 let b=binding(false);
 let mut coverage=[1;9];coverage[4]=0;coverage[6]=0;
 let occupied=[FABRICATION_ARCHER.to_owned()].into_iter().collect();
 let team=Plan::fabrication_team(&b,10,2,8,&occupied,coverage).unwrap();
 assert_eq!(team.guests[0].class,"JID_アーチャー");
 assert_eq!(team.guests[1].class,"JID_マージ");
 assert!(team.guests.iter().all(|g|g.pid!=FABRICATION_ARCHER));
 coverage[4]=1;coverage[6]=1;coverage[7]=0;
 let team=Plan::fabrication_team(&b,10,1,8,&occupied,coverage).unwrap();
 assert!(team.guests[0].kit.iter().any(|id|id=="IID_ライブ"));
}

#[test]
fn fabrication_kits_use_effective_level() {
    let binding = binding(false);
    for (level, bow, staff) in [(20, "IID_鉄の弓", "IID_ライブ"), (21, "IID_鋼の弓", "IID_リライブ"), (25, "IID_鋼の弓", "IID_リライブ")] {
        let mut team = Plan::fabrication_team(&binding, 14, 2, level, &BTreeSet::new(), [0; 9]).unwrap();
        assert_eq!(team.guests[0].kit, [bow, "IID_傷薬"]);
        assert_eq!(team.guests[1].kit[1], staff);
        
        team.guests[0].kit[0] = "IID_リライブ".into();
        assert!(team.validate(&binding.key()).is_err());
    }
}
