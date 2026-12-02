use engage_ap_runtime::general_store::Store;
use engage_ap_campaign_core::{catalogue::{catalogue,ClassOptions},run::{self,Binding,Contract},NetworkItem};
use std::{fs,path::PathBuf,sync::atomic::{AtomicU64,Ordering}};
fn binding()->Binding{Binding{seed:"fresh-store".into(),team:0,slot:1,contract:engage_ap_campaign_core::run::Contract{contract_version:27,catalogue_version:2,catalogue_sha256:engage_ap_campaign_core::contract_digest::current(),scope:"campaign".into(),stat_policy:"personal-class-rounded-v1".into(),randomize_dlc_classes:false,..engage_ap_campaign_core::run::Contract::current(&("fresh-store-1"),ClassOptions::default()).unwrap()}}}
struct Temp(PathBuf);
impl Temp{fn new()->Self{static N:AtomicU64=AtomicU64::new(0);let p=std::env::temp_dir().join(format!("engage-fresh-{}-{}",std::process::id(),N.fetch_add(1,Ordering::Relaxed)));fs::create_dir_all(&p).unwrap();Self(p)}}
impl Drop for Temp{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
#[test]fn plans_are_durable_and_do_not_alter_receipts_or_checks(){let t=Temp::new();let mut s=Store::load(&t.0).unwrap();s.create(binding()).unwrap();s.transact(|r|r.receive(0,&[NetworkItem{item:6304001,location:-1,player:1,flags:0}])).unwrap();let old=s.snapshot().unwrap().unwrap();let bytes=fs::read(t.0.join("campaign.0.json")).unwrap();let p=s.prepare_fresh_start().unwrap();assert_eq!(s.snapshot().unwrap().unwrap(),old);assert_eq!(fs::read(t.0.join("campaign.0.json")).unwrap(),bytes);assert_eq!(fs::read(t.0.join("fresh-start/plan.0.json")).unwrap(),fs::read(t.0.join("fresh-start/plan.1.json")).unwrap());drop(s);let mut s=Store::load(&t.0).unwrap();assert_eq!(s.prepare_fresh_start().unwrap(),p);}
#[test]fn changed_and_foreign_startup_plan_refuse_without_rewriting_history(){for corrupt in 1..3{let t=Temp::new();let mut s=Store::load(&t.0).unwrap();s.create(binding()).unwrap();s.prepare_fresh_start().unwrap();let old=fs::read(t.0.join("campaign.0.json")).unwrap();let f=t.0.join("fresh-start/plan.0.json");if corrupt==1{fs::write(f,b"corrupt").unwrap();}else{let mut b=binding();b.slot=2;fs::write(f,serde_json::to_vec(&engage_ap_campaign_core::fresh_start::Plan::new(b).unwrap()).unwrap()).unwrap();}assert!(s.prepare_fresh_start().is_err());assert_eq!(fs::read(t.0.join("campaign.0.json")).unwrap(),old);}}
#[test]fn interrupted_second_startup_copy_never_returns_a_native_token(){let t=Temp::new();let mut s=Store::load(&t.0).unwrap();s.create(binding()).unwrap();fs::create_dir_all(t.0.join("fresh-start/plan.1.json")).unwrap();assert!(s.prepare_fresh_start().is_err());assert!(s.prepare_fresh_start().is_err());assert!(s.snapshot().unwrap().unwrap().items.is_empty());}

#[test]fn production_start_pins_four_guaranteed_plans_without_receipt_credit(){
 let t=Temp::new();let mut b=binding();let selection=engage_ap_campaign_core::start_policy::generate(&b.contract.class_seed,b.contract.class_options).unwrap();
 b.contract.contract_version=27;b.contract.scope="campaign".into();b.contract.catalogue_sha256=engage_ap_campaign_core::contract_digest::current();b.contract.starting_characters=selection.characters.iter().map(|p|p.pid.clone()).collect();b.contract.starting_emblems=selection.emblems;
 let mut s=Store::load(&t.0).unwrap();s.create(b).unwrap();let before=s.snapshot().unwrap().unwrap();let p=s.prepare_fresh_start().unwrap();assert_eq!(p.schema,2);assert!(engage_ap_campaign_core::start_policy::viable(&p.characters));assert_eq!(s.snapshot().unwrap().unwrap(),before);drop(s);let mut s=Store::load(&t.0).unwrap();assert_eq!(s.prepare_fresh_start().unwrap(),p);assert!(s.snapshot().unwrap().unwrap().items.is_empty());
}

#[test]
fn each_valid_singleton_repairs_and_reopens(){
 for missing in 0..2{
  let t=Temp::new();
  let mut store=Store::load(&t.0).unwrap();
  store.create(binding()).unwrap();
  let plan=store.prepare_fresh_start().unwrap();
  let before=store.snapshot().unwrap();
  let file=t.0.join(format!("fresh-start/plan.{missing}.json"));
  let bytes=fs::read(&file).unwrap();
  fs::remove_file(&file).unwrap();
  for _ in 0..2{
   let mut reopened=Store::load(&t.0).unwrap();
   assert_eq!(reopened.prepare_fresh_start().unwrap(),plan);
   assert_eq!(reopened.snapshot().unwrap(),before);
   assert_eq!(fs::read(&file).unwrap(),bytes);
  }
  fs::remove_file(&file).unwrap();
  let survivor=t.0.join(format!("fresh-start/plan.{}.json",1-missing));
  fs::write(&survivor,b"{").unwrap();
  assert!(store.prepare_fresh_start().is_err());
  assert!(!file.exists());
  assert_eq!(fs::read(survivor).unwrap(),b"{");
 }
}
