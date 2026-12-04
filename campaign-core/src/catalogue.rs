//! Campaign catalogue and deterministic unit planning.
use serde::{Deserialize,Serialize};
use sha2::{Digest,Sha256};
use std::{collections::{BTreeMap,BTreeSet},sync::OnceLock};
pub type Result<T>=std::result::Result<T,&'static str>;
pub const JSON:&str=include_str!("../../worlds/fe_engage/delivery_catalogue.json");
/// English display labels are independent of delivery identities and seed contracts.
pub fn item_name(code: i64) -> Option<&'static str> {
    static NAMES: OnceLock<BTreeMap<i64, String>> = OnceLock::new();
    NAMES.get_or_init(|| serde_json::from_str(include_str!("../../worlds/fe_engage/item_names.json"))
        .expect("bundled English item names")).get(&code).map(String::as_str)
}
#[derive(Debug,Deserialize)]
pub struct Catalogue {
    pub catalogue_version:u32,pub characters:Vec<Character>,pub emblems:Vec<Emblem>,
    pub dlc_characters:Vec<Character>,pub dlc_personal_classes:Vec<Class>,
    pub classes:Vec<Class>,pub equipment:Vec<Equipment>,pub starter_items:BTreeMap<u8,String>,
    pub resources:Vec<Resource>,pub regional_keys:Vec<RegionalKey>,
}
#[derive(Debug,Deserialize)]
pub struct Character {pub id:String,pub name:String,pub code:Option<i64>,pub native_class:String,pub gender:u8,pub innate_aptitude:u32}
#[derive(Debug,Deserialize)]
pub struct Emblem {pub id:String,pub name:String,pub code:i64,pub forms:Vec<String>,pub linked_person:Option<String>,pub adapter:String}
#[derive(Debug,Deserialize)]
pub struct Class {
    pub id:String,pub tier:u8,pub max_level:u8,pub internal_offset:u8,pub flags:u32,pub randomizable:bool,
    pub promotions:Vec<String>,pub base_classes:Vec<String>,pub weapons:BTreeMap<u8,u8>,pub weapon_ranks:BTreeMap<u8,String>,
}
#[derive(Debug,Deserialize)]
pub struct Equipment {pub id:String,pub code:i64,pub kind:u8,pub rank:String,pub equip_condition:Option<String>}
#[derive(Debug,Deserialize)]
pub struct Resource {pub id:String,pub code:i64,pub diagnostic_quantity:u32}
#[derive(Debug,Deserialize)]
pub struct RegionalKey {pub id:String,pub code:i64,pub copies:u8,pub groups:Vec<Vec<u8>>}
pub fn catalogue()->&'static Catalogue {
    static CATALOGUE:OnceLock<Catalogue>=OnceLock::new();
    CATALOGUE.get_or_init(||serde_json::from_str(JSON).expect("bundled PH-06 catalogue"))
}
impl Catalogue {
    pub fn playable(&self) -> impl Iterator<Item=&Character> {
        self.characters.iter().chain(&self.dlc_characters)
    }
}

/// Personas/forms are aliases of one collection identity, never extra unlocks.
pub fn emblem_identity(gid:&str)->Option<&'static Emblem>{
    catalogue().emblems.iter().chain(crate::dlc_routes::bracelets().iter().map(|(emblem, _)| emblem))
        .find(|g|g.id==gid||g.forms.iter().any(|form|form==gid))
}
pub const CANNONEER: &str = "JID_マージカノン";
pub const STANDARD_BLAST: &str = "IID_弾_物理";
pub const BLAST_EQUIP_SKILL: &str = "SID_弾丸装備";
const SPECIAL_WEAPON: u8 = 9;

