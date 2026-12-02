use super::super::super::weapons;
use super::*;
use engage::app::unititememptymenuitem::{IUnitItemEmptyMenuItem, UnitItemEmptyMenuItem};
use engage::app::{
    basicitemmenucontent::{BasicItemMenuContent, IBasicItemMenuContentMethods},
    basicmenucontent::IBasicMenuContent,
    mapitemmenu::*,
    mapmind::MapMind_Type,
    maptarget::{IMapTargetMethods, IMapTarget_DataMethods, IMapTarget_DataSetMethods, MapTarget, MapTarget_ActionMask},
    mapsequencetargetselect::{IMapSequenceTargetSelect, IMapSequenceTargetSelectMethods, MapSequenceTargetSelect},
    mapunitcommandmenu::{MapUnitCommandMenu_AttackMenuItem, MapUnitCommandMenu_RodMenuItem},
    skilldata::SkillData,
};
use unity::FromIlInstance;
use engage::app::ut::Ut;
use engage::unity_engine::ui::layoutelement::{ILayoutElementMethods, LayoutElement};
use engage::unity_engine::{
    recttransform::{IRectTransformMethods, RectTransform},
    textanchor::TextAnchor,
    ui::layoutgroup::{ILayoutGroupMethods, LayoutGroup},
    vector2::Vector2,
};

#[derive(Clone, Copy, PartialEq)]
enum Menu {
    Items,
    Attack,
    Staff,
}

fn kit_value<T>(unit: Unit, read: impl FnOnce(&[Equipment]) -> T) -> Option<T> {
    ACTIVE.with(|state| {
        state
            .borrow()
            .as_ref()
            .filter(|s| s.key.0 == unit.as_instance().as_ptr() as usize)
            .map(|s| read(&s.gear))
    })
}

fn kit_size(unit: Unit) -> usize {
    kit_value(unit, |gear| gear.len()).unwrap_or(0)
}

pub(in super::super) fn large(unit: Unit) -> bool {
    kit_size(unit) > 3
}

pub(in super::super) fn preview(unit: Unit, index: usize) -> Option<UnitItem> {
    let gear = kit_value(unit, |gear| gear.get(index).cloned())??;
    let item = UnitItem::instantiate()?;
    IUnitItemMethods::ctor(item);
    fill(item, &gear, index, 0);
    (ordinal(item) == Some(index)).then_some(item)
}

// A row is identified by deployment ordinal even when several loans have
// the same IID. Never replace the equipped item or touch a carried slot.
fn slot(unit: Unit, index: usize) -> Option<(usize, bool)> {
    slot_except(unit, index, None)
}

fn slot_except(unit: Unit, index: usize, keep: Option<usize>) -> Option<(usize, bool)> {
    if unit.get_item_list().is_null() || unit.get_item_list().m_unit_items().is_null() {
        return None;
    }
    let items = unit.get_item_list().m_unit_items();
    items
        .iter()
        .position(|i| ordinal(i) == Some(index))
        .map(|i| (i, true))
        .or_else(|| {
            items
                .as_slice()
                .iter()
                .copied()
                .enumerate()
                .rposition(|(pos, i)| Some(pos) != keep && ordinal(i).is_some() && !i.get_is_equipped())
                .map(|i| (i, false))
        })
}

pub(in super::super) fn materialize(unit: Unit, index: usize) -> Option<i32> {
    let gear = kit_value(unit, |gear| gear.get(index).cloned())??;
    let (position, present) = slot(unit, index)?;
    if !present {
        let item = unit.get_item(position as i32);
        fill(item, &gear, index, position);
        if ordinal(item) != Some(index) {
            return None;
        }
    }
    Some(position as i32)
}

fn targeting(target: MapTarget, unit: Unit, kind: Menu, slot: i32) -> bool {
    let (mind, mask) = match kind {
        Menu::Attack => (MapMind_Type::attack(), MapTarget_ActionMask::attack_only()),
        Menu::Staff => (MapMind_Type::rod(), MapTarget_ActionMask::rod_only()),
        Menu::Items => return true,
    };
    target.reset_2(unit, mind, SkillData::null());
    target.set_position(unit.get_x(), unit.get_z());
    target.enumerate(mask);
    target.check_data_item_mask(slot)
}

