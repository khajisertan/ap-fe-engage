//! Mission-scoped reinforcement plans, separate from permanent AP recruitment.
use crate::{catalogue::{self,RecruitPlan},run::Binding};
use serde::{Deserialize,Serialize};
use sha2::{Digest,Sha256};
use std::{collections::BTreeSet,io::{Read,Write}};
use base64::Engine;
type Result<T>=std::result::Result<T,&'static str>;
pub const FABRICATION_ARCHER: &str = "PID_S003_幻影兵_アーチャー";

/// A generic Fabrication uses native PersonData growth rather than a playable
/// recruit's receipt stat plan. Pin its identity and loan kit for guest cleanup.
pub fn fabrication_archer(level: u8) -> RecruitPlan {
    let class = "JID_アーチャー".to_owned();
    RecruitPlan {
        catalogue_version: catalogue::catalogue().catalogue_version, receipt_index: 0,
        pid: FABRICATION_ARCHER.into(), base_class: class.clone(), promoted_class: None,
        class, effective_level: level, displayed_level: level, internal_level: 0,
        selected_weapon_mask: 0, kit: vec!["IID_鉄の弓".into(), "IID_傷薬".into()],
    }
}

// Distinct verified native PersonData identities let cleanup survive pool renumbering.
const FABRICATION_IDS: &[&str] = &[
    "PID_S003_幻影兵_アーチャー",
    "PID_S003_幻影兵_マージ",
    "PID_S005_幻影兵_マスターモンク",
    "PID_S003_幻影兵_アクスファイター",
    "PID_S003_幻影兵_ソードファイター",
    "PID_S003_幻影兵_ランスアーマー",
    "PID_S004_幻影兵_アーチャー",
    "PID_S004_幻影兵_マージ",
    "PID_S004_幻影兵_ソードファイター",
    "PID_S005_幻影兵_ベルセルク",
    "PID_S005_幻影兵_ソードマスター",
    "PID_S006_幻影兵_シーフ",
    "PID_S006_幻影兵_ジェネラル",
    "PID_S006_幻影兵_スナイパー",
    "PID_S009_幻影兵_マスターモンク",
    "PID_S009_幻影兵_セイジ",
    "PID_M002_幻影兵_ランスファイター",
    "PID_M002_幻影兵_アーチャー",
    "PID_M002_幻影兵_アクスファイター",
];
pub fn fabrication_identity(pid: &str) -> bool { FABRICATION_IDS.contains(&pid) }

const FABRICATION_ROLES: &[(u8, &str, &str, &str, &str)] = &[
    (4, "JID_アーチャー", "JID_スナイパー", "IID_鉄の弓", "IID_鋼の弓"),
    (7, "JID_モンク", "JID_マスターモンク", "IID_鉄身の法", "IID_鋼身の法"),
    (6, "JID_マージ", "JID_セイジ", "IID_ファイアー", "IID_エルファイアー"),
    (2, "JID_ランスファイター", "JID_ハルバーディア", "IID_鉄の槍", "IID_鋼の槍"),
    (3, "JID_アクスファイター", "JID_ベルセルク", "IID_鉄の斧", "IID_鋼の斧"),
    (1, "JID_ソードファイター", "JID_ソードマスター", "IID_鉄の剣", "IID_鋼の剣"),
];

fn fabrication_member(pid: &str, role: usize, level: u8, upgraded: bool) -> RecruitPlan {
    let (kind, base, advanced, starter_weapon, upgraded_weapon) = FABRICATION_ROLES[role];
    let mut g = fabrication_archer(level);
    g.pid = pid.into();
    g.base_class = base.into();
    if level > 20 { g.promoted_class = Some(advanced.into()); }
    g.class = g.promoted_class.as_deref().unwrap_or(base).into();
    g.displayed_level = if level > 20 { level - 20 } else { level };
    g.internal_level = level - g.displayed_level;
    let weapon = if upgraded { upgraded_weapon } else { starter_weapon };
    g.kit = vec![weapon.into()];
    if kind == 7 { let staff = if upgraded { "IID_リライブ" } else { "IID_ライブ" }; g.kit.push(staff.into()); }
    g.kit.push("IID_傷薬".into());
    g
}

pub const JADE: &str = "PID_ジェーデ";
const JADE_TALK_WAVE: &str = "M009.jade-talk.v1";
const JADE_GUEST_LEVEL: u8 = 12;
pub const SEADALL: &str = "PID_セアダス";
const SEADALL_TALK_WAVE: &str = "M015.seadall-talk.v1";

pub const LINDEN: &str = "PID_リンデン";
pub const SAPHIR: &str = "PID_ザフィーア";
const LINDEN_TALK_WAVE: &str = "M018.linden-talk.v1";
const SAPHIR_TALK_WAVE: &str = "M019.saphir-talk.v1";

pub fn contact_original_force(mission: u8) -> i32 {
 if mission==18 {1} else {2}
}

