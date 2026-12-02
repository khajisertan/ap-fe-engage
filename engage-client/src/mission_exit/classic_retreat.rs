use super::{Cause, GameMode, GameUserData, IGameUserDataMethods, ISingletonClass_1Methods};
use engage::app::{
    force::Force_Type, gamevariable::IGameVariableMethods,
    persondata::IPersonDataMethods, unit::{IUnitMethods, Unit, Unit_Status}, unitpool::UnitPool,
};
use engage_ap_campaign_core::run::Run;
use engage_ap_runtime::{general_delivery::SaveState, worker};
use engage_ap_campaign_core::deployment::RetreatBaseline as Baseline;
use std::{collections::{BTreeMap, BTreeSet}, sync::Mutex};
use unity::Cast;

const KEY: &str = "G_APClassicRetreatRosterV1";
static DISPLAYED: Mutex<Option<Preview>> = Mutex::new(None);

fn roster(ids: &BTreeSet<String>) -> Result<BTreeMap<String, Unit>, String> {
    let pool = UnitPool::s_units();
    if pool.is_null() { return Err("Classic roster unavailable".into()); }
    let mut rows = BTreeMap::new();
    for unit in pool.iter().filter(|u| !u.is_null() && matches!(u.get_force_type().value, 0|3|4)) {
        if unit.check_status(Unit_Status::dispos_guset()) { continue; }
        let person = unit.get_person();
        if person.is_null() || person.get_pid().is_null() { continue; }
        let id = person.get_pid().to_string();
        if ids.contains(&id) && rows.insert(id, unit).is_some() {
            return Err("Duplicate permanent actor in Classic retreat roster".into());
        }
    }
    Ok(rows)
}

pub(crate) fn record_retreat_roster(run: &Run, state: &SaveState) -> Result<(), String> {
    let user = GameUserData::get_instance();
    if user.get_game_mode() != GameMode::classic() { return Ok(()); }
    let owned = state.ownership(run).map_err(str::to_owned)?.characters;
    let living = roster(&owned)?.into_iter().filter(|(_, u)| !u.is_dead() && matches!(u.get_force_type().value,0|3))
        .map(|(id, _)| id).collect();
    let attempt = crate::mission_rewards::current_attempt(run)?;
    let baseline = Baseline { binding:run.binding.id(), mission:attempt.mission, attempt:attempt.id, living };
    let body = serde_json::to_string(&baseline).map_err(|e| e.to_string())?;
    let vars = user.get_variable();
    if vars.is_exist(KEY) { vars.set_string(KEY,body.as_str()); }
    else if !vars.entry_2(KEY,body.as_str()) { return Err("Could not record Classic retreat roster".into()); }
    let saved = vars.get_string(KEY);
    if saved.is_null() || saved.to_string()!=body { return Err("Classic retreat roster readback failed".into()); }
    Ok(())
}


