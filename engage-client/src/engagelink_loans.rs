//! Project deployment equipment into the three native Engage placeholders.
//! Ordinary inventory slots and the shared ItemData table remain owned by the game.
use super::*;
use engage::app::{
    gamevariable::GameVariable,
    bitfield32::IBitField32,
    sortietradeitemmenuitem::{ISortieTradeItemMenuItem, SortieTradeItemMenuItem},
    itemdata::{ItemData_FlagField, ItemData_Flags},
    stream_2::Stream_2,
    unititem::{IUnitItem, IUnitItemMethods, UnitItem, UnitItem_Flags},
    unititemlist::{IUnitItemList, IUnitItemListMethods, UnitItemList},
    unitpool::UnitPool,
    battleinfo::BattleInfo_Flags,
    capabilitydefinition::CapabilityDefinition_Type,
    unitinfoparammanager::{IUnitInfoParamManagerMethods, UnitInfoParamManager},
    unitparamdetail::{IUnitParamDetailMethods, UnitParamDetail_ValueDetail},
    unitring::UnitRing,
    unit::IUnit,
    unitenhancecalculator::IUnitEnhanceCalculator,
    unitenhancevalues::UnitEnhanceValues,
};
use engage::system::object::{IObjectMethods, Object};
use std::cell::Cell;

#[path = "engagelink_loan_menus.rs"]
pub(super) mod menus;

#[path = "engagelink_details.rs"]
mod details;
pub(crate) use details::{forecast_loan, map_loan_items, prepare_partner_name, reset_details_discs, guest_help, loan_disc, restore_loan_help, refresh_unit_details};

#[path = "engagelink_rewind_layout.rs"]
mod rewind_layout;
use rewind_layout::Slot;

const STOCK: &str = "IID_エンゲージ枠";
const EQUIPPED_LOAN: &str = "AP_EngageLinkEquippedLoanV1";
// Native UnitItem flags occupy the low bits. The ordinal survives inventory reorder.
use crate::engagelink_sync::LOAN_FLAG as LOAN;
const SAVED_SLOT: i32 = 1 << 23;
// Store the original reserve position plus one. Zero also reads older placeholders.
const HOME_SHIFT: u32 = 17;
const HOME_MASK: i32 = 15 << HOME_SHIFT;
// Mark the private data clone for the icon renderer. Native ItemData.Flags
// defines bits through 27. The real Engage bit also gates ringless use.
const LOAN_ICON: i32 = 1 << 28;
const FULL_KIT_SAVE: i32 = 1 << 22;
const ORDINAL_SHIFT: u32 = 25;

struct Active {
    key: (usize, usize, u32, usize),
    list: usize,
    original: i32,
    gear: Vec<Equipment>,
}
thread_local! {
    static ACTIVE: RefCell<Option<Active>> = const { RefCell::new(None) };
    static CHOICE: Cell<(usize,i32)> = const { Cell::new((0,-1)) };
    static BONUS: Cell<(usize, usize, [i32; 8])> = const { Cell::new((0, 0, [0; 8])) };
}

pub(super) fn stage(unit: Unit, choice: usize) {
    let original = ACTIVE
        .with(|s| {
            s.borrow()
                .as_ref()
                .filter(|a| a.key.0 == unit.as_instance().as_ptr() as usize)
                .map(|a| a.original)
        })
        .unwrap_or_else(|| unit.get_item_index_equipped());
    CHOICE.with(|s| s.set((choice, original)));
}
pub(super) fn selection() -> (usize, i32) {
    CHOICE.with(Cell::get)
}

pub(super) fn weapon_index() -> usize {
    ACTIVE.with(|active| active.borrow().as_ref().map_or(0, |a| a.key.3))
}

pub(super) fn ordinal(item: UnitItem) -> Option<usize> {
    if item.is_null() {
        return None;
    }
    let flags = item.m_flags().value;
    (flags & LOAN != 0).then_some(((flags >> ORDINAL_SHIFT) & 7) as usize)
}

fn stock(item: UnitItem) -> bool {
    !item.is_null()
        && item.m_index() == 2
        && !item.m_item().is_null()
        && item.m_item().get_iid().to_string() == STOCK
}