pub fn contact_guest(mission: u8) -> Option<&'static str> {
 match mission {9=>Some(JADE),15=>Some(SEADALL),18=>Some(LINDEN),19=>Some(SAPHIR),_=>None}
}
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan{
 #[serde(default,skip_serializing_if="Option::is_none")]pub wave:Option<String>,
 pub schema:u8,pub binding:String,pub excluded:BTreeSet<String>,pub guests:Vec<RecruitPlan>,
 #[serde(default,skip_serializing_if="Vec::is_empty")]pub reserves:Vec<String>,
 #[serde(default,skip_serializing_if="BTreeSet::is_empty")]pub deployed:BTreeSet<String>}

impl Plan{
 /// Pin the guest selection before changing native actors.
 pub fn production(binding:&Binding,owned:&BTreeSet<String>,occupied:&BTreeSet<String>,capacity:usize)->Result<Self>{
  binding.validate()?;
  let mut excluded=owned.union(occupied).cloned().collect::<BTreeSet<_>>();
  excluded.extend(catalogue::catalogue().characters.iter().filter(|p|p.code.is_none()).map(|p|p.id.clone()));
  let salt=format!("{:x}",Sha256::digest(format!("FEEngageGuests2:{}",binding.key()).as_bytes()));
  let mut people=catalogue::catalogue().characters.iter().filter(|p|p.code.is_some()&&!excluded.contains(&p.id)).map(|p|p.id.clone()).collect::<Vec<_>>();
  people.sort_by_key(|pid|(format!("{:x}",Sha256::digest(format!("{salt}\0{pid}").as_bytes())),pid.clone()));
  let count=capacity.min(3).min(people.len());let mut guests=Vec::new();
  if count>0{
   // Search eligible class plans instead of forcing randomization on or
   // silently losing bow coverage because the first class roll was different.
   for pid in &people{
    let bows=catalogue::starter_candidates(&salt,0,pid,binding.contract.class_options)?.into_iter().filter(bow_user).collect::<Vec<_>>();
    if !bows.is_empty(){
     let i=catalogue::stable_choice(&salt,pid,"guest-bow-class-v1",bows.len())?;
     let mut p=bows[i].clone();p.effective_level=3;p.displayed_level=3;p.validate()?;guests.push(p);break;
    }
   }
   for pid in &people{
    if guests.len()==count{break;}
    if guests.iter().any(|p|p.pid==*pid){continue;}
    let mut p=catalogue::plan(&salt,guests.len() as u64,pid,binding.contract.class_options,&[1])?;
    p.effective_level=3;p.displayed_level=3;p.validate()?;guests.push(p);
   }
  }
  let p=Self{wave:None,schema:2,binding:binding.key(),excluded,guests,reserves:Vec::new(),deployed:BTreeSet::new()};p.validate(&binding.key())?;Ok(p)
 }
 /// Schema 3 pins existing owned reserve identities after unowned guest priority.
 /// Free unit slots constrain only new guests; reserves reuse their own records.
 pub fn backfill(binding:&Binding,owned:&BTreeSet<String>,occupied:&BTreeSet<String>,deployed:&BTreeSet<String>,eligible_reserves:&BTreeSet<String>,capacity:usize,free_pool:usize)->Result<Self>{
  if !deployed.is_subset(owned)||!eligible_reserves.is_subset(owned)||!eligible_reserves.is_disjoint(deployed){return Err("reserve_candidates_invalid");}
  if !binding.contract.starting_characters.iter().all(|id|deployed.contains(id)){return Err("reserve_deployment_snapshot_incomplete");}
  let capacity=capacity.min(3);
  let mut p=Self::production(binding,owned,occupied,capacity.min(free_pool))?;
  let mut people=eligible_reserves.iter().filter(|id|catalogue::catalogue().playable().any(|c|c.code.is_some()&&c.id.as_str()==id.as_str())).cloned().collect::<Vec<_>>();
  people.sort_by_key(|pid|(format!("{:x}",Sha256::digest(format!("FEEngageReserves1:{}\0{pid}",binding.key()).as_bytes())),pid.clone()));
  p.schema=3;p.deployed=deployed.clone();p.reserves=people.into_iter().take(capacity-p.guests.len()).collect();p.validate(&binding.key())?;Ok(p)
 }
 /// Chapter 4 has seven authored initial sortie positions plus three arrivals.
 /// Plan levels follow original slots, never replacement-character defaults.
 pub fn chapter4(binding:&Binding,owned:&BTreeSet<String>,occupied:&BTreeSet<String>,deployed:&BTreeSet<String>,eligible_reserves:&BTreeSet<String>,free_pool:usize)->Result<Self>{
  Self::authored_wave(binding,owned,occupied,deployed,eligible_reserves,free_pool,4)
 }
 pub fn chapter6(binding:&Binding,owned:&BTreeSet<String>,occupied:&BTreeSet<String>,deployed:&BTreeSet<String>,eligible_reserves:&BTreeSet<String>,free_pool:usize)->Result<Self>{
  Self::authored_wave(binding,owned,occupied,deployed,eligible_reserves,free_pool,6)
 }
 pub fn authored_wave(binding:&Binding,owned:&BTreeSet<String>,occupied:&BTreeSet<String>,deployed:&BTreeSet<String>,eligible_reserves:&BTreeSet<String>,free_pool:usize,mission:u8)->Result<Self>{
  binding.validate()?;
  if deployed.is_empty()||!deployed.is_subset(owned)||!deployed.contains("PID_リュール")||!eligible_reserves.is_subset(owned)||!eligible_reserves.is_disjoint(deployed){return Err("reserve_candidates_invalid");}
  let capacity=wave_capacity(mission,deployed.len()).ok_or("firene_guest_wave_unknown")?;
  let slots=authored_slots(mission);
  if slots.is_empty(){return Err("firene_guest_wave_unknown");}
  let mut excluded=owned.union(occupied).cloned().collect::<BTreeSet<_>>();
  excluded.extend(catalogue::catalogue().characters.iter().filter(|p|p.code.is_none()).map(|p|p.id.clone()));
  let wave=format!("M{mission:03}.arrival.v1");
  let salt=format!("{:x}",Sha256::digest(format!("FEEngageGuests:{wave}:{}",binding.key()).as_bytes()));
  let order=|pid:&String| (format!("{:x}",Sha256::digest(format!("{salt}\0{pid}").as_bytes())),pid.clone());
  let mut people=catalogue::catalogue().characters.iter().filter(|p|p.code.is_some()&&!excluded.contains(&p.id)).map(|p|p.id.clone()).collect::<Vec<_>>();people.sort_by_key(order);
  let mut guests=Vec::new();
  for (i,pid) in people.into_iter().take(capacity.min(free_pool)).enumerate(){
   let mut p=if mission==6{
    catalogue::chapter6_thief(&salt,i as u64,&pid)?
   }else if matches!(mission,11..=13|16|21|22){catalogue::authored_guest(&salt,i as u64,&pid,binding.contract.class_options,slots[i].level,slots[i].internal_level)?
   }else{catalogue::plan(&salt,i as u64,&pid,binding.contract.class_options,&[])?};
   if mission<11{p.effective_level=slots[i].level;p.displayed_level=p.effective_level;}
   p.validate_guest()?;guests.push(p);
  }
  let mut reserves=eligible_reserves.iter().filter(|id|catalogue::catalogue().playable().any(|p|p.code.is_some()&&p.id==**id)).cloned().collect::<Vec<_>>();reserves.sort_by_key(order);
  reserves.truncate(capacity-guests.len());
  let p=Self{wave:Some(wave),schema:4,binding:binding.key(),excluded,guests,reserves,deployed:deployed.clone()};p.validate(&binding.key())?;Ok(p)
 }
 pub fn chapter9_jade(binding: &Binding, owned: &BTreeSet<String>, deployed: BTreeSet<String>) -> Result<Self> {
  if owned.contains(JADE) || !deployed.is_subset(owned) {
   return Err("jade_guest_ownership_invalid");
  }
  let mut jade = catalogue::plan(&binding.contract.class_seed, 0, JADE, catalogue::ClassOptions::default(), &[])?;
  jade.effective_level = JADE_GUEST_LEVEL;
  jade.displayed_level = JADE_GUEST_LEVEL;
  let plan = Self {
   wave: Some(JADE_TALK_WAVE.into()), schema: 4, binding: binding.key(), excluded: owned.clone(),
   guests: vec![jade], reserves: Vec::new(), deployed,
  };
  plan.validate(&binding.key())?;
  Ok(plan)
 }
 pub fn chapter15_seadall(binding: &Binding, owned: &BTreeSet<String>, deployed: BTreeSet<String>) -> Result<Self> {
  if owned.contains(SEADALL) || !deployed.is_subset(owned) {
   return Err("seadall_guest_ownership_invalid");
  }
  let seadall = catalogue::authored_guest(&binding.contract.class_seed, 0, SEADALL, catalogue::ClassOptions::default(), 15, 0)?;
  let plan = Self {
   wave: Some(SEADALL_TALK_WAVE.into()), schema: 4, binding: binding.key(), excluded: owned.clone(),
   guests: vec![seadall], reserves: Vec::new(), deployed,
  };
  plan.validate(&binding.key())?;
  Ok(plan)
 }
 pub fn elusia_contact(binding:&Binding,owned:&BTreeSet<String>,deployed:BTreeSet<String>,mission:u8)->Result<Self>{
  let (wave,pid,level,internal)=match mission{
   18=>(LINDEN_TALK_WAVE,LINDEN,5,18),
   19=>(SAPHIR_TALK_WAVE,SAPHIR,7,19),
   _=>return Err("elusia_contact_unknown"),
  };
  if owned.contains(pid)||!deployed.is_subset(owned){
   return Err("elusia_contact_ownership_invalid");
  }
  let guest=catalogue::authored_guest(&binding.contract.class_seed,0,pid,catalogue::ClassOptions::default(),level,internal)?;
  let plan=Self{wave:Some(wave.into()),schema:4,binding:binding.key(),excluded:owned.clone(),guests:vec![guest],reserves:Vec::new(),deployed};
  plan.validate(&binding.key())?;Ok(plan)
 }
 pub fn fabrication_team(binding:&Binding, mission:u8, count:usize, level:u8, occupied:&BTreeSet<String>, mut coverage:[usize;9])->Result<Self>{
  let cid=crate::mission::chapter_id(mission);
  let map=cid.strip_prefix("CID_").ok_or("fabrication_chapter_unknown")?;
  let prefix=format!("PID_{map}_");
  let mut candidates=FABRICATION_IDS.iter().copied().filter(|id|!id.starts_with(&prefix)&&!occupied.contains(*id));
  let mut guests=Vec::new();
  for _ in 0..count {
   let pid=candidates.next().ok_or("fabrication_identities_exhausted")?;
   let role=(0..FABRICATION_ROLES.len()).min_by_key(|i|coverage[FABRICATION_ROLES[*i].0 as usize]).unwrap();
   guests.push(fabrication_member(pid,role,level,level > 20));
   coverage[FABRICATION_ROLES[role].0 as usize]+=1;
  }
  let plan=Self{schema:6,wave:Some(format!("prep/{mission}")),binding:binding.key(),guests,excluded:BTreeSet::new(),reserves:vec![],deployed:BTreeSet::new()};
  plan.validate(&plan.binding)?;Ok(plan)
 }
 pub fn mission(&self)->u8{if self.schema==6{return self.wave.as_deref().and_then(|w|w.strip_prefix("prep/")).and_then(|m|m.parse().ok()).unwrap_or(0);}match (self.schema,self.wave.as_deref()){(4,Some("M004.arrival.v1"))=>4,(4,Some("M006.arrival.v1"))=>6,(4,Some("M007.arrival.v1"))=>7,(4,Some("M008.arrival.v1"))=>8,(4,Some(JADE_TALK_WAVE))=>9,(4,Some("M011.arrival.v1"))=>11,(4,Some("M012.arrival.v1"))=>12,(4,Some("M013.arrival.v1"))=>13,(4,Some(SEADALL_TALK_WAVE))=>15,(4,Some("M016.arrival.v1"))=>16,(4,Some(LINDEN_TALK_WAVE))=>18,(4,Some(SAPHIR_TALK_WAVE))=>19,(4,Some("M021.arrival.v1"))=>21,(4,Some("M022.arrival.v1"))=>22,_=>3}}
 pub fn validate_mission(&self,mission:u8)->Result<()>{self.validate(&self.binding)?;if self.mission()!=mission{return Err("guest_plan_mission_mismatch");}Ok(())}
 pub fn wave_len(&self)->usize{self.guests.len()+self.reserves.len()}
 pub fn validate(&self,binding:&str)->Result<()>{
  if self.schema == 6 {
   let b:Binding=serde_json::from_str(binding).map_err(|_|"fabrication_binding_invalid")?;
   b.validate()?;
   let mission=self.mission();
   let floor=crate::deployment::intended_size(mission).ok_or("fabrication_chapter_unknown")?.saturating_sub(2);
   let mut ids=BTreeSet::new();
   if self.binding!=binding || self.guests.is_empty() || self.guests.len()>floor || !self.reserves.is_empty()
    || !self.deployed.is_empty() || !self.excluded.is_empty() || self.guests.iter().any(|g| !fabrication_identity(&g.pid)
     || !ids.insert(&g.pid) || !(1..=40).contains(&g.effective_level)
     || !(0..FABRICATION_ROLES.len()).any(|r|{
      fabrication_member(&g.pid,r,g.effective_level,g.effective_level > 20)==*g
     })) {
    return Err("fabrication_prep_plan_invalid");
   }
   return Ok(());
  }
  if !matches!(self.schema,2|3|4)||self.binding!=binding||binding.is_empty()||self.wave_len()>3{return Err("guest_probe_plan_mismatch");}
  if self.schema==4{
   let b:Binding=serde_json::from_str(binding).map_err(|_|"reserve_binding_invalid")?;b.validate()?;
   let capacity=wave_capacity(self.mission(),self.deployed.len()).ok_or("firene_guest_wave_unknown")?;
   if self.deployed.is_empty()||!self.deployed.contains("PID_リュール")||!self.deployed.is_subset(&self.excluded)||self.wave_len()>capacity{return Err("firene_guest_plan_invalid");}
   if matches!(self.mission(),18|19) {
    let (pid,jid)=if self.mission()==18 {(LINDEN,"JID_セイジ")} else {(SAPHIR,"JID_ウォーリアー")};
    if !self.reserves.is_empty()||self.guests.len()!=1||self.guests[0].pid!=pid||self.guests[0].class!=jid {
     return Err("elusia_contact_plan_invalid");
    }
   }
   if self.mission()==15 && (!self.reserves.is_empty() ||
       self.guests.len()!=1 || self.guests[0].pid!=SEADALL || self.guests[0].class!="JID_ダンサー") {
    return Err("seadall_guest_plan_invalid");
   }
   if self.mission()==9 && (!self.reserves.is_empty() ||
       self.guests.len()!=1 || self.guests[0].pid!=JADE || self.guests[0].class!="JID_アクスアーマー") {
    return Err("jade_guest_plan_invalid");
   }
  }else if self.wave.is_some(){return Err("guest_plan_unexpected_wave");}
  if self.schema==3{let b:Binding=serde_json::from_str(binding).map_err(|_|"reserve_binding_invalid")?;b.validate()?;if !b.contract.starting_characters.iter().all(|id|self.deployed.contains(id)){return Err("reserve_deployment_snapshot_incomplete");}}
  if self.schema<3&&(!self.reserves.is_empty()||!self.deployed.is_empty()){return Err("guest_plan_unexpected_reserves");}
  if self.reserves.iter().any(|id|self.deployed.contains(id)||!self.excluded.contains(id)||!catalogue::catalogue().playable().any(|c|c.id==*id&&c.code.is_some())){return Err("reserve_plan_invalid");}
  let mut reserve_ids=BTreeSet::new();if self.reserves.iter().any(|id|!reserve_ids.insert(id)||self.guests.iter().any(|g|g.pid==*id)){return Err("reserve_plan_duplicate");}
  let mut seen=BTreeSet::new();
  for (i,p) in self.guests.iter().enumerate(){if self.schema==4{p.validate_guest()?;}else{p.validate()?;}
   if self.mission()==6&&p.class!=crate::catalogue::CHAPTER6_THIEF{return Err("chapter6_partner_class_invalid");}
   let level = match self.mission() {9 => JADE_GUEST_LEVEL, 15 => 15, 18 => 23, 19 => 26, mission if self.schema==4 => {let slot=&authored_slots(mission)[i];slot.level+slot.internal_level}, _ => 3};
   let internal=match self.mission(){
    18=>18,19=>19,
    22 if p.class!=p.base_class=>20,
    mission if matches!(mission,11..=13|16) && p.class!=p.base_class=>authored_slots(mission)[i].internal_level,
    _=>0,
   };
   if p.receipt_index!=i as u64||p.effective_level!=level||p.internal_level!=internal||self.excluded.contains(&p.pid)||!seen.insert(&p.pid){return Err("guest_probe_plan_invalid");}
  }Ok(())
 }
}
/// Source-audited M004 slots; Celine moves from (5,6) to (5,4) before control.
#[derive(Clone,Copy,Debug)]pub struct Chapter4Slot{pub pid:&'static str,pub group:&'static str,pub source:[i8;2],pub destination:[i8;2],pub level:u8,pub internal_level:u8}
pub const CHAPTER4_SLOTS:[Chapter4Slot;3]=[
 Chapter4Slot{pid:"PID_ルイ",group:"Ally",source:[12,9],destination:[12,9],level:6,internal_level:0},
 Chapter4Slot{pid:"PID_クロエ",group:"Ally",source:[13,8],destination:[13,8],level:6,internal_level:0},
 Chapter4Slot{pid:"PID_セリーヌ",group:"Celine",source:[5,6],destination:[5,4],level:5,internal_level:0},
];
pub fn authored_slots(mission:u8)->&'static [Chapter4Slot]{
 match mission{
  4=>&CHAPTER4_SLOTS,
  6=>&[Chapter4Slot{pid:"PID_ユナカ",group:"Ally",source:[22,13],destination:[19,13],level:6,internal_level:0}],
  7=>&[
   Chapter4Slot{pid:"PID_スタルーク",group:"Ally",source:[4,7],destination:[4,7],level:10,internal_level:0},
   Chapter4Slot{pid:"PID_シトリニカ",group:"Ally",source:[3,8],destination:[3,8],level:10,internal_level:0},
   Chapter4Slot{pid:"PID_ラピス",group:"Ally",source:[3,7],destination:[3,7],level:10,internal_level:0},
  ],
  8=>&[
   Chapter4Slot{pid:"PID_ディアマンド",group:"Ally",source:[9,16],destination:[9,16],level:11,internal_level:0},
   Chapter4Slot{pid:"PID_アンバー",group:"Ally_Amber",source:[8,14],destination:[8,16],level:11,internal_level:0},
  ],
  11=>&[
   Chapter4Slot{pid:"PID_アイビー",group:"Ally_Add0",source:[14,10],destination:[14,10],level:17,internal_level:0},
   Chapter4Slot{pid:"PID_カゲツ",group:"Ally_Add0",source:[15,10],destination:[15,10],level:1,internal_level:15},
   Chapter4Slot{pid:"PID_ゼルコバ",group:"Ally_Add1",source:[14,9],destination:[14,9],level:17,internal_level:0},
  ],
  12=>&[
   Chapter4Slot{pid:"PID_フォガート",group:"Ally",source:[14,14],destination:[14,14],level:17,internal_level:0},
   Chapter4Slot{pid:"PID_パンドロ",group:"Ally",source:[15,14],destination:[15,14],level:1,internal_level:15},
   Chapter4Slot{pid:"PID_ボネ",group:"Ally",source:[13,15],destination:[13,15],level:1,internal_level:15},
  ],
  13=>&[
   Chapter4Slot{pid:"PID_ミスティラ",group:"Ally",source:[6,20],destination:[10,13],level:18,internal_level:0},
   Chapter4Slot{pid:"PID_パネトネ",group:"Ally",source:[7,20],destination:[12,13],level:1,internal_level:15},
   Chapter4Slot{pid:"PID_メリン",group:"Ally",source:[6,21],destination:[11,14],level:1,internal_level:15},
  ],
  16=>&[
   Chapter4Slot{pid:"PID_ロサード",group:"Ally_Rosado",source:[26,11],destination:[26,11],level:3,internal_level:17},
   Chapter4Slot{pid:"PID_ゴルドマリー",group:"Ally_Goldmary",source:[26,13],destination:[26,13],level:3,internal_level:17},
  ],
  21=>&[Chapter4Slot{pid:"PID_モーヴ",group:"Ally",source:[13,6],destination:[13,6],level:12,internal_level:0}],
  22=>&[Chapter4Slot{pid:"PID_ヴェイル",group:"Ally",source:[12,25],destination:[12,25],level:35,internal_level:0}],
  _=>&[],
 }
}