// Enumerate against a private target dataset. The native target masks use
// physical slot bits, so install the candidate only for this synchronous read.
fn usable(unit: Unit, index: usize, kind: Menu) -> bool {
    let Some((position, present)) = slot(unit, index) else {
        return false;
    };
    let items = unit.get_item_list().m_unit_items();
    let prior = items.get(position);
    let candidate = if present {
        prior
    } else {
        let Some(item) = preview(unit, index) else {
            return false;
        };
        item
    };
    if (kind == Menu::Staff) != candidate.is_rod() {
        return false;
    }
    if !present {
        items.set(position, candidate);
    }
    let mask = MapTarget::weapon_mask();
    let valid = targeting(MapTarget::new(), unit, kind, position as i32);
    MapTarget::set_weapon_mask(mask);
    if !present {
        items.set(position, prior);
    }
    valid
}

fn row_kind(row: BasicMenuItem) -> Menu {
    if row.try_cast::<MapItemMenu_AttackMenuItem>().is_some() {
        Menu::Attack
    } else if row.try_cast::<MapItemMenu_RodMenuItem>().is_some() {
        Menu::Staff
    } else {
        Menu::Items
    }
}

fn choice(row: BasicMenuItem) -> Option<(Unit, usize)> {
    let unit = actor()?;
    if let Some(holder) = row.try_cast::<UnitItemEmptyMenuItem>() {
        return Some((unit, ordinal(holder.m_empty_unit_item())?));
    }
    if row.m_name().is_null() {
        return None;
    }
    Some((unit, row.m_name().to_string().parse().ok()?))
}

extern "C" fn display_item(row: BasicMenuItem, _: OptionalMethod) -> UnitItem {
    let Some((unit, index)) = choice(row) else {
        return UnitItem::null();
    };
    if let Some((pos, true)) = slot(unit, index) {
        return unit.get_item(pos as i32);
    }
    preview(unit, index).unwrap_or_else(UnitItem::null)
}

// Equip moves the selected physical item to the front. Native Items asks
// GetUnit before translating its visible index; resolve that index again
// against the carried rows, excluding every loan regardless of its IID.
extern "C" fn carried_row_unit(row: MapItemMenu_ItemMenuItem, _: OptionalMethod) -> Unit {
    let unit = unsafe { MapItemMenu_ItemMenuItem::get_unit(row.as_instance()) };
    if unit.is_null() { return unit; }
    let rank = row.m_name().to_string().parse::<usize>().ok();
    let items = unit.get_item_list().m_unit_items();
    let visible = items.iter()
        .filter(|item| !item.is_null() && !item.is_empty()
            && !item.m_item().is_flag(ItemData_Flags::unpublic()))
        .enumerate()
        .filter(|(_, item)| ordinal(*item).is_none())
        .nth(rank.unwrap_or(usize::MAX))
        .map_or(-1, |(index, _)| index as i32);
    row.set_m_unit_item_index(visible);
    unit
}

extern "C" fn inventory_loan_item(row: UnitItemEmptyMenuItem, _: OptionalMethod) -> UnitItem {
    let item = row.m_empty_unit_item();
    if let Some(index) = ordinal(item) {
        let equipped = actor().and_then(|unit| ordinal(unit.get_item_equipped()));
        item.set_is_equipped(equipped == Some(index));
    }
    item
}

extern "C" fn enabled(_: BasicMenuItem, _: OptionalMethod) -> BasicMenuItemAttribute {
    BasicMenuItemAttribute::enable()
}
extern "C" fn disabled(_: BasicMenuItem, _: OptionalMethod) -> BasicMenuItemAttribute {
    BasicMenuItemAttribute::disable()
}
extern "C" fn unreachable_attack(_: BasicMenuItem, _: OptionalMethod) -> BasicMenuItemAttribute {
    // BasicMenu's up/down scan tests the Blank bit. Disable alone blocks A
    // but still lets the cursor stop on the row.
    BasicMenuItemAttribute {
        value: BasicMenuItemAttribute::disable().value | BasicMenuItemAttribute::blank().value,
    }
}

extern "C" fn highlight(row: BasicMenuItem, _: OptionalMethod) {
    let Some((unit, _)) = choice(row) else { return };
    let Some(content) = row
        .m_menu()
        .m_menu_content()
        .try_cast::<BasicItemMenuContent>()
    else {
        return;
    };
    let item = display_item(row, None);
    if !item.is_null() {
        content.set_detail(unit, item);
    }
}