// The Trade grid addresses physical slots. When the stock entries precede
// consumables, place the new loans after the carried items in the same order.
// Only move loans. Their saved home positions let remove() reverse the move.
fn place_new_loans_after_inventory(list: UnitItemList) {
    let items = list.m_unit_items();
    let Some(last_owned) = items.iter().enumerate()
        .filter(|(_, item)| !item.is_null() && item.m_index() != 0 && !stock(*item) && ordinal(*item).is_none())
        .map(|(i, _)| i).last() else { return };
    let mut destination = last_owned;
    for index in (0..last_owned).rev() {
        if ordinal(list.get_item(index as i32)).is_some() {
            list.r#move(index as i32, destination as i32);
            destination -= 1;
        }
    }
}

fn inventory_rows(unit: Unit) -> i32 {
    if unit.is_null() || BONUS.with(|b| b.get().0) != unit.as_instance().as_ptr() as usize {
        return 0;
    }
    let list = unit.get_item_list();
    if list.is_null() { return 0; }
    let items = list.m_unit_items();
    if items.is_null() || items.len() != 8 { return 0; }
    5 + items.iter().filter(|item| ordinal(*item).is_some()).count().min(3) as i32
}

// CreateBindMap opens SortieSequenceTrade. Both columns use this builder
// on entry and after an exchange. Each row carries its physical item index,
// independent of where the row appears in the filtered menu.
#[skyline::hook(offset = 0x24eecf0)]
fn trade_rows(unit: Unit, receiver: Unit, default_select: i32, method: OptionalMethod) -> List_1<BasicMenuItem> {
    let rows = call_original!(unit, receiver, default_select, method);
    if !unit.is_null() && !rows.is_null() {
        for index in (0..rows.get_count()).rev() {
            let row = rows.get_item(index);
            if let Some(trade) = row.try_cast::<SortieTradeItemMenuItem>() {
                if ordinal(unit.get_item(trade.m_item_index())).is_some() {
                    rows.remove_at(index);
                }
            }
        }
    }
    rows
}

// InfoUtil supplies the row count for Unit Details and tactical item icons.
#[skyline::hook(offset = 0x29125d0)]
fn show_item_count(unit: Unit, method: OptionalMethod) -> i32 {
    let native = call_original!(unit, method);
    native.max(inventory_rows(unit))
}

// ItemMenu.CreateBind starts W23 at five on the non-Emblem path. Its existing
// row-to-item lookup scans all eight physical slots, skipping hidden stock.
#[skyline::hook(offset = 0x217fb18, inline)]
fn map_item_rows(ctx: &mut skyline::hooks::InlineCtx) {
    if BONUS.with(|b| b.get().0) == 0 { return; }
    let mind = MapMind::get_instance();
    if !mind.is_null() {
        let count = inventory_rows(mind.get_unit()) as u32;
        if count > ctx.registers[23].w() { ctx.registers[23].set_w(count); }
    }
}

fn fill(item: UnitItem, equipment: &Equipment, ordinal: usize, slot: usize) {
    let source = StructData_1::<ItemData>::try_get(equipment.iid.as_str().into());
    if source.is_null()
        || source.get_flag().is_null()
        || (!(1..=8).contains(&source.get_kind().value) && !cannon_round(source))
    {
        return;
    }
    let data = unsafe {
        source
            .cast::<Object>()
            .memberwise_clone()
            .cast::<ItemData>()
    };
    let flags = unsafe {
        source
            .get_flag()
            .cast::<Object>()
            .memberwise_clone()
            .cast::<ItemData_FlagField>()
    };
    // The native Engage flag also labels the item as requiring an active
    // Emblem. The loan marker tracks ownership, and ignore_weapon_level
    // supplies the equip exemption independently.
    flags.set_m_value(
        flags.m_value() | LOAN_ICON
            | ItemData_Flags::ignore_weapon_level().value
            | ItemData_Flags::not_trade().value
            | ItemData_Flags::not_entrust().value,
    );
    data.set_flag(flags);
    // The native seal check still evaluates EquipCondition after skipping
    // weapon rank. Only the linked borrower's private round gets this exemption.
    if cannon_round(source) {
        let condition = source.get_equip_condition();
        if !condition.is_null()
            && condition.to_string() == engage_ap_campaign_core::catalogue::BLAST_EQUIP_SKILL
        {
            data.set_equip_condition("");
        }
    }
    // Native Expend treats 255 as infinite even on the staff action path.
    if source.get_kind().value == 7 {
        data.set_endurance(255);
    }
    let saved_home = item.m_flags().value & HOME_MASK;
    let home = if saved_home != 0 { saved_home } else { ((slot as i32) + 1) << HOME_SHIFT };
    let equipped = item.get_is_equipped();
    IUnitItemMethods::new(item, data);
    item.set_refine_level(i32::from(equipment.refine));
    if let Some(gid) = &equipment.engraving {
        item.set_m_engrave(StructData_1::<GodData>::try_get(gid.as_str().into()));
    }
    item.set_m_flags(UnitItem_Flags {
        value: LOAN | home | ((ordinal as i32) << ORDINAL_SHIFT),
    });
    item.set_is_equipped(equipped);
}