pub fn wave_roster_ceiling(mission: u8) -> Option<usize> {
    match mission {
        3 => Some(7),
        4 | 12 => Some(10),
        6 | 13 => Some(11),
        7 | 8 => Some(9 + authored_slots(mission).len()),
        11 | 21 => Some(13),
        16 => Some(12),
        22 => Some(14),
        _ => None,
    }
}

pub fn is_arrival_wave(mission: u8) -> bool {
    mission == 3 || !authored_slots(mission).is_empty()
}

pub fn is_reinforcement_mission(mission: u8) -> bool {
    is_arrival_wave(mission) || matches!(mission, 9 | 15 | 18 | 19)
}

pub fn wave_capacity(mission: u8, deployed: usize) -> Option<usize> {
    match mission {
        // Yunaka's role is required regardless of the starting roster size.
        6 | 9 | 15 | 18 | 19 => Some(1),
        _ if !authored_slots(mission).is_empty() => {
            let ceiling = wave_roster_ceiling(mission)?;
            Some(ceiling.saturating_sub(deployed).min(authored_slots(mission).len()))
        }
        _ => None,
    }
}

pub fn chapter4_capacity(deployed: usize) -> usize {
    wave_capacity(4, deployed).expect("authored Chapter 4 wave")
}
pub fn bow_user(p:&RecruitPlan)->bool{p.selected_weapon_mask&(1<<4)!=0&&catalogue::catalogue().starter_items.get(&4).is_some_and(|bow|p.kit.contains(bow))}
/// Chapter 3 has four authored permanent starts and three arrival slots.
/// This is an opening adapter limit, not MapDispos.GetSortieLimit (which
/// derives native sortie positions and is not a live reinforcement ceiling).
pub fn chapter3_capacity(deployed:usize,free_pool:usize)->usize{wave_roster_ceiling(3).expect("Chapter 3 wave").saturating_sub(deployed).min(3).min(free_pool)}
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Journal{pub plan:Plan,pub phase:Phase,pub equipment:Option<Vec<Equipment>>}
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
pub enum Phase{Planned,Spawning,Active,Cleaning,Closed}
/// The native rewind command stream is 0x1400 bytes. Keep each AP value below
/// 2048 UTF-16 code units, leaving room for the command/key/type metadata.
pub const MAX_HISTORY_JOURNAL:usize=2048;
const MAX_JOURNAL_JSON:usize=65536;
const JOURNAL_PREFIX:&str="APGZ2:";
/// Decode the bounded guest journal.
pub fn journal_body(body:&str)->Result<String>{
 let encoded=body.strip_prefix(JOURNAL_PREFIX).ok_or("guest_journal_encoding_invalid")?;
 if body.len()>MAX_HISTORY_JOURNAL{return Err("guest_journal_wire_too_large");}
 let bytes=base64::engine::general_purpose::STANDARD.decode(encoded).map_err(|_|"guest_journal_encoding_invalid")?;
 let mut decoder=flate2::read::ZlibDecoder::new(bytes.as_slice());let mut plain=Vec::new();
 decoder.by_ref().take((MAX_JOURNAL_JSON+1) as u64).read_to_end(&mut plain).map_err(|_|"guest_journal_compression_invalid")?;
 if plain.len()>MAX_JOURNAL_JSON||decoder.total_in()!=bytes.len() as u64{return Err("guest_journal_compression_bounds");}
 String::from_utf8(plain).map_err(|_|"guest_journal_encoding_invalid")
}
/// Keep both rewind journal values within the native history limit.
pub fn history_write_safe(previous:Option<&str>,next:&str)->Result<()>{
 if previous.is_some_and(|s|s.encode_utf16().count()>MAX_HISTORY_JOURNAL)||!next.is_ascii()||next.len()>MAX_HISTORY_JOURNAL{return Err("Reinforcement journal exceeds native rewind capacity; reload a hub save and relaunch the mission");}Ok(())
}
impl Journal{
 pub fn encode(&self)->Result<String>{
  let mut compact=self.clone();
  compact.plan.binding=crate::run::binding_digest(&self.plan.binding);
  let body=serde_json::to_string(&compact).map_err(|_|"guest_journal_encode_failed")?;
  let mut encoder=flate2::write::ZlibEncoder::new(Vec::new(),flate2::Compression::best());
  encoder.write_all(body.as_bytes()).map_err(|_|"guest_journal_encode_failed")?;
  let bytes=encoder.finish().map_err(|_|"guest_journal_encode_failed")?;
  let wire=format!("{JOURNAL_PREFIX}{}",base64::engine::general_purpose::STANDARD.encode(bytes));history_write_safe(None,&wire)?;
  if Self::parse(&wire,&self.plan.binding)?!=*self{return Err("guest_journal_encode_readback");}Ok(wire)
 }
 pub fn parse(body:&str,binding:&str)->Result<Self>{
  let body=journal_body(body)?;
  let mut s:Self=serde_json::from_str(&body).map_err(|_|"guest_probe_journal_corrupt")?;
  if s.plan.binding != crate::run::binding_digest(binding){return Err("guest_probe_plan_mismatch");}
  s.plan.binding=binding.to_owned();
  s.plan.validate(binding)?;
  if let Some(rows)=&s.equipment{validate_equipment(rows)?;}
  if matches!(s.phase,Phase::Active|Phase::Cleaning)&&s.equipment.is_none(){return Err("guest_probe_equipment_baseline_missing");}Ok(s)
 }
}
#[derive(Clone,Debug)]pub struct Actor{pub index:i32,pub pid:String,pub class:String,pub force:i32,pub guest:bool}
// Native save/Retry may renumber actors: match unique PID plus native guest tag,
// never a stale index alone. Never remove an AP-owned or untagged character.
pub fn resolve_cleanup(plan:&Plan,owned:&BTreeSet<String>,actors:&[Actor])->Result<Vec<i32>>{
 let mut result=vec![];
 for p in &plan.guests{
  if owned.contains(&p.pid){return Err("guest_probe_owned_conflict; stop without saving");}
  let matches=actors.iter().filter(|a|a.pid==p.pid&&a.force!=7).collect::<Vec<_>>();
  if matches.is_empty(){continue;}
  if matches.len()!=1{return Err("guest_probe_duplicate_actor; stop without saving");}
  let a=matches[0];
  // Before Talk, an authored contact actor is still in its original force.
  if contact_guest(plan.mission()) == Some(p.pid.as_str()) && a.force==contact_original_force(plan.mission()) {
   if a.guest{return Err("contact_original_actor_has_guest_tag");}
   continue;
  }
  if a.index<0||!a.guest||a.class!=p.class||!matches!(a.force,0|2|3|4|5|6){return Err("guest_probe_identity_mismatch; stop without saving");}
  result.push(a.index);
 }Ok(result)
}

