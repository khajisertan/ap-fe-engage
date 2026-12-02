//! Read-only saved inventory telemetry; never initializes or edits inventory.
use engage::app::{
    itemdata::IItemDataMethods,
    persondata::IPersonDataMethods,
    transporter::{ITransporter_Data, Transporter},
    unit::{IUnit, IUnitMethods},
    unititem::{IUnitItem, UnitItem},
    unititemlist::IUnitItemList,
    unitpool::UnitPool,
};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use unity::{Cast, ClassIdentity};
fn item(value: UnitItem) -> Option<(String, Value)> {
    if value.is_null() || value.m_index() == 0 || value.m_item().is_null() {
        return None;
    }
    let iid = value.m_item().get_iid();
    if iid.is_null() {
        return None;
    }
    let iid = iid.to_string();
    Some((
        iid.clone(),
        json!({"iid":iid,"uses":value.m_endurance(),"refine":value.m_refine_level(),"emblem_linked":!value.m_god_unit().is_null(),"placeholder":iid == "IID_エンゲージ枠"}),
    ))
}
fn stage(name: &str, sequence: u64) {
    let body = json!({"version":env!("CARGO_PKG_VERSION"),"stage":name,"sequence":sequence})
        .to_string()
        + "\n";
    let _ = crate::diagnostic_trace::append("inventory-trace.jsonl", body.as_bytes());
}
fn snapshot(trace_sequence: Option<u64>, include_defeated: bool) -> Option<Value> {
    let trace = |name: &str| {
        if let Some(sequence) = trace_sequence {
            stage(name, sequence);
        }
    };
    trace("pool");
    let pool = UnitPool::s_units();
    if pool.is_null() {
        return None;
    }
    let mut counts = BTreeMap::<String, usize>::new();
    let mut complete = true;
    let mut units = Vec::new();
    let expanded=crate::missions::enabled();
    // Engage 2.0.0 UnitItemList ctor allocates eight entries (0x1fb3450).
    // ItemMax is not safely readable through the generated static accessor.
    let array_slots = 8usize;
    for unit in pool.iter().filter(|u| !u.is_null()) {
        let person = unit.get_person();
        if person.is_null() || person.get_pid().is_null() {
            continue;
        }
        let pid = person.get_pid().to_string();
        let tracked=crate::ownership_policy::party_character(&pid) || {
            
            {expanded&&engage_ap_campaign_core::catalogue::catalogue().playable().any(|c|c.id==pid)}
            
        };
        let force = unit.get_force_type().value;
        if !tracked || !(matches!(force, 0 | 2 | 3) || include_defeated && force == 4) {
            continue;
        }
        if trace_sequence.is_some() {
            trace(&format!("unit:{}", unit.get_index()));
        }
        let list = unit.m_item_list();
        let mut entries = Vec::new();
        let available = !list.is_null() && !list.m_unit_items().is_null();
        if available {
            complete &= list.m_unit_items().iter().count() == array_slots;
            for (slot, value) in list.m_unit_items().iter().take(array_slots).enumerate() {
                if let Some((iid, data)) = item(value) {
                    if data["emblem_linked"] == false && data["placeholder"] == false {
                        *counts.entry(iid).or_default() += 1;
                    }
                    entries.push(json!({"slot":slot,"item":data}));
                }
            }
        } else {
            complete = false;
        }
        units.push(
            json!({"pid":pid,"unit_index":unit.get_index(),"force":unit.get_force_type().value,
            "level":unit.get_level(),"exp":unit.get_exp(),"available":available,"items":entries}),
        );
    }
    trace("convoy_static");
    // A null static block must be checked BEFORE the generated getter.
    let convoy = if Transporter::class().raw().static_fields.is_null() {
        unity::Array::null()
    } else {
        Transporter::s_data()
    };
    trace("convoy_rows");
    let mut stored = Vec::new();
    if convoy.is_null() {
        complete = false;
    } else {
        for (slot, row) in convoy.iter().enumerate() {
            if row.is_null() {
                continue;
            }
            if let Some((iid, data)) = item(row.m_unit_item()) {
                if data["emblem_linked"] == false && data["placeholder"] == false {
                    *counts.entry(iid).or_default() += 1;
                }
                stored.push(json!({"slot":slot,"item":data}));
            }
        }
    }
    trace("serialize");
    Some(json!({"complete":complete,"array_slots":array_slots,"units":units,
        "roster_scope":if include_defeated{"base_catalogue_force_0_2_3_4"}else if expanded{"base_catalogue_force_0_2_3"}else{"opening_seven_force_0_2_3"},
        "convoy_available":!convoy.is_null(),"convoy":stored,"physical_item_counts":counts}))
}


pub fn mission_exit_snapshot() -> Option<Value> {
    if crate::diagnostic_trace::enabled() { snapshot(None, true) } else { None }
}

pub fn capture(event: &str, sequence: u64, slot: Option<i32>) {
    if !crate::diagnostic_trace::enabled() {
        return;
    }
    let Some(mut snapshot) = snapshot(Some(sequence), false) else { return; };
    snapshot["version"] = json!(env!("CARGO_PKG_VERSION"));
    snapshot["event"] = json!(event);
    snapshot["observation_sequence"] = json!(sequence);
    snapshot["internal_save_slot"] = json!(slot);
    let body = snapshot.to_string() + "\n";
    let _ = crate::diagnostic_trace::append("inventory.jsonl", body.as_bytes());
}