fn remove(unit: Unit, original: i32) {
    let list = unit.get_item_list();
    if list.is_null() || list.m_unit_items().is_null() {
        return;
    }
    // Forecast setup moves the selected item to zero. Reconstruct reserve
    // positions before using the saved equipment index. Keep ordinary items
    // in their current relative order, including any genuine inventory edits.
    let items = list.m_unit_items();
    let mut order: Vec<usize> = (0..items.len()).collect();
    let mut desired = [None; 8];
    if order.len() != desired.len() {
        return;
    }
    for (index, item) in items.iter().enumerate() {
        if ordinal(item).is_some() {
            let home = (item.m_flags().value & HOME_MASK) >> HOME_SHIFT;
            if (1..=8).contains(&home) {
                desired[(home - 1) as usize] = Some(index);
            }
        }
    }
    // Inspect ownership before Move or placeholder reconstruction can clear equip bits.
    // A native transition can also have cleared the loan's bit already.
    let owned_equipped = items.iter().any(|item| {
        !item.is_null() && ordinal(item).is_none() && !stock(item) && item.get_is_equipped()
    });
    let reserved = desired;
    let mut remaining = (0..8).filter(|i| !reserved.contains(&Some(*i)));
    for (to, entry) in desired.iter().enumerate() {
        let target = entry.unwrap_or_else(|| remaining.next().unwrap());
        let from = order.iter().position(|i| *i == target).unwrap();
        if from != to {
            list.r#move(from as i32, to as i32);
            let moved = order.remove(from);
            order.insert(to, moved);
        }
    }
    for item in list.m_unit_items().iter().filter(|i| ordinal(*i).is_some()) {
        item.new_2(STOCK);
    }
    if !owned_equipped && (0..8).contains(&original) {
        if !unit.item_equip_2(original, false) {
            unit.item_equip();
        }
    }
}

pub(super) fn clear() {
    BONUS.with(|b| b.set((0, 0, [0; 8])));
    let old = ACTIVE.with(|s| s.take());
    if let Some(old) = old {
        let pool = UnitPool::s_units();
        if !pool.is_null() {
            if let Some(unit) = pool
                .iter()
                .find(|u| !u.is_null() && u.as_instance().as_ptr() as usize == old.key.0)
            {
                if unit.get_item_list().as_instance().as_ptr() as usize == old.list {
                    remove(unit, old.original);
                }
            }
        }
    }
}

