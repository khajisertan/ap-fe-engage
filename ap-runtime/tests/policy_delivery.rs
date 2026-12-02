use engage_ap_runtime::{general_delivery::{self,Backend,SaveState},general_store::{Store,PreparedReceipt}};
use engage_ap_campaign_core::{run::{self,Binding,Contract,Reward},catalogue::{catalogue,ClassOptions},NetworkItem};
use std::{collections::{BTreeMap,BTreeSet},fs,path::PathBuf,sync::atomic::{AtomicUsize,Ordering}};
struct Temp(PathBuf);
impl Temp{fn new()->Self{static N:AtomicUsize=AtomicUsize::new(0);Self(std::env::temp_dir().join(format!("engage-v3-{}-{}",std::process::id(),N.fetch_add(1,Ordering::Relaxed))))}}
impl Drop for Temp{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
fn store(t:&Temp,codes:&[i64])->Store{
 let mut s=Store::load(&t.0).unwrap();s.create(Binding{seed:"v3-tests".into(),team:0,slot:1,contract:engage_ap_campaign_core::run::Contract{contract_version:27,catalogue_version:2,catalogue_sha256:engage_ap_campaign_core::contract_digest::current(),scope:"campaign".into(),stat_policy:"personal-class-rounded-v1".into(),randomize_dlc_classes:false,..engage_ap_campaign_core::run::Contract::current(&("v3-tests"),ClassOptions::default()).unwrap()}}).unwrap();
 s.transact(|r|r.receive(0,&codes.iter().map(|c|NetworkItem{item:*c,location:-1,player:2,flags:0}).collect::<Vec<_>>())).unwrap();s
}
#[derive(serde::Serialize,serde::Deserialize)]
struct Fake{body:Option<String>,resources:BTreeMap<String,u32>,equipment:BTreeMap<String,u32>,characters:BTreeSet<String>,emblems:BTreeSet<String>,free:u32,grants:Vec<usize>,uncertain:bool,ack_failure:bool}
impl Default for Fake {
 fn default()->Self {
  let c=Contract::current("v3-tests",ClassOptions::default()).unwrap();
  Self{body:None,resources:Default::default(),equipment:Default::default(),characters:c.starting_characters.into_iter().collect(),emblems:c.starting_emblems.into_iter().collect(),free:0,grants:vec![],uncertain:false,ack_failure:false}
 }
}
impl Backend for Fake{
 fn read(&mut self)->Result<Option<String>,String>{Ok(self.body.clone())}
 fn write(&mut self,s:&SaveState)->Result<(),String>{if s.pending.is_none()&&self.ack_failure{return Err("ack write failed".into());}self.body=Some(serde_json::to_string(s).unwrap());Ok(())}
 fn verify_owned(&mut self,r:&run::Run,s:&SaveState)->Result<(),String>{let expected=s.ownership(r).map_err(str::to_owned)?;let mut actual=self.characters.clone();actual.insert(catalogue().characters[0].id.clone());if expected.characters!=actual||expected.emblems!=self.emblems{return Err("missing permanent object".into());}Ok(())}
 fn preflight(&mut self,r:&PreparedReceipt)->Result<(),String>{if let Some(p)=r.cache(){p.check_capacity(&self.resources,self.free).map_err(str::to_owned)?;}Ok(())}
 fn grant(&mut self,r:&PreparedReceipt)->Result<(),String>{
  let s:SaveState=serde_json::from_str(self.body.as_deref().unwrap()).unwrap();assert_eq!(s.pending,Some(r.index()));self.grants.push(r.index());
  if let Some(p)=r.cache(){for (id,n) in &p.resources{*self.resources.entry(id.clone()).or_default()+=n;}if self.uncertain{return Err("uncertain mutation".into());}for (id,n) in &p.equipment{*self.equipment.entry(id.clone()).or_default()+=n;if !engage_ap_campaign_core::reward_policy::is_class_change_seal(id){self.free-=n;}}}
  match r.reward(){Reward::Character{id}=>{self.characters.insert(id.clone());},Reward::Emblem{id}=>{self.emblems.insert(id.clone());},Reward::Equipment{id,quantity}=>{*self.equipment.entry(id.clone()).or_default()+=quantity;},_=>{}}Ok(())
 }
}
fn drive(s:&mut Store,b:&mut Fake,n:usize){for _ in 0..n{general_delivery::apply_one(s,b).unwrap();}}

#[test]
fn named_bond_ring_receipts_survive_full_history_replay() {
    let temp = Temp::new();
    let mut journal = store(&temp, &[6306001, 6306002]);
    let mut game = Fake::default();
    for (index, id) in ["RNID_紋章_ナバール_B", "RNID_封印_リリーナ_A"].iter().enumerate() {
        let receipt = journal.snapshot().unwrap().unwrap().items[index].item;
        assert_eq!(engage_ap_campaign_core::reward_policy::reward(receipt).unwrap(),
                   Reward::BondRing { id: id.to_string() });
    }
    drive(&mut journal, &mut game, 2);
    let mut journal = Store::load(&temp.0).unwrap();
    let history = journal.snapshot().unwrap().unwrap().items.clone();
    assert_eq!(journal.transact(|run| run.receive(0, &history)).unwrap(), 0);
    assert!(!general_delivery::apply_one(&mut journal, &mut game).unwrap());
    assert_eq!(game.grants, [0, 1]);
}

#[test]
fn transferring_a_save_needs_its_pinned_history_and_resumes_without_regranting() {
    use engage_ap_runtime::general_sessions::Sessions;
    let source = Temp::new();
    let binding = Binding { seed:"v3-tests".into(), team:0, slot:1,
        contract:Contract::current("v3-tests",ClassOptions::default()).unwrap() };
    let mut original = Sessions::load(&source.0).unwrap();
    original.select(&binding).unwrap();
    let store = original.current().unwrap();
    store.create(binding.clone()).unwrap();
    let receipts: Vec<_> = [6304001,6300008,6303002].into_iter()
        .map(|item| NetworkItem { item,location:-1,player:1,flags:0 }).collect();
    store.transact(|r|r.receive(0,&receipts[..2])).unwrap();
    let mut save = Fake::default();
    save.resources.insert("gold".into(),0);
    drive(store,&mut save,3);
    assert_eq!(save.grants,[0,1]);
    assert_eq!(save.resources["gold"],3000);
    // Later progress would give different cache contents and a higher recruit level if repinned.
    store.transact(|r|{r.local_checks.insert(6310101);Ok(())}).unwrap();
    let expected = store.snapshot().unwrap().unwrap();
    assert_eq!(expected.cache_plans[&0].clears,0);
    assert_eq!(expected.recruit_plans[&1].effective_level,1);
    let native_save = source.0.join("native-save.json");
    fs::write(&native_save,serde_json::to_vec(&save).unwrap()).unwrap();
    drop(original);

    let campaign_dir = PathBuf::from("campaigns").join(binding.id());
    for paired in [true,false] {
        let target=Temp::new();
        fs::create_dir_all(&target.0).unwrap();
        let save_path=target.0.join("native-save.json");
        fs::copy(&native_save,&save_path).unwrap();
        let copy_history=|| {
            let destination=target.0.join(&campaign_dir);
            fs::create_dir_all(&destination).unwrap();
            for f in fs::read_dir(source.0.join(&campaign_dir)).unwrap(){
                let f=f.unwrap();
                fs::copy(f.path(),destination.join(f.file_name())).unwrap();
            }
        };
        let mut sessions=Sessions::load(&target.0).unwrap();
        let mut moved:Fake=serde_json::from_slice(&fs::read(&save_path).unwrap()).unwrap();
        let ledger:SaveState=serde_json::from_str(moved.body.as_deref().unwrap()).unwrap();
        let loaded:Binding=serde_json::from_str(&ledger.binding).unwrap();
        if !paired {
            assert_eq!(sessions.save_selected(Some(&loaded)).unwrap_err().to_string(),"campaign_save_journal_missing");
            assert_eq!(sessions.select(&loaded).unwrap_err().to_string(),"campaign_save_journal_missing");
            assert!(sessions.current().is_err());
            assert!(!target.0.join(&campaign_dir).exists());
            assert_eq!(fs::read(&save_path).unwrap(),fs::read(&native_save).unwrap());
        }
        copy_history();
        sessions.save_selected(Some(&loaded)).unwrap();
        sessions.select(&loaded).unwrap();
        let store=sessions.current().unwrap();
        assert_eq!(store.snapshot().unwrap(),Some(expected.clone()));
        assert_eq!(store.transact(|r|r.receive(0,&receipts[..2])).unwrap(),0);
        assert!(!general_delivery::apply_one(store,&mut moved).unwrap());
        assert_eq!(store.transact(|r|r.receive(0,&receipts)).unwrap(),1);
        drive(store,&mut moved,3);
        assert_eq!(moved.grants,[0,1,2]);
        assert_eq!(moved.resources,save.resources);
        assert_eq!(moved.characters,save.characters);
        let run=store.snapshot().unwrap().unwrap();
        assert_eq!(run.cache_plans,expected.cache_plans);
        assert_eq!(run.recruit_plans,expected.recruit_plans);
        assert_eq!(SaveState::reconcile(&run,moved.body.as_deref()).unwrap().applied_count(),3);
    }
}
#[test]
fn blocked_cache_allows_character_and_emblem_and_restart_without_duplicates(){
 let t=Temp::new();let mut s=store(&t,&[6304001,6300008,6300102]);let mut b=Fake::default();b.resources.insert("gold".into(),9_999_999);
 drive(&mut s,&mut b,6);assert_eq!(b.grants,vec![1,2]);let state=SaveState::reconcile(&s.snapshot().unwrap().unwrap(),b.body.as_deref()).unwrap();assert_eq!(state.applied_count(),2);assert!(state.acked.is_empty());assert_eq!(state.completed.len(),2);
 drop(s);let mut s=Store::load(&t.0).unwrap();drive(&mut s,&mut b,4);assert_eq!(b.grants,vec![1,2]);
 b.resources.insert("gold".into(),0);drive(&mut s,&mut b,5);assert_eq!(b.grants,vec![1,2,0]);let state=SaveState::reconcile(&s.snapshot().unwrap().unwrap(),b.body.as_deref()).unwrap();assert_eq!(state.acked.len(),3);assert!(state.completed.is_empty());assert_eq!(b.resources["gold"],3000);
}
#[test]
fn supply_waits_whole_and_first_attempt_contents_survive_progress_restart_and_old_save(){
 let t=Temp::new();let mut s=store(&t,&[6304004,6303002]);let mut b=Fake{free:2,..Fake::default()};drive(&mut s,&mut b,3);assert_eq!(b.grants,vec![1]);assert!(b.equipment.is_empty());let pin=s.snapshot().unwrap().unwrap().cache_plans[&0].clone();
 s.transact(|r|{r.local_checks.extend(6310101..=6310105);Ok(())}).unwrap();drop(s);let mut s=Store::load(&t.0).unwrap();b.free=4;drive(&mut s,&mut b,4);assert_eq!(s.snapshot().unwrap().unwrap().cache_plans[&0],pin);assert_eq!(b.equipment.values().sum::<u32>(),4);
 assert_eq!(b.equipment["IID_スキルの書・守"], 1);
 let mut old=Fake{free:4,..Fake::default()};drive(&mut s,&mut old,4);assert_eq!(old.equipment,b.equipment);
}
#[test]
fn one_full_material_refuses_all_components_before_mutation(){
 let t=Temp::new();let mut s=store(&t,&[6304003,6303002]);let mut b=Fake::default();for id in ["iron","steel","silver"]{b.resources.insert(id.into(),0);}b.resources.insert("silver".into(),9999);let before=b.resources.clone();drive(&mut s,&mut b,3);assert_eq!(b.resources,before);assert_eq!(b.grants,vec![1]);
 b.resources.insert("silver".into(),9998);drive(&mut s,&mut b,3);assert_eq!(b.resources["silver"],9999);assert_eq!(b.resources["iron"],50);assert_eq!(b.resources["steel"],5);
}
#[test]
fn uncertain_mutation_or_failed_ack_globally_halts_even_with_stale_backend_reads(){
 for ack in [false,true]{let t=Temp::new();let mut s=store(&t,&[6304001,6300008]);let mut b=Fake{uncertain:!ack,ack_failure:ack,..Fake::default()};b.resources.insert("gold".into(),0);assert!(general_delivery::apply_one(&mut s,&mut b).is_err());b.body=None;b.uncertain=false;b.ack_failure=false;for _ in 0..3{assert_eq!(general_delivery::apply_one(&mut s,&mut b).unwrap_err(),"campaign_native_pending_recovery_required");}assert_eq!(b.grants,vec![0]);}
}
#[test]
fn sparse_corruption_missing_owned_objects_and_wrong_schema_refuse_before_grant(){
 let t=Temp::new();let mut s=store(&t,&[6304001,6300008]);let mut b=Fake::default();b.resources.insert("gold".into(),9_999_999);drive(&mut s,&mut b,2);let saved=b.body.clone().unwrap();let run=s.snapshot().unwrap().unwrap();let mut state=SaveState::reconcile(&run,Some(&saved)).unwrap();
 state.completed.get_mut(&1).unwrap().player=999;assert!(SaveState::reconcile(&run,Some(&serde_json::to_string(&state).unwrap())).is_err());
 state=SaveState::reconcile(&run,Some(&saved)).unwrap();state.schema=2;assert!(SaveState::reconcile(&run,Some(&serde_json::to_string(&state).unwrap())).is_err());
 b.characters.clear();assert_eq!(general_delivery::apply_one(&mut s,&mut b).unwrap_err(),"missing permanent object");assert_eq!(b.grants,vec![1]);
}
#[test]
fn more_than_four_blocked_receipts_do_not_starve_a_later_reward(){
 let t=Temp::new();let mut codes=vec![6304001;12];codes.push(6300008);let mut s=store(&t,&codes);let mut b=Fake::default();b.resources.insert("gold".into(),9_999_999);drive(&mut s,&mut b,8);assert_eq!(b.grants,vec![12]);
}

#[test]
fn restart_scan_skips_applied_prefix_before_reporting_capacity() {
    let temp = Temp::new();
    let mut codes = vec![6303002; 12];
    codes.push(6304001);
    let mut original = store(&temp, &codes);
    let mut save = Fake::default();
    save.resources.insert("gold".into(), 9_999_999);
    drive(&mut original, &mut save, 12);
    assert_eq!(save.grants.len(), 12);
    drop(original);

    let mut reloaded = Store::load(&temp.0).unwrap();
    assert!(!general_delivery::apply_one(&mut reloaded, &mut save).unwrap());
    assert_eq!(save.grants.len(), 12);
    save.resources.insert("gold".into(), 0);
    assert!(general_delivery::apply_one(&mut reloaded, &mut save).unwrap());
    assert_eq!(save.grants.last(), Some(&12));
    assert_eq!(save.resources["gold"], 3_000);
}

#[test]
fn supply_cache_delivers_once_across_receipt_replay() {
    let vulnerary = &catalogue().equipment.iter().find(|row| row.code == 6300202).unwrap().id;
    let temp = Temp::new();
    let mut store = store(&temp, &[6304004, 6303002]);
    let mut save = Fake { free: 4, ..Default::default() };
    drive(&mut store, &mut save, 2);
    assert_eq!(save.grants, vec![0, 1]);
    assert_eq!(save.equipment[vulnerary], 3);
    assert_eq!(save.equipment["IID_スキルの書・守"], 1);
    let items = store.snapshot().unwrap().unwrap().items;
    drop(store);

    let mut restored = Store::load(&temp.0).unwrap();
    assert_eq!(restored.transact(|run| run.receive(0, &items)).unwrap(), 0);
    assert!(!general_delivery::apply_one(&mut restored, &mut save).unwrap());
    assert_eq!(save.grants, vec![0, 1]);
    assert_eq!(save.equipment[vulnerary], 3);
    assert_eq!(save.equipment["IID_スキルの書・守"], 1);
}
