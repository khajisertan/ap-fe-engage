// Mock weapon choices are local to one Engage preview. The managed selector rows
// retain their UnitItems, including mock weapons which never enter the inventory.
use super::*;
use engage::app::{
    basicitemmenucontent::{BasicItemMenuContent, IBasicItemMenuContentMethods},
    basicmenu::{BasicMenu, IBasicMenu, IBasicMenuMethods},
    basicmenuitem::{BasicMenuItem, IBasicMenuItem},
    unititem::{IUnitItemMethods, UnitItem},
    unititememptymenuitem::{IUnitItemEmptyMenuItem, UnitItemEmptyMenuItem},
    unititemmenu::{UnitItemMenu_RequestCloseEventHandler, UnitItemMenu_SelectEventHandler},
};
use engage::system::collections::generic::list_1::{IList_1Methods, List_1};
use engage::{BasicMenuExt, BasicMenuItemAttribute, BasicMenuResult};
use std::cell::Cell;
use unity::{FromIlInstance, IlNull};

#[cfg(feature = "engagelink-preview-fixture")]
const TOMES: [&str; 2] = ["IID_ボルガノン", "IID_エルサンダー"];
#[cfg(feature = "engagelink-preview-fixture")]
#[derive(Clone, Copy, Default)]
struct Pair { lead: i32, partner: usize, root: i32 }
#[cfg(feature = "engagelink-preview-fixture")]
thread_local! { static PAIR: Cell<Pair> = const { Cell::new(Pair {lead:-1, partner:0, root:0}) }; }

#[cfg(feature = "engagelink-preview-fixture")]
pub(super) fn reset(unit: Unit) {
    PAIR.set(Pair { lead: unit.get_item_index_equipped(), ..Pair::default() });
    BasicItemMenuContent::load_prefab_async();
}

#[cfg(feature = "engagelink-preview-fixture")]
pub(super) fn attach(root: GameObject) {
    PAIR.set(Pair { root: root.get_instance_id(), ..PAIR.get() });
}

#[cfg(feature = "engagelink-preview-fixture")]
pub(super) fn selected() -> (i32, &'static str) {
    let pair = PAIR.get();
    (pair.lead, TOMES[pair.partner])
}

#[cfg(feature = "engagelink-preview-fixture")]
pub(super) fn show_forecast(text: &str) {
    let object = Object_2::find_object_from_instance_id(PAIR.get().root);
    if !object.is_null() {
        if let Some(root) = object.try_cast::<GameObject>() {
            let path = "WdwEngageList/Content/Viewport/Engage/Skill1/Skill3";
            if let Some(row) = child(root, path) {
                row.set_active(!text.is_empty());
                visible(row, "Icon", false);
                label(row, "SkillName/Name", text);
            }
        }
    }
}

#[cfg(feature = "engagelink-preview-fixture")]
fn redraw() {
    show_forecast("");
    let pair = PAIR.get();
    let object = Object_2::find_object_from_instance_id(pair.root);
    if object.is_null() { return; }
    let Some(root) = object.try_cast::<GameObject>() else { return; };
    let unit = MapMind::get_instance().get_unit();
    if unit.is_null() || pair.lead < 0 { return; }
    let lead = unit.get_item(pair.lead);
    if lead.is_null() || lead.is_empty() { return; }
    let path = "WdwEngageList/Content/Viewport/Engage/Item";
    for (i, iid) in [lead.get_iid().to_string(), TOMES[pair.partner].to_owned()].iter().enumerate() {
        if let Some(row) = child(root, &format!("{path}/Item{i}")) {
            weapon(row, iid, 0, None);
            if i == 0 { label(row, "Name", &lead.get_name(true).to_string()); }
        }
    }
}

