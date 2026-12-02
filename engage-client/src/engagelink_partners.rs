//! Preview-only commands. Each window is bound as a child of its originating menu.
use super::*;
#[path = "engagelink_hud.rs"]
pub(super) mod hud;
#[path = "engagelink_appearance.rs"]
pub(super) mod appearance;
#[path = "alear_hair.rs"]
mod alear_hair;
#[path = "engagelink_loans.rs"]
mod loans;
pub(crate) use loans::{forecast_loan, map_loan_items, prepare_partner_name, reset_details_discs, guest_help, loan_disc, restore_loan_help, refresh_unit_details};
#[path = "engagelink_strike.rs"]
pub(super) mod strike;
pub(crate) use strike::{strike_hud_item, strike_forecast_gear, strike_map_hp};
use engage::app::{
    basicmenu::{BasicMenu, IBasicMenu, IBasicMenuMethods},
    capabilitybase_1::ICapabilityBase_1Methods,
    basicmenuitem::{BasicMenuItem, IBasicMenuItem},
    gameuserdata::{GameUserData, IGameUserDataMethods},
    gamevariable::IGameVariableMethods,
    jobdata::{IJobDataMethods, JobData},
    mapbasicmenu::MapBasicMenu, basicmenucontent::BasicMenuContent,
    mapunitcommandmenu::{MapUnitCommandMenu, MapUnitCommandMenu_EngageActionBaseMenuItem,
        MapUnitCommandMenu_EngageLinkMenuItem, MapUnitCommandMenu_EngageStartMenuItem},
};
use engage::system::collections::generic::list_1::{IList_1Methods, List_1};
use engage::{BasicMenuItemAttribute, BasicMenuResult};
use engage_ap_runtime::engagelink::Equipment;
use engage_ap_runtime::general_delivery::SaveState;
use engage_ap_campaign_core::{run::Binding, hair};
use std::cell::RefCell;
use unity::IlNull;
use engage::app::godunit::IGodUnit;
use engage::app::unitinfo::{UnitInfo, UnitInfo_Side};
use unity::Il2CppString;
use engage::app::battleinfoside::{BattleInfoSide, IBattleInfoSideMethods};
use engage::app::{mapmind::MapMind_CommandStack, mapsituation::{MapSituation, IMapSituationMethods}};

#[derive(Clone)]
struct Partner {
    hair: HairPalette,
    slot: u32,
    name: String,
    job: String,
    borrower_form: &'static str,
    outfit: Option<OutfitModels>,
    weapons: Vec<Equipment>,
    gender: usize,
    level: u8,
    live: bool,
}

thread_local! {
    // Arm the ringless meter test only after this battle's eligible Alear opens commands.
    static METER_OWNER: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static HID_PARENT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static COMMAND_ROW: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static PANEL: std::cell::Cell<i32> = const { std::cell::Cell::new(0) };
    static ROSTER: RefCell<Vec<Partner>> = const { RefCell::new(Vec::new()) };
    static INDEX: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static SELECTED: RefCell<Option<Partner>> = const { RefCell::new(None) };
}


pub(super) fn clear() {
    GEAR_TO_RECENTER.set(None);
    strike::clear();
    loans::clear();
    hud::clear();
    appearance::clear();
    discard_pending();
    METER_OWNER.with(|owner| owner.set(0));
    HID_PARENT.with(|hidden| hidden.set(false));
    ROSTER.with(|rows| rows.borrow_mut().clear());
    SELECTED.with(|partner| partner.take());
}

pub(super) fn restore_parent(seq: MapSequenceEngageConfirm) {
    if PANEL.with(|p|p.replace(0)) != 0 { engage::TitleBar::close_header(); }
    use engage::app::mapsequenceengageconfirm::IMapSequenceEngageConfirm;
    let root = seq.m_game_object();
    if !root.is_null() { visible(root, "Command/A", true); }
    if !HID_PARENT.with(|hidden| hidden.replace(false)) { return; }
    let parent = seq.get_super();
    if !parent.is_null() {
        if let Some(menu) = parent.try_cast::<BasicMenu>() {
            let staged = has_pending();
            if staged {
                loans::menus::prepare_commands(menu, menu.m_full_menu_item_list());
                hide_native_engage(menu.m_full_menu_item_list());
                menu.rebuild_instant(true);
            }
            menu.set_active(true);
            if staged {
                // Staging rebuilds the command menu in place, without a cursor move.
                // Reveal the final selection just as a native cursor arrival would.
                use engage::app::basicmenuitem::IBasicMenuItemMethods;
                let index = menu.get_select_index();
                if (0..menu.get_menu_item_num()).contains(&index) {
                    let row = menu.get_menu_item(index);
                    if !row.is_null() && !row.m_menu_item_content().is_null() {
                        row.on_cursor_move_end();
                    }
                }
            }
        }
    }
}

include!("engagelink_classwear.rs");

#[derive(Clone, Copy)]
struct HairPalette { base: u32, tips: u32 }

impl HairPalette {
    fn for_guest(binding: &Binding, slot: u32, colors: hair::HairColors) -> Self {
        let random = hair::seeded_palette(&binding.seed, binding.team, slot);
        let [base, tips] = colors.resolve(random, NATIVE_ALEAR_HAIR, true);
        Self { base: base.unwrap_or(random[0]), tips: tips.unwrap_or(random[1]) }
    }

