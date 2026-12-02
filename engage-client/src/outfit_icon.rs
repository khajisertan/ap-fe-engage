//! Resolve roster silhouettes using the recruit's own class or movement sprites.

use engage::app::{
    jobdata::IJobDataMethods,
    persondata::IPersonDataMethods,
    unit::{IUnitMethods, Unit},
    uniticon::{IUnitIcon, IUnitIconMethods, UnitIcon},
};
use std::sync::atomic::{AtomicBool, Ordering};
use unity::{Cast, OptionalMethod};

static INSTALLED: AtomicBool = AtomicBool::new(false);

// Each of these unarmed job sprites exists for every AP recruit's stock palette.
fn movement_sprite(movement: i32, female: bool) -> Option<&'static str> {
    match (movement, female) {
        (1, false) => Some("604SwordFighter"),
        (1, true) => Some("605SwordFighter"),
        (2, false) => Some("640Paladin"),
        (2, true) => Some("641Paladin"),
        (3, false) => Some("653DragonKnight"),
        (3, true) => Some("654DragonKnight"),
        _ => None,
    }
}

// Engage 2.0.0 UnitIcon.SetIcon(Unit).
#[skyline::hook(offset = 0x01f807b0)]
fn set_icon(this: UnitIcon, unit: Unit, method: OptionalMethod) {
    call_original!(this, unit, method);
    if this.is_null() || unit.is_null() || unit.is_engaging_2() {
        return;
    }
    let icon = this.m_icon_name();
    if icon.is_null() || !icon.to_string().contains("000Dummy") {
        return;
    }
    let person = unit.get_person();
    let job = unit.get_job();
    if person.is_null() || job.is_null() || !matches!(unit.get_force_type().value, 0 | 3) {
        return;
    }
    let pid = person.get_pid();
    let original = person.get_unit_icon_id();
    if pid.is_null() || original.is_null() {
        return;
    }
    let pid = pid.to_string();
    if !engage_ap_campaign_core::catalogue::catalogue().playable().any(|c| c.id == pid) {
        return;
    }
    let female = match unit.get_dress_gender().value {
        1 => false,
        2 => true,
        _ => return,
    };
    let palette = UnitIcon::convert_person_icon_id(original, female);
    if palette.is_null() { return; }
    let palette = palette.to_string();
    let try_job = |id: &str| {
        let key = format!("{palette}_{id}_NoWeapon");
        this.try_set(key.as_str(), palette.as_str())
    };
    let exact = job.get_unit_icon_id(female);
    if !exact.is_null() && try_job(&exact.to_string()) {
        return;
    }
    if let Some(id) = movement_sprite(job.get_move_type().value, female) {
        try_job(id);
    }
}

pub fn install() {
    if INSTALLED.swap(true, Ordering::Relaxed) {
        return;
    }
    if UnitIcon::set_icon_method_info().method_ptr as usize != unity::module_base() + 0x01f807b0 {
        println!("[AP Class Outfits] UnitIcon.SetIcon mismatch; icon adapter unavailable");
        return;
    }
    skyline::install_hooks!(set_icon);
}
