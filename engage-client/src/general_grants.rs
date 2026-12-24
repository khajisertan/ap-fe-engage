//! General native receipt adapter. SDK work stays on the game thread.

mod native {
    use engage::app::{
        bitfield32::IBitField32,capabilitybase_1::ICapabilityBase_1Methods,
        gameuserdata::{GameUserData,IGameUserDataMethods},gamevariable::{GameVariable,IGameVariableMethods},
        goddata::{GodData,IGodDataMethods},godpool::GodPool,godunit::{GodUnit,IGodUnitMethods},itemdata::{ItemData,IItemDataMethods},jobdata::{JobData,IJobDataMethods},
        persondata::{PersonData,IPersonDataMethods},singletonclass_1::ISingletonClass_1Methods,
        skilldata::{SkillData,ISkillDataMethods},
        structdata_1::{StructData_1,IStructData_1Methods},transporter::{Transporter,ITransporter_Data},
        unit::{Unit,IUnit,IUnitMethods,Unit_Status},unititem::{IUnitItem,IUnitItemMethods},unitpool::UnitPool,unitutil::UnitUtil};
    use engage_ap_campaign_core::{catalogue::{catalogue,RecruitPlan},run::{self,Reward,Run},recruit_stats};
    use engage_ap_runtime::{general_store::{Store,PreparedReceipt},general_delivery::{self,Backend,SaveState},campaign as network,worker};
    use engage_ap_campaign_core::reward_policy::is_class_change_seal;
    use serde_json::json;
    use std::{collections::BTreeMap,sync::{Mutex,atomic::{AtomicBool,Ordering}}};
    use unity::{Cast,ClassIdentity,IlNull,SystemObject};
    const KEY:&str="G_APCampaignLedger";
    static DELIVERY_UNCERTAIN: AtomicBool = AtomicBool::new(false);
    pub fn delivery_save_blocked() -> bool {
        DELIVERY_UNCERTAIN.load(Ordering::Relaxed) && super::blocks_missions()
    }
    static ARMED:AtomicBool=AtomicBool::new(false);
    static STORE:Mutex<Option<Store>>=Mutex::new(None);
    fn owned_emblem(id:&str)->Result<Option<GodUnit>,String>{
        let row=engage_ap_campaign_core::catalogue::emblem_identity(id).ok_or("unknown Emblem identity")?;
        let mut found:Option<GodUnit>=None;
        for form in &row.forms {
            let g=GodPool::try_get(form.as_str(),false);if g.is_null(){continue;}
            let identity=g.get_gid();let actual=g.get_actual_gid();
            if identity.is_null()||actual.is_null()||engage_ap_campaign_core::catalogue::emblem_identity(&identity.to_string()).map(|r|r.id.as_str())!=Some(row.id.as_str())||!row.forms.contains(&actual.to_string()){return Err("native Emblem identity/form differs from catalogue".into());}
            if found.is_some_and(|other|other.as_instance().as_ptr()!=g.as_instance().as_ptr()){return Err("duplicate native objects for one Emblem identity".into());}
            found=Some(g);
        }Ok(found)
    }
    fn linked_person(id:&str)->Result<Option<Unit>,String>{
        let row=engage_ap_campaign_core::catalogue::emblem_identity(id).ok_or("unknown Emblem")?;
        let Some(pid)=row.linked_person.as_deref() else{return Ok(None)};
        let u=*roster()?.get(pid).ok_or("linked Emblem requires its owned actor")?;
        let data=StructData_1::<GodData>::try_get(id.into());let link=u.get_person().get_link_god();let derived=GodData::try_get_link(u.get_person());
        if data.is_null()||link.is_null()||derived.is_null()||data.get_link().is_null()||data.get_link().to_string()!=pid||link.as_instance().as_ptr()!=data.as_instance().as_ptr()||derived.as_instance().as_ptr()!=data.as_instance().as_ptr(){return Err("linked Emblem metadata unavailable".into());}
        Ok(Some(u))
    }
    fn describe_god(g:GodUnit)->serde_json::Value{
        let parent=g.get_parent();
        json!({"identity":g.get_gid().to_string(),"actual":g.get_actual_gid().to_string(),
            "parent":if parent.is_null(){None}else{Some(parent.get_person().get_pid().to_string())},
            "has_bond_holder":!g.get_god_bonds().is_null()})
    }
    fn gods()->Result<Vec<serde_json::Value>,String>{
        let mut out=Vec::new();for row in catalogue().emblems.iter().filter(|g|g.adapter=="god-pool")
            .chain(engage_ap_campaign_core::dlc_routes::bracelets().iter().map(|(g, _)| g)) {
            if let Some(g)=owned_emblem(&row.id)?{out.push(json!({"id":row.id,"god":describe_god(g)}));}
        }Ok(out)
    }
    fn roster()->Result<BTreeMap<String,Unit>,String> {
        // This is the receipt ownership roster. A confirmed Classic death stays
        // here so verification and receipt replay use the original actor.
        use engage::app::{force::Force_Type, gamemode::GameMode};
        let pool=UnitPool::s_units();if pool.is_null(){return Err("unit pool unavailable".into());}
        let user=GameUserData::get_instance();
        let classic=!user.is_null() && user.get_game_mode()==GameMode::classic();
        let mut out=BTreeMap::new();
        for u in pool.iter().filter(|u|!u.is_null()) {
            let p=u.get_person();if p.is_null()||p.get_pid().is_null(){continue;}
            let id=p.get_pid().to_string();
            let force=u.get_force_type();
            if engage_ap_campaign_core::guests::fabrication_identity(&id) && u.check_status(Unit_Status::dispos_guset()) {
                continue;
            }
            let casualty=classic && force==Force_Type::dead() && u.is_dead()
                && !u.check_status(Unit_Status::dispos_guset())
                && catalogue().playable().any(|p|p.id==id);
            if matches!(force.value,0|3) || casualty {
                if out.insert(id,u).is_some(){return Err("duplicate owned actor".into());}
            } else if catalogue().playable().any(|p|p.id==id)&&force!=Force_Type::empty() {
                return Err("canonical actor outside owned/free forces".into());
            }
        }Ok(out)
    }
    fn job(id:&str)->JobData {StructData_1::<JobData>::try_get(id.into())}
    fn stats(p:&RecruitPlan)->Result<[i32;11],String> {stats_for(p,false)}
    fn stats_for(p:&RecruitPlan,guest:bool)->Result<[i32;11],String> {
        let person=StructData_1::<PersonData>::try_get(p.pid.as_str().into());
        let low=job(&p.base_class);let high=job(&p.class);
        if person.is_null()||low.is_null()||high.is_null(){return Err("missing recruit metadata".into());}
        let offset=person.get_capability_offset();let growth=person.get_grow();
        let bg=low.get_diff_grow();let hg=high.get_diff_grow();
        if offset.is_null()||growth.is_null()||bg.is_null()||hg.is_null(){return Err("missing recruit growth data".into());}
        let mut o=[0;11];let mut g=[0;11];let mut b=[0;11];let mut h=[0;11];
        for i in 0..11 {o[i]=offset.get(i as i32) as i32;g[i]=growth.get(i as i32) as i32;b[i]=bg.get(i as i32) as i32;h[i]=hg.get(i as i32) as i32;}
        let desired=if guest{recruit_stats::guest_capabilities(p,o,g,b,h)}else{recruit_stats::capabilities(p,o,g,b,h)}.map_err(str::to_owned)?;
        let total=p.effective_level as i32-1;let low=engage_ap_campaign_core::recruit_stats::base_growth_steps(p.internal_level,total);let high=total-low;
        for i in 0..11 {
            let percent=g[i]*total+b[i]*low+h[i]*high;
            let native=(o[i]+UnitUtil::get_round_grow(percent)).clamp(if i==0 {1}else{0},127);
            if desired[i]!=native {return Err("native growth rounding differs from host policy".into());}
        }
        worker::log("ph06_growth_inputs",json!({"receipt_index":p.receipt_index,"pid":p.pid,"offset":o,"personal":g,"base_growth":b,"promoted_growth":h,"expected":desired}));
        Ok(desired)
    }
    fn describe(u:Unit)->serde_json::Value {
        let items=(0..8).filter_map(|i|{let item=u.get_item(i);if item.is_null()||item.m_index()==0||item.m_item().is_null(){None}else{Some(item.m_item().get_iid().to_string())}}).collect::<Vec<_>>();
        json!({"pid":u.get_person().get_pid().to_string(),"jid":u.get_job().get_jid().to_string(),
            "level":u.get_level(),"internal":u.get_internal_level(),"hp":u.get_hp(),"exp":u.get_exp(),
            "base":(0..11).map(|i|u.get_base_capability().get(i) as i32).collect::<Vec<_>>(),
            "capabilities":(0..11).map(|i|u.get_capability(i,false)).collect::<Vec<_>>(),
            "learned_class_skill":if u.get_learned_job_skill().is_null(){None}else{Some(u.get_learned_job_skill().get_sid().to_string())},
            "selected":u.m_selected_weapon_mask().m_value(),"aptitude":u.m_aptitude().m_value(),"items":items})
    }
    fn recruit_origin(u:Unit)->serde_json::Value{
        let person=u.get_person();let job=u.get_job();
        json!({"index":u.get_index(),"force":u.get_force_type().value,"guest":u.check_status(Unit_Status::dispos_guset()),
            "sp":u.get_skill_point(),"person_sp":if person.is_null(){None}else{Some(person.get_skill_point())},"exp":u.get_exp(),"level":u.get_level(),
            "class":if job.is_null(){None}else{Some(job.get_jid().to_string())},
            "items":(0..8).filter_map(|slot|{let i=u.get_item(slot);if i.is_null()||i.m_index()==0||i.m_item().is_null(){None}else{Some(json!({"slot":slot,"iid":i.m_item().get_iid().to_string(),"uses":i.m_endurance()}))}}).collect::<Vec<_>>()})
    }
    fn recruit(p:&RecruitPlan)->Result<Unit,String> {
        stats(p)?;
        let pool=UnitPool::s_units();if pool.is_null(){return Err("recruit origin pool unavailable".into());}
        let prior=pool.iter().filter(|u|!u.is_null()&&!u.get_person().is_null()&&!u.get_person().get_pid().is_null()&&u.get_person().get_pid().to_string()==p.pid).map(recruit_origin).collect::<Vec<_>>();
        worker::log("ph06_recruit_origin_before",json!({"pid":p.pid,"receipt_index":p.receipt_index,"prior":prior}));
        let u=UnitUtil::join_unit(p.pid.as_str());
        if u.is_null()||!roster()?.contains_key(&p.pid){return Err("native recruitment failed".into());}
        worker::log("ph06_recruit_origin_joined",json!({"pid":p.pid,"receipt_index":p.receipt_index,"unit":recruit_origin(u)}));
        if u.check_status(Unit_Status::dispos_guset()){return Err("permanent recruit retained temporary guest status; recovery required".into());}
        configure_pristine_recruit(u,p)?;
        worker::log("ph06_recruit_origin_verified",json!({"pid":p.pid,"receipt_index":p.receipt_index,"unit":recruit_origin(u)}));Ok(u)
    }
    fn configure_pristine_recruit(u:Unit,p:&RecruitPlan)->Result<(),String>{
        configure_pristine_actor(u,p,false)
    }

    
    pub fn configure_guest_probe(u:Unit,p:&RecruitPlan)->Result<(),String>{
        if u.get_force_type().value!=7||u.get_person().is_null()||u.get_person().get_pid().to_string()!=p.pid||crate::ownership::owns_character(&p.pid){return Err("Guest probe refuses an existing owned actor".into());}
        configure_pristine_actor(u,p,true)
    }
    fn configure_pristine_actor(u:Unit,p:&RecruitPlan,guest:bool)->Result<(),String>{
        let desired=stats_for(p,guest)?;
        configure_pristine_actor_with_stats(u,p,guest,desired)
    }