// Native A/X commands expect an ItemMenuItem with a visible inventory
// index. Resolve it only for the action, after the loan occupies a slot.
fn inventory_action(row: BasicMenuItem, pos: i32, inspect: bool) -> BasicMenuResult {
    let menu = row.m_menu();
    if menu.is_null() || menu.m_menu_content().is_null() {
        return BasicMenuResult::se_miss();
    }
    let Some(content) = menu.m_menu_content().try_cast::<BasicItemMenuContent>() else {
        return BasicMenuResult::se_miss();
    };
    let proxy = MapItemMenu_ItemMenuItem::new(0, content);
    proxy.set_m_menu(menu);
    proxy.set_m_menu_item_content(row.m_menu_item_content());
    proxy.set_m_index(row.m_index());
    proxy.set_m_full_index(row.m_full_index());
    for visible in 0..8 {
        proxy.set_m_unit_item_index(visible);
        if proxy.get_unit_item_index() == pos {
            return BasicMenuResult(unsafe {
                if inspect {
                    MapItemMenu_ItemMenuItem::x_call(proxy.as_instance())
                } else {
                    MapItemMenu_ItemMenuItem::a_call(proxy.as_instance())
                }
            });
        }
    }
    BasicMenuResult::se_miss()
}

extern "C" fn select(row: BasicMenuItem, _: OptionalMethod) -> BasicMenuResult {
    let Some((unit, index)) = choice(row) else {
        return BasicMenuResult::se_miss();
    };
    let Some(pos) = materialize(unit, index) else {
        return BasicMenuResult::se_miss();
    };
    let kind = row_kind(row);
    if kind == Menu::Items {
        return inventory_action(row, pos, false);
    }
    if !targeting(MapTarget::get_instance(), unit, kind, pos) {
        return BasicMenuResult::se_miss();
    }
    let target_row = row.try_cast::<MapItemMenu_TargetMenuItem>().unwrap();
    target_row.set_m_unit_item_index(pos);
    unsafe {
        if kind == Menu::Staff {
            BasicMenuResult(MapItemMenu_RodMenuItem::a_call(row.as_instance()))
        } else {
            BasicMenuResult(MapItemMenu_AttackMenuItem::a_call(row.as_instance()))
        }
    }
}

// The stock equipped-row scan downcasts every row to ItemMenuItem before
// reading its native index. Full-kit Items also contains item-backed rows.
#[skyline::hook(offset = 0x217fd00)]
fn equipped_row(menu: MapItemMenu_ItemMenu, method: OptionalMethod) -> i32 {
    let rows = menu.m_full_menu_item_list();
    if rows.is_null()
        || !(0..rows.get_count()).any(|i| {
            let row = rows.get_item(i);
            !row.is_null() && row.try_cast::<UnitItemEmptyMenuItem>().is_some()
        })
    {
        return call_original!(menu, method);
    }
    let Some(unit) = actor() else { return -1 };
    let equipped = unit.get_item_index_equipped();
    if !(0..8).contains(&equipped) {
        return -1;
    }
    let equipped_loan = ordinal(unit.get_item(equipped));
    (0..rows.get_count())
        .find(|&i| {
            let row = rows.get_item(i);
            if row.is_null() {
                return false;
            }
            if let Some(held) = row.try_cast::<UnitItemEmptyMenuItem>() {
                let index = ordinal(held.m_empty_unit_item());
                index.is_some() && index == equipped_loan
            } else {
                equipped_loan.is_none() && row.try_cast::<MapItemMenu_ItemMenuItem>()
                    .is_some_and(|r| r.get_unit_item_index() == equipped)
            }
        })
        .unwrap_or(-1)
}

extern "C" fn highlight_inventory(row: BasicMenuItem, _: OptionalMethod) {
    let Some((unit, index)) = choice(row) else {
        return;
    };
    // SetDetail compares against the unit's inventory. Give it a real loan
    // instance while the row itself retains its stable, managed display copy.
    let Some(pos) = materialize(unit, index) else {
        return;
    };
    let menu = row.m_menu();
    if menu.is_null() || menu.m_menu_content().is_null() {
        return;
    }
    if let Some(content) = menu.m_menu_content().try_cast::<BasicItemMenuContent>() {
        content.set_detail(unit, unit.get_item(pos));
    }
}