    fn apply(self, result: AssetTable_Result) {
        apply_hair_colors(result, [Some(self.base), Some(self.tips)]);
    }
}

// MtHair and MtOdd base colors in the ordinary male and female combat assets.
const NATIVE_ALEAR_HAIR: [u32; 2] = [0x274676, 0xc52830];

fn hair_dye(rgb: u32) -> engage::unity_engine::color::Color {
    engage::unity_engine::color::Color {
        r: ((rgb >> 16) & 255) as f32 / 255.0,
        g: ((rgb >> 8) & 255) as f32 / 255.0,
        b: (rgb & 255) as f32 / 255.0,
        a: 1.0,
    }
}

fn apply_hair_colors(result: AssetTable_Result, [primary, secondary]: [Option<u32>; 2]) {
    use engage::app::assettable::IAssetTable_ResultMethods;
    if let Some(rgb) = primary { result.set_hair_color(hair_dye(rgb)); }
    if let Some(rgb) = secondary { result.set_grad_color(hair_dye(rgb)); }
}

#[derive(Clone, Copy)]
struct GuestLook { gender: usize, outfit: Option<OutfitModels>, hair: HairPalette }

impl Partner {
    fn look(&self) -> GuestLook {
        GuestLook { gender: self.gender, outfit: self.outfit, hair: self.hair }
    }
}

pub(super) fn preview_model(base: AssetTable_Result) -> AssetTable_Result {
    let Some(peer) = SELECTED.with(|selected| selected.borrow().clone()) else { return base };
    let mind = MapMind::get_instance();
    if mind.is_null() { return base; }
    appearance::partner_model(base, mind.get_unit(), &peer, peer.weapons.first().map(|w| w.iid.as_str()), None)
}