pub(super) fn sync(unit: Unit) {
    let list = unit.get_item_list();
    if list.is_null() || list.m_unit_items().is_null() || list.m_unit_items().len() != 8 {
        return;
    }
    let Some((slot, _)) = hud::displayed_link(unit) else {
        clear();
        return;
    };
    let Some(vars) = charge_variables() else {
        return;
    };
    let (choice, original) = if has_pending() {
        selection()
    } else {
        let record = vars.get_string(USED);
        if record.is_null() {
            return;
        }
        let text = record.to_string();
        let mut fields = text.split(':').skip(2);
        (
            fields.next().and_then(|n| n.parse().ok()).unwrap_or(0),
            fields.next().and_then(|n| n.parse().ok()).unwrap_or(-1),
        )
    };
    let owner = unit.as_instance().as_ptr() as usize;
    let key = (owner, vars.as_instance().as_ptr() as usize, slot, choice);
    let list_id = list.as_instance().as_ptr() as usize;
    if !ACTIVE.with(|s| {
        s.borrow()
            .as_ref()
            .is_some_and(|a| a.key == key && a.list == list_id)
    }) {
        clear();
        let Some(peer) = partners().and_then(|p| p.into_iter().find(|p| p.slot == slot)) else {
            return;
        };
        let job = StructData_1::<JobData>::try_get(peer.job.as_str().into());
        let mut bonus = [0; 8];
        if let Some(stats) = class_bonus(job) {
            for (name, amount) in stats {
                let index = match name {
                    "Str" => 1,
                    "Dex" => 2,
                    "Spd" => 3,
                    "Def" => 5,
                    "Mag" => 6,
                    "Res" => 7,
                    _ => continue,
                };
                bonus[index] = amount;
            }
        }
        let gear = peer.weapons;
        let calculator = unit.m_enhance_calculator();
        let values = if calculator.is_null() { 0 } else {
            calculator.m_values().as_instance().as_ptr() as usize
        };
        BONUS.with(|b| b.set((owner, values, bonus)));
        // Ringless units may not have had their Engage stock initialized yet.
        // PutEngageItem also knows how to preserve five ordinary inventory entries.
        let items = list.m_unit_items();
        let needs_stock = items.iter().filter(|i| stock(*i)).count() < gear.len().min(3);
        if needs_stock && !items.iter().any(|i| ordinal(i).is_some()
            || (stock(i) && i.m_flags().value & SAVED_SLOT != 0)) {
            list.put_engage_item(unit.get_god_unit(), false);
        }
        ACTIVE.with(|s| {
            s.replace(Some(Active {
                key,
                original,
                gear,
                list: list.as_instance().as_ptr() as usize,
            }))
        });
    }
    let mut changed = false;
    ACTIVE.with(|s| {
        let state=s.borrow();
        let Some(active)=state.as_ref() else {return};
        let items = list.m_unit_items();
        // Restore tagged placeholders first, including a previously equipped
        // fourth/fifth loan. Older large-kit saves numbered the sole loan zero.
        for (position, item) in items.iter().enumerate().filter(|(_, i)| stock(*i)) {
            let flags = item.m_flags().value;
            if flags & SAVED_SLOT == 0 { continue; }
            let index = if flags & FULL_KIT_SAVE == 0 && active.gear.len() > 3 {
                choice
            } else { ((flags >> ORDINAL_SHIFT) & 7) as usize };
            if let Some(gear) = active.gear.get(index) {
                fill(item, gear, index, position);
                changed |= ordinal(item) == Some(index);
            }
        }
        for (index, gear) in active.gear.iter().enumerate() {
            if items.iter().any(|i| ordinal(i) == Some(index)) { continue; }
            let Some((position, item)) = items.iter().enumerate().find(|(_, i)| stock(*i)) else { break };
            fill(item, gear, index, position);
            changed |= ordinal(item) == Some(index);
        }
    });
    if changed {
        if has_pending() {
            place_new_loans_after_inventory(list);
        }
        unit.update_state();
    }
    if !has_pending() && vars.is_exist(EQUIPPED_LOAN) {
        let index = vars.get_number(EQUIPPED_LOAN);
        let position = usize::try_from(index).ok().and_then(|index| {
            list.m_unit_items().iter().position(|i| ordinal(i) == Some(index))
                .map(|p| p as i32)
                .or_else(|| menus::materialize(unit, index))
        });
        // Consume the snapshot once. An equipment change later this turn owns
        // the selection, including a switch back to a carried weapon.
        vars.remove(EQUIPPED_LOAN);
        let equipped = position.is_some_and(|p| unit.item_equip_2(p, false));
        worker::log("engagelink_equipped_loan_restored", serde_json::json!({
            "ordinal": index, "position": position, "equipped": equipped
        }));
    }
}

// Ordinary state refreshes can rebuild stock for the equipped ring. The
// active link owns those three entries until it expires or is canceled.
#[skyline::hook(offset = 0x1fb84c0)]
fn put_stock(list: UnitItemList, god: GodUnit, engaged: bool, method: OptionalMethod) {
    if !engaged
        && ACTIVE.with(|s| {
            s.borrow()
                .as_ref()
                .is_some_and(|a| a.list == list.as_instance().as_ptr() as usize)
        })
    {
        return;
    }
    call_original!(list, god, engaged, method);
}

