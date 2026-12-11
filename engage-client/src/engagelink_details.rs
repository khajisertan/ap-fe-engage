//! Unit Details owns these rows and their help targets. Opening the panel never
//! materializes a loan in the borrower's inventory.
use super::*;
use engage::app::{
    helpitembase::HelpItemBase,
    helpitemlist::{HelpItemList, IHelpItemList},
    helpitemunititem::{HelpItemUnitItem, IHelpItemUnitItem, IHelpItemUnitItemMethods},
    helpitemgodname::HelpItemGodName,
    helpparamsetter::{HelpParamSetter, IHelpParamSetter, IHelpParamSetterMethods},
    infoutil::InfoUtil,
    unitstatussetter::{IUnitStatusSetter, IUnitStatusSetter_ItemSetter,
        IUnitStatusSetter_ItemSetterMethods, UnitStatusSetter, UnitStatusSetter_ItemSetter},
};
use engage::unity_engine::{color::Color, recttransform::{IRectTransformMethods, RectTransform},
    ui::{graphic::IGraphicMethods, rectmask2d::RectMask2D}, vector2::Vector2};
use unity::FromIlInstance;

const VIEW: &str = "APLinkInventory";
const PAPER: &str = "APLinkBackground";
const CONTENT: &str = "APLinkRows";
const STEP: f32 = 58.0;
const HEADER: f32 = 32.0;
const TOP_INSET: f32 = 10.0;
// Wdw includes transparent margins inside its sliced sprite. Reserve the
// margins inside the screen budget on both the small and scrolling layouts.
const PANEL_PADDING: f32 = 36.0;
const MAX_PANEL_HEIGHT: f32 = 866.0;
fn tint_item_text(text: TextMeshProUGUI) {
    crate::ap_item_visual::tint_loan_text(text.into());
}
fn reset_item_text(text: TextMeshProUGUI) {
    crate::ap_item_visual::restore_loan_text(text.into());
}
thread_local! {
    static TOOLTIP_DISC: Cell<Option<(i32, Color)>> = const { Cell::new(None) };
    // Scoped to SetCapability, including its synchronous stat calculation.
    static CAPABILITY: Cell<(usize, i32)> = const { Cell::new((0, 0)) };
}

// SetBattleInfo has just read ValueDetail.God into W0. Only its private
// tooltip array receives this split. The shared stat manager keeps the total.
#[skyline::hook(offset = 0x2160c68, inline)]
fn link_details_emblem_amount(ctx: &mut skyline::hooks::InlineCtx) {
    let (setter, amount) = CAPABILITY.with(Cell::get);
    if amount != 0 && setter == ctx.registers[19].x() as usize {
        let combined = ctx.registers[0].w() as i32;
        ctx.registers[0].set_w((combined - amount) as u32);
    }
}

#[skyline::hook(offset = 0x21609f0)]
fn link_details_capability(help: HelpParamSetter, frame: GameObject, unit: Unit, kind: CapabilityDefinition_Type, method: OptionalMethod) {
    let id = unit.as_instance().as_ptr() as usize;
    let (owner, _, stats) = BONUS.with(Cell::get);
    let amount = if id == owner { stats.get(kind.value as usize).copied().unwrap_or(0) } else { 0 };
    CAPABILITY.with(|scope| {
        let previous = scope.replace((help.as_instance().as_ptr() as usize, amount));
        call_original!(help, frame, unit, kind, method);
        scope.set(previous);
    });
}

#[skyline::hook(offset = 0x215a8b0)]
fn link_details_fixed_text(help: HelpParamSetter, frame: GameObject, text: Il2CppString, method: OptionalMethod) {
    let (setter, amount) = CAPABILITY.with(Cell::get);
    let value = if amount != 0 && !text.is_null() && setter == help.as_instance().as_ptr() as usize {
        format!("{}  <color=#DBADFF>Link {:+}</color>", text.to_string(), amount).as_str().into()
    } else { text };
    call_original!(help, frame, value, method);
}

enum Gear { Carried(UnitItem, UnitStatusSetter_ItemSetter), Loan(UnitItem, bool), Emblem(ItemData) }
struct Section { name: String, gear: Vec<Gear> }