    fn configure_pristine_actor_with_stats(u:Unit,p:&RecruitPlan,guest:bool,desired:[i32;11])->Result<(),String>{
        if u.m_selected_weapon_mask().is_null()||u.m_original_aptitude().is_null()||u.m_aptitude().is_null()||u.get_base_capability().is_null(){return Err("new recruit missing capability storage; recovery required".into());}
        let innate_aptitude = u.m_original_aptitude().m_value();
        // Some PersonData rows (e.g. Kagetsu) seed equipment in JoinUnit. Replace
        // only an exact authored kit, only inside this new-actor branch. Never
        // move it to convoy or touch any already-owned actor's inventory.
        let authored=u.get_person().get_items();
        let authored=if authored.is_null(){Vec::new()}else{authored.iter().filter(|id|!id.is_null()).map(|id|id.to_string()).filter(|id|!id.is_empty()).collect::<Vec<_>>()};
        let initial=(0..8).filter_map(|i|{let item=u.get_item(i);if item.is_null()||item.m_index()==0||item.m_item().is_null()||item.m_item().get_iid().to_string()=="IID_エンゲージ枠"{None}else{Some(item)}}).collect::<Vec<_>>();
        let actual=initial.iter().map(|i|i.m_item().get_iid().to_string()).collect::<Vec<_>>();
        worker::log("ph06_initial_inventory",json!({"pid":p.pid,"actual":actual,"authored":authored}));
        if !(guest&&actual.is_empty()){recruit_stats::validate_authored_inventory(&actual,&authored).map_err(str::to_owned)?;}
        for item in initial {item.dispose();}
        u.item_close_up();
        for i in 0..8 {let item=u.get_item(i);if !item.is_null()&&item.m_index()!=0&&!item.m_item().is_null()&&item.m_item().get_iid().to_string()!="IID_エンゲージ枠" {return Err("authored recruit kit removal unverified".into());}}
        u.set_job(job(&p.class));u.set_level(p.displayed_level as i32);u.set_internal_level(p.internal_level as i32);u.set_exp(0);
        // Recompute only this newly created actor's class skill. A high-level
        // native identity must not carry its original class's learned skill into
        // a randomized class, or miss a skill earned at the joining level.
        u.set_learned_job_skill(SkillData::null());u.learn_job_skill();
        let learning=u.get_job().get_learning_skill();
        let expected_skill=if p.displayed_level as i32>=u.get_job().get_learn_job_skill_level()&&!learning.is_null()&&!learning.to_string().is_empty(){Some(learning.to_string())}else{None};
        let actual_skill=if u.get_learned_job_skill().is_null(){None}else{Some(u.get_learned_job_skill().get_sid().to_string())};
        if expected_skill!=actual_skill{return Err("new recruit class-skill readback failed".into());}
        let class=engage_ap_campaign_core::catalogue::class(&p.class).map_err(str::to_owned)?;
        let choices=class.weapons.iter().filter(|(_,v)|**v>1).fold(0u32,|m,(k,_)|m|(1<<k));
        u.m_selected_weapon_mask().set_m_value((p.selected_weapon_mask&choices) as i32);
        // Minimum class proficiencies on this NEW actor only; retain innate ones.
        let apt=innate_aptitude|p.selected_weapon_mask as i32;
        u.m_original_aptitude().set_m_value(apt);u.m_aptitude().set_m_value(apt);u.update_weapon_mask();
        // SetJob only replaces the job pointer. Rebuild the native skill mask
        // before auto-equip checks conditions such as Can Equip Blasts.
        u.update_state();
        for (i,value) in desired.iter().enumerate(){u.set_base_capability(i as i32,*value);}
        u.set_hp(u.get_capability(0,true));
        for iid in &p.kit {
            let slot=u.item_add(iid.as_str());if !(0..8).contains(&slot){return Err("recruit kit grant failed".into());}
            let item=u.get_item(slot);if item.is_null()||item.m_item().is_null()||item.m_item().get_iid().to_string()!=*iid{return Err("recruit kit readback failed".into());}
        }
        if !u.item_equip(){
            use engage_ap_campaign_core::catalogue::BLAST_EQUIP_SKILL;
            worker::log("ph06_recruit_equip_failed",json!({
                "receipt_index":p.receipt_index,"pid":p.pid,"job":p.class,"kit":p.kit,
                "weapon_mask":u.get_weapon_mask().m_value(),
                "can_equip_blasts":u.has_skill_2(BLAST_EQUIP_SKILL),
            }));
            return Err("recruit weapon cannot equip".into());
        }
        let equipped=u.get_item_equipped();
        if equipped.is_null()||equipped.m_item().is_null()||equipped.m_item().get_iid().to_string()!=p.kit[0]{return Err("recruit equipped weapon differs".into());}
        if u.get_job().get_jid().to_string()!=p.class||u.get_level()!=p.displayed_level as i32||u.get_internal_level()!=p.internal_level as i32
            ||u.m_selected_weapon_mask().m_value()!=(p.selected_weapon_mask&choices) as i32
            ||(0..11).any(|i|u.get_base_capability().get(i as i32) as i32!=desired[i]) {return Err("recruit class/level/stats readback failed".into());}
        worker::log("ph06_recruit_verified",json!({"plan":p,"unit":describe(u)}));Ok(())
    }
    fn resource(user:GameUserData,id:&str)->Result<(i32,i32),String> {
        let cap=engage_ap_campaign_core::resources::cap_200(id).map_err(str::to_owned)? as i32;
        Ok((match id {"gold"=>user.get_gold(),"bond_fragments"=>user.get_piece_of_bond(),"iron"=>user.get_refine_iron(),"steel"=>user.get_refine_steel(),"silver"=>user.get_refine_silver(),_=>return Err("unknown resource".into())},cap))
    }
    fn resource_next(user:GameUserData,id:&str,quantity:u32)->Result<i32,String> {
        let (before,cap)=resource(user,id)?;
        if before<0||cap<=0{return Err("invalid native resource bounds".into());}
        engage_ap_campaign_core::catalogue::checked_resource_add(before as u32,quantity,cap as u32).map(|v|v as i32).map_err(str::to_owned)
    }
    fn seal_target(data:ItemData,quantity:u32)->Result<i32,String>{
        let balance=data.get_inventory();
        let cap=data.get_max_inventory();
        if balance<0 || balance>cap { return Err("invalid native seal balance".into()); }
        let quantity=i32::try_from(quantity).map_err(|_|"invalid seal quantity")?;
        if quantity>cap-balance { return Err("campaign_capacity_deferred".into()); }
        Ok(balance+quantity)
    }
    fn preflight_cache(p:&engage_ap_campaign_core::reward_policy::CachePlan)->Result<(),String>{
        let user=GameUserData::get_instance();let mut balances=BTreeMap::new();
        for (id,_) in &p.resources {
            let (current,cap)=resource(user,id)?;
            if current<0||current>cap{return Err("invalid native resource bounds".into());}
            balances.insert(id.clone(),current as u32);
        }
        for (id,n) in &p.equipment {
            let data=StructData_1::<ItemData>::try_get(id.as_str().into());
            if data.is_null(){return Err("cache item metadata unavailable".into());}
            if is_class_change_seal(id){seal_target(data,*n)?;}
        }
        let free=if p.convoy_slots()==0{0}else{
            if Transporter::class().raw().static_fields.is_null()||Transporter::s_data().is_null(){return Err("convoy unavailable".into());}
            let capacity=Transporter::s_data().len() as i64;let count=Transporter::get_count() as i64;
            if capacity!=999||count<0||count>capacity{return Err("unexpected native convoy layout".into());}
            (capacity-count) as u32
        };
        p.check_capacity(&balances,free).map_err(str::to_owned)
    }
    fn add_resource(id:&str,quantity:u32,binding:&str)->Result<(),String>{
        let user=GameUserData::get_instance();let next=resource_next(user,id,quantity)?;
        let before=resource(user,id)?.0 as u32;
        engage_ap_campaign_core::recovery::balance(before,next as u32,|value|{
            if let Some(value)=value {
                #[cfg(feature="completion-loot-fixture")]
                crate::completion_loot_fixture::hit(crate::completion_loot_policy::Point::ResourceSet,binding,0)?;
                let value=value as i32;match id {
                "gold"=>user.set_gold(value),"bond_fragments"=>user.set_piece_of_bond(value),
                "iron"=>user.set_refine_iron(value),"steel"=>user.set_refine_steel(value),
                "silver"=>user.set_refine_silver(value),_=>return Err("unknown resource".to_owned())
            }}
            u32::try_from(resource(user,id)?.0).map_err(|_|"invalid native resource balance".to_owned())
        },"resource readback failed".to_owned())
    }
    fn add_equipment(id:&str,quantity:u32)->Result<(i32,i32),String>{
        let data=StructData_1::<ItemData>::try_get(id.into());
        if data.is_null(){return Err("grant item metadata unavailable".into());}
        if is_class_change_seal(id){
            let target=seal_target(data,quantity)?;
            data.add_inventory(quantity as i32);
            let after=data.get_inventory();
            if after!=target{return Err("native seal grant unverified".into());}
            worker::log("seal_grant_verified",json!({"id":id,"quantity":quantity,"after":after}));
            return Ok((target-quantity as i32,after));
        }
        let before=Transporter::get_item_count(data);
        for _ in 0..quantity{
            let index=Transporter::add_2(data);if !(0..999).contains(&index){return Err("convoy grant failed; recovery required".into());}
            let entry=Transporter::get(index);if entry.is_null(){return Err("cache convoy entry unavailable".into());}
            let item=entry.m_unit_item();
            if item.is_null()||item.m_item().is_null()||item.m_item().get_iid().to_string()!=id||item.get_endurance()!=data.get_endurance() as i32{return Err("cache item identity/full-uses readback failed".into());}
        }
        let after=Transporter::get_item_count(data);
        if after!=before+quantity as i32{return Err("convoy grant unverified".into());}Ok((before,after))
    }
    /// AP removes only the four reviewed personal equip conditions. Class type
    /// and rank checks remain native. Applied after contract validation, also on load.
    // Keep only rows this client actually cleared. A mod can supply an empty
    // condition of its own or replace a row before the next save loads.
    struct PersonalWeaponEdit {
        code: i64,
        address: usize,
        original: String,
    }
    const WEAPONS_PENDING: &str = "AP personal weapon setup is pending";
    static PERSONAL_EDITS: Mutex<Result<Vec<PersonalWeaponEdit>, &'static str>> =
        Mutex::new(Err(WEAPONS_PENDING));

