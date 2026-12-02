//! Refuse the native battle Suspend action while guest recovery is unsafe.
use engage::app::{basicmenu::BasicMenu_Result, basicmenuitem::BasicMenuItem_Attribute, hubmenu::HubMenu_SaveItem,
    mapsystemmenu::MapSystemMenu_TemporarySaveItem};
use engage_ap_runtime::{campaign as ui, worker};
use serde_json::json;
use unity::{Il2CppString, OptionalMethod};
use std::sync::atomic::{AtomicBool,Ordering};

static REPORTED:AtomicBool=AtomicBool::new(false);
fn loot_blocked() -> bool {
    
    { crate::loot_checks::recovery_blocked() }
    
}

fn blocked(stage:&str)->bool {
    let blocked=crate::guest_runtime::restore_blocked() || crate::guest_rewind::held() || loot_blocked()
        || (!crate::lua_bridge::available() && crate::general_grants::blocks_missions());
    if !blocked { REPORTED.store(false,Ordering::Release); }
    else if !REPORTED.swap(true,Ordering::AcqRel) { worker::log("guest_suspend_blocked",json!({"stage":stage})); }
    blocked
}

#[skyline::hook(offset=(MapSystemMenu_TemporarySaveItem::get_map_attribute_method_info().method_ptr as usize)-unity::module_base())]
fn attribute(this:MapSystemMenu_TemporarySaveItem,method:OptionalMethod)->BasicMenuItem_Attribute {
    if blocked("menu_attribute") {
        return BasicMenuItem_Attribute::disable();
    }
    call_original!(this,method)
}

#[skyline::hook(offset=(MapSystemMenu_TemporarySaveItem::a_call_method_info().method_ptr as usize)-unity::module_base())]
fn activate(this:MapSystemMenu_TemporarySaveItem,method:OptionalMethod)->BasicMenu_Result {
    if blocked("menu_activate") {
        ui::delivery_blocked(if !crate::lua_bridge::available() {
            crate::lua_bridge_policy::UNAVAILABLE
        } else if loot_blocked() {
            "AP loot recovery could not be saved. Close without saving and load before collecting it."
        } else {
            "Guest recovery is required. Close without saving and load a clean checkpoint."
        });
        return BasicMenu_Result::se_miss();
    }
    call_original!(this,method)
}

#[skyline::hook(offset=(MapSystemMenu_TemporarySaveItem::get_help_text_method_info().method_ptr as usize)-unity::module_base())]
fn help(this:MapSystemMenu_TemporarySaveItem,method:OptionalMethod)->Il2CppString {
    if !crate::lua_bridge::available() && crate::general_grants::blocks_missions() {
        return crate::lua_bridge_policy::UNAVAILABLE.into();
    }
    if loot_blocked() {
        return "Saving is blocked because AP loot recovery could not be recorded. Load before collecting it.".into();
    }
    if crate::guest_runtime::restore_blocked() || crate::guest_rewind::held() {
        return "Saving is blocked until guest recovery completes. Load a clean checkpoint without saving.".into();
    }
    call_original!(this,method)
}

const DELIVERY_HELP: &str = "AP item delivery is uncertain. Close the game and load a save from before delivery.";

#[skyline::hook(offset=(HubMenu_SaveItem::build_attribute_method_info().method_ptr as usize)-unity::module_base())]
fn hub_save_attribute(this:HubMenu_SaveItem,method:OptionalMethod)->BasicMenuItem_Attribute {
    if crate::general_grants::delivery_save_blocked() { return BasicMenuItem_Attribute::disable(); }
    call_original!(this,method)
}

#[skyline::hook(offset=(HubMenu_SaveItem::a_call_method_info().method_ptr as usize)-unity::module_base())]
fn hub_save_activate(this:HubMenu_SaveItem,method:OptionalMethod)->BasicMenu_Result {
    if crate::general_grants::delivery_save_blocked() {
        ui::delivery_blocked(DELIVERY_HELP);
        return BasicMenu_Result::se_miss();
    }
    call_original!(this,method)
}

#[skyline::hook(offset=(HubMenu_SaveItem::get_help_text_method_info().method_ptr as usize)-unity::module_base())]
fn hub_save_help(this:HubMenu_SaveItem,method:OptionalMethod)->Il2CppString {
    if crate::general_grants::delivery_save_blocked() { return DELIVERY_HELP.into(); }
    call_original!(this,method)
}

pub fn install(){skyline::install_hooks!(attribute,activate,help,hub_save_attribute,hub_save_activate,hub_save_help);}