fn sections(panel: UnitStatusSetter, unit: Unit) -> Option<Vec<Section>> {
    let partner = hud::with_link_partner(unit, |peer| peer.name.clone())?;
    let list = unit.get_item_list();
    if list.is_null() || list.m_unit_items().is_null() { return None; }
    let physical = list.m_unit_items();
    let native = panel.m_item();
    let mut carried = Vec::new();
    // Use the native slot resolver so a loan equipped at index zero does
    // not displace or recolor an owned copy of the same weapon.
    for (index, row) in native.iter().enumerate() {
        let item = InfoUtil::get_unit_item(unit, index as i32);
        if item.is_null() || item.m_item().is_null() || item.m_index() == 0 || stock(item) || ordinal(item).is_some() { continue; }
        if row.is_null() || row.m_name().is_null() { continue; }
        carried.push(Gear::Carried(item, row));
    }
    let size = ACTIVE.with(|state| state.borrow().as_ref()
        .filter(|s| s.key.0 == unit.as_instance().as_ptr() as usize).map(|s| s.gear.len()))?;
    let mut loans = Vec::new();
    for index in 0..size {
        let existing = physical.iter().find(|item| ordinal(*item) == Some(index));
        let item = existing.or_else(|| menus::preview(unit, index))?;
        loans.push(Gear::Loan(item, existing.is_some() && item.get_is_equipped()));
    }
    let mut result = vec![Section { name: "Items".into(), gear: carried },
        Section { name: format!("Link · {partner}"), gear: loans }];
    let god = unit.get_god_unit();
    if !god.is_null() {
        let mut gear = Vec::new();
        for slot in 5..8 {
            let data = InfoUtil::get_engage_item_data(unit, god, slot);
            if data.is_null() { break; }
            gear.push(Gear::Emblem(data));
        }
        result.push(Section { name: format!("Emblem · {}", god.get_name().to_string()), gear });
    }
    result.retain(|section| !section.gear.is_empty());
    Some(result)
}

fn rect(object: GameObject) -> RectTransform { object.get_component::<RectTransform>() }
fn top(rect: RectTransform, width: f32, height: f32, y: f32) {
    let anchor = Vector2 { x: 0.5, y: 1.0 };
    rect.set_anchor_min(anchor);
    rect.set_anchor_max(anchor);
    rect.set_pivot(anchor);
    rect.set_size_delta(Vector2 { x: width, y: height });
    rect.set_anchored_position(Vector2 { x: 0.0, y });
}
fn container(parent: GameObject, name: &str) -> GameObject {
    if let Some(node) = child(parent, name) { return node; }
    let node = GameObject::new(name.into());
    node.add_component_2::<RectTransform>();
    node.get_transform().set_parent_2(parent.get_transform(), false);
    node
}
fn place(node: GameObject, y: f32) {
    let r = rect(node);
    let mut pos = r.get_anchored_position();
    pos.y = y;
    r.set_anchored_position(pos);
}

fn bind(panel: UnitStatusSetter, row: GameObject, unit: Unit, gear: Gear) -> Option<HelpItemBase> {
    let setter = UnitStatusSetter_ItemSetter::new();
    setter.set_m_root(row);
    setter.init(panel);
    reset_item_text(setter.m_name());
    reset_item_text(setter.m_count());
    let item = match gear {
        Gear::Carried(item, source) => {
            setter.set(unit, item, true, item.get_is_equipped());
            ITMP_TextMethods::set_color(setter.m_name(), ITMP_TextMethods::get_color(source.m_name()));
            ITMP_TextMethods::set_color(setter.m_count(), ITMP_TextMethods::get_color(source.m_count()));
            // The native row already knows the use restrictions at this position.
            for path in ["Frame", "Frame/Icon"] {
                if let (Some(from), Some(to)) = (child(source.m_root(), path), child(row, path)) {
                    let from = from.get_component::<Image>();
                    let to = to.get_component::<Image>();
                    if !from.is_null() && !to.is_null() { to.set_color(from.get_color()); }
                }
            }
            item
        }
        Gear::Loan(item, equipped) => {
            let active = !item.m_item().is_weapon() || unit.can_item_equip(item, true, true);
            setter.set(unit, item, active, equipped);
            tint_item_text(setter.m_name());
            tint_item_text(setter.m_count());
            tint_loan_frame(setter.m_icon(), item, equipped);
            item
        }
        Gear::Emblem(data) => {
            setter.set_engage_item_data(unit, data);
            let item = UnitItem::instantiate()?;
            item.ctor_2(data);
            item
        }
    };
    let help = row.get_component::<HelpItemUnitItem>();
    if help.is_null() { return None; }
    help.set_m_is_outside_setup(true);
    help.set_data(unit, item, false);
    help.try_cast::<HelpItemBase>()
}