extern "C" fn enable(_: BasicMenuItem, _: OptionalMethod) -> BasicMenuItemAttribute { BasicMenuItemAttribute::enable() }
pub(super) extern "C" fn show_detail(row: BasicMenuItem, _: OptionalMethod) {
    let menu = row.m_menu();
    if menu.is_null() { return; }
    let Some(content) = menu.m_menu_content().try_cast::<BasicItemMenuContent>() else { return; };
    let Some(holder) = row.try_cast::<UnitItemEmptyMenuItem>() else { return; };
    let item = holder.m_empty_unit_item();
    if item.is_null() || item.is_empty() { return; }
    let mind = MapMind::get_instance();
    if mind.is_null() { return; }
    let unit = mind.get_unit();
    if !unit.is_null() { content.set_detail(unit, item); }
}
extern "C" fn no_unit(_: BasicMenuItem, _: OptionalMethod) -> Unit { Unit::null() }
#[cfg(feature = "engagelink-preview-fixture")]
extern "C" fn choose(row: BasicMenuItem, _: OptionalMethod) -> BasicMenuResult {
    let Ok(index) = row.m_name().to_string().parse::<i32>() else { return BasicMenuResult::se_miss(); };
    let mut pair = PAIR.get();
    if index < 0 { pair.partner = (-index - 1) as usize; } else { pair.lead = index; }
    PAIR.set(pair);
    redraw();
    worker::log("engagelink_weapon_choice", serde_json::json!({"inventory_slot":pair.lead,"partner_iid":TOMES[pair.partner]}));
    BasicMenuResult::se_decide().with_close_this(true)
}

#[cfg(feature = "engagelink-preview-fixture")]
pub(super) fn open(seq: MapSequenceEngageConfirm, partner: bool) {
    let unit = MapMind::get_instance().get_unit();
    if unit.is_null() { return; }
    let rows = List_1::<BasicMenuItem>::new();
    let mut selected = 0;
    for i in 0..if partner { TOMES.len() } else { 8 } {
        let item = if partner {
            let Some(item) = UnitItem::instantiate() else { continue; };
            item.ctor_3(TOMES[i]);
            item
        } else {
            let item = unit.get_item(i as i32);
            if item.is_null() || item.is_empty() || !item.is_weapon() || !unit.can_item_equip(item, false, true) { continue; }
            item
        };
        if item.is_empty() { continue; }
        let row = weapon_row(item, if partner { -(i as i32)-1 } else { i as i32 }, unity::method_info!(choose,0));
        if (partner && i == PAIR.get().partner) || (!partner && i as i32 == PAIR.get().lead) { selected = rows.get_count(); }
        rows.add(row);
    }
    if rows.get_count() == 0 { return; }
    let content = BasicItemMenuContent::create();
    if content.is_null() { return; }
    // The mock has no combat unit yet. Native item-only mode uses the tome's own stats.
    if partner { content.change_is_performance_only(); }
    content.set_menu_title(if partner { "MockPartner's weapon" } else { "Alear's weapon" });
    let menu = <BasicMenu as BasicMenuExt>::build(rows, content.into());
    menu.create_bind(seq, BasicMenuExt::create_default_desc(menu), "EngageLinkWeapon");
    menu.set_select_index(selected);
    show_detail(rows.get_item(selected), None);
}

pub(super) fn weapon_row(item: UnitItem, index: i32, callback: &'static unity::il2cpp::MethodInfo) -> BasicMenuItem {
    let holder = UnitItemEmptyMenuItem::new(UnitItemMenu_SelectEventHandler::null(), UnitItemMenu_RequestCloseEventHandler::null());
    holder.set_m_empty_unit_item(item);
    let row: BasicMenuItem = holder.into();
    row.set_m_name(index.to_string().as_str().into());
    let class = row.override_class();
    class.override_virtual_method("GetUnit", unity::method_info!(no_unit,0));
    class.override_virtual_method("GetRecieverUnit", unity::method_info!(no_unit,0));
    class.override_virtual_method("BuildAttribute", unity::method_info!(enable,0));
    class.override_virtual_method("OnSelect", unity::method_info!(show_detail,0));
    class.override_virtual_method("ACall", callback);
    row
}