// Native Job.xml rows, kept outside the base catalogue and AP item pool.
fn late_dlc_classes() -> &'static [Class; 2] {
    static CLASSES: OnceLock<[Class; 2]> = OnceLock::new();
    CLASSES.get_or_init(|| {
        let class = |id: &str, ranks: &[(u8, &str)]| Class {
            id: id.into(),
            tier: 1,
            max_level: 20,
            internal_offset: 20,
            flags: 11,
            randomizable: true,
            promotions: vec![],
            base_classes: vec![],
            weapons: ranks.iter().map(|(kind, _)| (*kind, 1)).collect(),
            weapon_ranks: ranks.iter().map(|(kind, rank)| (*kind, (*rank).into())).collect(),
        };
        [
            class("JID_エンチャント", &[(5, "B+"), (8, "B+")]),
            class(CANNONEER, &[(SPECIAL_WEAPON, "S")]),
        ]
    })
}

pub fn is_late_dlc_class(id: &str) -> bool {
    late_dlc_classes().iter().any(|class| class.id == id)
}

pub fn class(id: &str) -> Result<&'static Class> {
    catalogue().classes.iter().chain(&catalogue().dlc_personal_classes).chain(late_dlc_classes()).find(|j| j.id == id)
        .ok_or("catalogue_class_unknown")
}

fn starter_item(class: &Class, kind: u8) -> Result<&'static str> {
    if class.id == CANNONEER && kind == SPECIAL_WEAPON {
        return Ok(STANDARD_BLAST);
    }
    catalogue().starter_items.get(&kind).map(String::as_str).ok_or("catalogue_kit_family_missing")
}
pub fn effective_level(clears:impl IntoIterator<Item=u8>)->u8 {
    let count=clears.into_iter().filter(|c|(1..=25).contains(c)).collect::<BTreeSet<_>>().len();
    (1+2*count).min(40) as u8
}
fn gender_compatible(job:&Class,person:&Character)->bool {
    // Alear's in-game gender is selected at new game. Use neutral classes in
    // their randomized pool until PH-05 explicitly binds that choice.
    if person.code.is_none(){return job.flags&20==0;}
    match person.gender {1=>job.flags&4==0,2=>job.flags&16==0,_=>job.flags&20==0}
}
/// Length-delimited UTF-8 fields and a versioned domain make the choice portable.
pub fn stable_choice(seed:&str,pid:&str,purpose:&str,count:usize)->Result<usize> {
    if seed.is_empty()||seed.len()>256||count==0{return Err("catalogue_seed_or_pool_invalid");}
    let mut digest=Sha256::new();digest.update(b"FEEngagePH06\0");
    for field in [seed,pid,purpose] {digest.update((field.len() as u32).to_be_bytes());digest.update(field.as_bytes());}
    let hash=digest.finalize();Ok((u64::from_be_bytes(hash[..8].try_into().unwrap())%(count as u64)) as usize)
}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClassOptions {
    pub randomize_characters: bool,
    pub randomize_alear: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub include_uniques: bool,
}

pub const UNIQUE_CLASSES_JSON: &str = include_str!("../../worlds/fe_engage/unique_classes.json");

fn unique_classes() -> &'static BTreeMap<String, u8> {
    static CLASSES: OnceLock<BTreeMap<String, u8>> = OnceLock::new();
    CLASSES.get_or_init(|| serde_json::from_str(UNIQUE_CLASSES_JSON).expect("authored unique classes"))
}

pub fn is_unique_line(base: &str) -> bool {
    unique_classes().contains_key(base)
}