// Keep the prefab's serialized help array rooted in Unity for the lifetime of
// this window. An inactive HelpItemList never registers with HelpManager.
fn saved_help(root: GameObject, registry: HelpItemList) -> Option<HelpItemList> {
    let store = container(root, "APLinkOriginalHelp");
    store.set_active(false);
    let mut saved = store.get_component::<HelpItemList>();
    if saved.is_null() {
        saved = store.add_component_2::<HelpItemList>();
        if saved.is_null() { return None; }
        saved.set_m_list(registry.m_list());
    }
    Some(saved)
}

fn render(panel: UnitStatusSetter, unit: Unit, sections: Vec<Section>) -> Option<()> {
    let root = panel.m_item_root();
    let rows = panel.m_item();
    let donor = rows.get(0).m_root();
    let original = child(root, "Contents")?;
    let title = child(donor.get_transform().get_parent().get_game_object(), "Title")?;
    let paper = child(root, "Wdw")?;
    let registry = panel.get_game_object().get_component::<HelpItemList>();
    if registry.is_null() || registry.m_list().is_null() { return None; }
    let bg = preview_copy(paper, root, PAPER)?;
    let viewport = container(root, VIEW);
    if viewport.get_component::<RectMask2D>().is_null() { viewport.add_component_2::<RectMask2D>(); }
    let body = container(viewport, CONTENT);
    let height = sections.iter().map(|s| HEADER + STEP * s.gear.len() as f32).sum::<f32>() + TOP_INSET + 12.0;
    let visible = height.min(MAX_PANEL_HEIGHT - 2.0 * PANEL_PADDING);
    let panel_height = visible + 2.0 * PANEL_PADDING;
    let lift = ((panel_height - rect(root).get_rect().m_height) * 0.5).clamp(0.0, 218.0);
    let width = rect(root).get_rect().m_width;
    top(rect(bg), width, panel_height, lift);
    top(rect(viewport), width, visible, lift - PANEL_PADDING);
    top(rect(body), rect(donor).get_rect().m_width, height, 0.0);
    let children = body.get_transform();
    for i in 0..children.get_child_count() { children.get_child(i).get_game_object().set_active(false); }
    let saved = saved_help(root, registry)?;
    let authored_parent = donor.get_transform().get_parent().as_instance().as_ptr();
    let mut targets: Vec<_> = saved.m_list().iter().filter(|target| {
        target.is_null() || target.get_game_object().get_transform().get_parent().as_instance().as_ptr() != authored_parent
    }).collect();
    let mut y = TOP_INSET;
    let mut index = 0;
    for (section_index, section) in sections.into_iter().enumerate() {
        let heading = preview_copy(title, body, &format!("Section{section_index}"))?;
        // The donor localizes itself to "Items" on each OnEnable, including
        // when an ancestor is reopened. Only disable this on our copies.
        let text = child(heading, "Text")?;
        let message = text.get_component::<engage::app::textmeshmessage::TextMeshMessage>();
        if !message.is_null() {
            engage::unity_engine::behaviour::IBehaviourMethods::set_enabled(message, false);
        }
        label(heading, "Text", &section.name);
        place(heading, -y - 8.0);
        heading.set_active(true);
        y += HEADER;
        for gear in section.gear {
            let row = preview_copy(donor, body, &format!("Gear{index}"))?;
            place(row, -y - STEP * 0.5);
            targets.push(bind(panel, row, unit, gear)?);
            row.set_active(true);
            y += STEP;
            index += 1;
        }
    }
    registry.set_m_list(unity::Array::from_slice(&targets)?);
    original.set_active(false);
    paper.set_active(false);
    bg.set_active(true);
    viewport.set_active(true);
    Some(())
}