extern "C" fn inspect(row: BasicMenuItem, _: OptionalMethod) -> BasicMenuResult {
    let Some((unit, index)) = choice(row) else {
        return BasicMenuResult::se_miss();
    };
    let Some(pos) = materialize(unit, index) else {
        return BasicMenuResult::se_miss();
    };
    if let Some(r) = row.try_cast::<MapItemMenu_TargetMenuItem>() {
        r.set_m_unit_item_index(pos);
    }
    BasicMenuResult(unsafe {
        match row_kind(row) {
            Menu::Items => return inventory_action(row, pos, true),
            Menu::Attack => MapItemMenu_AttackMenuItem::x_call(row.as_instance()),
            Menu::Staff => MapItemMenu_RodMenuItem::x_call(row.as_instance()),
        }
    })
}

// Items normally fits on one page. Its cursor reads the requested row's
// widget directly, even during focus changes before recycling has finished.
extern "C" fn items_cursor_y(content: BasicItemMenuContent, index: i32, _: OptionalMethod) -> f32 {
    let menu = content.m_menu();
    if menu.is_null() {
        return 0.0;
    }
    let rows = menu.m_menu_item_list();
    if rows.is_null() {
        return 0.0;
    }
    let bound = |i: i32| {
        let row = rows.get_item(i);
        !row.is_null() && !row.m_menu_item_content().is_null()
    };
    let count = rows.get_count();
    let position = if (0..count).contains(&index) && bound(index) {
        index
    } else {
        let Some(closest) = (0..count).filter(|&i| bound(i)).min_by_key(|i| i.abs_diff(index)) else {
            return 0.0;
        };
        closest
    };
    unsafe { BasicItemMenuContent::calc_cursor_moved_pos_y(content.as_instance(), position) }
}

extern "C" fn items_widget_count(_: BasicItemMenuContent, _: OptionalMethod) -> i32 {
    9
}

// WdwItemRoot's Viewport fits the preferred height of Content. When the
// recycling row disappears at the bottom, that fit also moves the window.
fn fix_items_viewport(content: BasicItemMenuContent) -> bool {
    let viewport = Ut::find_child_game_object_2(content.get_game_object(), "Viewport");
    if viewport.is_null() {
        return false;
    }
    let list = Ut::find_child_game_object_2(viewport, "Content");
    if list.is_null() {
        return false;
    }
    let parent = list.get_transform();
    let rect = list.get_component::<RectTransform>();
    let group = list.get_component::<LayoutGroup>();
    if parent.get_child_count() != 8 || rect.is_null() || group.is_null() {
        return false;
    }
    let mut layouts = Vec::with_capacity(8);
    for i in 0..8 {
        let widget = parent.get_child(i).get_game_object();
        let layout = widget.get_component::<LayoutElement>();
        if layout.is_null() || layout.get_preferred_height() <= 0.0 {
            return false;
        }
        layouts.push(layout);
    }
    let width = layouts.iter().map(|layout| layout.get_preferred_width()).fold(0.0, f32::max);
    if width <= 0.0 {
        return false;
    }
    let source = parent.get_child(7).get_game_object();
    let spare = Object_2::instantiate_5(source, parent, false);
    if spare.is_null() {
        return false;
    }
    // The battlefield prefab overlaps adjacent 80px rows by 20px. Pin
    // the mask to eight rows and let the ninth keep its size outside it.
    let mut height = -20.0 * 7.0;
    for layout in layouts {
        let row_height = layout.get_preferred_height();
        height += row_height;
        layout.set_min_height(row_height);
    }
    let spare_layout = parent.get_child(8).get_game_object().get_component::<LayoutElement>();
    spare_layout.set_min_height(spare_layout.get_preferred_height());
    let mut frame = viewport.get_component::<LayoutElement>();
    if frame.is_null() {
        frame = viewport.add_component_2::<LayoutElement>();
    }
    frame.set_min_height(height);
    frame.set_preferred_height(height);
    frame.set_flexible_height(0.0);
    frame.set_min_width(width);
    frame.set_preferred_width(width);

    // UpdateAfterScroll writes Content.localPosition from its saved origin.
    // Keep the viewport's layout pass from moving that same transform when
    // a selection rebuilds the details or the last pooled row is hidden.
    let mut placement = list.get_component::<LayoutElement>();
    if placement.is_null() {
        placement = list.add_component_2::<LayoutElement>();
    }
    placement.set_ignore_layout(true);
    group.set_child_alignment(TextAnchor::upper_left());
    let left_center = Vector2 { x: 0.0, y: 0.5 };
    rect.set_anchor_min(left_center);
    rect.set_anchor_max(left_center);
    rect.set_pivot(left_center);
    rect.set_size_delta(Vector2 { x: width, y: height });
    rect.set_anchored_position(Vector2 { x: 0.0, y: 0.0 });
    true
}