    fn personal_weapons_ready(state: &Result<Vec<PersonalWeaponEdit>, &'static str>) -> Result<(), String> {
        state.as_ref().map(|_| ()).map_err(|message| message.to_string())
    }

    pub fn restore_personal_weapons() {
        let mut owned = PERSONAL_EDITS.lock().unwrap();
        if let Ok(edits) = std::mem::replace(&mut *owned, Err(WEAPONS_PENDING)) {
            restore_weapon_edits(edits);
        }
    }

    fn restore_weapon_edits(edits: Vec<PersonalWeaponEdit>) {
        let mut restored = Vec::new();
        for edit in edits {
            let row = catalogue().equipment.iter().find(|r| r.code == edit.code).unwrap();
            let data = StructData_1::<ItemData>::try_get(row.id.as_str().into());
            if data.is_null() || data.as_instance().as_ptr() as usize != edit.address {
                continue;
            }
            let condition = data.get_equip_condition();
            if condition.is_null() || condition.to_string().is_empty() {
                data.set_equip_condition(edit.original.as_str());
                restored.push(&row.id);
            }
        }
        worker::log("personal_weapon_restore_readback", json!({"restored": restored}));
    }

    fn personal_weapons() -> Result<(), String> {
        let mut owned = PERSONAL_EDITS.lock().unwrap();
        if owned.is_err() {
            *owned = apply_personal_weapons();
        }
        personal_weapons_ready(&owned)
    }

