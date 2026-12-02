//! Resolved slot options and save binding identity.
use crate::{catalogue::{self, ClassOptions}, run::{Reward, Result, SeedExclusion}};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StartingPartner {
    pub slot: u32,
    pub name: String,
    pub job: String,
    pub weapons: Vec<String>,
    #[serde(default, skip_serializing_if = "crate::hair::HairColors::is_empty")]
    pub hair: crate::hair::HairColors,
}

#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Contract {
    #[serde(default, skip_serializing_if = "catalogue::Eligibility::is_native")]
    pub class_change_eligibility: catalogue::Eligibility,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar_classes: Option<[String;2]>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub engagelink_partners: Vec<StartingPartner>,
    #[serde(default, skip_serializing_if = "crate::hair::HairColors::is_empty")]
    pub alear_hair: crate::hair::HairColors,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub death_link: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fabrication_backfill: bool,
    pub contract_version:u8,pub catalogue_version:u8,pub catalogue_sha256:String,
    pub scope:String,pub class_seed:String,pub class_options:ClassOptions,pub stat_policy:String,
    pub starting_characters:Vec<String>,pub starting_emblems:Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub randomize_dlc_classes: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub randomize_personal_skills: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal: Option<crate::goal::Goal>,
}
impl Contract {
    pub fn is_release_contract(&self)->bool {
        self.contract_version==crate::contract_digest::VERSION && crate::contract_digest::supported_scope(&self.scope)
    }
    pub fn current(class_seed:&str,class_options:ClassOptions)->Result<Self>{
        let selection=crate::start_policy::generate(class_seed,class_options)?;
        Ok(Self{class_change_eligibility:Default::default(),avatar_classes:None,fabrication_backfill:false,death_link:false,engagelink_partners:Vec::new(),alear_hair:Default::default(),contract_version:crate::contract_digest::VERSION,catalogue_version:2,
            catalogue_sha256:crate::contract_digest::current(),scope:"campaign".into(),class_seed:class_seed.into(),
            class_options,stat_policy:"personal-class-rounded-v1".into(),
            starting_characters:selection.characters.into_iter().map(|p|p.pid).collect(),starting_emblems:selection.emblems,
            randomize_dlc_classes:false,
            randomize_personal_skills:false,
            goal:Some(crate::goal::Goal::StoryClears{required:20})})
    }
    pub fn fell_xenologue(&self)->bool {self.is_release_contract()&&self.scope.starts_with("campaign-xenologue")}
    pub fn supports_xenologue(&self,mission:u8)->bool {self.fell_xenologue()&&crate::dlc_routes::is_xenologue(mission)}
    pub fn divine_paralogues(&self)->bool {self.is_release_contract()&&self.scope.contains("-divine")}
    pub fn shopsanity(&self)->bool {self.is_release_contract()&&self.scope.ends_with("-shopsanity")}
    pub fn victory_chapter(&self) -> Option<u8> {
        self.goal.and_then(crate::goal::Goal::cutoff)
    }
    pub fn locations(&self)->Vec<crate::Location>{crate::locations::locations(self)}
    pub fn supports_emblem(&self,id:&str)->bool {
        catalogue::emblem_identity(id).is_some_and(|e| e.id == id && match e.adapter.as_str() {
            "god-pool" => true,
            "linked-pending" => self.is_release_contract(),
            "dlc-god-pool" => self.divine_paralogues(),
            _ => false,
        })
    }
    pub fn reward(&self,code:i64)->Result<Reward>{
        if !self.is_release_contract() { return Err("campaign_version_unsupported"); }
        if code == crate::capabilities::ENGAGELINK_RING {
            return if self.engagelink_partners.is_empty() { Err("campaign_engagelink_disabled") }
                   else { Ok(Reward::EngageLinkRing) };
        }
        if let Some(person) = catalogue::catalogue().dlc_characters.iter().find(|p| p.code == Some(code)) {
            return if self.fell_xenologue() {
                Ok(Reward::Character { id: person.id.clone() })
            } else { Err("campaign_xenologue_recruit_disabled") };
        }
        if let Some((emblem, _)) = crate::dlc_routes::bracelets().iter().find(|(emblem, _)| emblem.code == code) {
            return if self.divine_paralogues() { Ok(Reward::Emblem { id: emblem.id.clone() }) }
                   else { Err("campaign_divine_bracelet_disabled") };
        }
        crate::reward_policy::reward(code)
    }
    pub(crate) fn receipt_rejection(&self, code: i64) -> Result<Option<SeedExclusion>> {
        match self.reward(code) {
            Ok(_) => Ok(None),
            Err("campaign_xenologue_recruit_disabled") => Ok(Some(SeedExclusion::FellXenologue)),
            Err("campaign_divine_bracelet_disabled") => Ok(Some(SeedExclusion::DivineParalogues)),
            Err("campaign_engagelink_disabled") => Ok(Some(SeedExclusion::EngageLink)),
            Err(error) => Err(error),
        }
    }
    pub fn validate(&self)->Result<()> {
        if !self.is_release_contract() || self.catalogue_sha256 != crate::contract_digest::current()
            || self.catalogue_version!=2 || self.stat_policy!="personal-class-rounded-v1"
            {
            return Err("campaign_version_unsupported");
        }
        let c=catalogue::catalogue();
        if !self.alear_hair.valid() { return Err("campaign_alear_hair_invalid"); }
        let mut peers = BTreeSet::new();
        for partner in &self.engagelink_partners {
            if partner.slot == 0 || !peers.insert(partner.slot) || partner.name.is_empty() || !partner.hair.valid()
                || partner.name.chars().any(char::is_control)
                || !c.classes.iter().any(|job| job.tier == 0 && job.id == partner.job)
                || partner.weapons.len() > c.starter_items.len()
                || partner.weapons.iter().any(|iid| !c.starter_items.values().any(|item| item == iid)) {
                return Err("campaign_engagelink_partner_invalid");
            }
        }
        if self.class_options.include_uniques && !self.class_options.randomize_characters {
            return Err("campaign_unique_class_option_invalid");
        }
        self.goal.ok_or("campaign_goal_contract_invalid")?.validate()?;
        if self.randomize_dlc_classes && !self.class_options.randomize_characters {
            return Err("campaign_dlc_class_option_invalid");
        }
        if self.class_seed.is_empty()||self.class_seed.len()>256||self.class_seed.chars().any(char::is_control){return Err("campaign_class_seed_invalid");}
        let chars=self.starting_characters.iter().collect::<BTreeSet<_>>();
        let emblems=self.starting_emblems.iter().collect::<BTreeSet<_>>();
        if chars.len()!=self.starting_characters.len()||emblems.len()!=self.starting_emblems.len()
            ||!chars.iter().any(|id|c.characters.iter().any(|p|p.code.is_none()&&&p.id==*id))
            ||chars.iter().any(|id|!c.characters.iter().any(|p|&p.id==*id))
            ||emblems.iter().any(|id|!self.supports_emblem(id)) {return Err("campaign_start_contract_invalid");}
        let selection=crate::start_policy::cached(&self.class_seed,self.class_options)?;
        if let Some(classes)=&self.avatar_classes {
            for (index,base) in classes.iter().enumerate(){
                let mut plans=selection.characters.clone();
                plans[0]=catalogue::avatar_start(&self.class_seed,self.class_options,index as u8+1,base)?;
                if !crate::start_policy::viable(&plans) || (self.class_options.include_uniques && catalogue::is_unique_line(base) && plans[1..].iter().any(|p|catalogue::is_unique_line(&p.base_class))){
                    return Err("avatar_class_party_conflict");
                }
            }
        }
        if self.starting_characters!=selection.characters.iter().map(|p|p.pid.clone()).collect::<Vec<_>>()||self.starting_emblems!=selection.emblems{return Err("campaign_production_starters_conflict");}
        Ok(())
    }
}
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Binding {pub seed:String,pub team:u32,pub slot:u32,pub contract:Contract}
pub fn binding_digest(key:&str)->String {format!("{:x}",Sha256::digest(key.as_bytes()))}
impl Binding {
    pub fn validate(&self)->Result<()> {
        if self.seed.is_empty()||self.seed.len()>128||self.seed.chars().any(char::is_control)||self.slot==0 {return Err("campaign_identity_invalid");}
        if self.contract.engagelink_partners.iter().any(|p| p.slot == self.slot) {return Err("campaign_engagelink_self_partner");}
        self.contract.validate()
    }
    pub fn key(&self)->String {serde_json::to_string(self).expect("typed campaign binding")}
    pub fn id(&self)->String {binding_digest(&self.key())}
}