fn extend(ctx: &mut skyline::hooks::InlineCtx, kind: Menu) {
    let Some(unit) = actor() else { return };
    let count = kit_size(unit);
    // Native Items and Staff already address resident loans directly. Attack
    // needs loan rows even when the whole kit fits in the three reserve slots.
    if count == 0 || (kind != Menu::Attack && count <= 3) {
        return;
    }
    let instance = |r: usize| unity::IlInstance::from_raw(ctx.registers[r].x() as *mut ());
    let rows = List_1::<BasicMenuItem>::from_il_instance(instance(1));
    let content = BasicItemMenuContent::from_il_instance(instance(2));
    if rows.is_null() || content.is_null() {
        return;
    }
    for at in (0..rows.get_count()).rev() {
        let row = rows.get_item(at);
        let pos = if let Some(r) = row.try_cast::<MapItemMenu_TargetMenuItem>() {
            if let Some(a) = row.try_cast::<MapItemMenu_AttackMenuItem>() {
                if a.m_mind() != MapMind_Type::attack() || !a.m_skill().is_null() {
                    return;
                }
            }
            r.m_unit_item_index()
        } else if let Some(r) = row.try_cast::<MapItemMenu_ItemMenuItem>() {
            if row.try_cast::<MapItemMenu_EnchantItemMenuItem>().is_some() {
                return;
            }
            r.get_unit_item_index()
        } else {
            continue;
        };
        // Native Items pads its short lists with blank rows. Once the kit
        // supplies its own entries, keep only actual carried items here.
        if kind == Menu::Items
            && (!(0..8).contains(&pos)
                || unit.get_item(pos).is_null()
                || unit.get_item(pos).is_empty())
        {
            rows.remove_at(at);
            continue;
        }
        if !(0..8).contains(&pos) {
            rows.remove_at(at);
            continue;
        }
        let item = unit.get_item(pos);
        if item.is_null() || ordinal(item).is_some()
            || (kind == Menu::Staff && !item.is_rod())
            || (kind == Menu::Attack && (!item.is_weapon() || item.is_rod())) {
            rows.remove_at(at);
        }
    }
    if kind == Menu::Items {
        let mut rank = 0;
        for at in 0..rows.get_count() {
            if let Some(row) = rows.get_item(at).try_cast::<MapItemMenu_ItemMenuItem>() {
                row.set_m_name(rank.to_string().as_str().into());
                row.override_class().override_virtual_method("GetUnit", unity::method_info!(carried_row_unit, 0));
                rank += 1;
            }
        }
    }
    for index in 0..count {
        let Some(item) = preview(unit, index) else {
            continue;
        };
        let row: BasicMenuItem = match kind {
            Menu::Items => {
                if let Some((pos, true)) = slot(unit, index) {
                    item.set_is_equipped(unit.get_item(pos as i32).get_is_equipped());
                }
                let holder =
                    weapons::weapon_row(item, index as i32, unity::method_info!(select, 0));
                let class = holder.get_class();
                class.override_virtual_method("GetUnitItem", unity::method_info!(inventory_loan_item, 0));
                class.override_virtual_method("XCall", unity::method_info!(inspect, 0));
                class.override_virtual_method(
                    "OnSelect",
                    unity::method_info!(highlight_inventory, 0),
                );
                rows.add(holder);
                continue;
            }
            Menu::Staff if item.is_rod() => MapItemMenu_RodMenuItem::new(0, content).into(),
            Menu::Attack if !item.is_rod() => MapItemMenu_AttackMenuItem::new(
                0,
                MapMind_Type::attack(),
                MapTarget_ActionMask::attack_only(),
                SkillData::null(),
                content,
            )
            .into(),
            _ => continue,
        };
        row.set_m_name(index.to_string().as_str().into());
        let class = row.override_class();
        class.override_virtual_method("GetUnitItem", unity::method_info!(display_item, 0));
        let attribute = if usable(unit, index, kind) {
            unity::method_info!(enabled, 0)
        } else if kind == Menu::Attack {
            unity::method_info!(unreachable_attack, 0)
        } else {
            unity::method_info!(disabled, 0)
        };
        class.override_virtual_method("BuildAttribute", attribute);
        class.override_virtual_method("OnSelect", unity::method_info!(highlight, 0));
        class.override_virtual_method("ACall", unity::method_info!(select, 0));
        class.override_virtual_method("XCall", unity::method_info!(inspect, 0));
        rows.add(row);
    }
    let count_register = match kind { Menu::Items => 23, Menu::Attack => 25, Menu::Staff => 22 };
    let pool = content.get_menu_item_content_max();
    if pool > 1 && rows.get_count() > pool {
        // The three factories pass their saved visible count to SetShowRowNum.
        // Leave one widget free for the row entering the viewport.
        let class = content.override_class();
        let pool = if pool == 8 && fix_items_viewport(content) {
            class.override_virtual_method(
                "GetMenuItemContentMax", unity::method_info!(items_widget_count, 0),
            );
            9
        } else {
            pool
        };
        let visible = (pool - 1) as u32;
        ctx.registers[count_register].set_w(visible);
        class.override_virtual_method(
            "CalcCursorMovedPosY", unity::method_info!(items_cursor_y, 1),
        );
    } else if kind != Menu::Items {
        ctx.registers[count_register].set_w(rows.get_count().clamp(1, pool.max(1)) as u32);
    }
}

