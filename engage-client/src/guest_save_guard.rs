//! Guard battle Suspend and Somniel Save during recovery or uncertain delivery.
use engage::app::{
    basicmenu::BasicMenu_Result,
    basicmenuitem::{BasicMenuItem, BasicMenuItem_Attribute},
    hubmenu::HubMenu_SaveItem,
    mapsystemmenu::MapSystemMenu_TemporarySaveItem,
};
use engage_ap_runtime::{campaign as ui, worker};
use serde_json::json;
use std::sync::atomic::{AtomicBool, Ordering};
use unity::{Il2CppString, OptionalMethod};

static REPORTED: AtomicBool = AtomicBool::new(false);
fn loot_blocked() -> bool {
    crate::loot_checks::recovery_blocked()
}

fn blocked(stage: &str) -> bool {
    let blocked = crate::guest_runtime::restore_blocked()
        || crate::guest_rewind::held()
        || loot_blocked()
        || (!crate::lua_bridge::available() && crate::general_grants::blocks_missions());
    if !blocked {
        REPORTED.store(false, Ordering::Release);
    } else if !REPORTED.swap(true, Ordering::AcqRel) {
        worker::log("guest_suspend_blocked", json!({"stage":stage}));
    }
    blocked
}

extern "C" fn attribute(
    this: MapSystemMenu_TemporarySaveItem,
    _: OptionalMethod,
) -> BasicMenuItem_Attribute {
    if blocked("menu_attribute") {
        return BasicMenuItem_Attribute::disable();
    }
    unsafe { MapSystemMenu_TemporarySaveItem::get_map_attribute(this) }
}

extern "C" fn activate(
    this: MapSystemMenu_TemporarySaveItem,
    _: OptionalMethod,
) -> BasicMenu_Result {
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
    unsafe { MapSystemMenu_TemporarySaveItem::a_call(this) }
}

extern "C" fn help(this: MapSystemMenu_TemporarySaveItem, _: OptionalMethod) -> Il2CppString {
    if !crate::lua_bridge::available() && crate::general_grants::blocks_missions() {
        return crate::lua_bridge_policy::UNAVAILABLE.into();
    }
    if loot_blocked() {
        return "Saving is blocked because AP loot recovery could not be recorded. Load before collecting it.".into();
    }
    if crate::guest_runtime::restore_blocked() || crate::guest_rewind::held() {
        return "Saving is blocked until guest recovery completes. Load a clean checkpoint without saving.".into();
    }
    unsafe { MapSystemMenu_TemporarySaveItem::get_help_text(this) }
}

const DELIVERY_HELP: &str =
    "AP item delivery is uncertain. Close the game and load a save from before delivery.";

extern "C" fn hub_save_attribute(
    this: HubMenu_SaveItem,
    _: OptionalMethod,
) -> BasicMenuItem_Attribute {
    if crate::general_grants::delivery_save_blocked() {
        return BasicMenuItem_Attribute::disable();
    }
    unsafe { HubMenu_SaveItem::build_attribute(this) }
}

extern "C" fn hub_save_activate(this: HubMenu_SaveItem, _: OptionalMethod) -> BasicMenu_Result {
    if crate::general_grants::delivery_save_blocked() {
        ui::delivery_blocked(DELIVERY_HELP);
        return BasicMenu_Result::se_miss();
    }
    unsafe { HubMenu_SaveItem::a_call(this) }
}

extern "C" fn hub_save_help(this: HubMenu_SaveItem, _: OptionalMethod) -> Il2CppString {
    if crate::general_grants::delivery_save_blocked() {
        return DELIVERY_HELP.into();
    }
    unsafe { HubMenu_SaveItem::get_help_text(this) }
}

pub(crate) fn bind_suspend(row: BasicMenuItem) {
    static SUSPEND: std::sync::OnceLock<unity::Class> = std::sync::OnceLock::new();
    crate::menu_rows::bind::<MapSystemMenu_TemporarySaveItem, _>(row, &SUSPEND, || {
        [
            (
                MapSystemMenu_TemporarySaveItem::get_map_attribute_method_info(),
                unity::method_info!(attribute, 0),
            ),
            (
                MapSystemMenu_TemporarySaveItem::get_help_text_method_info(),
                unity::method_info!(help, 0),
            ),
            (
                MapSystemMenu_TemporarySaveItem::a_call_method_info(),
                unity::method_info!(activate, 0),
            ),
        ]
    });
}

pub(crate) fn bind_save(row: BasicMenuItem) {
    static SAVE: std::sync::OnceLock<unity::Class> = std::sync::OnceLock::new();
    crate::menu_rows::bind::<HubMenu_SaveItem, _>(row, &SAVE, || {
        [
            (
                HubMenu_SaveItem::build_attribute_method_info(),
                unity::method_info!(hub_save_attribute, 0),
            ),
            (
                HubMenu_SaveItem::get_help_text_method_info(),
                unity::method_info!(hub_save_help, 0),
            ),
            (
                HubMenu_SaveItem::a_call_method_info(),
                unity::method_info!(hub_save_activate, 0),
            ),
        ]
    });
}