// Native stat-specific getters and GetCapability both read the unit's final
// enhancement values. Add the temporary bonus on read so base stats and the
// serialized enhancement array retain their native values.
#[skyline::hook(offset = 0x1f781b0)]
fn enhancement(values: UnitEnhanceValues, index: i32, method: OptionalMethod) -> i32 {
    let native = call_original!(values, index, method);
    let (_, active_values, stats) = BONUS.with(Cell::get);
    if active_values != 0 && active_values == values.as_instance().as_ptr() as usize {
        return native + stats.get(index as usize).copied().unwrap_or(0);
    }
    native
}

// Unit details builds fresh per-stat breakdowns using scratch copies of the
// unit. The overview uses the combined balloon. Capability help supplies its
// own Link line after the native formatter has described the other sources.
#[skyline::hook(offset = 0x1f8cd80)]
fn details_stats(manager: UnitInfoParamManager, unit: Unit, x: i32, z: i32,
    diff: bool, flags: BattleInfo_Flags, ring_change: bool, god: GodUnit, ring: UnitRing,
    method: OptionalMethod) {
    call_original!(manager, unit, x, z, diff, flags, ring_change, god, ring, method);
    let (owner, _, stats) = BONUS.with(Cell::get);
    if owner == 0 || owner != unit.as_instance().as_ptr() as usize { return; }
    for (index, amount) in stats.into_iter().enumerate() {
        if amount == 0 { continue; }
        let detail = manager.get_param_2(CapabilityDefinition_Type { value: index as i32 });
        if !detail.is_null() {
            detail.add_param(UnitParamDetail_ValueDetail::god(), amount);
        }
    }
}

#[skyline::hook(offset = 0x1a42b50)]
fn can_equip(unit: Unit, item: UnitItem, rod: bool, exp: bool, method: OptionalMethod) -> bool {
    if ordinal(item).is_some() && BONUS.with(|b| b.get().0) == unit.as_instance().as_ptr() as usize
    {
        return (rod || !item.is_rod()) && !unit.is_item_sealed(item);
    }
    call_original!(unit, item, rod, exp, method)
}

#[skyline::hook(offset = 0x1a43120)]
fn can_equip_data(
    unit: Unit,
    data: ItemData,
    rod: bool,
    rank: bool,
    method: OptionalMethod,
) -> bool {
    let native = call_original!(unit, data, rod, rank, method);
    if native
        || data.is_null()
        || unit.is_null()
        || BONUS.with(|b| b.get().0) != unit.as_instance().as_ptr() as usize
    {
        return native;
    }
    let list = unit.get_item_list();
    if list.is_null() || list.m_unit_items().is_null() {
        return false;
    }
    list.m_unit_items().iter().any(|item| {
        ordinal(item).is_some()
            && item.m_item().as_instance().as_ptr() == data.as_instance().as_ptr()
            && (rod || !item.is_rod())
            && !unit.is_item_sealed(item)
    })
}

// A native stock placeholder can lose its equipped bit during load. Snapshot
// the actual deployment ordinal alongside the activation in the save stream.
#[skyline::hook(offset = 0x2517b50)]
fn save_variables(vars: GameVariable, stream: Stream_2, method: OptionalMethod) {
    let snapshot = ACTIVE.with(|state| {
        let state = state.borrow();
        let active = state.as_ref()?;
        if active.key.1 != vars.as_instance().as_ptr() as usize
            || !committed_link().is_some_and(|(slot, turns)| slot == active.key.2 && turns > 0)
            || vars.is_exist(EQUIPPED_LOAN) {
            return None;
        }
        let unit = UnitPool::get_hero(false);
        if unit.is_null() || unit.as_instance().as_ptr() as usize != active.key.0
            || unit.get_item_list().as_instance().as_ptr() as usize != active.list {
            return None;
        }
        ordinal(unit.get_item_equipped())
    });
    let inserted = snapshot.is_some_and(|i| vars.entry_no_rewind(EQUIPPED_LOAN, i as i32));
    call_original!(vars, stream, method);
    if inserted {
        vars.remove(EQUIPPED_LOAN);
    }
}

fn placeholder_flags(item: UnitItem, index: usize) -> i32 {
    FULL_KIT_SAVE | SAVED_SLOT | (item.m_flags().value & HOME_MASK) | ((index as i32) << ORDINAL_SHIFT)
}

