//! MockPartner owns a chapter-local link. The equipped ring supplies the meter only.
use super::*;
use engage::app::{
    basicmenuitem::{BasicMenuItem, IBasicMenuItem},
    gameuserdata::{GameUserData, IGameUserDataMethods},
    gamevariable::{GameVariable, IGameVariableMethods},
    mapunitcommandmenu::{MapUnitCommandMenu, MapUnitCommandMenu_EngageAttackMenuItem,
        MapUnitCommandMenu_EngageStartMenuItem, MapUnitCommandMenu_EngageLinkMenuItem},
    mapsituation::{IMapSituationMethods, MapSituation},
    mapbasicmenu::MapBasicMenu, basicmenucontent::BasicMenuContent,
    unititem::IUnitItemMethods,
};
use engage::system::collections::generic::list_1::{IList_1Methods, List_1};
use engage::{BasicMenuItemAttribute, BasicMenuResult};
use unity::Il2CppString;
use std::cell::Cell;
use engage::app::mapmind::MapMind_CommandStack;

// Keep only identities for comparison. The game owns all three objects.
#[derive(Clone, Copy)]
struct PendingLink { unit: usize, map: usize, variables: usize, value: i32 }
thread_local! { static PENDING: Cell<Option<PendingLink>> = const { Cell::new(None) }; }

pub(super) fn discard_pending() { PENDING.set(None); }

fn pending_value(unit: Unit, map: MapSituation, vars: GameVariable) -> Option<i32> {
    let p = PENDING.get()?;
    (p.unit == unit.as_instance().as_ptr() as usize && p.map == map.as_instance().as_ptr() as usize
        && p.variables == vars.as_instance().as_ptr() as usize && p.value / 16 == map.get_turn()).then_some(p.value)
}

// Native chapter variables follow mid-battle saves, rewinds and mission resets.
const KEY: &str = "AP_EngageLinkMockV2";
const LEGACY_KEY: &str = "AP_EngageLinkMock";
const MOCK_TURNS: i32 = 3;

fn variables() -> Option<GameVariable> {
    let user = GameUserData::get_instance();
    if user.is_null() { return None; }
    let vars = user.get_variable();
    (!vars.is_null()).then_some(vars)
}

pub(super) fn spent() -> bool {
    variables().is_some_and(|v| v.is_exist(KEY) || v.is_exist(LEGACY_KEY))
}

pub(super) fn activate() -> Result<(), &'static str> {
    let unit = actor().ok_or("Alear unavailable")?;
    let vars = variables().ok_or("Map unavailable")?;
    let map = MapSituation::get_instance();
    if map.is_null() || spent() { return Err("EngageLink unavailable"); }
    let (slot, tome) = weapons::selected();
    if !(0..8).contains(&slot) { return Err("Select a usable weapon"); }
    let item = unit.get_item(slot);
    if item.is_null() || item.is_empty() || !item.is_weapon() || !unit.can_item_equip(item, false, true) {
        return Err("Select a usable weapon");
    }
    let turn = map.get_turn();
    let selection = slot + 8 * i32::from(tome == "IID_エルサンダー");
    let value = turn.checked_mul(16).and_then(|v| v.checked_add(selection))
        .filter(|_| turn >= 0).ok_or("Map turn unavailable")?;
    PENDING.set(Some(PendingLink { unit: unit.as_instance().as_ptr() as usize,
        map: map.as_instance().as_ptr() as usize, variables: vars.as_instance().as_ptr() as usize, value }));
    worker::log("engagelink_mock_staged", serde_json::json!({"partner":"MockPartner","slot":slot,"tome":tome,"turn":turn}));
    Ok(())
}

fn actor() -> Option<Unit> {
    let mind = MapMind::get_instance();
    if mind.is_null() { return None; }
    let u = mind.get_unit();
    (!u.is_null() && !u.get_person().is_null() && u.get_person().is_hero()).then_some(u)
}

fn choices() -> Option<(i32, &'static str)> {
    let unit = actor()?;
    let vars = variables()?;
    let map = MapSituation::get_instance();
    if map.is_null() { return None; }
    let value = if vars.is_exist(KEY) { vars.get_number(KEY) } else { pending_value(unit, map, vars)? };
    if value < 0 || !(0..MOCK_TURNS).contains(&(map.get_turn() - value / 16)) { return None; }
    Some((value % 8, if value % 16 >= 8 { "IID_エルサンダー" } else { "IID_ボルガノン" }))
}

fn commit_pending(unit: Unit) {
    if PENDING.get().is_none() { return; }
    let Some(vars) = variables() else { return; };
    let map = MapSituation::get_instance();
    if map.is_null() { return; }
    let Some(value) = pending_value(unit, map, vars) else { return; };
    discard_pending();
    if !vars.is_exist(KEY) && vars.entry(KEY, value) {
        unit.set_engage_count(0);
        worker::log("engagelink_mock_committed", serde_json::json!({"choices":value}));
    }
}

fn has_pending() -> bool { PENDING.get().is_some() }
include!("engagelink_commit_hooks.rs");

extern "C" fn name(_: BasicMenuItem, _: OptionalMethod) -> Il2CppString { ATTACK_NAME.into() }
extern "C" fn help(_: BasicMenuItem, _: OptionalMethod) -> Il2CppString {
    "Forecast the linked Alears' attack.".into()
}
extern "C" fn attribute(_: BasicMenuItem, _: OptionalMethod) -> BasicMenuItemAttribute {
    if choices().is_some() { BasicMenuItemAttribute::enable() } else { BasicMenuItemAttribute::hide() }
}
extern "C" fn select(row: BasicMenuItem, _: OptionalMethod) -> BasicMenuResult {
    let Some((slot, tome)) = choices() else { return BasicMenuResult::se_miss(); };
    let menu = row.m_menu();
    if menu.is_null() { return BasicMenuResult::se_miss(); }
    let result = blast::forecast(slot, tome);
    crate::depart_menu::explain(menu.into(), &format!("{ATTACK_NAME}\n{result}"));
    BasicMenuResult::se_decide()
}

// CreateBind inlines the derived constructor and calls the base at 0x202c268.
#[skyline::hook(offset = 0x1f036a0)]
fn commands(menu: MapBasicMenu, rows: List_1<BasicMenuItem>, content: BasicMenuContent, method: OptionalMethod) {
    if menu.is_null() || menu.try_cast::<MapUnitCommandMenu>().is_none() || rows.is_null() {
        return call_original!(menu, rows, content, method);
    }
    if choices().is_some() {
        // Block a second transformation even if a map effect refills the meter.
        for index in (0..rows.get_count()).rev() {
            let entry = rows.get_item(index);
            if !entry.is_null() && (entry.try_cast::<MapUnitCommandMenu_EngageStartMenuItem>().is_some() ||
                entry.try_cast::<MapUnitCommandMenu_EngageLinkMenuItem>().is_some()) {
                rows.remove_at(index);
            }
        }
        let row: BasicMenuItem = MapUnitCommandMenu_EngageAttackMenuItem::new().into();
        let class = row.override_class();
        class.override_virtual_method("GetName", unity::method_info!(name,0));
        class.override_virtual_method("GetCommandHelp", unity::method_info!(help,0));
        class.override_virtual_method("BuildAttribute", unity::method_info!(attribute,0));
        class.override_virtual_method("GetMapAttribute", unity::method_info!(attribute,0));
        class.override_virtual_method("ACall", unity::method_info!(select,0));
        rows.insert(0, row);
    }
    call_original!(menu, rows, content, method);
}

pub(super) fn install() { skyline::install_hooks!(commands, decide_target, decide_stack, cancel_move); }