// SetDataImpl receives the battlefield unit. Its inner SetItemIcons call
// receives UnitInfoParamManager.m_CalcUnit, which has no loan ledger.
pub(crate) fn reset_details_discs(panel: UnitStatusSetter) {
    if panel.is_null() || panel.m_item().is_null() { return; }
    for row in panel.m_item().iter().filter(|row| !row.is_null()) {
        reset_item_text(row.m_name());
        reset_item_text(row.m_count());
        loan_disc(row.m_icon(), false);
    }
}

pub(crate) fn refresh_unit_details(panel: UnitStatusSetter, unit: Unit) {
    let root = panel.m_item_root();
    if root.is_null() || panel.m_item().is_null() || panel.m_item().len() == 0 { return; }
    let partner = hud::with_link_partner(unit, |peer| peer.name.clone());
    let name = panel.m_god_name();
    prepare_partner_name(name, panel.m_god_name_root(), partner.is_some());
    // The status window is pooled across units. Reset only a customized panel.
    if let Some(store) = child(root, "APLinkOriginalHelp") {
        let registry = panel.get_game_object().get_component::<HelpItemList>();
        let saved = store.get_component::<HelpItemList>();
        if !registry.is_null() && !saved.is_null() { registry.set_m_list(saved.m_list()); }
        visible(root, VIEW, false);
        visible(root, PAPER, false);
        visible(root, "Contents", true);
        visible(root, "Wdw", true);
    }
    if crate::guest_runtime::equipment_guest(unit) {
        for (index, row) in panel.m_item().iter().enumerate() {
            if row.is_null() { continue; }
            let item = InfoUtil::get_unit_item(unit, index as i32);
            if crate::guest_runtime::guest_equipment(unit, item) {
                loan_disc(row.m_icon(), true);
                tint_item_text(row.m_name());
                tint_item_text(row.m_count());
            }
        }
    }
    if let Some(partner) = partner {
        let groups = sections(panel, unit);
        let rows = groups.as_ref().map(|parts| parts.iter().map(|p| p.gear.len()).collect::<Vec<_>>());
        let shown = groups.and_then(|parts| render(panel, unit, parts)).is_some();
        worker::log("engagelink_unit_details", serde_json::json!({"partner": partner, "section_sizes":rows, "rendered":shown}));
        if !shown {
            visible(root, VIEW, false);
            visible(root, PAPER, false);
        }
    }
}

#[skyline::hook(offset = 0x215a0d0)]
fn link_details_move_cursor(help: HelpParamSetter, frame: GameObject, method: OptionalMethod) {
    if !frame.is_null() {
        let body = frame.get_transform().get_parent();
        if !body.is_null() && body.get_name().to_string() == CONTENT {
            let host = rect(body.get_game_object());
            let view = rect(body.get_parent().get_game_object()).get_rect().m_height;
            let offset = host.get_anchored_position().y;
            let center = -rect(frame).get_anchored_position().y;
            let bottom = (center + STEP * 0.5 - view).max(0.0);
            let scroll = offset.max(bottom).min((center - STEP * 0.5).max(0.0));
            let scroll = if frame.get_name().to_string() == "Gear0" { 0.0 } else { scroll };
            place(body.get_game_object(), scroll.min((host.get_rect().m_height - view).max(0.0)));
        }
    }
    call_original!(help, frame, method);
}

// Name widgets are pooled. Give only the active partner the custom help
// methods and restore the stock class when the panel switches units.
pub(crate) fn prepare_partner_name(name: TextMeshProUGUI, group: GameObject, linked: bool) {
    use unity::ClassIdentity;
    static PARTNER_HELP: std::sync::OnceLock<unity::Class> = std::sync::OnceLock::new();
    if name.is_null() || (!linked && PARTNER_HELP.get().is_none()) { return; }
    let help = IComponentMethods::get_game_object(name).get_component::<HelpItemGodName>();
    if help.is_null() { return; }
    if linked {
        crate::menu_rows::bind::<HelpItemGodName, _>(help, &PARTNER_HELP, || [
            (HelpItemGodName::is_valid_method_info(), unity::method_info!(link_details_name_valid, 0)),
            (HelpItemGodName::set_contents_method_info(), unity::method_info!(link_details_name_help, 1)),
        ]);
        if !group.is_null() { group.set_active(true); }
    } else if PARTNER_HELP.get() == Some(&help.get_class()) {
        help.rebind_class(HelpItemGodName::class());
    }
}

const DISC_COLOR: Color = Color { r: 0.76, g: 0.32, b: 1.0, a: 1.0 };