fn eligible_unique(job: &Class, person: &Character) -> bool {
    person.code.is_some() && unique_classes().get(&job.id) == Some(&person.gender)
}
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecruitPlan {
    pub catalogue_version:u32,pub receipt_index:u64,pub pid:String,pub base_class:String,
    pub promoted_class:Option<String>,pub class:String,pub effective_level:u8,
    pub displayed_level:u8,pub internal_level:u8,pub selected_weapon_mask:u32,pub kit:Vec<String>,
}
impl RecruitPlan {
    pub fn validate(&self)->Result<()> {self.validate_impl(false)}
    /// Slot-level guests may use even levels; ordinary receipt plans keep their
    /// distinct-story-clear curve validation unchanged.
    pub fn validate_guest(&self)->Result<()> {self.validate_impl(true)}
    fn validate_impl(&self,guest:bool)->Result<()> {
        let c=catalogue();
        if self.catalogue_version!=c.catalogue_version||self.receipt_index>=crate::MAX_RECEIPTS as u64{return Err("catalogue_plan_version_or_index");}
        let person=c.playable().find(|p|p.id==self.pid).ok_or("catalogue_character_unknown")?;
        let base=class(&self.base_class)?;let selected=class(&self.class)?;
        if base.tier!=0||!gender_compatible(base,person)||!gender_compatible(selected,person){return Err("catalogue_plan_class_incompatible");}
        if let Some(id)=&self.promoted_class {
            let promoted=class(id)?;
            let late_dlc = is_late_dlc_class(id);
            if late_dlc && (guest || person.code.is_none() || self.effective_level <= 20
                || !base.randomizable || self.class != *id)
            {
                return Err("catalogue_plan_dlc_class_ineligible");
            }
            // E.g. Rosado's native Wyvern class has only female Pegasus
            // parents in the tables. Preserve the agreed eligible generic
            // early base -> native class fallback when no parent is eligible.
            let native_fallback=*id==person.native_class
                &&promoted.base_classes.iter().all(|p|class(p).map(|p|!gender_compatible(p,person)).unwrap_or(false))
                &&base.weapons.keys().any(|k|promoted.weapons.contains_key(k));
            if promoted.tier != 1 || !gender_compatible(promoted,person)
                || (!late_dlc && (base.max_level > 20 || (!base.promotions.contains(id) && !native_fallback)))
            {
                return Err("catalogue_plan_promotion_invalid");
            }
        }else if base.max_level<=20{return Err("catalogue_plan_promotion_missing");}
        let authored_promotion = guest && matches!((self.effective_level,self.internal_level),(16,15)|(20,17)|(23,18)|(26,19));
        let expected=if self.effective_level>20 || authored_promotion {self.promoted_class.as_deref().unwrap_or(&self.base_class)}else{&self.base_class};
        let offset=if authored_promotion && selected.tier>0 {self.internal_level}else if selected.tier>0 {20}else{0};
        if self.class!=expected||!(1..=40).contains(&self.effective_level)
            ||(!guest&&self.effective_level!=40&&self.effective_level%2==0)
            ||self.internal_level!=offset||self.displayed_level==0||self.displayed_level>selected.max_level
            ||self.displayed_level as u16+offset as u16!=self.effective_level as u16{return Err("catalogue_plan_level_invalid");}
        let allowed=selected.weapons.keys().fold(0u32,|mask,k|mask|(1<<k));
        if self.selected_weapon_mask&!allowed!=0||self.selected_weapon_mask&!(1<<7)==0{return Err("catalogue_plan_weapon_invalid");}
        let required=selected.weapons.iter().filter(|(_,v)|**v==1).fold(0u32,|mask,(k,_)|mask|(1<<k));
        let expected_choices=selected.weapons.values().copied().max().unwrap_or(1).saturating_sub(1) as u32;
        if self.selected_weapon_mask&required!=required||(self.selected_weapon_mask&!required).count_ones()!=expected_choices{return Err("catalogue_plan_weapon_invalid");}
        let mut kinds=selected.weapons.keys().filter(|kind|self.selected_weapon_mask&(1<<*kind)!=0).copied().collect::<Vec<_>>();
        kinds.sort_by_key(|kind|(*kind==7,*kind));
        let mut kit=kinds.iter().map(|kind|starter_item(selected, *kind).map(str::to_owned)).collect::<Result<Vec<_>>>()?;
        kit.push("IID_傷薬".into());
        if kit!=self.kit||kit.len()>8{return Err("catalogue_plan_kit_invalid");}
        Ok(())
    }
}
fn choose<'a>(seed:&str,pid:&str,purpose:&str,mut pool:Vec<&'a Class>)->Result<&'a Class> {
    pool.sort_by(|a,b|a.id.cmp(&b.id));pool.dedup_by(|a,b|a.id==b.id);
    Ok(pool[stable_choice(seed,pid,purpose,pool.len())?])
}
pub fn plan(seed:&str,index:u64,pid:&str,options:ClassOptions,clears:&[u8])->Result<RecruitPlan> {plan_impl(seed,index,pid,options,clears,None,false,None,None)}
pub(crate) fn authored_guest(seed:&str,index:u64,pid:&str,options:ClassOptions,level:u8,offset:u8)->Result<RecruitPlan>{
    plan_impl(seed,index,pid,options,&[],None,false,Some((level,offset)),None)
}
pub const CHAPTER6_THIEF:&str="JID_シーフ";
pub fn chapter6_thief(seed:&str,index:u64,pid:&str)->Result<RecruitPlan>{
    let options=ClassOptions{randomize_characters:true,randomize_alear:false, include_uniques: false};
    plan_impl(seed,index,pid,options,&[],Some(CHAPTER6_THIEF),false,None,None)
}
pub fn plan_receipt(
    seed: &str, index: u64, pid: &str, options: ClassOptions, clears: &[u8], dlc_classes: bool,
) -> Result<RecruitPlan> {
    plan_impl(seed, index, pid, options, clears, None, dlc_classes, None, None)
}