#[skyline::hook(offset = 0x217fbc0, inline)]
fn items(ctx: &mut skyline::hooks::InlineCtx) {
    extend(ctx, Menu::Items);
    if let Some(kit) = actor().map(kit_size).filter(|&kit| kit > 0) {
        let rows = List_1::<BasicMenuItem>::from_il_instance(unity::IlInstance::from_raw(
            ctx.registers[1].x() as *mut (),
        ));
        if rows.is_null() { return; }
        if kit <= 3 {
            // A resident loan uses the native rows. The factory can count a
            // padded row that its own visible-to-physical slot lookup rejects.
            // BuildAttribute needs a resolved slot even for a disabled row.
            let invalid: Vec<_> = (0..rows.get_count()).filter(|&index| {
                let row = rows.get_item(index);
                row.try_cast::<MapItemMenu_ItemMenuItem>().is_some_and(|item| {
                    row.try_cast::<MapItemMenu_EnchantItemMenuItem>().is_none()
                        && !(0..8).contains(&item.get_unit_item_index())
                })
            }).collect();
            if !invalid.is_empty() && invalid.len() < rows.get_count() as usize {
                for index in invalid.into_iter().rev() {
                    rows.remove_at(index);
                }
                let visible = ctx.registers[23].w().min(rows.get_count() as u32);
                ctx.registers[23].set_w(visible);
            }
        }
    }
}

// The native setter leaves the reserved count untouched if it receives more
// rows than the menu can show. Measure capacity after the menu constructor.
#[skyline::hook(offset = 0x217fc2c, inline)]
fn items_visible(ctx: &mut skyline::hooks::InlineCtx) {
    if !actor().is_some_and(|unit| kit_size(unit) > 0) { return; }
    let instance = unity::IlInstance::from_raw(ctx.registers[0].x() as *mut ());
    let menu = BasicMenu::from_il_instance(instance);
    if menu.is_null() { return; }
    let rows = menu.m_full_menu_item_list();
    if rows.is_null() || rows.get_count() <= 0 { return; }
    let count = rows.get_count();
    let capacity = menu.get_show_row_max();
    let requested = ctx.registers[1].w() as i32;
    if capacity <= 0 { return; }
    let limit = if count > capacity { (capacity - 1).max(1) } else { capacity };
    let visible = requested.clamp(1, limit);
    if visible != requested {
        ctx.registers[1].set_w(visible as u32);
    }
    if visible != requested && count > visible {
        if let Some(content) = menu.m_menu_content().try_cast::<BasicItemMenuContent>() {
            content.override_class().override_virtual_method(
                "CalcCursorMovedPosY", unity::method_info!(items_cursor_y, 1),
            );
        }
    }
}

#[skyline::hook(offset = 0x217e55c, inline)]
fn attacks(ctx: &mut skyline::hooks::InlineCtx) {
    extend(ctx, Menu::Attack);
}
#[skyline::hook(offset = 0x2181fb8, inline)]
fn staves(ctx: &mut skyline::hooks::InlineCtx) {
    extend(ctx, Menu::Staff);
}

