use engage_ap_runtime::{general_delivery::{self,Backend,SaveState},general_store::{Store,PreparedReceipt}};
use engage_ap_campaign_core::{catalogue::{catalogue,ClassOptions},run::{self,Binding,Contract},NetworkItem};
use std::{fs,path::PathBuf,sync::atomic::{AtomicU64,Ordering}};
struct Temp(PathBuf);
impl Temp {fn new()->Self {static N:AtomicU64=AtomicU64::new(0);Self(std::env::temp_dir().join(format!("engage-v2-delivery-{}-{}",std::process::id(),N.fetch_add(1,Ordering::Relaxed))))}}
impl Drop for Temp {fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
fn store(root:&Temp)->Store {
    let mut store=Store::load(&root.0).unwrap();
    store.create(Binding{seed:"delivery-test".into(),team:0,slot:1,contract:engage_ap_campaign_core::run::Contract{contract_version:27,catalogue_version:2,catalogue_sha256:engage_ap_campaign_core::contract_digest::current(),scope:"campaign".into(),stat_policy:"personal-class-rounded-v1".into(),randomize_dlc_classes:false,..engage_ap_campaign_core::run::Contract::current(&("delivery-test"),ClassOptions::default()).unwrap()}}).unwrap();
    store.transact(|r|r.receive(0,&[NetworkItem{item:6300008,location:-1,player:2,flags:0}])).unwrap();store
}

#[test]
fn journal_recovers_torn_creation_update_and_repair_without_losing_a_pin() {
    let source = Temp::new();
    let mut store = store(&source);
    let previous = store.snapshot().unwrap().unwrap();
    store.prepare_receipt(0).unwrap();
    let pinned = store.snapshot().unwrap().unwrap();
    let old = run::encode(&previous).unwrap();
    let new = run::encode(&pinned).unwrap();
    let torn = &new[..new.len() / 2];

    for (intent, first, second, expected) in [
        (torn, None, None, None),
        (&new[..], None, None, Some(&pinned)),
        (&new[..], None, Some(torn), Some(&pinned)),
        (torn, Some(&old[..]), Some(&old[..]), Some(&previous)),
        (&new[..], Some(&old[..]), Some(torn), Some(&pinned)),
        (&new[..], Some(torn), Some(&new[..]), Some(&pinned)),
        (&new[..], Some(torn), Some(torn), Some(&pinned)),
    ] {
        let case = Temp::new();
        fs::create_dir_all(&case.0).unwrap();
        fs::write(case.0.join("campaign.pending.json"), intent).unwrap();
        for (index, bytes) in [first, second].into_iter().enumerate() {
            if let Some(bytes) = bytes {
                fs::write(case.0.join(format!("campaign.{index}.json")), bytes).unwrap();
            }
        }
        let recovered = Store::load(&case.0).unwrap().snapshot().unwrap();
        assert_eq!(recovered.as_ref(), expected);
        if let Some(expected) = expected {
            let canonical = run::encode(expected).unwrap();
            for index in 0..2 {
                assert_eq!(fs::read(case.0.join(format!("campaign.{index}.json"))).unwrap(), canonical);
            }
        }
    }
}

#[test]
fn journal_keeps_conflicting_or_unproven_history_untouched() {
    let source = Temp::new();
    let store = store(&source);
    let run = store.snapshot().unwrap().unwrap();
    let body = run::encode(&run).unwrap();
    let mut foreign = run;
    foreign.binding.slot += 1;
    let foreign = run::encode(&foreign).unwrap();
    for intent in [None, Some(&foreign)] {
        let case = Temp::new();
        fs::create_dir_all(&case.0).unwrap();
        let first = case.0.join("campaign.0.json");
        let second = case.0.join("campaign.1.json");
        fs::write(&first, &body).unwrap();
        fs::write(&second, b"{interrupted").unwrap();
        if let Some(bytes) = intent {
            fs::write(case.0.join("campaign.pending.json"), bytes).unwrap();
        }
        let Err(error) = Store::load(&case.0) else { panic!("unproven journal accepted"); };
        assert_eq!(error.to_string(), if intent.is_some() { "campaign_journal_conflict" } else { "campaign_journal_corrupt" });
        assert_eq!(fs::read(first).unwrap(), body);
        assert_eq!(fs::read(second).unwrap(), b"{interrupted");
    }
}

#[test]
fn receipt_history_reports_exact_capacity_and_conflict_without_mutating() {
    let root = Temp::new();
    let mut store = store(&root);
    let limit = engage_ap_campaign_core::MAX_RECEIPTS;
    let initial = store.snapshot().unwrap().unwrap();
    let item = initial.items[0].clone();
    assert_eq!(store.transact(|run| run.receive(1, &vec![item.clone(); limit-2])).unwrap(), limit-2);
    assert_eq!(store.snapshot().unwrap().unwrap().items.len(), limit-1);
    assert_eq!(store.transact(|run| run.receive(limit-1, std::slice::from_ref(&item))).unwrap(), 1);
    let full = store.snapshot().unwrap().unwrap();
    assert_eq!(full.items.len(), limit);
    let overflow = store.transact(|run| run.receive(limit, std::slice::from_ref(&item))).unwrap_err();
    let mut conflicting = item;
    conflicting.location = 123;
    let conflict = store.transact(|run| run.receive(limit-1, &[conflicting])).unwrap_err();
    assert_eq!(overflow.to_string(), "campaign_receipt_limit");
    assert_eq!(conflict.to_string(), "campaign_receipt_conflict");
    assert_ne!(
        engage_ap_runtime::campaign::friendly_error(&overflow.to_string()),
        engage_ap_runtime::campaign::friendly_error(&conflict.to_string()),
    );
    assert_eq!(store.snapshot().unwrap().unwrap(), full);
}

#[derive(Default)]
struct Fake {body:Option<String>,writes:usize,grants:usize,notices:usize,hold:bool,fail_write:usize,fail_from:usize,write_then_error:bool,corrupt_ack:bool,fail_grant:bool,missing_owned:bool}
impl Backend for Fake {
    fn read(&mut self)->Result<Option<String>,String>{Ok(self.body.clone())}
    fn write(&mut self,state:&SaveState)->Result<(),String>{self.writes+=1;if self.writes==self.fail_write||(self.fail_from>0&&self.writes>=self.fail_from){return Err("write failure".into());}self.body=Some(serde_json::to_string(state).unwrap());if self.corrupt_ack&&self.writes>1{self.body=Some("{}".into());return Err("corrupt".into());}if self.write_then_error&&self.writes>1{return Err("late error".into());}Ok(())}
    fn preflight(&mut self,r:&PreparedReceipt)->Result<(),String>{assert!(r.plan().is_some()||r.cache().is_some()||matches!(r.reward(), run::Reward::EngageLinkRing | run::Reward::RegionalKey{..}));if self.hold {Err("capacity".into())}else{Ok(())}}
    fn grant(&mut self,r:&PreparedReceipt)->Result<(),String>{
        let state:SaveState=serde_json::from_str(self.body.as_deref().unwrap()).unwrap();assert_eq!(state.pending,Some(r.index()));
        self.grants+=1;if self.fail_grant {Err("uncertain native mutation".into())}else{Ok(())}
    }
    fn verify_owned(&mut self,_:&run::Run,_:&SaveState)->Result<(),String>{if self.missing_owned {Err("missing acknowledged permanent object".into())}else{Ok(())}}
    fn committed(&mut self,_:&PreparedReceipt){self.notices+=1;}
}
#[test]
fn ordered_pending_mutation_ack_and_replay_are_exactly_once() {
    let root=Temp::new();let mut s=store(&root);let mut b=Fake::default();
    assert!(general_delivery::apply_one(&mut s,&mut b).unwrap());
    assert!(!general_delivery::apply_one(&mut s,&mut b).unwrap());
    assert_eq!((b.writes,b.grants,b.notices),(2,1,1));
    let mut restored=Store::load(&root.0).unwrap();assert!(!general_delivery::apply_one(&mut restored,&mut b).unwrap());
}
#[test]
fn rejected_nel_never_enters_save_ownership_or_queue_and_key_replays_once() {
    use engage_ap_runtime::{pending_delivery::{View, Capacity}, tracker};
    let root = Temp::new();
    let mut store = Store::load(&root.0).unwrap();
    store.create(Binding { seed: "batch-e".into(), team: 0, slot: 1,
        contract: Contract::current("batch-e", ClassOptions::default()).unwrap() }).unwrap();
    let nel = NetworkItem { item: 6300036, location: -1, player: 2, flags: 1 };
    let key = NetworkItem { item: 6303002, ..nel.clone() };
    let mut backend = Fake::default();
    store.transact(|r| r.receive(0, std::slice::from_ref(&nel))).unwrap();
    assert!(!general_delivery::apply_one(&mut store,&mut backend).unwrap());
    assert_eq!((backend.writes,backend.grants), (0,0));
    store.transact(|r| r.receive(1, std::slice::from_ref(&key))).unwrap();
    let run = store.snapshot().unwrap().unwrap();
    let empty = SaveState::reconcile(&run,None).unwrap();
    let body = serde_json::to_string(&empty).unwrap();
    let view = View::build(&run,Some(&body),&Capacity::default(),true,true).unwrap();
    assert_eq!(view.queued,1);
    assert_eq!(view.pages.len(),2);
    assert!(view.pages[1].title.contains("Firene"));
    assert!(general_delivery::apply_one(&mut store,&mut backend).unwrap());
    let mut reopened = Store::load(&root.0).unwrap();
    assert_eq!(reopened.transact(|r| r.receive(0,&[nel.clone(),key.clone()])).unwrap(),0);
    assert!(!general_delivery::apply_one(&mut reopened,&mut backend).unwrap());
    assert_eq!((backend.writes,backend.grants,backend.notices),(2,1,1));
    let saved = SaveState::reconcile(&run,backend.body.as_deref()).unwrap();
    assert_eq!(saved.applied_indices(),[1].into_iter().collect());
    assert_eq!(saved.ownership(&run).unwrap(),empty.ownership(&run).unwrap());
    assert_eq!(View::build(&run,backend.body.as_deref(),&Capacity::default(),true,true).unwrap().queued,0);
    let table = tracker::build(&run,&saved,&Default::default(),&Default::default(),1,true);
    assert!(table.rows[0].detail.contains("Rejected: 1"));
    assert!(table.rows[1].detail.contains("Applied: 1"));
    let mut false_ack = empty;
    false_ack.acked.push(nel);
    assert_eq!(SaveState::reconcile(&run,Some(&serde_json::to_string(&false_ack).unwrap())).unwrap_err(),
        "campaign_save_history_mismatch");
    // An older save still needs the key exactly once on its own timeline.
    let mut rewound = Fake { body: Some(body), ..Default::default() };
    assert!(general_delivery::apply_one(&mut reopened,&mut rewound).unwrap());
    assert!(!general_delivery::apply_one(&mut reopened,&mut rewound).unwrap());
    assert_eq!(rewound.grants,1);
    assert_eq!(rewound.body,backend.body);
}
#[test]
fn preflight_hold_and_pending_write_failure_never_mutate() {
    let root=Temp::new();let mut s=store(&root);let mut b=Fake{hold:true,..Fake::default()};
    assert!(general_delivery::apply_one(&mut s,&mut b).is_err());assert_eq!((b.writes,b.grants),(0,0));
    b.hold=false;b.fail_write=1;assert!(general_delivery::apply_one(&mut s,&mut b).is_err());assert_eq!(b.grants,0);
    assert!(s.snapshot().unwrap().unwrap().recruit_plans.contains_key(&0));
}
#[test]
fn mutation_and_ack_failures_leave_pending_and_never_retry_mutation() {
    for fail_grant in [true,false] {
        let root=Temp::new();let mut s=store(&root);let mut b=Fake{fail_grant,fail_from:if fail_grant {0}else{2},..Fake::default()};
        assert!(general_delivery::apply_one(&mut s,&mut b).is_err());
        assert!(general_delivery::apply_one(&mut s,&mut b).unwrap_err().contains("pending"));
        assert_eq!((b.grants,b.notices),(1,0));
    }
}
#[test]
fn wrong_save_identity_and_receipt_metadata_fail_before_native() {
    let root=Temp::new();let mut s=store(&root);let mut b=Fake::default();
    general_delivery::apply_one(&mut s,&mut b).unwrap();
    let saved=b.body.clone().unwrap();let mut state:SaveState=serde_json::from_str(&saved).unwrap();state.binding="other".into();b.body=Some(serde_json::to_string(&state).unwrap());
    assert!(general_delivery::apply_one(&mut s,&mut b).is_err());
    let mut state:SaveState=serde_json::from_str(&saved).unwrap();state.acked[0].player=999;b.body=Some(serde_json::to_string(&state).unwrap());
    assert!(general_delivery::apply_one(&mut s,&mut b).is_err());assert_eq!(b.grants,1);
}

#[test]
fn saved_pending_survives_store_restart_and_never_repeats_native_mutation() {
    for fail_grant in [true,false] {
        let root=Temp::new();let mut s=store(&root);
        let mut b=Fake{fail_grant,fail_from:if fail_grant {0}else{2},..Fake::default()};
        assert!(general_delivery::apply_one(&mut s,&mut b).is_err());
        let saved=b.body.clone();let before=(b.writes,b.grants,b.notices);
        drop(s);let mut restarted=Store::load(&root.0).unwrap();
        // Model serializing the pending game variables and reloading them in a
        // fresh process. No ephemeral fault latch is needed for rejection.
        let mut reloaded=Fake{body:saved.clone(),..Fake::default()};
        for _ in 0..2 {
            assert_eq!(general_delivery::apply_one(&mut restarted,&mut reloaded).unwrap_err(),"campaign_native_pending_recovery_required");
        }
        assert_eq!((reloaded.writes,reloaded.grants,reloaded.notices),(0,0,0));
        assert_eq!(reloaded.body,saved);assert_eq!(before.1,1);
    }
}

#[test]
fn malformed_and_incompatible_saved_ledgers_fail_before_pinning_or_writing() {
    let root=Temp::new();let mut s=store(&root);let run=s.snapshot().unwrap().unwrap();
    let empty=SaveState::reconcile(&run,None).unwrap();
    let mut old=empty.clone();old.schema=1;
    let mut foreign=empty.clone();foreign.binding.push_str("other");
    let mut ahead=empty.clone();ahead.acked=vec![run.items[0].clone();2];
    let mut pending=empty.clone();pending.pending=Some(999);
    let mut unknown=serde_json::to_value(&empty).unwrap();unknown["automatic_recovery"]=true.into();
    let invalid=["{".to_owned(),serde_json::to_string(&old).unwrap(),serde_json::to_string(&foreign).unwrap(),
        serde_json::to_string(&ahead).unwrap(),serde_json::to_string(&pending).unwrap(),unknown.to_string()];
    let before=fs::read(root.0.join("campaign.0.json")).unwrap();
    for saved in invalid {
        let mut b=Fake{body:Some(saved.clone()),..Fake::default()};
        assert!(general_delivery::apply_one(&mut s,&mut b).is_err());
        assert_eq!((b.writes,b.grants,b.notices),(0,0,0));assert_eq!(b.body.as_deref(),Some(saved.as_str()));
        assert_eq!(fs::read(root.0.join("campaign.0.json")).unwrap(),before);
        assert!(s.snapshot().unwrap().unwrap().recruit_plans.is_empty());
    }
}

#[test]
fn missing_acknowledged_object_blocks_next_reward_without_recreating_or_replenishing() {
    let root=Temp::new();let mut s=store(&root);let mut b=Fake::default();
    general_delivery::apply_one(&mut s,&mut b).unwrap();
    s.transact(|r|r.receive(1,&[NetworkItem{item:6300203,location:-1,player:2,flags:0}])).unwrap();
    let saved=b.body.clone();let counts=(b.writes,b.grants,b.notices);
    b.missing_owned=true;
    for _ in 0..2 {assert_eq!(general_delivery::apply_one(&mut s,&mut b).unwrap_err(),"missing acknowledged permanent object");}
    assert_eq!((b.writes,b.grants,b.notices),counts);assert_eq!(b.body,saved);
    assert_eq!(SaveState::reconcile(&s.snapshot().unwrap().unwrap(),b.body.as_deref()).unwrap().acked.len(),1);
}

#[test]
fn boundary_sparse_save_replays_once_and_pending_interrupt_stays_guarded() {
    use std::collections::BTreeMap;
    let root=Temp::new();let mut s=store(&root);let limit=engage_ap_campaign_core::MAX_RECEIPTS;
    assert_eq!(limit,1024);
    let key=NetworkItem{item:6303002,location:-2,player:0,flags:0};
    let mut tail=vec![key;limit-1];tail[511].item=6304004;tail[limit-2].item=6300008;
    s.transact(|r|r.receive(1,&tail)).unwrap();
    for index in [0,512,limit-1]{s.prepare_receipt(index).unwrap();}
    let run=s.snapshot().unwrap().unwrap();
    let state=SaveState{schema:3,binding:run.binding.key(),acked:run.items[..512].to_vec(),pending:None,
        completed:(513..limit).map(|i|(i,run.items[i].clone())).collect::<BTreeMap<_,_>>()};
    let body=serde_json::to_string(&state).unwrap();
    assert_eq!(SaveState::reconcile(&run,Some(&body)).unwrap().applied_count(),1023);
    let older=SaveState{schema:3,binding:run.binding.key(),acked:run.items[..1].to_vec(),pending:None,completed:BTreeMap::new()};
    assert_eq!(SaveState::reconcile(&run,Some(&serde_json::to_string(&older).unwrap())).unwrap().applied_count(),1);
    // A torn mirror at the maximum receipt count must preserve history and pins.
    fs::write(root.0.join("campaign.1.json"),b"{").unwrap();drop(s);
    let mut restarted=Store::load(&root.0).unwrap();assert_eq!(restarted.snapshot().unwrap().unwrap(),run);
    let mut backend=Fake{body:Some(body.clone()),..Fake::default()};
    assert!(general_delivery::apply_one(&mut restarted,&mut backend).unwrap());
    let completed:SaveState=serde_json::from_str(backend.body.as_deref().unwrap()).unwrap();
    assert_eq!(completed.acked.len(),limit);assert!(completed.completed.is_empty());
    assert!(!general_delivery::apply_one(&mut restarted,&mut backend).unwrap());assert_eq!(backend.grants,1);
    // An acknowledgement failure at the same large sparse prefix remains uncertain.
    let mut interrupted=Fake{body:Some(body),fail_from:2,..Fake::default()};
    assert!(general_delivery::apply_one(&mut restarted,&mut interrupted).is_err());assert_eq!(interrupted.grants,1);
    drop(restarted);let mut reloaded=Store::load(&root.0).unwrap();
    assert_eq!(general_delivery::apply_one(&mut reloaded,&mut interrupted).unwrap_err(),"campaign_native_pending_recovery_required");
    assert_eq!(interrupted.grants,1);
}

#[test]
fn acknowledgement_recovers_without_regrant_even_if_setter_reports_error_after_write(){
 for late in [false,true]{
  let root=Temp::new();let mut s=store(&root);
  let mut b=Fake{fail_write:if late{0}else{2},write_then_error:late,..Fake::default()};
  assert!(general_delivery::apply_one(&mut s,&mut b).unwrap());
  assert!(!general_delivery::apply_one(&mut s,&mut b).unwrap());
  assert_eq!((b.grants,b.notices),(1,1));assert!(!s.delivery_halted());
 }
}
#[test]
fn acknowledgement_conflict_is_never_overwritten(){
 let root=Temp::new();let mut s=store(&root);let mut b=Fake{corrupt_ack:true,..Fake::default()};
 assert!(general_delivery::apply_one(&mut s,&mut b).is_err());
 assert_eq!(b.body.as_deref(),Some("{}"));assert_eq!((b.writes,b.grants),(2,1));assert!(s.delivery_halted());
}

#[test]
fn starting_partner_unlock_follows_the_acknowledged_save() {
    use engage_ap_campaign_core::capabilities::ENGAGELINK_RING;
    let root = Temp::new();
    let mut contract = Contract::current("starter-preview", ClassOptions::default()).unwrap();
    assert!(contract.reward(ENGAGELINK_RING).is_err());
    let start = engage_ap_campaign_core::start_policy::generate("partner", ClassOptions::default()).unwrap();
    let alear = &start.characters[0];
    let peer = run::StartingPartner {
        slot: 2, name: "Partner".into(), job: alear.class.clone(),
        weapons: alear.kit.iter().filter(|iid| catalogue().starter_items.values().any(|id| id == *iid)).cloned().collect(),
        hair: Default::default(),
    };
    contract.engagelink_partners.push(peer.clone());
    let binding = Binding { seed: "preview".into(), team: 0, slot: 1, contract };
    let mut store = Store::load(&root.0).unwrap();
    store.create(binding.clone()).unwrap();
    let item = NetworkItem { item: ENGAGELINK_RING, location: -2, player: 1, flags: 2 };
    store.transact(|run| run.receive(0, std::slice::from_ref(&item))).unwrap();
    let before = SaveState::reconcile(&store.snapshot().unwrap().unwrap(), None).unwrap();
    assert!(before.engagelink_partners().is_none());
    let mut backend = Fake::default();
    assert!(general_delivery::apply_one(&mut store, &mut backend).unwrap());
    let mut restored = Store::load(&root.0).unwrap();
    assert!(!general_delivery::apply_one(&mut restored, &mut backend).unwrap());
    let after = SaveState::reconcile(&restored.snapshot().unwrap().unwrap(), backend.body.as_deref()).unwrap();
    assert_eq!(after.engagelink_partners(), Some(vec![peer]));
    let mut interrupted = after.clone();
    interrupted.pending = Some(1);
    assert!(interrupted.engagelink_partners().is_none());
    let mut legacy = binding;
    legacy.contract.catalogue_sha256 = "adfde43d1bf60548ee56deb89bfcf0b2bf747f86f507ad72b27cdc2ecfb7f73b".into();
    assert!(legacy.validate().is_err());
    legacy.contract.engagelink_partners.clear();
    assert!(legacy.validate().is_err());
    assert!(!legacy.key().contains("engagelink_partners"));
    legacy.contract.catalogue_sha256.replace_range(..1, "0");
    assert!(legacy.validate().is_err());
}