fn tint_loan_frame(frame: GameObject, item: UnitItem, equipped: bool) {
    let source = StructData_1::<ItemData>::try_get(item.m_item().get_iid());
    if frame.is_null() || source.is_null() { return; }
    InfoUtil::try_set_item_icon_base(frame, source, true, equipped, false, false);
    let disc = frame.get_component::<Image>();
    if !disc.is_null() { disc.set_color(DISC_COLOR); }
}

const MAP_LOAN: &str = "APMapLoan";
fn map_help(target: GameObject, loan: Option<(Unit, UnitItem)>) {
    let help = target.get_component::<HelpItemUnitItem>();
    if help.is_null() { return; }
    if let Some((unit, item)) = loan {
        container(target, MAP_LOAN).set_active(true);
        help.set_data(unit, item, false);
        help.set_m_is_outside_setup(true);
    } else if let Some(marker) = child(target, MAP_LOAN).filter(|node| node.get_active_self()) {
        help.set_m_is_outside_setup(false);
        help.set_data(Unit::null(), UnitItem::null(), false);
        marker.set_active(false);
    }
}

// The tactical panel has a separate help hitbox for its large equipped
// item. The remaining HelpItemUnitItems live on their icon frames.
pub(crate) fn map_loan_items(panel: engage::app::unitinfoparamsetter::UnitInfoParamSetter, owner: Option<Unit>) {
    use engage::app::unitinfoparamsetter::IUnitInfoParamSetter;
    let frames = panel.m_items();
    if frames.is_null() || frames.len() == 0 || frames.get(0).is_null() { return; }
    let list = frames.get(0).get_transform().get_parent();
    if list.is_null() || list.get_parent().is_null() { return; }
    let Some(first_help) = child(list.get_parent().get_game_object(), "Help/HelpItem0") else { return };
    let count = owner.map_or(0, |u| InfoUtil::get_show_item_icon_num(u).max(0) as usize);
    for (index, frame) in frames.iter().enumerate() {
        if frame.is_null() { continue; }
        let target = if index == 0 { first_help } else { frame };
        let gear = owner.filter(|_| index < count).map(|unit| (unit, InfoUtil::get_unit_item(unit, index as i32)));
        let loan = gear.filter(|(_, item)| ordinal(*item).is_some());
        let styled = loan.or_else(|| gear.filter(|(unit, item)| crate::guest_runtime::guest_equipment(*unit, *item)));
        map_help(target, loan);
        // The compact strip keeps the art/help and its background on separate objects.
        let frame = if index == 0 { frame } else {
            let discs = panel.m_frames();
            if discs.is_null() || index >= discs.len() { continue; }
            discs.get(index)
        };
        if frame.is_null() { continue; }
        if !loan_disc(frame, styled.is_some()) { continue; }
        if let Some((_, item)) = styled {
            if index == 0 && loan.is_some() { tint_loan_frame(frame, item, item.get_is_equipped()); }
            if index == 0 {
                let title = panel.m_item_name();
                if !title.is_null() && !title.get_text().is_null() {
                    title.set_text(format!("<color=#DBADFF>{}</color>", item.get_name(true).to_string()).as_str());
                }
            }
        }
    }
}

// Pooled map and forecast frames recover their original color before native binding.
pub(crate) fn loan_disc(frame: GameObject, active: bool) -> bool {
    use engage::unity_engine::behaviour::IBehaviourMethods;
    if frame.is_null() { return false; }
    let disc = frame.get_component::<Image>();
    if disc.is_null() { return false; }
    if active {
        let node = container(frame, "APLoanDiscColor");
        let mut saved = node.get_component::<Image>();
        if saved.is_null() {
            saved = node.add_component_2::<Image>();
            if saved.is_null() { return false; }
            saved.set_enabled(false);
        }
        saved.set_color(disc.get_color());
        node.set_active(true);
        disc.set_color(DISC_COLOR);
    } else if let Some(node) = child(frame, "APLoanDiscColor").filter(|node| node.get_active_self()) {
        let saved = node.get_component::<Image>();
        if !saved.is_null() { disc.set_color(saved.get_color()); }
        node.set_active(false);
    }
    true
}

