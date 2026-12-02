/// Called immediately before CreatePlayerTeam("Player") fills the mission's
/// selectable formation rows. The native team builder places reserve actors.
pub fn fabrication_prep() -> Result<(), String> {
    use engage::app::{chapterdata::IChapterDataMethods, gamemode::GameMode};
    use engage_ap_campaign_core::deployment::{fabrication_count, ALEAR};
    let user = GameUserData::get_instance();
    if user.is_null() || user.get_game_mode() != GameMode::classic() {
        return Ok(());
    }
    let chapter = user.get_chapter();
    let mission = crate::routing::active_mission();
    let Some(intended) = engage_ap_campaign_core::deployment::intended_size(mission) else { return Ok(()) };
    if chapter.is_null() || chapter.get_cid().to_string() != engage_ap_campaign_core::mission::chapter_id(mission) {
        return Ok(());
    }
    let (run, owned) = context()?;
    if !run.binding.contract.fabrication_backfill { return Ok(()); }
    let pool = units()?;
    let mut living = BTreeSet::new();
    let mut dead = BTreeSet::new();
    let mut coverage=[0usize;9];
    let mut alear_level = None;
    for &u in &pool {
        let Some(id) = pid(u) else { continue };
        if !owned.contains(&id) || !engage_ap_campaign_core::deployment::permanent_slot_eligible(mission, &id) || u.check_status(Unit_Status::dispos_guset()) { continue; }
        match u.get_force_type().value {
            0 | 3 if !u.is_dead() => {
                if id == ALEAR { alear_level = Some(u.get_level() + u.get_internal_level()); }
                if living.insert(id) {
                    let mut kinds=BTreeSet::new();
                    for slot in 0..8 {
                        let item=u.get_item(slot);
                        if !real_item(item) || !u.can_item_equip(item,true,true) {continue;}
                        let kind=item.m_item().get_kind().value as usize;
                        if kind==7 && !matches!(item.m_item().get_use_type().value,2|3){continue;}
                        if kind < coverage.len() {kinds.insert(kind);}
                    }
                    for k in kinds {coverage[k]+=1;}
                }
            }
            4 if u.is_dead() => { dead.insert(id); }
            _ => {}
        }
    }
    let count = fabrication_count(true, intended, living.len(), dead.len());
    worker::log("fabrication_prep_allocation", json!({"mission":mission,"intended":intended,"floor":intended.saturating_sub(2),"living":living,"casualties":dead,"count":count}));
    if count == 0 { return Ok(()); }
    if let Some(prior)=read_at(&run,FAB_KEY)? {
        return match prior.phase {
            Phase::Active | Phase::Closed => Ok(()),
            _ => Err("Incomplete Fabrication setup. Reload the mission checkpoint.".into()),
        };
    }
    if !TRANSFER_GUARDS_READY.load(Ordering::Acquire){return Err("Guest equipment guards unavailable".into());}
    if read(&run)?.is_some_and(|j|j.plan.schema==5){return Ok(());}
    // Fell Xenologues normalize the roster to HoldLevel; their ordinary
    // RecommendedLevel is 1 even on maps with promoted units.
    let mission_level = if engage_ap_campaign_core::dlc_routes::is_xenologue(mission) {
        chapter.get_hold_level()
    } else {
        chapter.get_recommended_level()
    };
    let mission_level = i32::from(mission_level);
    let alear = alear_level.ok_or("Alear missing during Fabrication setup")?;
    if mission_level<1 || alear<1 {return Err("Invalid Fabrication level inputs".into());}
    let level=((mission_level+alear.min(mission_level))/2).min(40) as u8;
    let occupied=pool.iter().filter(|u|u.get_force_type().value!=7).filter_map(|u|pid(*u)).chain(owned).collect();
    let plan=Plan::fabrication_team(&run.binding,mission,count,level,&occupied,coverage).map_err(str::to_owned)?;
    if UnitPool::get_count(1u32<<7)<count as i32 {return Err("Not enough empty unit records for Fabrications".into());}
    for g in &plan.guests {
        if StructData_1::<PersonData>::try_get(g.pid.as_str().into()).is_null()
            || StructData_1::<JobData>::try_get(g.class.as_str().into()).is_null()
            || g.kit.iter().any(|iid|StructData_1::<engage::app::itemdata::ItemData>::try_get(iid.as_str().into()).is_null()) {
            return Err("Fabrication actor, class or kit unavailable".into());
        }
    }
    let mut journal=Journal{plan,phase:Phase::Spawning,equipment:None};
    write(&journal)?;
    ATTEMPT_BLOCKED.store(true, Ordering::Release);
    for g in &journal.plan.guests {spawn_fabrication(g)?;}
    let owners:BTreeSet<_>=journal.plan.guests.iter().map(|g|format!("guest:{}",g.pid)).collect();
    journal.equipment=Some(equipment_snapshot()?.into_iter().filter(|row|owners.contains(&row.owner)).collect());
    journal.phase = Phase::Active;
    write(&journal)?;
    ATTEMPT_BLOCKED.store(false, Ordering::Release);
    worker::log("fabrication_prep_ready",json!({"mission":mission,"count":count,"level":level,"guests":journal.plan.guests}));
    Ok(())
}

fn spawn_fabrication(g:&engage_ap_campaign_core::catalogue::RecruitPlan)->Result<(),String>{
    let person=StructData_1::<PersonData>::try_get(g.pid.as_str().into());
    let job=StructData_1::<JobData>::try_get(g.class.as_str().into());
    let unit=UnitPool::get_first(1u32<<7,0);
    if unit.is_null(){return Err("Fabrication reserve allocation failed".into());}
    unit.create(person,job,i32::from(g.displayed_level),Random_2::get_game());
    unit.set_internal_level(i32::from(g.internal_level));
    unit.set_status(Unit_Status::dispos_guset());
    unit.set_skill_point(0);
    unit.set_hp(unit.get_max_hp());
    for slot in 0..8 {
        let item=unit.get_item(slot);
        if real_item(item){item.dispose();}
    }
    unit.item_close_up();
    for id in &g.kit {
        let slot=unit.item_add(id.as_str());
        if !(0..8).contains(&slot){return Err("Fabrication loan kit did not fit".into());}
        let item=unit.get_item(slot);
        if item.is_null()||item.m_item().is_null()||item.m_item().get_iid().to_string()!=*id {
            return Err("Fabrication loan item readback failed".into());
        }
    }
    if !unit.item_equip(){return Err("Fabrication could not equip its loan weapon".into());}
    unit.transfer(Force_Type::absent(),true);
    if pid(unit).as_deref()!=Some(g.pid.as_str()) || unit.get_force_type().value!=3 ||
        !unit.check_status(Unit_Status::dispos_guset()) || unit.get_level()!=i32::from(g.displayed_level) {
        return Err("Fabrication reserve placement failed".into());
    }
    Ok(())
}