pub(crate) fn plan_with_uniques(
    seed: &str, index: u64, pid: &str, options: ClassOptions, clears: &[u8],
    dlc_classes: bool, reserved: &BTreeSet<String>,
) -> Result<RecruitPlan> {
    plan_impl(seed, index, pid, options, clears, None, dlc_classes, None, Some(reserved))
}
/// Exhaustive eligible base choices for the bounded production-start fallback.
/// Ordinary receipt planning continues to use its unchanged seeded choice.
pub fn avatar_start(seed:&str, options:ClassOptions, gender:u8, base:&str)->Result<RecruitPlan>{
    if !matches!(gender,1|2) || !options.randomize_alear {return Err("avatar_class_option_invalid");}
    if unique_classes().get(base).is_some_and(|g| *g!=gender){return Err("avatar_unique_gender_conflict");}
    let pid=&catalogue().characters.iter().find(|p|p.code.is_none()).unwrap().id;
    plan_impl(seed,0,pid,options,&[],Some(base),false,None,None)
}
pub fn starter_candidates(seed:&str,index:u64,pid:&str,options:ClassOptions)->Result<Vec<RecruitPlan>>{
 let person=catalogue().characters.iter().find(|p|p.id==pid).ok_or("catalogue_character_unknown")?;
 let random=if person.code.is_none(){options.randomize_alear}else{options.randomize_characters};
 if !random{return Ok(vec![plan(seed,index,pid,options,&[])?]);}
 let mut bases=catalogue().classes.iter().filter(|j|j.tier==0&&j.randomizable&&gender_compatible(j,person)).collect::<Vec<_>>();
 bases.sort_by(|a,b|a.id.cmp(&b.id));
 bases.into_iter().map(|base|plan_impl(seed,index,pid,options,&[],Some(&base.id),false,None,None)).collect()
}
fn plan_impl(seed:&str,index:u64,pid:&str,options:ClassOptions,clears:&[u8],forced_base:Option<&str>,dlc_classes:bool,guest_level:Option<(u8,u8)>,reserved:Option<&BTreeSet<String>>)->Result<RecruitPlan> {
    let c=catalogue();let person=c.playable().find(|p|p.id==pid).ok_or("catalogue_character_unknown")?;
    let native=class(&person.native_class)?;
    let random=if person.code.is_none(){options.randomize_alear}else{options.randomize_characters};
    let generic=||c.classes.iter().filter(|j|j.tier==0&&j.randomizable&&gender_compatible(j,person)).collect::<Vec<_>>();
    let effective=guest_level.map(|(level,offset)|level+offset).unwrap_or_else(||effective_level(clears.iter().copied()));
    let dlc_promotion = if dlc_classes && options.randomize_characters && person.code.is_some() && effective > 20 {
        // Give each extra class one slot alongside the eligible generic late classes.
        // Keep the existing seeded base/promotion path for ordinary outcomes.
        let ordinary = c.classes.iter().filter(|j| {
            j.randomizable && (j.tier == 1 || j.max_level > 20) && gender_compatible(j, person)
        }).count();
        let extras = late_dlc_classes();
        let roll = stable_choice(seed, pid, "late-dlc-class-v1", ordinary + extras.len())?;
        extras.get(roll)
    } else {
        None
    };
    let base=if let Some(id)=forced_base {
            if !random{return Err("catalogue_starter_class_option_conflict");}
            if person.code.is_none() && is_unique_line(id) {class(id)?}
            else {generic().into_iter().find(|j|j.id==id).ok_or("catalogue_starter_class_ineligible")?}
        }else if random {
            let mut pool = generic();
            if let Some(reserved) = reserved.filter(|_| options.include_uniques && dlc_promotion.is_none()) {
                pool.extend(c.classes.iter().filter(|j| eligible_unique(j, person) && !reserved.contains(&j.id)));
            }
            choose(seed,pid,"base-class-v1",pool)?
        }else if native.tier==0 {native}
        else {
            let parents=native.base_classes.iter().filter_map(|id|class(id).ok()).filter(|j|gender_compatible(j,person)).collect::<Vec<_>>();
            let pool=if parents.is_empty(){generic().into_iter().filter(|j|j.weapons.keys().any(|k|native.weapons.contains_key(k))).collect()}else{parents};
            choose(seed,pid,"native-demotion-v1",pool)?
        };
    let promoted=if let Some(dlc)=dlc_promotion {Some(dlc)}
        else if base.max_level>20 {None}
        else if !random&&native.tier>0 {Some(native)}
        else {let pool=base.promotions.iter().filter_map(|id|class(id).ok()).filter(|j|gender_compatible(j,person)).collect::<Vec<_>>();
            if pool.is_empty(){return Err("catalogue_promotion_missing");}Some(choose(seed,pid,"promotion-v1",pool)?)};
    let authored_offset=guest_level.map(|(_,offset)|offset).unwrap_or(0);
    let selected=if effective>20 || authored_offset>0 {promoted.unwrap_or(base)}else{base};
    let internal=if selected.tier>0 && authored_offset>0 {authored_offset}else if selected.tier>0 {20}else{0};
    let displayed=effective.checked_sub(internal).filter(|v|*v>0&&*v<=selected.max_level).ok_or("catalogue_level_incompatible")?;
    let mut weapons=selected.weapons.iter().filter_map(|(kind,value)|(*value==1).then_some(*kind)).collect::<Vec<_>>();
    let mut choices=selected.weapons.iter().filter_map(|(kind,value)|(*value>=2).then_some(*kind)).collect::<Vec<_>>();
    let count=selected.weapons.values().copied().max().unwrap_or(1).saturating_sub(1) as usize;
    for n in 0..count {
        let choice=stable_choice(seed,pid,&format!("weapon-v1:{}:{n}",selected.id),choices.len())?;
        weapons.push(choices.remove(choice));
    }
    weapons.sort_by_key(|kind|(*kind==7,*kind)); // Attack before healing staff.
    let mut kit=Vec::new();let mut mask=0;
    for kind in weapons {
        let iid=starter_item(selected, kind)?;
        if selected.id == CANNONEER && kind == SPECIAL_WEAPON {
            mask |= 1 << kind;
            kit.push(iid.to_owned());
            continue;
        }
        let item=c.equipment.iter().find(|i|i.id==iid).ok_or("catalogue_kit_item_missing")?;
        let rank=|s:&str|match s.trim_end_matches('+') {"D"=>1,"C"=>2,"B"=>3,"A"=>4,"S"=>5,_=>0};
        if item.equip_condition.is_some()||rank(&item.rank)>rank(selected.weapon_ranks.get(&kind).ok_or("catalogue_rank_missing")?) {return Err("catalogue_kit_incompatible");}
        mask|=1u32<<kind;kit.push(iid.to_owned());
    }
    if kit.is_empty()||mask&!(1<<7)==0{return Err("catalogue_no_attack_kit");}
    kit.push("IID_傷薬".into());
    if kit.len()>8{return Err("catalogue_kit_too_large");}
    let result=RecruitPlan{catalogue_version:c.catalogue_version,receipt_index:index,pid:pid.into(),base_class:base.id.clone(),
        promoted_class:promoted.map(|j|j.id.clone()),class:selected.id.clone(),effective_level:effective,
        displayed_level:displayed,internal_level:internal,selected_weapon_mask:mask,kit};
    if guest_level.is_some(){result.validate_guest()?;}else{result.validate()?;}Ok(result)
}
/// Pure pinned-plan authority candidate. Persistence must commit this candidate
/// before native mutation.
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PinnedPlans {pub binding:String,pub entries:BTreeMap<u64,RecruitPlan>}
impl PinnedPlans {
    pub fn validate(&self)->Result<()> {
        if self.binding.is_empty()||self.binding.len()>2048||self.binding.chars().any(char::is_control)||self.entries.len()>crate::MAX_RECEIPTS{return Err("catalogue_plan_binding_invalid");}
        for (index,plan) in &self.entries {if *index!=plan.receipt_index{return Err("catalogue_plan_receipt_conflict");}plan.validate()?;}
        Ok(())
    }
    pub fn pin(&mut self,binding:&str,candidate:RecruitPlan)->Result<RecruitPlan> {
        self.validate()?;candidate.validate()?;
        if self.binding!=binding{return Err("catalogue_plan_binding_mismatch");}
        if candidate.catalogue_version!=2{return Err("catalogue_plan_version_unsupported");}
        if let Some(old)=self.entries.get(&candidate.receipt_index) {
            if old.pid!=candidate.pid{return Err("catalogue_plan_receipt_conflict");}
            return Ok(old.clone());
        }
        self.entries.insert(candidate.receipt_index,candidate.clone());Ok(candidate)
    }
}
pub fn checked_resource_add(current:u32,amount:u32,cap:u32)->Result<u32> {
    if amount==0{return Err("catalogue_resource_quantity_invalid");}
    current.checked_add(amount).filter(|total|*total<=cap).ok_or("catalogue_resource_cap_deferred")
}
#[derive(Clone,Debug,Default,Serialize,Deserialize)]
pub struct RegionalReceipts {receipts:BTreeMap<u64,String>}
impl RegionalReceipts {
    pub fn receive(&mut self,index:u64,region:&str)->Result<bool> {
        if !catalogue().regional_keys.iter().any(|k|k.id==region){return Err("catalogue_region_unknown");}
        if let Some(old)=self.receipts.get(&index){return if old==region {Ok(false)}else{Err("catalogue_key_receipt_conflict")};}
        self.receipts.insert(index,region.into());Ok(true)
    }
    pub fn mission_unlocked(&self,mission:u8)->bool {
        if (1..=3).contains(&mission){return true;}
        for key in &catalogue().regional_keys {
            let count=self.receipts.values().filter(|r|*r==&key.id).count().min(key.copies as usize);
            if key.groups[..count].iter().flatten().any(|m|*m==mission){return true;}
        }false // Chapter 26 is governed by the selected goal, not these keys.
    }
}