pub(crate) fn forecast_loan(panel: engage::app::mapbattleinfoparamsetter::MapBattleInfoParamSetter,
    binding: Option<(Unit, UnitItem)>) {
    use engage::app::mapbattleinfoparamsetter::IMapBattleInfoParamSetter;
    if binding.is_none() {
        reset_item_text(panel.m_weapon_name());
        reset_item_text(panel.m_weapon_endurance());
    }
    let loan = binding.filter(|(_, item)| ordinal(*item).is_some());
    let target = panel.m_weapon_root();
    if !target.is_null() {
        if let Some((unit, item)) = loan {
            let node = container(target, "APForecastLoan");
            let mut source = node.get_component::<HelpItemUnitItem>();
            if source.is_null() { source = node.add_component_2::<HelpItemUnitItem>(); }
            // Keep the helper inactive. The native weapon row owns navigation.
            node.set_active(false);
            if !source.is_null() { source.set_data(unit, item, false); }
        } else if let Some(node) = child(target, "APForecastLoan") {
            let source = node.get_component::<HelpItemUnitItem>();
            if !source.is_null() { source.set_data(Unit::null(), UnitItem::null(), false); }
        }
    }
    let styled = loan.or_else(|| binding.filter(|(unit, item)| crate::guest_runtime::guest_battle_item(*unit, *item)));
    loan_disc(panel.m_weapon_icon_root(), styled.is_some());
    if styled.is_some() {
        tint_item_text(panel.m_weapon_name());
        tint_item_text(panel.m_weapon_endurance());
    }
}

// The tooltip reuses one frame for successive items. Undo its tint before
// native binding picks the next item's sprite, color and title.
pub(crate) fn restore_loan_help(help: HelpParamSetter) {
    if help.is_null() { return; }
    reset_item_text(help.m_endurance());
    if help.m_item_icon().is_null() { return; }
    let disc = help.m_item_icon().get_component::<Image>();
    if disc.is_null() { return; }
    TOOLTIP_DISC.with(|state| {
        if let Some((id, color)) = state.get() {
            if id == disc.get_instance_id() {
                let c = disc.get_color();
                if (c.r, c.g, c.b) == (DISC_COLOR.r, DISC_COLOR.g, DISC_COLOR.b) { disc.set_color(color); }
                state.set(None);
            }
        }
    });
}

pub(crate) fn guest_help(help: HelpParamSetter, unit: Unit, item: UnitItem) {
    if !crate::guest_runtime::guest_equipment(unit, item) && !crate::guest_runtime::guest_loan_item(item) { return; }
    let title = help.m_content_name();
    tint_item_text(help.m_endurance());
    if !title.is_null() && !title.get_text().is_null() {
        title.set_text(format!("<color=#DBADFF>{}</color>", title.get_text().to_string()).as_str());
    }
    let frame = help.m_item_icon();
    if frame.is_null() { return; }
    let disc = frame.get_component::<Image>();
    if !disc.is_null() {
        TOOLTIP_DISC.with(|state| state.set(Some((disc.get_instance_id(), disc.get_color()))));
        disc.set_color(DISC_COLOR);
    }
}

#[skyline::hook(offset = 0x2160420)]
fn link_details_item_help(help: HelpParamSetter, row: GameObject, item: UnitItem, unit: Unit,
    god: GodUnit, ring: UnitRing, enchant: bool, method: OptionalMethod) {
    let forecast = if row.is_null() { None } else {
        child(row, "APForecastLoan").and_then(|node| {
            let source = node.get_component::<HelpItemUnitItem>();
            if source.is_null() { return None; }
            let item = source.m_unit_item();
            ordinal(item).map(|_| (source.m_unit(), item))
        })
    };
    let (unit, item) = forecast.unwrap_or((unit, item));
    call_original!(help, row, item, unit, god, ring, enchant, method);
    if row.is_null() || help.is_null() { return; }
    if ordinal(item).is_none() { return; }
    let body = row.get_transform().get_parent();
    let map = forecast.is_some() || child(row, MAP_LOAN).is_some_and(|marker| marker.get_active_self());
    if !map && (body.is_null() || body.get_name().to_string() != CONTENT) { return; }
    tint_item_text(help.m_endurance());
    let title = help.m_content_name();
    if !title.is_null() && !title.get_text().is_null() {
        title.set_text(format!("<color=#DBADFF>{}</color>", title.get_text().to_string()).as_str());
    }
    if map {
        let frame = help.m_item_icon();
        if !frame.is_null() {
            let disc = frame.get_component::<Image>();
            if !disc.is_null() {
                TOOLTIP_DISC.with(|state| state.set(Some((disc.get_instance_id(), disc.get_color()))));
                tint_loan_frame(frame, item, false);
            }
        }
        return;
    }
    let Some(source) = child(row, "Frame") else { return };
    if help.m_item_icon().is_null() { return; }
    let src = source.get_component::<Image>();
    let disc = help.m_item_icon().get_component::<Image>();
    if !src.is_null() && !disc.is_null() {
        TOOLTIP_DISC.with(|state| state.set(Some((disc.get_instance_id(), disc.get_color()))));
        disc.set_sprite(src.get_sprite());
        disc.set_color(DISC_COLOR);
    }
}