pub(crate) fn launch_roster(run:&Run,mission:u8)->Result<Option<Baseline>,String>{
    let user=GameUserData::get_instance();
    if user.get_game_mode()!=GameMode::classic(){return Ok(None);}
    let attempt = crate::mission_rewards::current_attempt(run)?;
    let vars = user.get_variable();
    if !vars.is_exist(KEY) { return Err("This battle predates Classic Retreat. Start a fresh attempt from the Somniel.".into()); }
    let value = vars.get_string(KEY);
    if value.is_null() { return Err("Classic retreat roster unavailable".into()); }
    let baseline:Baseline = serde_json::from_str(&value.to_string()).map_err(|_|"Invalid Classic retreat roster")?;
    if baseline.binding!=run.binding.id() || baseline.mission!=mission || attempt.mission!=mission || baseline.attempt!=attempt.id {
        return Err("Classic retreat roster belongs to another attempt".into());
    }
    Ok(Some(baseline))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Preview {
    binding: String, attempt: u64, mission: u8,
    fallen: BTreeMap<String,String>,
}

pub(super) fn preview(cause: Cause, mission: u8) -> Result<Option<Preview>, String> {
    let user = GameUserData::get_instance();
    if cause == Cause::Defeat || user.get_game_mode()!=GameMode::classic() { return Ok(None); }
    let (run, _) = crate::general_grants::mission_snapshot(false)?;
    let baseline=launch_roster(&run,mission)?.ok_or("Classic launch roster unavailable")?;
    let attempt=crate::mission_rewards::current_attempt(&run)?;
    let mut fallen = BTreeMap::new();
    for (id, unit) in roster(&baseline.living)? {
        if unit.is_dead() && unit.get_force_type()==Force_Type::dead() {
            let name = unit.get_name();
            if name.is_null() { return Err("Fallen ally name unavailable".into()); }
            fallen.insert(id,name.to_string());
        }
    }
    Ok(Some(Preview { binding:baseline.binding, attempt:attempt.id, mission, fallen }))
}

pub(super) fn remember(preview: Option<Preview>) -> Option<String> {
    let text = preview.as_ref().filter(|p| !p.fallen.is_empty()).map(|p| {
        let mut names = p.fallen.values().take(5).cloned().collect::<Vec<_>>().join(", ");
        if p.fallen.len()>5 { names.push_str(&format!(" and {} more",p.fallen.len()-5)); }
        format!("Retreat to the Somniel?\nReturning alive: {names}.")
    });
    *DISPLAYED.lock().unwrap() = preview;
    text
}

pub(super) fn confirmed(cause: Cause, mission:u8) -> Result<Option<Preview>,String> {
    let current = preview(cause,mission)?;
    if cause!=Cause::Defeat && *DISPLAYED.lock().unwrap()!=current {
        return Err("Retreat outcome changed. Reopen Retreat to review it.".into());
    }
    Ok(current)
}

impl Preview {
    // Only read physical items. Native teardown should preserve the remaining
    // uses, refinements, engravings and owner without reconstructing any kit.
    pub(super) fn log_inventory(&self, phase: &str) {
        if self.fallen.is_empty() { return; }
        use crate::guest_runtime::equipment_row;
        use engage::app::transporter::{Transporter, ITransporter_Data};
        let Ok(units) = roster(&self.fallen.keys().cloned().collect()) else { return; };
        let mut kit = Vec::new();
        for (pid, unit) in units {
            for slot in 0..8 {
                kit.extend(equipment_row(pid.clone(), slot, unit.get_item(slot)));
            }
        }
        let storage = Transporter::s_data();
        let convoy = (!storage.is_null()).then(|| storage.iter().enumerate().filter(|(_, row)| !row.is_null())
            .filter_map(|(slot, row)| equipment_row("convoy".into(), slot as i32, row.m_unit_item())).collect::<Vec<_>>());
        worker::log("classic_retreat_inventory", serde_json::json!({"phase":phase,"mission":self.mission,
            "attempt":self.attempt,"kit":kit,"convoy":convoy}));
    }

    pub(super) fn settle(&self) -> Result<(),String> {
        let ids = self.fallen.keys().cloned().collect();
        let units = roster(&ids)?;
        if units.len()!=self.fallen.len() { return Err("Classic retreat casualty missing at map exit".into()); }
        for unit in units.values() {
            if unit.get_force_type()==Force_Type::dead() {
                unit.clear_status(Unit_Status::dead_mask());
                unit.transfer(Force_Type::absent(),true);
                unit.set_hp(unit.get_max_hp());
            }
            if unit.is_dead() || unit.get_force_type()!=Force_Type::absent() || unit.get_hp()<=0 {
                return Err("Classic retreat could not verify the restored ally".into());
            }
        }
        worker::log("classic_retreat_settled",serde_json::json!({"attempt":self.attempt,"mission":self.mission,
            "fallen":self.fallen,"outcome":"restore"}));
        Ok(())
    }
}
