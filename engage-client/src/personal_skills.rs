//! Reconcile shared native templates with the selected save's permanent roster.
use engage::app::{
    persondata::{IPersonDataMethods, PersonData},
    skillarray::{ISkillArray, ISkillArrayMethods, SkillArray_Entity},
    skilldata::ISkillDataMethods,
    structdata_1::{IStructData_1Methods, StructData_1},
    unit::IUnitMethods,
    unitpool::UnitPool,
};
use engage::ext::List_1Ext;
use engage_ap_campaign_core::personal_skills::Swap;
use engage_ap_runtime::worker;
use serde_json::json;
use std::{collections::BTreeMap, sync::Mutex};
use unity::Cast;

static ACTIVE: Mutex<BTreeMap<String, Swap>> = Mutex::new(BTreeMap::new());

fn replace(pid: &str, from: &str, to: &str) -> Result<(), &'static str> {
    let person = StructData_1::<PersonData>::try_get(pid.into());
    if person.is_null() {
        return Err("character template unavailable");
    }
    let skills = person.get_common_skills();
    if skills.is_null() || skills.m_list().is_null() || skills.test(to) {
        return Err("unexpected personal skill array");
    }
    let mut original: SkillArray_Entity = skills.m_list().iter().find(|row| {
        let mut row = *row;
        let data = row.get_skill();
        !data.is_null() && data.get_sid().to_string() == from
    }).ok_or("expected personal skill missing")?;
    let count = skills.m_list().count();
    let category = original.get_category();
    let age = original.get_age();
    if !skills.remove(from) {
        return Err("could not remove previous personal skill");
    }
    let remaining = skills.m_list().count();
    if skills.add(to, category, age) && skills.test(to) && !skills.test(from)
        && remaining == count - 1 && skills.m_list().count() == count
    {
        Ok(())
    } else {
        if skills.test(to) { skills.remove(to); }
        if !skills.add(from, category, age) || !skills.test(from) || skills.m_list().count() != count {
            return Err("personal skill rollback failed");
        }
        Err("personal skill replacement failed")
    }
}

fn apply(pid: &str, from: &str, to: &str) -> bool {
    match replace(pid, from, to) {
        Ok(()) => {
            worker::log("personal_skill_template_updated", json!({"pid":pid,"from":from,"to":to}));
            true
        }
        Err(reason) => {
            worker::log("personal_skill_template_refused", json!({"pid":pid,"from":from,"to":to,"reason":reason}));
            false
        }
    }
}

// Called on game-thread save and ownership transitions.
pub fn reconcile(mut desired: BTreeMap<String, Swap>, refresh_unchanged: bool) {
    let mut active = ACTIVE.lock().unwrap();
    let mut refresh = BTreeMap::new();
    active.retain(|pid, swap| {
        if desired.get(pid) == Some(swap) {
            desired.remove(pid);
            if refresh_unchanged { refresh.insert(pid.clone(), swap.replacement); }
            return true;
        }
        if apply(pid, swap.replacement, swap.original) {
            refresh.insert(pid.clone(), swap.original);
            false
        } else {
            true
        }
    });
    for (pid, swap) in desired {
        if !active.contains_key(&pid) && apply(&pid, swap.original, swap.replacement) {
            refresh.insert(pid.clone(), swap.replacement);
            active.insert(pid, swap);
        }
    }
    drop(active);
    if refresh.is_empty() { return; }
    let units = UnitPool::s_units();
    if units.is_null() { return; }
    for unit in units.iter().filter(|unit| !unit.is_null() && unit.get_force_type().value != 7) {
        let person = unit.get_person();
        if person.is_null() || person.get_pid().is_null() { continue; }
        let pid = person.get_pid().to_string();
        if let Some(sid) = refresh.get(&pid) {
            unit.update_state();
            worker::log("personal_skill_unit_readback", json!({
                "pid":pid, "index":unit.get_index(), "sid":sid, "present":unit.has_skill_2(*sid),
            }));
        }
    }
}