fn rewind_layout(unit: Unit) -> [Slot; 8] {
    std::array::from_fn(|pos| {
        let item = unit.get_item(pos as i32);
        if let Some(index) = ordinal(item) {
            Slot::Loan { flags: placeholder_flags(item, index), equipped: item.get_is_equipped() }
        } else if stock(item) {
            Slot::Stock
        } else {
            Slot::Other
        }
    })
}

// The native rewind stream can discard the private tags carried by save
// placeholders. Retain only scalar metadata for this preview, never UnitItems.
pub(crate) struct RewindLoans {
    unit_index: i32,
    activation: String,
    slots: [Slot; 8],
}

impl RewindLoans {
    pub(crate) fn capture() -> Option<Self> {
        let (_, turns) = committed_link()?;
        if turns <= 0 { return None; }
        let unit = UnitPool::get_hero(false);
        if unit.is_null() { return None; }
        Some(Self {
            unit_index: unit.get_index(),
            activation: charge_variables()?.get_string(USED).to_string(),
            slots: rewind_layout(unit),
        })
    }

    pub(crate) fn restore(self) -> Result<(), &'static str> {
        let unit = UnitPool::get_hero(false);
        let vars = charge_variables().ok_or("Missing EngageLink variables after rewind cancellation")?;
        if unit.is_null() || unit.get_index() != self.unit_index || has_pending()
            || !committed_link().is_some_and(|(_, turns)| turns > 0)
            || vars.get_string(USED).to_string() != self.activation
        {
            return Err("EngageLink activation changed during rewind cancellation");
        }
        let current = rewind_layout(unit);
        let changes = rewind_layout::changes(self.slots, current)?;
        for (pos, target) in changes.into_iter().enumerate() {
            let Some(target) = target else { continue };
            let item = unit.get_item(pos as i32);
            if ordinal(item).is_some() {
                item.new_2(STOCK);
            }
            if let Slot::Loan { flags, equipped } = target {
                item.set_m_flags(UnitItem_Flags { value: flags });
                item.set_is_equipped(equipped);
            }
        }
        // Use the normal tagged-slot loader, including loans outside the
        // first three deployment entries and the original reserve positions.
        sync(unit);
        // Sync can return early or pick a fallback slot. Check the resulting
        // inventory even on maps without a guest party snapshot.
        rewind_layout::verify(self.slots, rewind_layout(unit))
    }
}

// Save a native placeholder in the same position for loan reconstruction.
#[skyline::hook(offset = 0x1fb2220)]
fn serialize(item: UnitItem, stream: Stream_2, method: OptionalMethod) {
    if let Some(index) = ordinal(item) {
        let placeholder = UnitItem::new_5(item);
        placeholder.new_2(STOCK);
        placeholder.set_m_flags(UnitItem_Flags {
            value: placeholder_flags(item, index),
        });
        placeholder.set_is_equipped(item.get_is_equipped());
        return call_original!(placeholder, stream, method);
    }
    call_original!(item, stream, method);
}

// Both native renderers test the private data flags in W8 against the Engage mask.
fn style_loan(ctx: &mut skyline::hooks::InlineCtx) {
    let flags = ctx.registers[8].w();
    if flags & LOAN_ICON as u32 != 0 {
        ctx.registers[8].set_w(flags | ItemData_Flags::engage().value as u32);
    }
}

#[skyline::hook(offset = 0x29141d0, inline)]
fn loan_icon(ctx: &mut skyline::hooks::InlineCtx) { style_loan(ctx); }

#[skyline::hook(offset = 0x245a810, inline)]
fn loan_menu_color(ctx: &mut skyline::hooks::InlineCtx) {
    use unity::FromIlInstance;
    style_loan(ctx);
    let item = UnitItem::from_il_instance(unity::IlInstance::from_raw(ctx.registers[22].x() as *mut ()));
    if crate::guest_runtime::guest_loan_item(item) {
        let flags = ctx.registers[8].w() | ItemData_Flags::engage().value as u32;
        ctx.registers[8].set_w(flags);
    }
}

pub(super) fn install() {
    menus::install();
    details::install();
    skyline::install_hooks!(
        loan_icon,
        loan_menu_color,
        trade_rows,
        show_item_count,
        map_item_rows,
        enhancement,
        details_stats,
        can_equip,
        can_equip_data,
        serialize,
        save_variables,
        put_stock
    );
}