// For small kits every loan is resident. A staff-only kit adds no Attack choice.
fn needs_attack_picker(unit: Unit) -> bool {
    match kit_size(unit) {
        0 => false,
        1..=3 => (0..8).any(|i| {
            let item = unit.get_item(i);
            ordinal(item).is_some() && item.is_weapon() && !item.is_rod()
        }),
        _ => true,
    }
}

// Native Attack can count only one weapon before the loan rows are built.
#[skyline::hook(offset = 0x1dedee8, inline)]
fn attack_picker(ctx: &mut skyline::hooks::InlineCtx) {
    if ctx.registers[0].w() == 1 && ctx.registers[19].w() == MapMind_Type::attack().value as u32
        && ctx.registers[21].x() == 0 && actor().is_some_and(needs_attack_picker) {
        ctx.registers[0].set_w(2);
    }
}

// Return None for native targeting modes. For an ordinary full-kit attack,
// cycle carried slots followed by snapshot ordinals, independently of which
// three loans currently occupy the Engage slots.
fn cycle_forecast(seq: MapSequenceTargetSelect, forward: bool, apply: bool) -> Option<bool> {
    let target = MapTarget::get_instance();
    if target.is_null() || target.get_mind() != MapMind_Type::attack()
        || !target.get_command_skill().is_null() || super::super::strike::aiming() {
        return None;
    }
    let unit = target.get_unit();
    let count = kit_size(unit);
    let current = usize::try_from(seq.m_item_index()).ok()?;
    let data = seq.m_target_data();
    if count <= 3 || current >= 8 || data.is_null() || data.get_unit().is_null() { return None; }
    let start = ordinal(unit.get_item(current as i32)).map_or(current, |i| 8 + i);
    let len = 8 + count;
    for step in 1..len {
        let candidate = (start + if forward { step } else { len - step }) % len;
        let (pos, present) = if candidate < 8 {
            let item = unit.get_item(candidate as i32);
            if item.is_null() || !item.is_weapon() || item.is_rod() || ordinal(item).is_some() { continue; }
            (candidate, true)
        } else {
            let Some(slot) = slot_except(unit, candidate - 8, Some(current)) else { continue };
            slot
        };
        let next = pos as i32;
        if present {
            if !seq.is_item_change_enable(current as i32, next) { continue; }
        } else {
            let Some(item) = preview(unit, candidate - 8) else { continue };
            if item.is_rod() || !item.is_weapon() { continue; }
            // Enumerate from the active attack tile. A reachable enemy
            // elsewhere on the map cannot make this weapon legal here.
            let items = unit.get_item_list().m_unit_items();
            let old = items.get(pos);
            let mask = MapTarget::weapon_mask();
            items.set(pos, item);
            let probe = MapTarget::new();
            probe.reset_2(unit, MapMind_Type::attack(), SkillData::null());
            probe.set_position(target.get_x(), target.get_z());
            probe.enumerate(MapTarget_ActionMask::attack_only());
            let candidate_mask = MapTarget::weapon_mask();
            let enemies = probe.get_datas();
            let at = enemies.index_of(data.get_unit());
            let allowed = at >= 0 && {
                seq.set_m_target_data(enemies.get_item(at));
                let ok = seq.is_item_change_enable(current as i32, next);
                seq.set_m_target_data(data);
                ok
            };
            items.set(pos, old);
            MapTarget::set_weapon_mask(mask);
            if !allowed { continue; }
            if apply {
                let gear = kit_value(unit, |gear| gear[candidate - 8].clone())?;
                fill(old, &gear, candidate - 8, pos);
                if ordinal(old) != Some(candidate - 8) { return Some(false); }
                let live = target.get_datas();
                live.copy_from(enemies);
                seq.set_m_target_data(live.get_item(at));
                MapTarget::set_weapon_mask(candidate_mask);
            }
        }
        if apply { seq.set_item_index(next); }
        return Some(true);
    }
    Some(false)
}

#[skyline::hook(offset = 0x1f39e40)]
fn forecast_prev(seq: MapSequenceTargetSelect, method: OptionalMethod) {
    if cycle_forecast(seq, false, true).is_none() { call_original!(seq, method); }
}
#[skyline::hook(offset = 0x1f3a000)]
fn forecast_next(seq: MapSequenceTargetSelect, method: OptionalMethod) {
    if cycle_forecast(seq, true, true).is_none() { call_original!(seq, method); }
}
#[skyline::hook(offset = 0x1f40710)]
fn forecast_has_choice(seq: MapSequenceTargetSelect, method: OptionalMethod) -> bool {
    call_original!(seq, method) || cycle_forecast(seq, true, false) == Some(true)
}