extern "C" fn link_details_name_valid(_: HelpItemGodName, _: OptionalMethod) -> bool { true }

extern "C" fn link_details_name_help(help: HelpItemGodName, setter: HelpParamSetter, _: OptionalMethod) {
    let unit = engage::app::unitpool::UnitPool::get_hero(false);
    if let Some(text) = hud::with_link_partner(unit, |peer| {
        let job = StructData_1::<JobData>::try_get(peer.job.as_str().into());
        let mut text = format!("EngageLink partner: {}", peer.name);
        if !job.is_null() && !job.get_name().is_null() {
            let name = Mess::get(job.get_name());
            if !name.is_null() { text.push_str(&format!("\n{}, Lv. {}", name.to_string(), peer.level)); }
            if let Some(bonus) = bonus_preview(job) { text.push_str(&format!("\n{bonus}")); }
        }
        text
    }) {
        setter.set_fixed_text(help.get_game_object(), text.as_str());
        return;
    }
    unsafe { HelpItemGodName::set_contents(help, setter) }
}

use engage::app::basicitemmenuitemcontent::{BasicItemMenuItemContent, IBasicItemMenuItemContent, IBasicItemMenuItemContentMethods};
thread_local! { static MENU_LOAN_COLOR: Cell<bool> = const { Cell::new(false) }; }

// Refresh after the native menu has applied context-specific availability.
// The inline palette selection below identifies the exact physical row.
#[skyline::hook(offset = (BasicItemMenuItemContent::update_text_color_method_info().method_ptr as usize) - unity::module_base())]
fn loan_menu_row(widget: BasicItemMenuItemContent, method: OptionalMethod) {
    let title = widget.get_text_mesh_pro_component();
    let count_root = widget.m_count();
    let count = if count_root.is_null() { TextMeshProUGUI::null() } else {
        count_root.get_component_in_children_3::<TextMeshProUGUI>()
    };
    reset_item_text(title);
    reset_item_text(count);
    let outer = MENU_LOAN_COLOR.replace(false);
    call_original!(widget, method);
    if MENU_LOAN_COLOR.replace(outer) {
        tint_item_text(title);
        tint_item_text(count);
    }
}

// UpdateTextColor loads four consecutive floats from X0 + 0xd8 on the
// Engage branch. Substitute the palette input before the load so native code
// applies its own alpha/dimming and the inline hook only edits a GPR.
#[repr(C)]
struct MenuPalette {
    prefix: [u8; 0xd8],
    rgba: [f32; 4],
}
static LOAN_PALETTE: MenuPalette = MenuPalette {
    prefix: [0; 0xd8],
    rgba: [DISC_COLOR.r, DISC_COLOR.g, DISC_COLOR.b, DISC_COLOR.a],
};

#[skyline::hook(offset = 0x245a848, inline)]
fn loan_menu_disc(ctx: &mut skyline::hooks::InlineCtx) {
    let item = UnitItem::from_il_instance(unity::IlInstance::from_raw(ctx.registers[22].x() as *mut ()));
    if ordinal(item).is_some() || crate::guest_runtime::guest_loan_item(item) {
        MENU_LOAN_COLOR.set(true);
        ctx.registers[0].set_x(&LOAN_PALETTE as *const MenuPalette as u64);
    }
}

pub(super) fn install() { skyline::install_hooks!(loan_menu_row, loan_menu_disc, link_details_item_help, link_details_capability, link_details_fixed_text, link_details_emblem_amount, link_details_move_cursor); }