// First-playtest tuning. Rank the class's combat growths, with a stable
// tie order. The partner's level, personal growths and item never enter it.
fn class_bonus(job: JobData) -> Option<[(&'static str, i32); 2]> {
    if job.is_null() { return None; }
    let growth = job.get_diff_grow();
    if growth.is_null() { return None; }
    let mut stats = [("Str", growth.get_str()), ("Mag", growth.get_magic()),
        ("Dex", growth.get_tech()), ("Spd", growth.get_quick()),
        ("Def", growth.get_def()), ("Res", growth.get_mdef())];
    stats.sort_by(|a, b| b.1.cmp(&a.1));
    Some([(stats[0].0, 3), (stats[1].0, 2)])
}

fn bonus_preview(job: JobData) -> Option<String> {
    let [first, second] = class_bonus(job)?;
    Some(format!("{} +{}  {} +{}", first.0, first.1, second.0, second.1))
}

fn partners() -> Option<Vec<Partner>> {
    let user = GameUserData::get_instance();
    if user.is_null() { return None; }
    let vars = user.get_variable();
    if vars.is_null() || !vars.is_exist("G_APCampaignLedger") { return None; }
    let body = vars.get_string("G_APCampaignLedger");
    if body.is_null() { return None; }
    let saved: SaveState = serde_json::from_str(&body.to_string()).ok()?;
    let starters=saved.engagelink_partners()?;
    let binding=serde_json::from_str(&saved.binding).ok()?;
    let mut builds=crate::engagelink_sync::deployed(&binding);
    use engage::app::dlcmanager::{DLCManager, DLCManager_Content};
    let pass = DLCManager::has_content(DLCManager_Content::e0());
    let heroes = DLCManager::has_content(DLCManager_Content::h0());
    Some(starters.into_iter().map(|starter|{
        let hair = HairPalette::for_guest(&binding, starter.slot, starter.hair);
        let (job, mut weapons, gender, level, live) = if let Some(build) = builds.remove(&starter.slot) {
            (build.job, build.equipment, build.gender as usize, build.level, true)
        } else {
            let weapons=starter.weapons.into_iter().map(|iid|Equipment{iid,refine:0,engraving:None,uses:0}).collect();
            (starter.job, weapons, 1 + starter.slot as usize % 2, 1, false)
        };
        for weapon in &mut weapons {
            if let Some(iid) = compatible_weapon(&weapon.iid, pass, heroes) {
                weapon.iid = iid.to_owned();
            }
        }
        let outfit = partner_outfit(outfit_job(&job, pass), gender);
        let borrower_form = borrower_outfit(&job, pass);
        Partner { borrower_form, hair, slot: starter.slot, name: starter.name, job, weapons, gender, level, live, outfit }
    }).collect())
}

include!("engagelink_compatibility.rs");

// Kind 9 also contains dragonstones, enemy attacks and map weapons.
fn cannon_round(data: ItemData) -> bool {
    !data.is_null() && data.get_kind().value == 9 && data.is_bullet()
}

fn actor() -> Option<Unit> {
    let mind = MapMind::get_instance();
    if mind.is_null() { return None; }
    let unit = mind.get_unit();
    if unit.is_null() || unit.get_person().is_null() || !unit.get_person().is_hero() { return None; }
    Some(unit)
}

fn has_equipped_emblem(unit: Unit) -> bool {
    let god = unit.get_god_unit();
    !god.is_null() && !god.get_data().is_null()
}

fn preview_data(unit: Unit) -> GodData {
    if has_equipped_emblem(unit) { unit.get_god_unit().get_data() }
        else { StructData_1::<GodData>::try_get("GID_マルス".into()) }
}

fn tracked_ringless(unit: Unit) -> bool {
    !unit.is_null()
        && METER_OWNER.with(|owner| owner.get() == unit.as_instance().as_ptr() as usize)
        && unit.get_god_unit().is_null()
}

const RINGLESS_CAPACITY: i32 = 7;
const RINGLESS_CHARGE: &str = "AP_EngageLinkRinglessCharge";
const USED: &str = "AP_EngageLinkActivationV1";
const ENDED: &str = ":ended";

#[derive(Clone, Copy, PartialEq)]
struct MoveContext { unit: usize, map: usize, variables: usize, turn: i32 }
impl MoveContext {
    fn current(unit: Unit) -> Option<Self> {
        let map = MapSituation::get_instance();
        if unit.is_null() || map.is_null() { return None; }
        Some(Self { unit:unit.as_instance().as_ptr() as usize, map:map.as_instance().as_ptr() as usize,
            variables:charge_variables()?.as_instance().as_ptr() as usize, turn:map.get_turn() })
    }
}
thread_local! { static PENDING: std::cell::Cell<Option<(MoveContext,u32)>> = const { std::cell::Cell::new(None) }; }
fn discard_pending() { PENDING.with(|p|p.set(None)); }
pub(super) fn pending_unit_id() -> Option<usize> {
    PENDING.with(|p| p.get().map(|(context, _)| context.unit))
}

pub(super) fn refresh_map_name(unit_id: usize) {
    appearance::transition(unit_id, pending_unit_id() == Some(unit_id));
    // UnitInfo keeps the current selection across command-menu transitions.
    // Rebind only the actor's already populated panel, after native teardown.
    for side in [UnitInfo_Side::left(), UnitInfo_Side::right()] {
        let shown = UnitInfo::get_unit(side);
        if !shown.is_null() && shown.as_instance().as_ptr() as usize == unit_id {
            UnitInfo::update_current_unit(side);
        }
    }
}
fn has_pending() -> bool { PENDING.with(|p|p.get().is_some()) }
fn committed_link() -> Option<(u32,i32)> {
    let vars = charge_variables()?;
    if !vars.is_exist(USED) {return None;}
    let data = vars.get_string(USED);
    let map = MapSituation::get_instance();
    if data.is_null() || map.is_null() {return None;}
    read_activation(&data.to_string(), map.get_turn())
}

fn read_activation(record: &str, current_turn: i32) -> Option<(u32, i32)> {
    let (slot,turn) = record.split_once(':')?;
    let elapsed = current_turn.checked_sub(turn.split(':').next()?.parse::<i32>().ok()?)?;
    let remaining = if !record.ends_with(ENDED) && (0..3).contains(&elapsed) { 3 - elapsed } else { 0 };
    Some((slot.parse().ok()?, remaining))
}

pub(crate) fn end_lumera_round_one() {
    let Some((slot, turns)) = committed_link() else { return };
    if turns == 0 { return; }
    let Some(vars) = charge_variables() else { return };
    let record = vars.get_string(USED).to_string();
    // Keep the chapter's spent activation and saved equipment metadata.
    vars.set_string(USED, format!("{record}{ENDED}").as_str());
    loans::clear();
    let hero = engage::app::unitpool::UnitPool::get_hero(false);
    if !hero.is_null() {
        refresh_map_name(hero.as_instance().as_ptr() as usize);
    }
    worker::log("engagelink_round_one_ended", serde_json::json!({"slot":slot,"turns_remaining_before_reset":turns}));
}
fn can_stage(unit: Unit) -> bool {
    !unit.is_engaging_2() && unit.get_engage_count_limit() > 0 && charge(unit) >= unit.get_engage_count_limit()
        && charge_variables().is_some_and(|vars| !vars.is_exist(USED))
}
fn commit_pending(unit: Unit) {
    let Some((context,slot)) = PENDING.with(|p|p.get()) else {return};
    if MoveContext::current(unit) != Some(context) {return;}
    discard_pending();
    if !can_stage(unit) {return;}
    let Some(vars) = charge_variables() else {return};
    let (choice, original) = loans::selection();
    let record = format!("{}:{}:{}:{}",slot,context.turn,choice,original);
    if vars.entry_2(USED, record.as_str()) {
        // The native setter only changes the unit. Record the effective count
        // first, including charge retained in the ringless chapter variable.
        let previous_charge = charge(unit);
        engage::app::maphistory::MapHistory::engage_count_2(unit, previous_charge);
        if tracked_ringless(unit) {
            if vars.is_exist(RINGLESS_CHARGE) { vars.set_number(RINGLESS_CHARGE, 0); }
            else { vars.entry(RINGLESS_CHARGE, 0); }
        }
        unit.set_engage_count(0);
        crate::engagelink_sync::notify_commit(slot);
        worker::log("engagelink_activation_committed",serde_json::json!({"slot":slot,"turn":context.turn,"previous_charge":previous_charge}));
    }
}
include!("engagelink_commit_hooks.rs");

fn charge_variables() -> Option<engage::app::gamevariable::GameVariable> {
    let user = GameUserData::get_instance();
    if user.is_null() { return None; }
    let vars = user.get_variable();
    (!vars.is_null()).then_some(vars)
}

fn charge(unit: Unit) -> i32 {
    if tracked_ringless(unit) {
        if let Some(vars) = charge_variables() {
            if vars.is_exist(RINGLESS_CHARGE) {
                return vars.get_number(RINGLESS_CHARGE).clamp(0, RINGLESS_CAPACITY);
            }
            // A fresh mission has no chapter meter yet. Native ringless units
            // have a zero-capacity field, so it cannot supply the opening charge.
            return if vars.is_exist(USED) { 0 } else { RINGLESS_CAPACITY };
        }
    }
    unit.get_engage_count()
}

// The game initializes both the running total and its pre-combat baseline here.
// A forecast may read the chapter total, but only a committed animation writes it.
#[skyline::hook(offset = 0x1e81580)]
fn battle_charge(side: BattleInfoSide, method: OptionalMethod) {
    call_original!(side, method);
    let unit = side.get_unit();
    if tracked_ringless(unit) {
        let start = charge(unit);
        side.set_engage_first_count(start);
        side.set_engage_count(start);
    }
}

fn ringless_limit(unit: Unit, native: i32) -> i32 {
    if native != 0 || !tracked_ringless(unit) {
        return native;
    }
    // The standard base capacity used by Marth, Sigurd and Celica.
    RINGLESS_CAPACITY
}

// Unit.UpdateStateImpl inlines its own limit calculation. At the clamp,
// W2 is the native maximum and W19 is the real charge. The ringless path
// retains Unit* in X20; the equipped path has replaced X20 with a small count.
#[skyline::hook(offset = 0x1a190e4, inline)]
fn state_meter_limit(ctx: &mut skyline::hooks::InlineCtx) {
    let owner = METER_OWNER.with(|owner| owner.get());
    if owner != 0 && ctx.registers[20].x() as usize == owner && ctx.registers[2].w() == 0 {
        ctx.registers[2].set_w(RINGLESS_CAPACITY as u32);
    }
}

#[skyline::hook(offset = 0x1a55100)]
fn animate_meter(unit: Unit, requested: i32, target: Unit, method: OptionalMethod) {
    let before = tracked_ringless(unit).then(|| unit.get_engage_count());
    if !unit.is_null() && METER_OWNER.with(|owner| owner.get() == unit.as_instance().as_ptr() as usize) && committed_link().is_some_and(|(_,turns)| turns > 0) { return; }
    if before.is_some() {
        unit.set_engage_count(charge(unit));
    }
    call_original!(unit, requested, target, method);
    if let Some(before) = before {
        let after = unit.get_engage_count();
        if let Some(vars) = charge_variables().filter(|_| (0..=RINGLESS_CAPACITY).contains(&after)) {
            if vars.is_exist(RINGLESS_CHARGE) {
                vars.set_number(RINGLESS_CHARGE, after);
            } else {
                vars.entry(RINGLESS_CHARGE, after);
            }
        }
        worker::log("engagelink_meter_animation", serde_json::json!({
            "before":before, "requested":requested, "after":after,"retained":charge(unit)
        }));
    }
}

#[skyline::hook(offset = 0x1a1a740)]
fn reset_meter(unit: Unit, method: OptionalMethod) {
    let before = tracked_ringless(unit).then(|| unit.get_engage_count());
    call_original!(unit, method);
    if let Some(before) = before {
        worker::log("engagelink_meter_reset", serde_json::json!({
            "before":before, "after":unit.get_engage_count()
        }));
    }
}

#[skyline::hook(offset = 0x1a57b90)]
fn unit_meter_limit(unit: Unit, method: OptionalMethod) -> i32 {
    ringless_limit(unit, call_original!(unit, method))
}

#[skyline::hook(offset = 0x1e85540)]
fn battle_meter_limit(side: BattleInfoSide, method: OptionalMethod) -> i32 {
    let native = call_original!(side, method);
    if native != 0 || METER_OWNER.with(|owner| owner.get() == 0) { return native; }
    ringless_limit(side.get_unit(), native)
}

extern "C" fn name(_: BasicMenuItem, _: OptionalMethod) -> Il2CppString {
    "EngageLink".into()
}

extern "C" fn help(_: BasicMenuItem, _: OptionalMethod) -> Il2CppString {
    "Merge with an AP player.".into()
}

extern "C" fn attribute(_: BasicMenuItem, _: OptionalMethod) -> BasicMenuItemAttribute {
    let Some(unit) = actor() else { return BasicMenuItemAttribute::hide(); };
    if unit.is_engaging_2() || has_pending() || committed_link().is_some() {
        return BasicMenuItemAttribute::hide();
    }
    if can_stage(unit) { BasicMenuItemAttribute::enable() }
    else { BasicMenuItemAttribute::hide() }
}

extern "C" fn select(row: BasicMenuItem, _: OptionalMethod) -> BasicMenuResult {
    let Some(unit) = actor() else { return BasicMenuResult::se_miss(); };
    let menu = row.m_menu();
    if menu.is_null() || !menu.get_child().is_null() || !can_stage(unit) { return BasicMenuResult::se_miss(); }
    let slot = PENDING.with(|p| p.get()).map(|(_, slot)| slot);
    let peer = ROSTER.with(|roster| {
        let roster = roster.borrow();
        let index = roster.iter().position(|peer| Some(peer.slot) == slot).unwrap_or(0);
        INDEX.with(|i| i.set(index));
        roster.get(index).cloned()
    });
    let Some(peer) = peer else { return BasicMenuResult::se_miss(); };

    let data = preview_data(unit);
    if data.is_null() { return BasicMenuResult::se_miss(); }
    MapSequenceEngageConfirm::create_bind(menu);
    let child = menu.get_child();
    if child.is_null() || child.try_cast::<MapSequenceEngageConfirm>().is_none() {
        return BasicMenuResult::se_miss();
    }
    PARTNER_GENDER.store(peer.gender, Relaxed);
    SELECTED.with(|selected| selected.replace(Some(peer)));
    RING_DATA.store(data.as_instance().as_ptr() as usize, Relaxed);
    SEQUENCE.store(child.as_instance().as_ptr() as usize, Relaxed);
    let content = menu.m_menu_content();
    if !content.is_null() && content.get_game_object().get_active_self() {
        HID_PARENT.with(|hidden| hidden.set(true));
        menu.set_active(false);
    }
    BasicMenuResult::se_decide()
}

fn hide_native_engage(entries: List_1<BasicMenuItem>) {
    if entries.is_null() {return;}
    for index in (0..entries.get_count()).rev() {
        let entry = entries.get_item(index);
        if entry.is_null() || COMMAND_ROW.with(|key|key.get()==entry.as_instance().as_ptr() as usize) {continue;}
        if entry.try_cast::<MapUnitCommandMenu_EngageStartMenuItem>().is_some()
            || entry.try_cast::<MapUnitCommandMenu_EngageLinkMenuItem>().is_some()
            || entry.try_cast::<MapUnitCommandMenu_EngageActionBaseMenuItem>().is_some() {
            entries.remove_at(index);
        }
    }
}

#[skyline::hook(offset = 0x1f036a0)]
fn partner_commands(menu: MapBasicMenu, entries: List_1<BasicMenuItem>, content: BasicMenuContent, method: OptionalMethod) {
    if !menu.is_null() && !entries.is_null() && menu.try_cast::<MapUnitCommandMenu>().is_some() {
        COMMAND_ROW.with(|key| key.set(0));
        ROSTER.with(|rows| rows.borrow_mut().clear());
        if let Some(peers) = actor().and_then(|_| partners()) {
            if let Some(unit) = actor() {
                METER_OWNER.with(|owner| owner.set(unit.as_instance().as_ptr() as usize));
                worker::log("engagelink_command_meter", serde_json::json!({
                    "emblem_equipped":has_equipped_emblem(unit), "charge":charge(unit), "unit_field":unit.get_engage_count(),
                    "limit":unit.get_engage_count_limit(), "engaged":unit.is_engaging_2()
                }));
            }
            if !peers.is_empty() {
                let mut peers = peers;
                peers.sort_by_key(|peer| peer.slot);
                ROSTER.with(|roster| roster.replace(peers));
                if has_pending() || committed_link().is_some_and(|(_, turns)| turns > 0) {
                    loans::menus::prepare_commands(menu.into(), entries);
                    hide_native_engage(entries);
                }
                let row: BasicMenuItem = MapUnitCommandMenu_EngageStartMenuItem::new().into();
                let class = row.override_class();
                class.override_virtual_method("GetName", unity::method_info!(name,0));
                class.override_virtual_method("GetCommandHelp", unity::method_info!(help,0));
                class.override_virtual_method("BuildAttribute", unity::method_info!(attribute,0));
                class.override_virtual_method("GetMapAttribute", unity::method_info!(attribute,0));
                class.override_virtual_method("ACall", unity::method_info!(select,0));
                COMMAND_ROW.with(|key|key.set(row.as_instance().as_ptr() as usize));
                entries.insert(0, row);
                if let Some(strike) = strike::command() {
                    entries.insert(1, strike);
                }
            }
        }
    }
    call_original!(menu, entries, content, method);
}

#[skyline::hook(offset = 0x1dbf2d0)]
fn partner_setup(panel: MapEngageConfirmRoot, unit: Unit, god: GodUnit, method: OptionalMethod) {
    if !panel.is_null() { hide_partner_layout(panel); }
    call_original!(panel, unit, god, method);
    if panel.is_null() || SEQUENCE.load(Relaxed) == 0 { return; }
    engage::TitleBar::open_header("EngageLink", "Choose a partner.", "");
    render_partner(panel);
}

fn render_partner(panel: MapEngageConfirmRoot) {
    SELECTED.with(|selected| {
        let selected = selected.borrow();
        let Some(peer) = selected.as_ref() else { return; };
        let root = panel.get_game_object();
        let name = panel.m_god_name();
        let job = StructData_1::<JobData>::try_get(peer.job.as_str().into());
        let mut class = format!("Lv. {}",peer.level);
        if !job.is_null() && !job.get_name().is_null() {
            let localized = Mess::get(job.get_name());
            if !localized.is_null() { class = format!("{}, Lv. {}", localized.to_string(),peer.level); }
        }
        PANEL.with(|p|p.set(root.get_instance_id()));
        if !name.is_null() {
            let count = ROSTER.with(|r| r.borrow().len());
            let mut title = peer.name.clone();
            if count > 1 { title.push_str(&format!("  ({}/{count})", INDEX.with(|i| i.get()) + 1)); }
            name.set_text(title.as_str());
            partner_header(name, &class, bonus_preview(job).as_deref());
        }
        display_gear(root, peer);
        picker_guides(ROSTER.with(|r| r.borrow().len()) > 1);
        let ready = actor().is_some_and(can_stage);
        visible(root, "Command/A", ready);
        if ready { label(root, "Command/A/Command", "Select Partner"); }
    });
}

fn picker_guides(multiple: bool) {
    use engage::app::{titlebar::{TitleBar,ITitleBar,ITitleBar_Title},
        keyhelptitlebarcontroller::{IKeyHelpTitleBarController,IKeyHelpTitleBarControllerMethods,KeyHelpTitleBarController_Type as Key}};
    let bar = TitleBar::get_instance();
    if bar.is_null() {return;}
    let title = bar.m_current_title();
    if title.is_null() {return;}
    let guide = title.key_help();
    if guide.is_null() {return;}
    let objects = guide.m_help_object();
    if objects.is_null() {return;}
    guide.hide();
    for (key, caption, show) in [(Key::b(), "Back", true), (Key::lr(), "Partner", multiple)] {
        if show && key.value < objects.get_count() {
            let object = objects.get_item(key.value);
            if !object.is_null() {
                guide.set_text(object, caption);
                object.set_active(true);
                object.get_transform().set_as_first_sibling();
            }
        }
    }
}

const BOND_VIEWPORT: &str = "WdwEngageList/Content/Viewport";
const BOND_LIST: &str = "WdwEngageList/Content/Viewport/Engage";

fn preview_copy(source: GameObject, parent: GameObject, name: &str) -> Option<GameObject> {
    if let Some(existing) = child(parent, name) { return Some(existing); }
    let copy = Object_2::instantiate_5(source, parent.get_transform(), false);
    if copy.is_null() { return None; }
    let object = copy.try_cast::<GameObject>()?;
    object.set_name(name);
    Some(object)
}

// The native panel is reused for ordinary Engage. Remember its original
// position for the duration of this preview, including partner switches.
thread_local! {
    static NAME_ORIGIN: std::cell::Cell<Option<(i32, f32, f32)>> = const { std::cell::Cell::new(None) };
    static GEAR_TO_RECENTER: std::cell::Cell<Option<(i32, i32)>> = const { std::cell::Cell::new(None) };
}

fn partner_header(name: TextMeshProUGUI, class: &str, bonus: Option<&str>) {
    use engage::unity_engine::{recttransform::IRectTransformMethods, vector2::Vector2,
        ui::layoutelement::{ILayoutElementMethods, LayoutElement}};
    let source = IComponentMethods::get_game_object(name);
    let parent = source.get_transform().get_parent();
    if parent.is_null() { return; }
    let rect = ITMP_TextMethods::get_rect_transform(name);
    let id = source.get_instance_id();
    let (_, x, y) = NAME_ORIGIN.get().filter(|origin| origin.0 == id).unwrap_or_else(|| {
        let pos = rect.get_anchored_position();
        let origin = (id, pos.x, pos.y);
        NAME_ORIGIN.set(Some(origin));
        origin
    });
    let size = name.get_font_size();
    rect.set_anchored_position(Vector2 { x, y: y + size * 0.76 });
    let parent = parent.get_game_object();
    for (key, value, font_scale, offset) in [
        ("APPartnerClass", Some(class), 0.66, -0.14),
        ("APPartnerBonus", bonus, 0.62, -0.90),
    ] {
        let Some(value) = value else { visible(parent, key, false); continue };
        let Some(object) = preview_copy(source, parent, key) else { continue };
        let text = object.get_component::<TextMeshProUGUI>();
        if text.is_null() { continue; }
        let mut layout = object.get_component::<LayoutElement>();
        if layout.is_null() { layout = object.add_component_2::<LayoutElement>(); }
        if !layout.is_null() { layout.set_ignore_layout(true); }
        let line = ITMP_TextMethods::get_rect_transform(text);
        line.set_anchored_position(Vector2 { x, y: y + size * offset });
        text.set_enable_auto_sizing(false);
        text.set_font_size(size * font_scale);
        text.set_text(value);
        object.set_active(true);
    }
}

fn hide_partner_layout(panel: MapEngageConfirmRoot) {
    GEAR_TO_RECENTER.set(None);
    let name = panel.m_god_name();
    if !name.is_null() {
        use engage::unity_engine::{recttransform::IRectTransformMethods, vector2::Vector2};
        let source = IComponentMethods::get_game_object(name);
        if let Some((_, x, y)) = NAME_ORIGIN.take().filter(|origin| origin.0 == source.get_instance_id()) {
            ITMP_TextMethods::get_rect_transform(name).set_anchored_position(Vector2 { x, y });
        }
        let parent = source.get_transform().get_parent();
        if !parent.is_null() {
            for key in ["APPartnerClass", "APPartnerBonus"] { visible(parent.get_game_object(), key, false); }
        }
    }
    if let Some(list) = child(panel.get_game_object(), BOND_LIST) {
        for id in ["APGearLeft", "APGearRight", "APCompactLeft", "APCompactRight"] { visible(list, id, false); }
    }
}

// Center against the visible viewport in the row parent's coordinate system.
// TMP's preferred width includes the refine suffix and inline engraving sprite.
fn center_gear(root: GameObject, row: GameObject) {
    use engage::unity_engine::{recttransform::{IRectTransformMethods, RectTransform},
        vector3::Vector3};
    let Some(viewport) = child(root, BOND_VIEWPORT) else { return };
    let (Some(icon), Some(name)) = (child(row, "Frame/Icon"), child(row, "Name")) else { return };
    let text = name.get_component::<TextMeshProUGUI>();
    let panel = viewport.get_component::<RectTransform>();
    let image = icon.get_component::<RectTransform>();
    let rect = row.get_component::<RectTransform>();
    if text.is_null() || panel.is_null() || image.is_null() || rect.is_null() { return; }
    let host = row.get_transform().get_parent();
    let x_in_host = |node: GameObject, x: f32| {
        host.inverse_transform_point(node.get_transform().transform_point(Vector3 { x, y: 0.0, z: 0.0 })).x
    };
    let bounds = panel.get_rect();
    let icon_bounds = image.get_rect();
    let text_width = text.get_preferred_width();
    if bounds.m_width <= 0.0 || icon_bounds.m_width <= 0.0 || text_width <= 0.0 { return; }
    let center = x_in_host(viewport, bounds.m_x_min + bounds.m_width * 0.5);
    let left = x_in_host(icon, icon_bounds.m_x_min);
    let name_start = ITMP_TextMethods::get_rect_transform(text).get_rect().m_x_min;
    let right = x_in_host(name, name_start + text.get_margin().x + text_width);
    let shift = center - (left + right) * 0.5;
    if !shift.is_finite() || shift.abs() < 0.1 { return; }
    let mut pos = rect.get_anchored_position();
    pos.x += shift;
    rect.set_anchored_position(pos);
}

fn display_gear(root: GameObject, peer: &Partner) {
    use engage::unity_engine::{recttransform::{IRectTransformMethods, RectTransform},
        time::Time, ui::layoutrebuilder::LayoutRebuilder, vector2::Vector2, vector3::Vector3};
    GEAR_TO_RECENTER.set(None);
    let Some(list) = child(root, BOND_LIST) else { return };
    let (Some(items), Some(skills)) = (child(list, "Item"), child(list, "Skill1")) else { return };
    let Some(template) = child(items, "Item0") else { return };
    items.set_active(false);
    skills.set_active(false);
    let count = peer.weapons.len();
    let compact = count > 6;
    let (left, right, hide) = if compact {
        ("APCompactLeft", "APCompactRight", ["APGearLeft", "APGearRight"])
    } else {
        ("APGearLeft", "APGearRight", ["APCompactLeft", "APCompactRight"])
    };
    for key in hide { visible(list, key, false); }
    let scale = if compact { 0.75 } else { 1.0 };
    // The native panel reserves three row heights. Large kits use four smaller
    // rows across that same footprint. Unarmed retains its two-line explanation.
    let rows = if count == 0 { 2 } else { (count + 1) / 2 };
    let placements: &[(usize, f32)] = if compact {
        &[(0, 0.625), (1, 0.875), (1, 0.125), (2, 0.375)]
    } else { &[(0, 0.5), (1, 0.5), (2, 0.5)] };
    let mut trailing = None;
    for (col, (source, key, prefix)) in [(items, left, "Item"), (skills, right, "Skill")].into_iter().enumerate() {
        let Some(group) = preview_copy(source, list, key) else { continue };
        group.set_active(count != 0 || col == 0);
        for i in 0..5 { visible(group, &format!("{prefix}{i}"), i < rows.min(3)); }
        for (r, &(host_index, center_y)) in placements.iter().enumerate().take(rows) {
            let Some(host) = child(group, &format!("{prefix}{host_index}")) else { continue };
            for native in ["Frame", "Name", "Count", "Efficacy", "Cursor", "Icon", "SkillName"] {
                visible(host, native, false);
            }
            let index = 2 * r + col;
            let id = format!("APWeapon{r}");
            let gear = peer.weapons.get(index);
            if gear.is_none() && (count != 0 || col == 1) { visible(host, &id, false); continue; }
            let Some(row) = preview_copy(template, host, &id) else { continue };
            let rect = row.get_component::<RectTransform>();
            if rect.is_null() { continue; }
            rect.set_pivot(Vector2 { x: 0.0, y: 0.5 });
            rect.set_anchor_min(Vector2 { x: 0.0, y: center_y - 0.5 });
            rect.set_anchor_max(Vector2 { x: 1.0, y: center_y + 0.5 });
            rect.set_size_delta(Vector2 { x: 0.0, y: 0.0 });
            rect.set_anchored_position(Vector2 { x: 0.0, y: 0.0 });
            row.get_transform().set_local_scale(Vector3 { x: scale, y: scale, z: 1.0 });
            visible(row, "Frame", gear.is_some() || r == 0);
            visible(row, "Frame/Icon", gear.is_some());
            visible(row, "Name", true);
            let shown = if let Some(item) = gear {
                weapon(row, &item.iid, item.refine, item.engraving.as_deref())
            } else {
                for key in ["Frame/Equip", "Cursor", "Count", "Efficacy"] { visible(row, key, false); }
                label(row, "Name", if r == 0 { "Unarmed" } else { "Link Strike unavailable" })
            };
            row.set_active(shown);
            if shown && col == 0 && index + 1 == count { trailing = Some(row); }
        }
    }
    if let Some(row) = trailing {
        let layout = list.get_component::<RectTransform>();
        if !layout.is_null() { LayoutRebuilder::force_rebuild_layout_immediate(layout); }
        center_gear(root, row);
        // The first canvas layout can resize the viewport after Setup returns.
        GEAR_TO_RECENTER.set(Some((row.get_instance_id(), Time::get_frame_count())));
    }
}

// The native window requires a GodUnit to render the right portrait. Supply
// a detached presentation object only at the window's missing-ring branch.
fn presentation_god(unit: Unit) -> GodUnit {
    use engage::app::godbondholder::{GodBondHolder, IGodBondHolderMethods};
    // SetGod compares object identity and skips rendering an identical GodUnit.
    // A fresh, unattached carrier makes changing gender/class reload the model.
    let data = preview_data(unit);
    if data.is_null() { return GodUnit::null(); }
    let god = GodUnit::new();
    let bonds = GodBondHolder::new().build(data);
    if bonds.is_null() { return GodUnit::null(); }
    god.set_m_data(data);
    god.set_m_bonds(bonds);
    god.set_m_parent(unit);
    god.create_bond(unit);
    god
}

#[skyline::hook(offset = 0x23ceb70, inline)]
fn ringless_preview(ctx: &mut skyline::hooks::InlineCtx) {
    let sequence = SEQUENCE.load(Relaxed);
    if sequence != 0 && sequence == ctx.registers[19].x() as usize && ctx.registers[20].x() == 0 {
        if let Some(unit) = actor() {
            let god = presentation_god(unit);
            ctx.registers[20].set_x(god.as_instance().as_ptr() as u64);
        }
    }
}

#[skyline::hook(offset = 0x23ced90)]
fn partner_tick(seq: MapSequenceEngageConfirm, method: OptionalMethod) {
    if SEQUENCE.load(Relaxed) != seq.as_instance().as_ptr() as usize {
        return call_original!(seq, method);
    }
    if Pad::is_trigger(NpadButton::b()) {
        seq.end("Cancel");
        return;
    }
    let object = Object_2::find_object_from_instance_id(PANEL.with(|p|p.get()));
    if object.is_null() { return; }
    let Some(root) = object.try_cast::<GameObject>() else {return;};
    if let Some((id, _)) = GEAR_TO_RECENTER.get()
        .filter(|&(_, frame)| frame != engage::unity_engine::time::Time::get_frame_count())
    {
        GEAR_TO_RECENTER.set(None);
        let row = Object_2::find_object_from_instance_id(id);
        if let Some(row) = row.try_cast::<GameObject>() { center_gear(root, row); }
    }
    if Pad::is_trigger(NpadButton::a()) {
        let Some(unit) = actor().filter(|unit| can_stage(*unit)) else {return;};
        let Some(context) = MoveContext::current(unit) else {return;};
        if let Some(slot) = SELECTED.with(|s| s.borrow().as_ref().map(|peer| peer.slot)) {
            loans::stage(unit, 0);
            PENDING.with(|p|p.set(Some((context,slot))));
            loans::sync(unit);
            worker::log("engagelink_activation_staged",serde_json::json!({"slot":slot,"turn":context.turn}));
            seq.end("Cancel"); // Native Decide would activate the equipped Emblem.
        }
    } else if Pad::is_trigger(NpadButton::l()) || Pad::is_trigger(NpadButton::r()) {
        let panel = root.get_component::<MapEngageConfirmRoot>();
        if panel.is_null() { return; }
        let Some(unit) = actor() else {return;};
        let peer = ROSTER.with(|r| {
            let r = r.borrow();
            if r.len() < 2 {return None;}
            INDEX.with(|i| {
                let step = if Pad::is_trigger(NpadButton::l()) {r.len()-1} else {1};
                i.set((i.get()+step)%r.len());
                r.get(i.get()).cloned()
            })
        });
        if let Some(peer) = peer {
            PARTNER_GENDER.store(peer.gender, Relaxed);
            SELECTED.with(|s| s.replace(Some(peer)));
            let god = presentation_god(unit);
            if !god.is_null() {
                UnitInfo::set_god(UnitInfo_Side::right(), god, false, true, engage::system::action::Action::null());
            }
            render_partner(panel);
        }

    }
}

pub(super) fn install() { strike::install(); loans::install(); appearance::install(); alear_hair::install(); hud::install(); skyline::install_hooks!(ringless_preview, partner_commands, partner_setup, partner_tick, unit_meter_limit, battle_meter_limit, state_meter_limit, battle_charge, animate_meter, reset_meter, decide_target, decide_stack, cancel_move); }