/// A bit per playable catalogue row, in the order covered by the seed contract.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all="snake_case")]
pub enum Eligibility {
    #[default]
    Native,
    Unrestricted,
    Restricted(u8),
}

fn reclass_pool() -> impl Iterator<Item=&'static Class> {
    catalogue().classes.iter().chain(&catalogue().dlc_personal_classes)
}

fn same_promotion_family(a: &Class, b: &Class) -> bool {
    a.id == b.id || (!a.promotions.is_empty() && a.promotions.len() == b.promotions.len()
        && a.promotions.iter().all(|id| b.promotions.contains(id)))
}

fn restricted_bases(seed: &str, pid: &str, seeded: &str, mut bases: Vec<&'static Class>,
                    extras: u8) -> Result<Vec<&'static Class>> {
    let index = bases.iter().position(|job| job.id == seeded).ok_or("seeded base outside eligibility pool")?;
    let seeded = bases.remove(index);
    let draws = usize::from(extras).min(bases.len());
    let mut selected = vec![seeded];
    // Keep catalog order for seeded draws. Standalone classes each form their own family.
    let mut families: Vec<Vec<&Class>> = Vec::new();
    for &job in &bases {
        if same_promotion_family(job, seeded) { continue; }
        if let Some(family) = families.iter_mut().find(|family| same_promotion_family(family[0], job)) {
            family.push(job);
        } else {
            families.push(vec![job]);
        }
    }
    let distinct = draws.min(families.len());
    for draw in 0..distinct {
        let index = stable_choice(seed, pid, &format!("extra-base-v1-{draw}"), families.len())?;
        let variants = families.remove(index);
        let variant = stable_choice(seed, pid, &format!("family-weapon-v1-{draw}"), variants.len())?;
        selected.push(variants[variant]);
    }
    if draws > distinct {
        bases.retain(|job| !selected.iter().any(|picked| picked.id == job.id));
        for draw in distinct..draws {
            let index = stable_choice(seed, pid, &format!("extra-variant-v1-{draw}"), bases.len())?;
            selected.push(bases.remove(index));
        }
    }
    Ok(selected)
}