    fn apply_personal_weapons() -> Result<Vec<PersonalWeaponEdit>, &'static str> {
        let mut edits = Vec::new();
        for code in [6300203, 6301015, 6301080, 6301100] {
            let row = catalogue().equipment.iter().find(|r| r.code == code).unwrap();
            let data = StructData_1::<ItemData>::try_get(row.id.as_str().into());
            if data.is_null() { return Err("personal weapon metadata unavailable"); }
            let condition = data.get_equip_condition();
            if condition.is_null() { continue; }
            let original = condition.to_string();
            if original.is_empty() { continue; }
            if Some(original.as_str()) != row.equip_condition.as_deref() {
                return Err("personal weapon condition differs; check other mods");
            }
            edits.push((data, PersonalWeaponEdit {
                code, address: data.as_instance().as_ptr() as usize, original,
            }));
        }
        let mut applied = Vec::new();
        for (data, edit) in edits {
            data.set_equip_condition("");
            let value = data.get_equip_condition();
            if !value.is_null() && !value.to_string().is_empty() {
                restore_weapon_edits(applied);
                return Err("personal weapon restriction readback failed");
            }
            applied.push(edit);
        }
        Ok(applied)
    }
    struct Native {vars:GameVariable,already_owned:bool,faults:bool}
    impl Backend for Native {
        fn read(&mut self)->Result<Option<String>,String> {
            if !self.vars.is_exist(KEY){return Ok(None);}let s=self.vars.get_string(KEY);if s.is_null(){return Err("missing AP save ledger".into());}Ok(Some(s.to_string()))
        }
        fn write(&mut self,state:&SaveState)->Result<(),String> {
            #[cfg(feature="completion-loot-fixture")]
            if self.faults&&state.pending.is_none(){
                crate::completion_loot_fixture::hit(crate::completion_loot_policy::Point::DeliveryAck,&state.binding,0)?;
            }
            
            let body=serde_json::to_string(state).map_err(|e|e.to_string())?;
            if self.vars.is_exist(KEY){self.vars.set_string(KEY,body.as_str());}else if !self.vars.entry_2(KEY,body.as_str()){return Err("cannot create AP ledger".into());}
            if state.pending.is_some(){DELIVERY_UNCERTAIN.store(true,Ordering::Relaxed);}
            if self.read()?.as_deref()!=Some(body.as_str()){return Err("AP save-ledger readback failed".into());}
            DELIVERY_UNCERTAIN.store(state.pending.is_some(),Ordering::Relaxed);
            Ok(())
        }
        fn verify_owned(&mut self,run:&Run,state:&SaveState)->Result<(),String> {
            let owned=state.ownership(run).map_err(str::to_owned)?;
            let chars=owned.characters;let gods=owned.emblems;
            if roster()?.keys().cloned().collect::<std::collections::BTreeSet<_>>()!=chars{return Err("native roster differs from starting/acknowledged AP ownership".into());}
            for id in engage_ap_campaign_core::goal::enabled_emblems(&run.binding.contract) {
                if run.binding.contract.supports_emblem(&id) && owned_emblem(&id)?.is_some()!=gods.contains(&id){return Err("native Emblems differ from starting/acknowledged AP ownership".into());}
            }Ok(())
        }
        fn preflight(&mut self,r:&PreparedReceipt)->Result<(),String> {
            #[cfg(feature = "completion-loot-fixture")]
            if self.faults {crate::completion_loot_fixture::delivery_preflight(r.binding())?;}
            
            match r.reward() {
                Reward::EngageLinkRing=>{}, // Entitlement is the acknowledged save-local receipt.
                Reward::TimeCrystal=>crate::time_crystal::require_ready()?,
                Reward::Character{id} if catalogue().dlc_characters.iter().any(|p| p.id == *id)
                    && !engage::app::dlcmanager::DLCManager::has_content(engage::app::dlcmanager::DLCManager_Content::e0()) =>
                    return Err("Install the Expansion Pass to receive this Fell Xenologue recruit".into()),
                Reward::Character{id}=>if !roster()?.contains_key(id) {
                    if UnitPool::get_count(1u32<<7)==0{return Err("campaign_capacity_deferred".into());}
                    let p=r.plan().ok_or("missing durable recruit plan")?;
                    use engage_ap_campaign_core::catalogue::{is_late_dlc_class, BLAST_EQUIP_SKILL, CANNONEER, STANDARD_BLAST};
                    use engage::app::dlcmanager::{DLCManager, DLCManager_Content};
                    if is_late_dlc_class(&p.class) && !DLCManager::has_content(DLCManager_Content::e0()) {
                        return Err("Install the Expansion Pass to deliver this recruit's DLC class".into());
                    }
                    stats(p)?;
                    let class=job(&p.class);let sid=class.get_learning_skill();
                    if p.displayed_level as i32>=class.get_learn_job_skill_level()&&!sid.is_null()&&!sid.to_string().is_empty()&&StructData_1::<SkillData>::try_get(sid).is_null(){return Err("planned class skill unavailable".into());}
                    for iid in &p.kit {if StructData_1::<ItemData>::try_get(iid.as_str().into()).is_null(){return Err("unknown kit item".into());}}
                    if p.class == CANNONEER {
                        let blast = StructData_1::<ItemData>::try_get(STANDARD_BLAST.into());
                        let condition = blast.get_equip_condition();
                        let skills = class.get_skills();
                        if blast.get_kind().value != 9 || condition.is_null()
                            || condition.to_string() != BLAST_EQUIP_SKILL || skills.is_null()
                            || !skills.iter().any(|skill| !skill.is_null() && skill.to_string() == BLAST_EQUIP_SKILL)
                            || StructData_1::<SkillData>::try_get(condition).is_null()
                        {
                            return Err("Mage Cannoneer class or Standard Blast equip data differs".into());
                        }
                    }
                },
                Reward::Emblem{id}=>{
                    let row = engage_ap_campaign_core::catalogue::emblem_identity(id).ok_or("unknown Emblem")?;
                    if row.adapter == "dlc-god-pool" && !engage::app::dlcmanager::DLCManager::has_content(engage::app::dlcmanager::DLCManager_Content::e0()) {
                        return Err("Install the Expansion Pass to receive DLC bracelets".into());
                    }
                    linked_person(id)?;
                    if StructData_1::<GodData>::try_get(id.as_str().into()).is_null(){return Err("unknown Emblem".into());}
                    if owned_emblem(id)?.is_none()&&row.forms.iter().any(|form|!GodPool::try_get(form.as_str(),true).is_null()){return Err("reserved Emblem requires recovery".into());}
                },
                Reward::Equipment{id,quantity}=>{let data=StructData_1::<ItemData>::try_get(id.as_str().into());if *quantity!=1||data.is_null(){return Err("unsupported equipment grant".into());}
                    if is_class_change_seal(id){seal_target(data,*quantity)?;return Ok(());}
                    if Transporter::class().raw().static_fields.is_null()||Transporter::s_data().is_null(){return Err("convoy unavailable".into());}
                    if !Transporter::can_add(){return Err("campaign_capacity_deferred".into());}},
                Reward::Resource{id,quantity}=>{resource_next(GameUserData::get_instance(),id,*quantity)?;},
                Reward::BondRing{id}=>{bond_ring_target(id)?;},
                Reward::Cache{..}=>preflight_cache(r.cache().ok_or("missing durable cache plan")?)?,
                Reward::RegionalKey{..}=>{},
            }Ok(())
        }
        fn grant(&mut self,r:&PreparedReceipt)->Result<(),String> {
            self.already_owned=false;
            match r.reward() {
                Reward::EngageLinkRing=>{},
                Reward::TimeCrystal=>{self.already_owned=crate::time_crystal::grant(GameUserData::get_instance())?;},

                Reward::Character{id}=>{
                    if let Some(u)=roster()?.get(id) {self.already_owned=true;let before=describe(*u);worker::log("ph06_existing_preserved",json!({"index":r.index(),"unit":before}));}
                    else {
                        let plan=r.plan().ok_or("missing pinned plan")?;
                        let binding:run::Binding=serde_json::from_str(r.binding()).map_err(|_|"invalid recruit binding")?;
                        let unit=recruit(plan)?;
                        let native_start = unit.get_person().get_skill_point();
                        let sp = recruit_stats::joining_skill_points(plan, native_start);
                        unit.set_skill_point(sp);
                        if unit.get_skill_point() != sp {
                            return Err("new recruit SP readback failed".into());
                        }
                        worker::log("recruit_starting_sp_granted",json!({
                            "receipt_index":r.index(),"pid":id,"native_sp":native_start,"awarded_sp":sp,
                        }));
                        save_reclass_pool(unit,plan,&binding.contract)?;
                    }
                },
                Reward::Emblem{id}=>{let linked=linked_person(id)?;let before=if linked.is_some(){Some((roster()?.values().map(|u|describe(*u)).collect::<Vec<_>>(),gods()?))}else{None};
                    self.already_owned=owned_emblem(id)?.is_some();if !self.already_owned{let g=GodPool::create(StructData_1::<GodData>::try_get(id.as_str().into()));if g.is_null()||owned_emblem(id)?.is_none(){return Err("Emblem creation unverified".into());}}
                    if let Some(u)=linked{let g=owned_emblem(id)?.unwrap();let available=u.get_linkable_god_unit();
                        if available.is_null()||available.as_instance().as_ptr()!=g.as_instance().as_ptr()||!g.can_link()||g.get_god_bonds().is_null(){return Err("linked Emblem lookup/bond readback failed".into());}
                        if !self.already_owned&&!g.get_parent().is_null(){return Err("new linked Emblem unexpectedly assigned".into());}
                        let (units,ordinary)=before.unwrap();if units!=roster()?.values().map(|u|describe(*u)).collect::<Vec<_>>()||ordinary!=gods()?{return Err("linked receipt changed roster/ordinary assignments".into());}
                        worker::log("ph06_linked_receipt_verified",json!({"index":r.index(),"already_owned":self.already_owned,"id":id,"god":describe_god(g),"linkable_same_object":true}));
                    }
                    worker::log("ph06_emblem_verified",json!({"id":id,"already_owned":self.already_owned,"god":describe_god(owned_emblem(id)?.unwrap())}));},
                Reward::Equipment{id,quantity}=>{
                    let (before,after)=add_equipment(id,*quantity)?;
                    worker::log("ph06_equipment_verified",json!({"id":id,"quantity":quantity,"before":before,"after":after}));},
                Reward::BondRing{id}=>{
                    use engage::app::unitringpool::UnitRingPool;
                    let (data,before) = bond_ring_target(id)?;
                    let ring = UnitRingPool::add(id.as_str(), Unit::null(), 1);
                    let after = UnitRingPool::get_all_stock_count(data);
                    if ring.is_null() || after != before + 1 { return Err("Bond Ring grant readback failed".into()); }
                    worker::log("bond_ring_receipt_verified",json!({"id":id,"index":r.index(),"before":before,"after":after}));
                },
                Reward::Resource{id,quantity}=>{
                    add_resource(id,*quantity,r.binding())?;
                    worker::log("ph06_resource_verified",json!({"id":id,"quantity":quantity,"after":resource(GameUserData::get_instance(),id)?.0}));},
                Reward::Cache{..}=>{
                    let p=r.cache().ok_or("missing durable cache plan")?;
                    preflight_cache(p)?;
                    for (id,n) in &p.resources{add_resource(id,*n,r.binding())?;}
                    for (id,n) in &p.equipment{add_equipment(id,*n)?;}
                    worker::log("ph06_cache_verified",json!({"index":r.index(),"plan":p}));
                },
                // Only acknowledged receipt identities own the key. No story
                // flags or later mission routing are changed by delivery.
                Reward::RegionalKey{..}=>{},
            }
            
            #[cfg(feature = "completion-loot-fixture")]
            if self.faults && !matches!(r.reward(),Reward::RegionalKey{..}) {
                crate::completion_loot_fixture::hit(crate::completion_loot_policy::Point::DeliveryAfterMutation,r.binding(),0)?;
            }
            Ok(())
        }
        fn committed(&mut self,r:&PreparedReceipt){
            if matches!(r.reward(), engage_ap_campaign_core::run::Reward::Character { .. }) {
                reconcile_saved_personal_skills(self, false);
            }
            #[cfg(feature = "release-profile")]
            if !self.already_owned && r.plan().is_some() {
                crate::credits::record_join(self.vars, r.index());
            }
            crate::unit_deliveries::committed(r,self.already_owned);
            if engage_ap_runtime::general_network::enabled(){network::general_receipt_token(r.binding(),r.index(),r.item(),true,self.already_owned);}
            worker::log("ph06_receipt_committed",json!({"index":r.index(),"reward":r.reward(),"plan":r.plan(),"cache":r.cache()}));
            if engage_ap_runtime::general_network::enabled(){crate::delivery_snapshot("ph06_linked_network_delivery");}
        }
    }

    fn bond_ring_target(id: &str) -> Result<(engage::app::ringdata::RingData, i32), String> {
        use engage::app::{ringdata::RingData, unitringpool::UnitRingPool};
        let data = StructData_1::<RingData>::try_get(id.into());
        if data.is_null() { return Err("unknown Bond Ring".into()); }
        let before = UnitRingPool::get_all_stock_count(data);
        if before < 0 || before == i32::MAX { return Err("invalid Bond Ring stock".into()); }
        if !UnitRingPool::can_add(id, 1) { return Err("campaign_capacity_deferred".into()); }
        Ok((data,before))
    }

    #[skyline::hook(offset=0x1eb8130)]
    fn owned_ring_pages(unit: Unit, method: unity::OptionalMethod) -> i32 {
        use engage::app::{ringdata::IRingDataMethods, ringselectmenu::RingSelectMenu,
            singletonpool_2::{SingletonPool_2, ISingletonPool_2Methods}, unitring::{UnitRing, IUnitRingMethods},
            unitringpool::UnitRingPool};
        use engage::system::collections::generic::list_1::IList_1Methods;
        let selected = call_original!(unit, method);
        if unit.is_null() || loot_save_binding().is_none() {
            return selected;
        }
        let pages = RingSelectMenu::m_gid_page_name();
        let rings = SingletonPool_2::<UnitRingPool, UnitRing>::get_list();
        if rings.is_null() || pages.is_null() { return selected; }
        let equipped = unit.get_ring();
        let mut preferred = selected;
        // Native page zero contains the Emblems. Subsequent pages use the GID
        // at index page - 1, including a null GID for special rings.
        for i in 0..rings.get_count() {
            let ring = rings.get_item(i);
            if ring.is_null() || RingSelectMenu::is_ignore_for_relay_2(ring) { continue; }
            let data = ring.get_data();
            if data.is_null() || (ring.get_stock_count() <= 0 && ring.get_owner().is_null()) { continue; }
            let gid = data.get_gid();
            if gid.is_null() { continue; }
            let name = gid.to_string();
            let index = (0..pages.get_count()).find(|&j| {
                let page = pages.get_item(j);
                !page.is_null() && page.to_string() == name
            }).unwrap_or_else(|| {
                let index = pages.get_count();
                pages.add(gid);
                worker::log("bond_ring_collection_page", json!({"gid":name,"page":index + 1}));
                index
            });
            if !equipped.is_null() && ring.as_instance().as_ptr() == equipped.as_instance().as_ptr() {
                preferred = index + 1;
            }
        }
        preferred
    }

    // UnitSelectSubMenu.ClassChangeMenuItem.BuildAttribute checks the
    // restricted-mode flags first, then tests TutorialSequence.IsClassChanged.
    // Override that result for the Somniel menu on a save with an AP ledger.
    // The tutorial flag itself is shared by other native callers.
    #[skyline::hook(offset=0x1b56e08, inline)]
    fn somniel_class_change_row(ctx:&mut skyline::hooks::InlineCtx){
        if ctx.registers[0].w() & 1 != 0 {return;}
        let user=GameUserData::get_instance();
        if user.is_null() || user.get_sequence().value!=4 {return;}
        let vars=user.get_variable();
        if vars.is_null() || !vars.is_exist(KEY){return;}
        ctx.registers[0].set_w(1);
        static LOGGED:AtomicBool=AtomicBool::new(false);
        if !LOGGED.swap(true,Ordering::Relaxed){
            worker::log("somniel_class_change_menu_visible",json!({"native_tutorial":false}));
        }
    }


    // Persist the admitted actor's pool with the save. No network/store access is
    // needed inside class menu hooks, including after a disconnected reload.
    fn save_reclass_pool(unit:Unit, plan:&RecruitPlan, contract:&run::Contract)->Result<(),String>{
        if contract.class_change_eligibility.is_native(){return Ok(());}
        use engage::app::dlcmanager::{DLCManager,DLCManager_Content};
        let dlc=DLCManager::has_content(DLCManager_Content::e0());
        let mask=contract.class_change_eligibility.mask(&contract.class_seed,&plan.pid,
            &plan.base_class,unit.get_gender().value as u8,dlc)?.ok_or("missing reclass pool")?;
        let vars=GameUserData::get_instance().get_variable();
        let key=format!("G_APReclass_{}",plan.pid);
        let value=format!("{mask:x}");
        if !vars.is_exist(key.as_str()){vars.entry_2(key.as_str(),value.as_str());}
        let saved=vars.get_string(key.as_str());
        if saved.is_null() || saved.to_string()!=value{return Err("reclass pool readback failed".into());}
        Ok(())
    }

    fn reclass_access(unit:Unit,job:JobData)->Option<bool>{
        if unit.is_null() || unit.check_status(Unit_Status::dispos_guset()){return None;}
        let person=unit.get_person();
        if person.is_null() || person.get_pid().is_null(){return None;}
        let user=GameUserData::get_instance();
        if user.is_null(){return None;}
        let vars=user.get_variable();
        if vars.is_null(){return None;}
        let key=format!("G_APReclass_{}",person.get_pid().to_string());
        if vars.is_exist(key.as_str()){
            let value=vars.get_string(key.as_str());
            let mask=if value.is_null(){0}else{u64::from_str_radix(&value.to_string(),16).unwrap_or(0)};
            return mask_access(mask,job);
        }
        // Native pools have no saved mask. A randomized starting job does
        // not change the person's default line used by enumeration and CCCheck.
        if job.is_null() || job.get_jid().to_string()!=crate::fell_scion::JOB
            || !vars.is_exist(KEY){return None;}
        let current=unit.get_job();
        if current.is_null(){return None;}
        crate::fell_scion::native_line_access(&current.get_jid().to_string())
    }

    fn mask_access(mask:u64,job:JobData)->Option<bool>{
        if job.is_null(){return None;}
        let id=job.get_jid().to_string();
        use engage_ap_campaign_core::catalogue::{is_late_dlc_class,reclass_bit};
        if is_late_dlc_class(&id){return None;} // Native special items and DLC checks.
        Some(reclass_bit(&id).is_some_and(|bit|mask&bit!=0))
    }



    fn selected_class_unit() -> Option<Unit> {
        use engage::app::sortieselectionunitmanager::{SortieSelectionUnitManager,ISortieSelectionUnitManager};
        let manager = SortieSelectionUnitManager::get_instance();
        (!manager.is_null()).then(|| manager.m_unit())
    }

    // SetAttribute runs on creation and again when SortMenuItem refreshes the
    // full backing list after an L/R switch. Keep rows available for reuse and
    // override only the attribute written to this unit's ineligible rows.
    #[skyline::hook(offset=0x19c758c,inline)]
    fn hide_ineligible_class_row(ctx: &mut skyline::hooks::InlineCtx) {
        use engage::app::basicmenuitem::BasicMenuItem_Attribute;
        let item = ctx.registers[19].x() as *const u8;
        let row = unsafe {
            // ClassChangeJobMenuItem.m_JobData
            ChangeRow::from_il_instance(IlInstance::from_raw(*item.add(0x68).cast::<*mut _>()))
        };
        if !row.is_null()
            && selected_class_unit().and_then(|unit| reclass_access(unit, row.get_job())) == Some(false)
        {
            ctx.registers[21].set_w(BasicMenuItem_Attribute::hide().value as u32);
        }
    }

    // Create can choose a disabled row for its initial preview after CCCheck
    // returns false. Skip that fallback for rows hidden by the AP pool.
    #[skyline::hook(offset=0x1ea32cc,inline)]
    fn skip_ineligible_class_preview(ctx: &mut skyline::hooks::InlineCtx) {
        if ctx.registers[8].w() == 0 { return; }
        let row = unsafe {
            ChangeRow::from_il_instance(IlInstance::from_raw(ctx.registers[23].x() as _))
        };
        if selected_class_unit().and_then(|unit| reclass_access(unit, row.get_job())) == Some(false) {
            ctx.registers[8].set_w(0);
        }
    }

    use engage::app::classchange::{ClassChange_ChangeJobData as ChangeRow,IClassChange_ChangeJobDataMethods};
    use unity::{FromIlInstance,IlInstance};

    // CCCheck computes seal type, level, stock, weapon mask and gender before
    // combining them with the personal-class gate. Keep its result for every
    // allowed row, including disabled rows with unmet native requirements.
    #[skyline::hook(offset=0x19c6700)]
    fn check_reclass(row:ChangeRow,unit:Unit,method:unity::OptionalMethod)->bool{
        let native=call_original!(row,unit,method);
        let job = row.get_job();
        if job.is_null() || reclass_access(unit, job) == Some(false) {
            return false;
        }
        if job.get_jid().to_string() == crate::fell_scion::JOB {
            use engage::app::classchange::ClassChange_ChangeJobData_ProofTypes;
            let Some(eligible) = crate::fell_scion::promotion_requirement(
                &unit.get_job().get_jid().to_string(),
                unit.get_level(),
                row.get_proof_type() == ClassChange_ChangeJobData_ProofTypes::master(),
            ) else {
                // Preserve the native Second Seal reset and its menu text.
                return native;
            };
            row.set_is_enough_level(eligible);
            row.set_cost_level("25");
            return native && eligible;
        }
        native
    }

    // AddToListForChange's generic enumeration tests the reclass flag in
    // w8. The original unit argument is saved at fp-0x38 and x27 is the
    // candidate. Keep every subsequent tier, aptitude and unlock check.
    #[skyline::hook(offset=0x1ea29e4,inline)]
    fn enumerate_reclasses(ctx:&mut skyline::hooks::InlineCtx){
        let fp=ctx.registers[29].x() as usize;
        let unit=unsafe{Unit::from_il_instance(IlInstance::from_raw(*((fp-0x38) as *const usize) as _))};
        let job=unsafe{JobData::from_il_instance(IlInstance::from_raw(ctx.registers[27].x() as _))};
        if let Some(allowed)=reclass_access(unit,job){
            let flags=ctx.registers[8].w();
            ctx.registers[8].set_w(if allowed {flags|2} else {flags & !2});
        }
    }

    // AddToList also receives native default jobs and their promotions via a
    // separate path. Use its existing null-job early return for excluded rows.
    #[skyline::hook(offset=0x1ea2ccc,inline)]
    fn filter_reclass_list(ctx:&mut skyline::hooks::InlineCtx){
        let unit=unsafe{Unit::from_il_instance(IlInstance::from_raw(ctx.registers[21].x() as _))};
        let job=unsafe{JobData::from_il_instance(IlInstance::from_raw(ctx.registers[19].x() as _))};
        if reclass_access(unit,job)==Some(false){ctx.registers[19].set_x(0);}
    }

    const AVATAR_LINE: &str = "G_APAlearStartingLine";
    // ChangeJobData.CCCheck has finished comparing the destination with the
    // person's default job and its promotions. Its remaining stock checks
    // combine this field with the level, proof, gender and proficiency results.
    #[skyline::hook(offset=0x19c6f0c, inline)]
    fn avatar_master_line(ctx: &mut skyline::hooks::InlineCtx) {
        use engage::app::classchange::{ClassChange_ChangeJobData, IClassChange_ChangeJobDataMethods,
            ClassChange_ChangeJobData_ProofTypes};
        use unity::{FromIlInstance, IlInstance};
        let row=unsafe {ClassChange_ChangeJobData::from_il_instance(IlInstance::from_raw(ctx.registers[19].x() as _))};
        let unit=unsafe {Unit::from_il_instance(IlInstance::from_raw(ctx.registers[20].x() as _))};
        if let Some(allowed)=reclass_access(unit,row.get_job()){
            row.set_is_default_job(allowed);
            return;
        }
        if row.get_is_default_job() || row.get_proof_type()!=ClassChange_ChangeJobData_ProofTypes::master(){return;}
        let person=unit.get_person();
        if person.is_null() || person.get_pid().to_string()!="PID_リュール"{return;}
        let vars=GameUserData::get_instance().get_variable();
        if vars.is_null() || !vars.is_exist(AVATAR_LINE){return;}
        let assigned=vars.get_string(AVATAR_LINE);
        let job=unit.get_job();
        let target=row.get_job();
        if assigned.is_null() || job.is_null() || target.is_null(){return;}
        let base=assigned.to_string();
        if job.get_jid().to_string()==base && engage_ap_campaign_core::catalogue::is_unique_line(&base)
            && engage_ap_campaign_core::catalogue::class(&base).is_ok_and(|j| j.promotions.contains(&target.get_jid().to_string())){
            row.set_is_default_job(true);
        }
    }
    pub fn install(){

        
        if engage_ap_runtime::general_network::enabled(){skyline::install_hooks!(avatar_master_line,check_reclass,enumerate_reclasses,filter_reclass_list,hide_ineligible_class_row,skip_ineligible_class_preview,somniel_class_change_row);
            skyline::install_hooks!(owned_ring_pages);
            worker::log("ph06_network_adapter_ready",json!({"contract_version":engage_ap_campaign_core::contract_digest::VERSION}));}
    }
    
    fn network_native()->Result<Native,String>{
        if !engage_ap_runtime::general_network::enabled()||!crate::campaign::idle(){return Err("AP delivery requires idle Somniel".into());}
        let vars=GameUserData::get_instance().get_variable();if vars.is_null(){return Err("save variables unavailable".into());}
        if vars.is_exist("G_APFreshStartV1"){
            let s=vars.get_string("G_APFreshStartV1");
            if s.is_null()||!s.to_string().starts_with("complete:"){return Err("Fresh start incomplete; restart New Game without saving".into());}
        }
        Ok(Native{vars,already_owned:false,faults:false})
    }

    pub fn resume_saved_session()->Result<(),String>{
        DELIVERY_UNCERTAIN.store(false,Ordering::Relaxed);
        let user=GameUserData::get_instance();if user.is_null(){return Ok(());}let vars=user.get_variable();
        if vars.is_null()||!vars.is_exist(KEY){return engage_ap_runtime::loaded_save_connection(None);}
        let saved=vars.get_string(KEY);if saved.is_null(){return Err("Missing AP save binding".into());}
        let state:SaveState=serde_json::from_str(&saved.to_string()).map_err(|_|"Invalid AP save binding")?;
        DELIVERY_UNCERTAIN.store(state.pending.is_some(),Ordering::Relaxed);
        let binding:run::Binding=serde_json::from_str(&state.binding).map_err(|_|"Invalid AP campaign identity")?;
        binding.validate().map_err(str::to_owned)?;
        engage_ap_runtime::loaded_save_connection(Some(&binding))?;
        checked_network()?;
        personal_weapons()?;
        worker::log("campaign_saved_session_selected",json!({"identity":binding.id(),"slot":binding.slot}));Ok(())
    }

    pub(crate) fn checked_network()->Result<(Run,SaveState),String>{
        // Binding/check validation is read-only and must also work in battle or
        // cutscenes. Only the mutation/bind entry points require idle Somniel.
        if !engage_ap_runtime::general_network::enabled(){return Err("AP network mode disabled".into());}
        let user=GameUserData::get_instance();if user.is_null(){return Err("No active game save".into());}
        let vars=user.get_variable();if vars.is_null(){return Err("save variables unavailable".into());}
        let mut native=Native{vars,already_owned:false,faults:false};
        let run=engage_ap_runtime::general_network::snapshot().map_err(|e|e.to_string())?.ok_or("Connect to the AP room first")?;
        // Refuse another campaign before interpreting its startup marker.
        let body=native.read()?.ok_or("Start this AP campaign through Start Archipelago")?;
        let saved=SaveState::reconcile(&run,Some(&body))?;
        if !vars.is_exist("G_APFreshStartV1"){return Err("AP save lacks startup proof; load its fresh-start save".into());}
        let state=vars.get_string("G_APFreshStartV1");
        let plan=engage_ap_campaign_core::fresh_start::Plan::new(run.binding.clone()).map_err(str::to_owned)?;
        if state.is_null()||state.to_string()!=format!("complete:{}",plan.id()){return Err("Fresh start incomplete; restart New Game without saving".into());}
        Ok((run,saved))
    }
    
    pub fn bound_network()->Result<Run,String>{let (run,_)=checked_network()?;Ok(run)}
    
    pub fn shop_snapshot() -> Result<Run, String> {
        let (run, _) = checked_network()?;
        Ok(run)
    }
    /// Read-only presentation authority; never applies an item or changes
    /// personal-weapon data while resolving a toast or battle menu count.
    
    pub fn presentation_snapshot()->Result<(String,usize,usize,usize),String>{
        let (run,state)=checked_network()?;Ok((run.binding.key(),run.items.len(),state.applied_count(),run.rejected.len()))
    }
    
    pub fn loot_save_binding() -> Option<run::Binding> {
        let user = GameUserData::get_instance();
        if user.is_null() { return None; }
        let vars = user.get_variable();
        if vars.is_null() || !vars.is_exist(KEY) { return None; }
        let saved = vars.get_string(KEY);
        if saved.is_null() { return None; }
        serde_json::from_str::<SaveState>(&saved.to_string()).ok()
            .and_then(|state| serde_json::from_str::<run::Binding>(&state.binding).ok())
            .filter(|binding| binding.contract.is_release_contract())
    }
    
    // Save authority is local so assigned skills work before reconnect and while offline.
    fn reconcile_saved_personal_skills(native: &mut Native, refresh_unchanged: bool) {
        let desired = (|| {
            let state: SaveState = serde_json::from_str(&native.read().ok()??).ok()?;
            if state.schema != 3 || !native.vars.is_exist("G_APFreshStartV1") {
                return None;
            }
            let binding: run::Binding = serde_json::from_str(&state.binding).ok()?;
            if !binding.contract.randomize_personal_skills {
                return None;
            }
            binding.validate().ok()?;
            let marker = native.vars.get_string("G_APFreshStartV1");
            if marker.is_null() || !marker.to_string().starts_with("complete:") {
                return None;
            }
            Some(engage_ap_campaign_core::personal_skills::owned_assignments(
                &binding.contract, state.acked.iter().chain(state.completed.values()),
            ))
        })().unwrap_or_default();
        crate::personal_skills::reconcile(desired, refresh_unchanged);
    }

    pub fn reconcile_personal_skills_on_load() {
        let user = GameUserData::get_instance();
        if user.is_null() || user.get_variable().is_null() {
            crate::personal_skills::reconcile(Default::default(), false);
            return;
        }
        let mut native = Native { vars: user.get_variable(), already_owned: false, faults: false };
        reconcile_saved_personal_skills(&mut native, true);
    }

    pub fn loot_save_selected() -> bool {
        loot_save_binding().is_some()
    }
    
    pub fn completed_loot_locations() -> Option<std::collections::BTreeSet<i64>> {
        let binding = loot_save_binding()?;
        engage_ap_runtime::general_network::with_store(|store| {
            Ok(store.completed_locations(&binding))
        }).ok().flatten()
    }
    
    pub fn observe_network_feedback(){
        static LAST:Mutex<Option<std::time::Instant>>=Mutex::new(None);
        {let Ok(mut last)=LAST.try_lock()else{return};if last.is_some_and(|t|t.elapsed()<std::time::Duration::from_millis(250)){return;}*last=Some(std::time::Instant::now());}
        if let Ok((_,received,applied,rejected))=presentation_snapshot(){network::progress(received,Some(applied),rejected);}
    }
    
    pub fn mission_snapshot(verify_native:bool)->Result<(Run,SaveState),String>{
        let (run, state) = checked_network()?;
        if verify_native {
            personal_weapons_ready(&PERSONAL_EDITS.lock().unwrap())?;
            let vars = GameUserData::get_instance().get_variable();
            Native { vars, already_owned: false, faults: false }.verify_owned(&run, &state)?;
        }
        Ok((run,state))
    }
    
    pub fn battle_link_audit()->bool{
        crate::guest_runtime::observe_visuals();
        let result=(||->Result<(),String>{
            if !crate::missions::enabled()||crate::routing::active_mission()==0||GameUserData::get_instance().get_sequence().value!=3{return Err("Battle audit requires an active AP mission".into());}
            let (run,state)=mission_snapshot(false)?;let owned=state.ownership(&run).map_err(str::to_owned)?;
            // On-demand balance evidence, including enemies after native
            // autogrowth. Read only; no forecasts, allocation of actors or RNG.
            let pool=UnitPool::s_units();
            if pool.is_null(){return Err("Battle unit pool unavailable".into());}
            let battlers=pool.iter().filter(|unit|!unit.is_null()&&unit.is_on_map()&&matches!(unit.get_force_type().value,0|1|2)).filter_map(|unit|{
                if unit.get_person().is_null()||unit.get_job().is_null(){return None;}
                let god=unit.get_god_unit();
                Some(json!({"index":unit.get_index(),"force":unit.get_force_type().value,"pid":unit.get_person().get_pid().to_string(),"jid":unit.get_job().get_jid().to_string(),"level":unit.get_level(),"hp":unit.get_hp(),"max_hp":unit.get_max_hp(),
                    "capabilities_plain":(0..11).map(|i|unit.get_capability(i,false)).collect::<Vec<_>>(),"capabilities_enhanced":(0..11).map(|i|unit.get_capability(i,true)).collect::<Vec<_>>(),
                    "emblem":if god.is_null(){None}else{Some(god.get_gid().to_string())},"engaging":unit.is_engaging_2(),
                    "items":(0..8).filter_map(|i|{let item=unit.get_item(i);if item.is_null()||item.m_index()==0||item.m_item().is_null(){None}else{Some(json!({"slot":i,"iid":item.m_item().get_iid().to_string(),"uses":item.m_endurance(),"refine":item.m_refine_level()}))}}).collect::<Vec<_>>()}))
            }).collect::<Vec<_>>();
            worker::log("ph05_balance_battle_snapshot",json!({"mission":crate::routing::active_mission(),"battlers":battlers,"received":run.items.len(),"acked":state.applied_count(),"read_only":true}));
            let row=catalogue().emblems.iter().find(|g|g.linked_person.is_some()).unwrap();
            let u=crate::recruits::original(row.linked_person.as_deref().unwrap()).ok_or("Alear baseline unavailable")?;
            if !u.is_on_map(){return Err("Alear not on map yet".into());}
            let g=owned_emblem(&row.id)?;let available=u.get_linkable_god_unit();let ordinary=u.get_god_unit();let partner=u.get_engage_link_unit();
            let same_link=g.is_some_and(|god|!available.is_null()&&god.as_instance().as_ptr()==available.as_instance().as_ptr());
            let can_engage=if g.is_some(){Some(u.can_engage_link())}else{None};
            let deployed=UnitPool::s_units().iter().filter(|unit|!unit.is_null()&&matches!(unit.get_force_type().value,0|2)&&unit.is_on_map()).filter_map(|unit|{
                let p=unit.get_person();if p.is_null()||p.get_pid().is_null()||unit.get_job().is_null(){return None;}
                let gid=unit.get_god_unit();let link=unit.get_engage_link_unit();
                Some(json!({"pid":p.get_pid().to_string(),"jid":unit.get_job().get_jid().to_string(),"force":unit.get_force_type().value,"x":unit.get_x(),"z":unit.get_z(),
                    "unit_index":unit.get_index(),"owned":owned.characters.contains(&p.get_pid().to_string()),"engaging":unit.is_engaging_2(),"engage_turn":unit.get_engage_turn(),
                    "ordinary":if gid.is_null(){None}else{Some(gid.get_gid().to_string())},"partner":if link.is_null(){None}else{Some(link.get_person().get_pid().to_string())},
                    "adjacent_to_alear":(unit.get_x()-u.get_x()).abs()+(unit.get_z()-u.get_z()).abs()==1,
                    "actor":if catalogue().playable().any(|c|c.id==p.get_pid().to_string()){Some(describe(unit))}else{None}}))
            }).collect::<Vec<_>>();
            worker::log("campaign_battle_link_state",json!({"engage_count":u.get_engage_count(),"engage_limit":u.get_engage_count_limit(),"engaging":u.is_engaging_2(),"deployed":deployed,"mission":crate::routing::active_mission(),"acked":state.applied_count(),"received":run.items.len(),"linked_owned":owned.emblems.contains(&row.id),"linked_present":g.is_some(),"linkable_present":!available.is_null(),"linkable_same_object":same_link,"can_engage_link":can_engage,"ordinary":if ordinary.is_null(){None}else{Some(ordinary.get_gid().to_string())},"partner":if partner.is_null(){None}else{Some(partner.get_person().get_pid().to_string())}}));
            crate::delivery_snapshot("campaign_battle_audit");
            if owned.emblems.contains(&row.id)&&!same_link{return Err("Owned linked Emblem missing/mismatched on map; stop without saving".into());}
            network::notice(&format!("Battle captured: Engage+ {}; gauge {}/{}; partner {}",if can_engage==Some(true){"eligible"}else{"unavailable"},u.get_engage_count(),u.get_engage_count_limit(),if partner.is_null(){"none"}else{"linked"}));Ok(())
        })();if let Err(e)=result{network::notice(&e);false}else{true}
    }
    /// Only called synchronously after an explicitly approved native new-game reset.
    
    pub fn initialize_fresh_start(plan:&engage_ap_campaign_core::fresh_start::Plan)->Result<(),String>{
        plan.validate().map_err(str::to_owned)?;
        let user=GameUserData::get_instance();let vars=user.get_variable();
        let mode=user.get_game_mode();
        if !crate::creation_network::supports_start_mode(mode){return Err("Unexpected game mode after native reset".into());}
        worker::log("fresh_start_mode_verified",json!({"mode":mode.value,"before_ap_mutation":true}));
        if vars.is_null()||vars.is_exist(KEY)||vars.is_exist("G_APFreshStartV1"){return Err("fresh_start_not_pristine".into());}
        let alear=engage_ap_campaign_core::catalogue::catalogue().characters.iter().find(|c|c.code.is_none()).ok_or("Alear catalogue missing")?.id.clone();
        let initial=roster()?;
        if initial.len()!=1||!initial.contains_key(&alear){return Err("fresh_start_native_roster_unexpected".into());}
        let id=plan.id();
        let mut plan=plan.clone();
        if let Some(classes)=&plan.binding.contract.avatar_classes {
            let gender=initial[&alear].get_gender().value;
            let base=match gender {1=>&classes[0],2=>&classes[1],_=>return Err("Unknown New Game avatar gender".into())};
            plan.characters[0]=engage_ap_campaign_core::catalogue::avatar_start(
                &plan.binding.contract.class_seed,plan.binding.contract.class_options,gender as u8,base)?;
            worker::log("fresh_start_avatar_class",json!({"gender":gender,"base":base,"kit":plan.characters[0].kit}));
        }
        if plan.characters.iter().any(|p|p.pid!=alear&&initial.contains_key(&p.pid)){return Err("fresh_start_duplicate_roster".into());}
        if UnitPool::get_count(1u32<<7)<plan.characters.len().saturating_sub(1) as i32{return Err("fresh_start_unit_capacity_unavailable".into());}
        for p in &plan.characters{stats(p)?;for iid in &p.kit{if StructData_1::<ItemData>::try_get(iid.as_str().into()).is_null(){return Err("fresh_start_kit_unavailable".into());}}}
        for id in &plan.emblems{let data=StructData_1::<GodData>::try_get(id.as_str().into());if data.is_null()||owned_emblem(id)?.is_some()||!GodPool::try_get(id.as_str(),true).is_null(){return Err("fresh_start_emblem_unexpected".into());}}
        for n in 0..=26{let key=format!("G_Cleared_M{n:03}");if vars.is_exist(key.as_str())&&vars.get_bool(key.as_str()){return Err("fresh_start_clear_credit_unexpected".into());}}
        let gold_before=user.get_gold();
        let starting_gold=engage_ap_campaign_core::start_policy::policy().starting_gold;
        let gold_after=resource_next(user,"gold",starting_gold)?;
        let pending=format!("pending:{id}");
        if !vars.entry_2("G_APFreshStartV1",pending.as_str())||vars.get_string("G_APFreshStartV1").to_string()!=pending{return Err("fresh_start_pending_write_failed".into());}
        if plan.binding.contract.avatar_classes.is_some() && engage_ap_campaign_core::catalogue::is_unique_line(&plan.characters[0].base_class) {
            let base=plan.characters[0].base_class.as_str();
            if !vars.entry_2(AVATAR_LINE,base) || vars.get_string(AVATAR_LINE).to_string()!=base {
                return Err("fresh_start_avatar_line_write_failed".into());
            }
        }
        for p in &plan.characters{
            let unit=if p.pid==alear {
                let unit=initial[&alear];
                configure_pristine_recruit(unit,p)?;
                unit
            }else{recruit(p)?};
            save_reclass_pool(unit,p,&plan.binding.contract)?;
        }
        for id in &plan.emblems{let g=GodPool::create(StructData_1::<GodData>::try_get(id.as_str().into()));if g.is_null()||owned_emblem(id)?.is_none(){return Err("fresh_start_emblem_creation_failed".into());}}
        let run=engage_ap_runtime::general_network::snapshot().map_err(|e|e.to_string())?.ok_or("fresh_start_campaign_unavailable")?;
        if run.binding!=plan.binding{return Err("fresh_start_campaign_changed".into());}
        let state=SaveState::reconcile(&run,None)?;
        let mut native=Native{vars,already_owned:false,faults:false};native.verify_owned(&run,&state)?;native.write(&state)?;personal_weapons()?;
        // Equip the starting ordinary Emblem without changing ownership or receipts.
        let god=owned_emblem(&plan.emblems[0])?.ok_or("fresh_start_emblem_missing")?;
        let a=*roster()?.get(&alear).ok_or("fresh_start_alear_missing")?;
        if !god.can_link(){a.set_god_unit(god);if a.get_god_unit().is_null()||a.get_god_unit().as_instance().as_ptr()!=god.as_instance().as_ptr(){return Err("fresh_start_emblem_equip_failed".into());}}
        user.set_gold(gold_after);if user.get_gold()!=gold_after{return Err("fresh_start_gold_readback_failed".into());}
        worker::log("fresh_start_production_guarantees",json!({"schema":plan.schema,"starting_gold":starting_gold,"gold_before":gold_before,"gold_after":gold_after,"roles_verified":engage_ap_campaign_core::start_policy::viable(&plan.characters),"characters":plan.characters.len()}));
        let complete=format!("complete:{id}");vars.set_string("G_APFreshStartV1",complete.as_str());
        if vars.get_string("G_APFreshStartV1").to_string()!=complete{return Err("fresh_start_complete_write_failed".into());}
        reconcile_saved_personal_skills(&mut native, false);
        worker::log("fresh_start_native_initialized",json!({"plan_id":id,"characters":plan.characters,"emblems":plan.emblems,"acked":0,"native_roster":roster()?.values().map(|u|describe(*u)).collect::<Vec<_>>()}));
        Ok(())
    }
    

    
    #[cfg(any(feature="admission-fixture",feature="completion-loot-fixture"))]
    pub fn admission_probe()->bool{
        match checked_network(){Ok(_)=>true,Err(error)=>{network::delivery_blocked(&error);false}}
    }
    /// Presentation only: no receipt preparation, preflight fixtures or writes.
    pub fn pending_view()->engage_ap_runtime::pending_delivery::View {
        use engage_ap_runtime::pending_delivery::{View,Capacity};
        let result=(||->Result<View,String>{
            let (run,_) = checked_network()?;
            let user=GameUserData::get_instance();let vars=user.get_variable();
            let native=Native{vars,already_owned:false,faults:false};
            let mut native=native;let body=native.read()?;
            let safe=crate::campaign::idle()&&!crate::guest_runtime::active()&&!crate::guest_rewind::held();
            let mut capacity=Capacity::default();
            if safe {
                for id in ["gold","bond_fragments","iron","steel","silver"] {
                    let (value,cap)=resource(user,id)?;
                    if value>=0&&value<=cap{capacity.balances.insert(id.into(),value as u32);}
                }
                if !Transporter::class().raw().static_fields.is_null()&&!Transporter::s_data().is_null(){
                    let count=Transporter::get_count();
                    if Transporter::s_data().len()==999&&(0..=999).contains(&count){capacity.convoy_free=Some((999-count) as u32);}
                }
                for id in engage_ap_campaign_core::reward_policy::CLASS_CHANGE_SEALS {
                    let data=StructData_1::<ItemData>::try_get(id.into());
                    if !data.is_null(){
                        let balance=data.get_inventory();
                        let cap=data.get_max_inventory();
                        if (0..=cap).contains(&balance){capacity.seal_free.insert(id.into(),(cap-balance) as u32);}
                    }
                }
                capacity.unit_slots=u32::try_from(UnitPool::get_count(1u32<<7)).ok();
            }
            View::build(&run,body.as_deref(),&capacity,safe,engage_ap_runtime::setup_connection_ready())
        })();
        result.unwrap_or_else(|error|View::unavailable(&engage_ap_runtime::campaign::friendly_error(&error)))
    }
    pub fn apply_network()->bool{
        let result=(||->Result<(),String>{
            if crate::guest_runtime::active(){return Err("Wait for temporary guests to finish recovery before AP delivery".into());}
            let mut native=network_native()?;native.faults=true;
            let run=engage_ap_runtime::general_network::snapshot().map_err(|e|e.to_string())?.ok_or("Connect to the AP room first")?;
            if !native.vars.is_exist(KEY){return Err("Load a save from this AP run before receiving items".into());}
            let state=SaveState::reconcile(&run,native.read()?.as_deref())?;
            
            crate::loot_checks::flush_pending(&run.binding)?;
            
            crate::shopsanity::reconcile(GameUserData::get_instance(), &run)?;
            crate::mission_rewards::settle(&run)?;
            personal_weapons()?;
            network::progress(run.items.len(),Some(state.applied_count()),run.rejected.len());
            if state.applied_count()<run.eligible_count(){
                let applied=engage_ap_runtime::general_network::with_store(|store|general_delivery::apply_one(store,&mut native).map_err(std::io::Error::other)).map_err(|e|e.to_string())?;
                let count=state.applied_count()+usize::from(applied);
                if applied { DELIVERY_UNCERTAIN.store(false,Ordering::Relaxed); }
                network::progress(run.items.len(),Some(count),run.rejected.len());
                if applied {worker::log("campaign_delivery_progress",json!({"received":run.items.len(),"applied":count}));}
                else {network::notice("Some rewards are waiting for capacity; free convoy or resource space");}
            }else{native.verify_owned(&run,&state)?;}
            
            crate::shopsanity::reconcile(GameUserData::get_instance(), &run)?;
            Ok(())
        })();if let Err(e)=result{
            // Only an uncertain native transaction needs the stop/reload alarm.
            // Transport errors, deferred capacity and ordinary queued rewards do not.
            // The apply/store closure has returned, so no store mutex is held here.
            
            if e=="campaign_native_pending_recovery_required" { DELIVERY_UNCERTAIN.store(true,Ordering::Relaxed); }
            if engage_ap_runtime::general_network::with_store(|store|Ok(store.delivery_halted())).unwrap_or(false) {
                DELIVERY_UNCERTAIN.store(true,Ordering::Relaxed);
                crate::recovery_notice::delivery_failed();
            }
            network::delivery_blocked(&e);false
        }else{network::clear_delivery_error();true}
    }
    
    pub fn poll_network(){
        static LAST:Mutex<Option<std::time::Instant>>=Mutex::new(None);
        {let Ok(mut last)=LAST.try_lock() else{return};if last.is_some_and(|t|t.elapsed()<std::time::Duration::from_millis(250)){return;}*last=Some(std::time::Instant::now());}
        // A passive delivery tick must not hide a transport/login failure with
        // the generic pre-login prompt. Explicit Bind/Apply still explains it.
        if matches!(engage_ap_runtime::general_network::snapshot(),Ok(None)){return;}
        apply_network();
    }

}
 pub use native::*;

// Recognize an AP save even when the runtime is unavailable.

pub fn blocks_missions()->bool {
    use engage::app::{gameuserdata::{GameUserData,IGameUserDataMethods},gamevariable::IGameVariableMethods,singletonclass_1::ISingletonClass_1Methods};
    use unity::Cast;
    let u=GameUserData::get_instance();if u.is_null(){return false;}
    let vars=u.get_variable();!vars.is_null()&&vars.is_exist("G_APCampaignLedger")
}