fn command_kind(row: BasicMenuItem) -> Menu {
    if row.try_cast::<MapUnitCommandMenu_RodMenuItem>().is_some() {
        Menu::Staff
    } else {
        Menu::Attack
    }
}

fn native_attribute(row: BasicMenuItem, kind: Menu) -> BasicMenuItemAttribute {
    unsafe {
        if kind == Menu::Staff {
            MapUnitCommandMenu_RodMenuItem::get_map_attribute(row.as_instance())
        } else {
            MapUnitCommandMenu_AttackMenuItem::get_map_attribute(row.as_instance())
        }
    }
}

fn extra_choice(row: BasicMenuItem, kind: Menu) -> Option<(Unit, usize)> {
    let unit = actor()?;
    for index in 0..kit_size(unit) {
        if !usable(unit, index, kind) {
            continue;
        }
        // An already resident loan can also be absent from the command's
        // earlier range scan (the unit may have just staged the link).
        if kind == Menu::Attack { return Some((unit, index)); }
        let (position, present) = slot(unit, index)?;
        if present { continue; }
        let items = unit.get_item_list().m_unit_items();
        let prior = items.get(position);
        items.set(position, preview(unit, index)?);
        let enabled = native_attribute(row, kind) == BasicMenuItemAttribute::enable();
        items.set(position, prior);
        if enabled {
            return Some((unit, index));
        }
    }
    None
}

extern "C" fn command_attribute(row: BasicMenuItem, _: OptionalMethod) -> BasicMenuItemAttribute {
    let kind = command_kind(row);
    let native = native_attribute(row, kind);
    if native != BasicMenuItemAttribute::enable() && extra_choice(row, kind).is_some() {
        BasicMenuItemAttribute::enable()
    } else {
        native
    }
}

extern "C" fn open_command(row: BasicMenuItem, _: OptionalMethod) -> BasicMenuResult {
    let kind = command_kind(row);
    if native_attribute(row, kind) != BasicMenuItemAttribute::enable() {
        if let Some((unit, index)) = extra_choice(row, kind) {
            materialize(unit, index);
        }
    }
    unsafe {
        if kind == Menu::Staff {
            BasicMenuResult(MapUnitCommandMenu_RodMenuItem::a_call(row.as_instance()))
        } else {
            BasicMenuResult(MapUnitCommandMenu_AttackMenuItem::a_call(row.as_instance()))
        }
    }
}

pub(in super::super) fn prepare_commands(menu: BasicMenu, rows: List_1<BasicMenuItem>) {
    let Some(unit) = actor() else { return };
    let count = kit_size(unit);
    if count == 0 { return; }
    for kind in [Menu::Attack, Menu::Staff] {
        if kind == Menu::Staff && count <= 3 { continue; }
        let found = (0..rows.get_count())
            .map(|i| rows.get_item(i))
            .filter(|r| !r.is_null())
            .find(|r| {
                // An overridden row keeps its native type hierarchy. Match the concrete
                // type so skill commands derived from Attack retain their own handlers.
                r.get_class().hierarchy().last().is_some_and(|class| match kind {
                    Menu::Attack => class.is::<MapUnitCommandMenu_AttackMenuItem>(),
                    _ => class.is::<MapUnitCommandMenu_RodMenuItem>(),
                })
            });
        let row = if let Some(row) = found {
            row
        } else {
            let row: BasicMenuItem = if kind == Menu::Staff {
                MapUnitCommandMenu_RodMenuItem::new().into()
            } else {
                MapUnitCommandMenu_AttackMenuItem::new().into()
            };
            if !(0..kit_size(unit)).any(|i| usable(unit, i, kind)) {
                continue;
            }
            row.set_m_menu(menu);
            rows.insert(0, row);
            row
        };
        let c = row.override_class();
        c.override_virtual_method("GetMapAttribute", unity::method_info!(command_attribute, 0));
        c.override_virtual_method("ACall", unity::method_info!(open_command, 0));
    }
}

pub(super) fn install() {
    skyline::install_hooks!(items, attacks, staves, equipped_row, attack_picker,
        forecast_prev, forecast_next, forecast_has_choice);
    if MapItemMenu_ItemMenu::create_bind_method_info().method_ptr as usize == unity::module_base() + 0x217f830 {
        skyline::install_hooks!(items_visible);
    }
}