pub fn reclass_bit(id: &str) -> Option<u64> {
    static BITS: OnceLock<BTreeMap<String,u64>> = OnceLock::new();
    BITS.get_or_init(|| reclass_pool().enumerate().map(|(i,j)| {
        (j.id.clone(), 1u64.checked_shl(i as u32).expect("class eligibility mask overflow"))
    }).collect()).get(id).copied()
}

impl Eligibility {
    pub fn is_native(&self) -> bool { *self == Self::Native }

    pub fn mask(self, seed: &str, pid: &str, base: &str, gender: u8, dlc: bool) -> Result<Option<u64>> {
        if self.is_native() { return Ok(None); }
        if !matches!(gender, 1 | 2) { return Err("invalid class eligibility gender"); }
        let mut bases = Vec::new();
        for job in reclass_pool().filter(|j| j.tier == 0) {
            if job.flags & (if gender == 1 {4} else {16}) != 0 { continue; }
            if unique_classes().get(&job.id).is_some_and(|g| *g != gender) { continue; }
            if catalogue().dlc_personal_classes.iter().any(|j| j.id == job.id) {
                if !dlc || !catalogue().dlc_characters.iter().any(|p| p.gender == gender && p.native_class == job.id) { continue; }
            }
            bases.push(job);
        }
        let selected = match self {
            Self::Restricted(n) => restricted_bases(seed, pid, base, bases, n)?,
            Self::Unrestricted => bases,
            Self::Native => unreachable!(),
        };
        let mut mask=0;
        for job in selected {
            for id in std::iter::once(&job.id).chain(&job.promotions) {
                mask |= reclass_bit(id).ok_or("unknown eligible class")?;
            }
        }
        Ok(Some(mask))
    }
}