/// Read-only reserve identity validation. These indices must never be disposed.
pub fn resolve_reserves(plan:&Plan,owned:&BTreeSet<String>,actors:&[Actor])->Result<Vec<i32>>{
 let mut result=Vec::new();
 if !plan.deployed.is_subset(owned){return Err("reserve_deployed_ownership_conflict");}
 for pid in &plan.reserves{
  if !owned.contains(pid)||plan.deployed.contains(pid){return Err("reserve_ownership_conflict");}
  let rows=actors.iter().filter(|a|a.force!=7&&a.pid==*pid).collect::<Vec<_>>();
  if rows.len()!=1{return Err("reserve_record_missing_or_duplicate");}
  let a=rows[0];if a.index<0||a.guest||!matches!(a.force,0|3|4)||a.class.is_empty(){return Err("reserve_record_invalid");}
  result.push(a.index);
 }Ok(result)
}

// A catalogue index identifies an item type, never a unique loan instance.
// This no-action diagnostic instead pins every inventory slot and attributes.
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Equipment{pub owner:String,pub slot:i32,pub catalogue_index:i32,pub uses:u8,pub refine:u8,pub flags:i32,pub engrave:Option<String>,#[serde(default)]pub consumable:bool}
fn validate_equipment(rows:&[Equipment])->Result<()>{
 let mut slots=BTreeSet::new();
 for r in rows{if r.owner.is_empty()||r.slot<0||r.catalogue_index<=0||!slots.insert((&r.owner,r.slot)){return Err("guest_probe_equipment_snapshot_invalid");}}
 Ok(())
}
pub fn check_equipment(expected:&[Equipment],current:&[Equipment])->Result<()>{
 validate_equipment(expected)?;validate_equipment(current)?;
 if expected!=current{return Err("Guest inventory changed since spawn; stop without saving");}Ok(())
}

// Gameplay fixture: only the guests' loan kits are constrained. Ordinary-party
// combat, loot and healing must not be mistaken for movement of guest gear.
// Compare multiset item attributes, not slots or item-instance identities.
pub fn check_wave_equipment(expected:&[Equipment],current:&[Equipment],owners:&BTreeSet<String>)->Result<()>{
 validate_equipment(expected)?;validate_equipment(current)?;
 for owner in owners{
  let mut remaining=expected.iter().filter(|r|&r.owner==owner).collect::<Vec<_>>();
  for item in current.iter().filter(|r|&r.owner==owner){
   // Consumability is baseline policy metadata. Match the item attributes here.
   let at=remaining.iter().position(|r|r.catalogue_index==item.catalogue_index&&r.refine==item.refine&&r.engrave==item.engrave&&item.uses<=r.uses&&(r.flags & !1)==(item.flags & !1))
    .ok_or("Guest holds unexpected equipment; stop without saving")?;
   remaining.remove(at);
  }
  if remaining.iter().any(|r|!r.consumable){return Err("Guest loan equipment missing; stop without saving");}
 }
 Ok(())
}

// Native Filene rows are allied before the Lua UnitJoin event. Guest ownership
// remains separate; source-row allegiance must not be confused with final force.
#[derive(Clone,Debug,Serialize,Deserialize)]
pub struct ArrivalSource{pub pid:String,pub force:i32}
pub fn filene_sources(rows:&[ArrivalSource])->Result<[usize;3]>{
 let mut result=[0;3];
 for (n,pid) in ["PID_アルフレッド","PID_エーティエ","PID_ブシュロン"].iter().enumerate(){
  let matches=rows.iter().enumerate().filter(|(_,r)|r.pid==*pid).collect::<Vec<_>>();
  if matches.len()!=1||matches[0].1.force!=2{return Err("Native Filene source row missing, duplicated or not allied");}
  result[n]=matches[0].0;
 }Ok(result)
}

#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize)]
pub enum RestoreState{Dormant,Planned,Active,Closed}
// Read-only consistency check after native restoration. Never repair an unknown
// pool, regrant a partial attempt, or infer ownership from native guest actors.
pub fn restored(journal:Option<&Journal>,owned:&BTreeSet<String>,actors:&[Actor])->Result<RestoreState>{
 let live=actors.iter().filter(|a|a.force!=7&&a.guest&&(a.pid==FABRICATION_ARCHER&&matches!(a.force,0|3|4)||crate::catalogue::catalogue().playable().any(|c|c.id==a.pid))).collect::<Vec<_>>();
 let unowned_players=actors.iter().filter(|a|matches!(a.force,0|3)&&!owned.contains(&a.pid)&&crate::catalogue::catalogue().playable().any(|c|c.id==a.pid)).collect::<Vec<_>>();
 if unowned_players.iter().any(|a|journal.is_none_or(|j|!j.plan.guests.iter().any(|g|g.pid==a.pid))){return Err("Unowned player actor has no guest plan; close without saving");}
 if let Some(j)=journal{
  j.plan.validate(&j.plan.binding)?;
  let reserves=resolve_reserves(&j.plan,owned,actors)?;
  if j.phase==Phase::Planned&&actors.iter().any(|a|reserves.contains(&a.index)&&a.force!=3){return Err("Planned reserve is already deployed; reload saved attempt");}
  if matches!(j.phase,Phase::Spawning|Phase::Cleaning){return Err("Guest operation was incomplete; close without saving");}
  if live.iter().any(|a|!j.plan.guests.iter().any(|g|g.pid==a.pid)||owned.contains(&a.pid)){return Err("Unexpected/owned guest actor after restore; close without saving");}
  match j.phase{
   Phase::Active=>{
    let indices=resolve_cleanup(&j.plan,owned,actors)?;
    if indices.len()!=j.plan.guests.len(){return Err("Saved guest roster is incomplete; close without saving");}
    if actors.iter().any(|a|reserves.contains(&a.index)&&!matches!(a.force,0|4)){return Err("Saved reserve roster is incomplete; close without saving");}
    Ok(RestoreState::Active)
   },
   Phase::Planned|Phase::Closed=>{
    if !live.is_empty()||!unowned_players.is_empty(){return Err("Guest actors remain without an active attempt; close without saving");}
    Ok(if j.phase==Phase::Planned{RestoreState::Planned}else{RestoreState::Closed})
   },_=>unreachable!(),
  }
 }else{
  if !live.is_empty(){return Err("Guest actors have no saved journal; close without saving");}
  Ok(RestoreState::Dormant)
 }
}
#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize)]pub enum Transition{Preserve,Cleanup,Refuse}
pub fn transition(destination:i32)->Transition{
 match destination{
  // Map resume, defeat/retry chooser, native save loading/recovery.
  12|14|17..=23=>Transition::Preserve,
  // Actual mission exits, completion/save-after-clear, title/hub routes.
  0..=11|13|15|16|24..=29=>Transition::Cleanup,
  _=>Transition::Refuse,
 }
}

// Do not validate the dying scene's actors as though they were the restored
// checkpoint. Native menu confirmation sets a pending Chapter/Sortie target.
pub fn defer_restore_validation(destination:i32,pending_target:i32)->bool{
 matches!(destination,14|17..=23)||(destination==12&&matches!(pending_target,0|1))
}

// Return-to-title has already discarded the battle pool before the root
// title-loop callback. This is not a restored save or a guest cleanup request.
// Permit only the observed title boundary with no surviving temporary actors.
pub fn title_discarded(destination:i32,sequence:i32,pending_target:i32,actors:&[Actor])->bool{
 destination==2&&sequence==0&&pending_target==-1&&!actors.iter().any(|a|a.guest&&a.force!=7)
}

#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize)]pub enum RetryAction{Keep,Rearm}
#[derive(Clone,Copy,Debug)]pub struct RetryContext{pub success:bool,pub target:i32,pub completed:bool,pub mission:u8,pub sequence:i32}
// Native Retry preserves global G_ values while restoring a pre-wave unit pool.
// Rearm only that proven opening checkpoint boundary, keeping the pinned plan.
pub fn retry_action(journal:Option<&Journal>,owned:&BTreeSet<String>,actors:&[Actor],context:RetryContext)->Result<RetryAction>{
 retry_after_casualties(journal,owned,actors,context,&BTreeSet::new())
}
pub fn retry_after_casualties(journal:Option<&Journal>,owned:&BTreeSet<String>,actors:&[Actor],context:RetryContext,prior_dead:&BTreeSet<String>)->Result<RetryAction>{
 if !context.success||context.target!=1||context.completed||!is_reinforcement_mission(context.mission)||context.sequence!=2{return Ok(RetryAction::Keep);}
 let Some(j)=journal else{return Ok(RetryAction::Keep);};j.plan.validate_mission(context.mission)?;
 if matches!(j.phase,Phase::Spawning|Phase::Cleaning){return Err("Cannot rearm an uncertain guest operation; reload saved attempt");}
 let players=actors.iter().filter(|a|(if prior_dead.contains(&a.pid){a.force==4}else{matches!(a.force,0|3)})&&!a.guest&&owned.contains(&a.pid)).collect::<Vec<_>>();
 let ids=players.iter().map(|a|a.pid.clone()).collect::<BTreeSet<_>>();
 if owned.is_empty()||ids!=*owned||players.len()!=owned.len(){return Err("Native retry owned roster differs; reload saved attempt");}
 let guests=resolve_cleanup(&j.plan,owned,actors)?;
 let reserve_indices=resolve_reserves(&j.plan,owned,actors)?;
 let reserve_arrived=actors.iter().filter(|a|reserve_indices.contains(&a.index)&&matches!(a.force,0|4)).count();
 if guests.len()==j.plan.guests.len()&&reserve_arrived==j.plan.reserves.len(){restored(Some(j),owned,actors)?;return Ok(RetryAction::Keep);}
 if !guests.is_empty()||reserve_arrived!=0{return Err("Partial reinforcement checkpoint; reload saved attempt");}
 restored(None,owned,actors)?;
 Ok(RetryAction::Rearm)
}


#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize)]pub enum RewindAction{Keep,Rearm}
/// Plan a confirmed rewind against the selected timeline, not the latest pool.
/// Ghost guests may remain during native preview; only verified guest indices
/// may be removed. Owned reserves must already be absent on a pre-wave target.
pub fn rewind_action(binding:&str,pinned:Option<&Journal>,selected:Option<&Journal>,owned:&BTreeSet<String>,actors:&[Actor])->Result<RewindAction>{
 for pid in owned{
  let rows=actors.iter().filter(|a|a.force!=7&&a.pid==*pid).collect::<Vec<_>>();
  if rows.len()!=1||rows[0].guest||!matches!(rows[0].force,0|3|4){return Err("rewind_owned_roster_invalid");}
 }
 let Some(pin)=pinned else{
  if selected.is_some(){return Err("rewind_selected_without_pin");}
  restored(None,owned,actors)?;return Ok(RewindAction::Keep);
 };
 pin.plan.validate(binding)?;
 if !matches!(pin.phase,Phase::Active|Phase::Planned){return Err("rewind_origin_incomplete_or_closed");}
 if let Some(current)=selected{
  current.plan.validate(binding)?;
  if current.plan!=pin.plan{return Err("rewind_selected_plan_changed");}
  match current.phase{
   Phase::Active=>{if pin.phase!=Phase::Active{return Err("rewind_active_without_active_origin");}restored(Some(current),owned,actors)?;return Ok(RewindAction::Keep);},
   Phase::Planned=>{},_=>return Err("rewind_selected_phase_unsupported"),
  }
 }
 let guests=resolve_cleanup(&pin.plan,owned,actors)?;
 if pin.phase==Phase::Planned&&!guests.is_empty(){return Err("rewind_planned_origin_has_guests");}
 let reserves=resolve_reserves(&pin.plan,owned,actors)?;
 if actors.iter().any(|a|reserves.contains(&a.index)&&a.force!=3){return Err("rewind_reserve_not_absent_before_wave");}
 let remaining=actors.iter().filter(|a|!guests.contains(&a.index)).cloned().collect::<Vec<_>>();
 restored(None,owned,&remaining)?;
 Ok(RewindAction::Rearm)
}
