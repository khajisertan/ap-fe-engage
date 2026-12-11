use super::*;
use engage::combat::characterappearance::CharacterAppearance;
use engage::combat::{character::{Character, ICharacterMethods}, charactergamestatus::ICharacterGameStatusMethods};
use engage::combat::combatrecord::{CombatRecord, ICombatRecordMethods};
use engage::app::{assettable::AssetTable_Modes, unit::IUnit, unitpool::UnitPool};
use std::{cell::Cell, time::{Duration, Instant}};
use unity::FromIlInstance;

// Keep a scalar identity across frames. Resolve it against the current pool
// before requesting a reload, since retreat and loading can replace actors.
#[derive(Clone, Copy)]
struct MapLook {
    unit: usize,
    linked: bool,
    refresh: bool,
    flash: bool,
    checked: Instant,
}
thread_local! { static MAP_LOOK: Cell<Option<MapLook>> = const { Cell::new(None) }; }

pub(super) fn clear() { MAP_LOOK.with(|look| look.set(None)); }

pub(super) fn observe(unit: usize, linked: bool) {
    MAP_LOOK.with(|state| {
        let old = state.get();
        if old.is_some_and(|old| old.unit == unit && old.linked == linked) { return; }
        if !linked && !old.is_some_and(|old| old.unit == unit) { return; }
        let leaving = !linked && old.is_some_and(|old| old.unit == unit && old.linked);
        state.set(Some(MapLook { unit, linked, refresh: true, flash: leaving, checked: Instant::now() }));
    });
}

pub(super) fn transition(unit: usize, linked: bool) {
    observe(unit, linked);
    MAP_LOOK.with(|state| {
        if let Some(mut look) = state.get().filter(|look| look.unit == unit) {
            look.flash = true;
            look.refresh = true;
            state.set(Some(look));
        }
    });
}

pub(super) fn is_local_alear(unit: Unit) -> bool {
    !unit.is_null() && !unit.get_person().is_null() && unit.get_person().is_hero()
        && unit.as_instance().as_ptr() == UnitPool::get_hero(false).as_instance().as_ptr()
}

pub(super) fn is_linked(unit: Unit) -> bool {
    is_local_alear(unit) && !MapSituation::get_instance().is_null() && hud::displayed_link(unit).is_some()
}

fn refresh_selection_model(unit: Unit) {
    use engage::app::{
        unitinfo::{IUnitInfo, IUnitInfo_Window},
        unitinfowindowcharamodel::{IUnitInfoWindowCharaModel, IUnitInfoWindowCharaModelMethods},
    };
    let info = SingletonProcInst_1::<UnitInfo>::get_instance();
    if info.is_null() { return; }
    let windows = info.m_windows();
    if windows.is_null() { return; }
    for window in windows.iter() {
        if window.is_null() || window.m_unit().as_instance().as_ptr() != unit.as_instance().as_ptr() { continue; }
        let model = window.m_unit_info_window_chara_model();
        if model.is_null() || !model.m_is_valid() { continue; }
        // The panel caches by unit identity, which stays the same when Alear
        // changes outfit. Rebuild its model in the current map battle pose.
        model.forced_set_unit(unit, false, model.m_is_reverse_rotation(), false);
    }
}

pub(in crate::engagelink_preview) fn poll() {
    let Some(mut look) = MAP_LOOK.with(Cell::get) else { return; };
    if !look.refresh && look.checked.elapsed() < Duration::from_millis(200) { return; }
    let pool = UnitPool::s_units();
    if pool.is_null() { clear(); return; }
    let Some(unit) = pool.iter().find(|u| !u.is_null() && u.as_instance().as_ptr() as usize == look.unit)
        else { clear(); return; };
    super::loans::sync(unit);
    let linked = is_linked(unit);
    let refresh = look.refresh || look.linked != linked;
    let flash = (look.flash && look.linked == linked) || (look.linked && !linked);
    look.linked = linked;
    look.flash = false;
    look.refresh = false;
    look.checked = Instant::now();
    MAP_LOOK.with(|state| state.set(linked.then_some(look)));
    if refresh && unit.is_on_map() {
        unit.reload_actor();
        if flash { unit.play_engage(linked); }
        refresh_selection_model(unit);
    }
}

// AssetTable has separate Ler2 main/support clips for the combined attack.
fn strike_appearance(result: AssetTable_Result, unit: Unit, item: ItemData, guest: bool) {
    use engage::app::assettable::{IAssetTable_ResultMethods};
    if result.is_null() {return;}
    let female = unit.get_gender().value == 2;
    let motion = match (female,guest) {
        (true,false) => "Ler2AF-Sw1_c051_N", (true,true) => "Ler2AF-Sw1_p051_N",
        (false,false) => "Ler2AM-Sw1_c001_N", (false,true) => "Ler2AM-Sw1_p001_N",
    };
    let animations=result.get_body_anims();
    let key:Il2CppString=motion.into();
    if !animations.is_null() && !(0..animations.get_count()).map(|i|animations.get_item(i)).any(|a|!a.is_null() && a.to_string()==motion) {animations.add(key);}
    result.set_body_anim(key);
    if !item.is_null() {
        let visual=AssetTable_Result::get_from_item(AssetTable_Modes::combat(),item);
        if !visual.is_null() {
            result.set_left_hand(visual.get_left_hand());
            result.set_right_hand(visual.get_right_hand());
            result.set_trail(visual.get_trail());
        }
    }
    worker::log("engagelink_strike_actor",serde_json::json!({"guest":guest,"motion":motion,"iid":(!item.is_null()).then(||item.get_iid().to_string())}));
}

// Result.Setup receives the actual unit, weapon and caller's scene conditions.
// Let the ordinary Engage rows select the rig, movement and accessories for this class.
#[skyline::hook(offset = 0x1bb2430)]
fn setup(result: AssetTable_Result, mode: AssetTable_Modes, unit: Unit, equipped: ItemData,
    conditions: unity::Array<Il2CppString>, method: OptionalMethod) -> AssetTable_Result {
    use engage::app::unititem::IUnitItemMethods;
    let cinematic = mode == AssetTable_Modes::combat() && super::strike::cinematic_actor(unit);
    if let Some(lead) = cinematic.then(||super::strike::cinematic_guest(unit)).flatten() {
        let mut keys = Vec::new();
        if !conditions.is_null() { keys.extend(conditions.iter()); }
        keys.push("リュール".into());
        keys.push("エンゲージ合体技".into());
        keys.push("サブ".into());
        keys.push("EID_リュール".into());
        if let Some(keys) = unity::Array::from_slice(&keys) {
            let weapon=unit.get_item_equipped();
            let item=if weapon.is_null() || weapon.is_empty(){equipped}else{weapon.get_data()};
            let resolved = call_original!(result,mode,unit,item,keys,method);
            if let Some(look) = hud::map_look(lead) {
                apply_companion_look(resolved,mode,look);
            }
            strike_appearance(resolved,unit,item,true);
            return resolved;
        }
        return call_original!(result,mode,unit,equipped,conditions,method);
    }
    if (mode == AssetTable_Modes::onmap() || mode == AssetTable_Modes::combat()) && (cinematic || is_linked(unit)) {
        let mut keys = Vec::new();
        if !cinematic && !conditions.is_null() { keys.extend(conditions.iter()); }
        // JobData.StyleName is the native rig condition, including cavalry
        // and flying variants. Use the borrower's currently deployed class.
        let job = unit.get_job();
        if !job.is_null() {
            let style = job.get_style_name();
            if !style.is_null() { keys.push(style); }
        }
        for key in ["エンゲージ中", hud::borrower_form(unit)] { keys.push(key.into()); }
        if let Some(keys) = unity::Array::from_slice(&keys) {
            if mode == AssetTable_Modes::onmap() { observe(unit.as_instance().as_ptr() as usize, true); }
            let item=if cinematic {super::strike::strike_hud_item(unit).map(|w|w.get_data()).unwrap_or(equipped)} else {equipped};
            // The paired attack flags request the native Engage+ costume. Resolve
            // the borrower's ordinary linked outfit on a detached visual copy.
            let visual_unit = if cinematic {
                use engage::app::unit::{IUnit, Unit_Status};
                let copy = super::super::blast::copy_unit(unit);
                copy.set_m_god_link(GodUnit::null());
                copy.clear_status(Unit_Status::engage_linked());
                copy.clear_status(Unit_Status::engage_attack());
                copy
            } else { unit };
            let resolved = call_original!(result, mode, visual_unit, item, keys, method);
            if cinematic { strike_appearance(resolved,unit,item,false); }
            if !cinematic && mode == AssetTable_Modes::combat() && cannon_round(item) {
                cannon_motion(resolved, unit.get_gender().value == 2, true);
            }
            // Record the first resolved palette in each view for visual testing.
            if !resolved.is_null() {
                use engage::app::assettable::IAssetTable_ResultMethods;
                if mode == AssetTable_Modes::combat() {
                    // The native hair shader exposes the two endpoint colors.
                    // For its existing blend weight w, extending the endpoint
                    // by 1.7 gives the original pink near w = 0.59.
                    let base = resolved.get_hair_color();
                    let mut tips = resolved.get_grad_color();
                    let extend = |root: f32, tip: f32| (root + 1.7 * (tip - root)).max(0.);
                    tips.r = extend(base.r, tips.r);
                    tips.g = extend(base.g, tips.g);
                    tips.b = extend(base.b, tips.b);
                    resolved.set_grad_color(tips);
                }
                if let Some(colors) = alear_hair::configured_colors() {
                    apply_hair_colors(resolved, colors);
                }
                thread_local! { static REPORTED: Cell<u8> = const { Cell::new(0) }; }
                let bit = if mode == AssetTable_Modes::onmap() { 1 } else { 2 };
                REPORTED.with(|seen| {
                    if seen.get() & bit != 0 { return; }
                    seen.set(seen.get() | bit);
                    let base = resolved.get_hair_color();
                    let tips = resolved.get_grad_color();
                    worker::log("engagelink_player_hair", serde_json::json!({
                        "mode": mode.value, "base": [base.r, base.g, base.b],
                        "tips": [tips.r, tips.g, tips.b]
                    }));
                });
            }
            return resolved;
        }
    }
    call_original!(result, mode, unit, equipped, conditions, method)
}

// Both the forecast guide and the native + action consult Unit.CanChangeEngage.
#[skyline::hook(offset = 0x1a27c50)]
fn can_change_engage(unit: Unit, target: Unit, method: OptionalMethod) -> bool {
    call_original!(unit, target, method) && !is_linked(unit)
}

use engage::app::unitactor::{IUnitActor, UnitActor};

thread_local! {
    static MAP_PARTNER: Cell<Option<Unit>> = const { Cell::new(None) };
    static COMPANION: Cell<Option<(usize, usize)>> = const { Cell::new(None) };
}

pub(in crate::engagelink_preview) fn companion_gender(data: GodData) -> Option<Gender> {
    let (id, gender) = COMPANION.with(Cell::get)?;
    (data.as_instance().as_ptr() as usize == id).then_some(Gender { value: gender as i32 })
}

fn with_companion<T>(data: GodData, gender: usize, render: impl FnOnce() -> T) -> T {
    COMPANION.with(|scope| {
        let old = scope.replace(Some((data.as_instance().as_ptr() as usize, gender)));
        let result = render();
        scope.set(old);
        result
    })
}

fn emblem_alear() -> GodData { StructData_1::<GodData>::try_get("GID_リュール".into()) }

fn companion_carrier(lead: Unit) -> Option<GodUnit> {
    if lead.is_null() || !lead.m_god_link().is_null() || super::strike::cinematic_actor(lead) {
        return None;
    }
    hud::map_look(lead)?;
    let data = emblem_alear();
    if data.is_null() { return None; }
    let carrier = GodUnit::new();
    carrier.set_m_data(data);
    carrier.set_m_parent(lead);
    Some(carrier)
}

// CombatRecord's per-side Grandew importer tests the Unit's link/ring fields
// before it asks for an appearance. The link is visible only during this import.
#[skyline::hook(offset = 0x2928a80)]
fn import_combat_companion(record: CombatRecord, side: i32) {
    let lead = [record.get_game_status_dragonize(), record.get_game_status()]
        .into_iter()
        .filter(|statuses| !statuses.is_null())
        .filter_map(|statuses| statuses.iter().nth(side as usize))
        .filter(|status| !status.is_null())
        .map(|status| status.get_unit())
        .find(|unit| !unit.is_null());
    if let Some((lead, carrier)) = lead.and_then(|lead| companion_carrier(lead).map(|god| (lead, god))) {
        lead.set_m_god_link(carrier);
        call_original!(record, side);
        lead.set_m_god_link(GodUnit::null());
    } else {
        call_original!(record, side);
    }
}

// Unit Details has already imported the lead. At the ringless check x8 is
// used only as a predicate, and x20 is the unit being viewed.
#[skyline::hook(offset = 0x1fa15d0, inline)]
fn details_has_companion(ctx: &mut skyline::hooks::InlineCtx) {
    if ctx.registers[8].x() != 0 { return; }
    let raw = ctx.registers[20].x();
    let lead = Unit::from_il_instance(unity::IlInstance::from_raw(raw as *mut ()));
    if is_local_alear(lead) && hud::map_look(lead).is_some() && !emblem_alear().is_null() {
        ctx.registers[8].set_x(raw);
    }
}

// The ordinary details companion branch takes its GodUnit from x19 and still
// has the lead in x8. Substitute the visual carrier before importing that actor.
#[skyline::hook(offset = 0x1fa16d0, inline)]
fn details_companion(ctx: &mut skyline::hooks::InlineCtx) {
    if ctx.registers[19].x() != 0 { return; }
    let lead = Unit::from_il_instance(unity::IlInstance::from_raw(ctx.registers[8].x() as *mut ()));
    if is_local_alear(lead) {
        if let Some(carrier) = companion_carrier(lead) {
            ctx.registers[19].set_x(carrier.as_instance().as_ptr() as u64);
        }
    }
}

#[skyline::hook(offset = 0x1f64bf0)]
fn load_map(actor: UnitActor, conditions: unity::Array<Il2CppString>, method: OptionalMethod) -> bool {
    let lead = actor.m_unit();
    let owner = hud::map_look(lead).map(|_| lead);
    MAP_PARTNER.with(|scope| {
        let old = scope.replace(owner);
        let result = call_original!(actor, conditions, method);
        scope.set(old);
        result
    })
}

// At this branch x28 is the optional GodUnit used by the actor's model loader.
#[skyline::hook(offset = 0x1f64f20, inline)]
fn ringless_map(ctx: &mut skyline::hooks::InlineCtx) {
    if ctx.registers[28].x() != 0 || MAP_PARTNER.with(Cell::get).is_none() { return; }
    let data = emblem_alear();
    if data.is_null() { return; }
    let carrier = GodUnit::new();
    carrier.set_m_data(data);
    ctx.registers[28].set_x(carrier.as_instance().as_ptr() as u64);
}

#[skyline::hook(offset = 0x1bb2d80)]
fn setup_companion(result: AssetTable_Result, mode: AssetTable_Modes, data: GodData, dark: bool,
    conditions: unity::Array<Il2CppString>, method: OptionalMethod) -> AssetTable_Result {
    if let Some(lead) = MAP_PARTNER.with(Cell::get) {
        let emblem = emblem_alear();
        if !emblem.is_null() {
            if let Some(peer) = hud::with_link_partner(lead, Partner::clone) {
                let resolved = with_companion(emblem, peer.gender, || call_original!(result, mode, emblem, false, conditions, method));
                apply_companion_look(resolved, mode, peer.look());
                if mode == AssetTable_Modes::onmap() && !resolved.is_null() {
                    apply_partner_map_rig(resolved, lead, &peer, conditions);
                }
                return resolved;
            }
        }
    }
    call_original!(result, mode, data, dark, conditions, method)
}

fn apply_companion_look(result: AssetTable_Result, mode: AssetTable_Modes, look: GuestLook) {
    use engage::app::assettable::IAssetTable_ResultMethods;
    if result.is_null() { return; }
    look.hair.apply(result);
    let Some((dress, body)) = look.outfit else { return };
    if mode == AssetTable_Modes::onmap() {
        result.set_body_model(body);
    } else if mode == AssetTable_Modes::combat() {
        result.set_dress_model(dress);
    }
}

// CharacterAppearance.CreateFromGodUnit resolves combat assets here.
fn cannon_motion(result: AssetTable_Result, female: bool, engaged: bool) {
    use engage::app::assettable::IAssetTable_ResultMethods;
    if result.is_null() { return; }
    let model = if engaged { "Enh0" } else { "Mcn3" };
    let sex = if female { "F" } else { "M" };
    let motion: Il2CppString = format!("{model}A{sex}-Mg2_c000_M").as_str().into();
    let layers = result.get_body_anims();
    if !layers.is_null() && !(0..layers.get_count()).map(|i| layers.get_item(i)).any(|key| !key.is_null() && key.to_string() == motion.to_string()) {
        layers.add(motion);
    }
    result.set_body_anim(motion);
}

fn partner_visual_unit(lead: Unit, peer: &Partner) -> Option<Unit> {
    use engage::app::{random_2::Random_2, unit::IUnit, unitedit::{IUnitEditMethods, UnitEdit}};
    if lead.is_null() || lead.get_person().is_null() { return None; }
    let job = StructData_1::<JobData>::try_get(peer.job.as_str().into());
    if job.is_null() { return None; }
    let visual = Unit::new(true);
    visual.clear();
    visual.create(lead.get_person(), job, 1, Random_2::new_2(17));
    let edit = UnitEdit::new();
    edit.set_gender(Gender { value: peer.gender as i32 });
    edit.set_name(peer.name.as_str());
    visual.set_m_edit(edit);
    visual.set_m_force(lead.m_force());
    Some(visual)
}

fn apply_partner_map_rig(base: AssetTable_Result, lead: Unit, peer: &Partner, conditions: unity::Array<Il2CppString>) {
    use engage::app::assettable::IAssetTable_ResultMethods;
    let Some(visual) = partner_visual_unit(lead, peer) else { return };
    let native = AssetTable_Result::get_from_unit_2(AssetTable_Modes::onmap(), visual, ItemData::null(), conditions);
    if native.is_null() { return; }
    let previous_scale = base.get_map_scale_all();
    base.set_map_scale_all(native.get_map_scale_all());
    base.set_map_scale_head(native.get_map_scale_head());
    base.set_map_scale_wing(native.get_map_scale_wing());
    let ride = native.get_ride_model();
    if ride.is_null() || ride.to_string().is_empty() { return; }
    base.set_ride_model(ride);
    base.set_ride_dress_model(native.get_ride_dress_model());
    base.set_ride_anim(native.get_ride_anim());
    base.set_body_anim(native.get_body_anim());
    let src = native.get_body_anims();
    let dst = base.get_body_anims();
    if !src.is_null() && !dst.is_null() && src.as_instance().as_ptr() != dst.as_instance().as_ptr() {
        dst.clear();
        for i in 0..src.get_count() { dst.add(src.get_item(i)); }
    }
    worker::log("engagelink_map_mount", serde_json::json!({
        "job":peer.job, "ride":ride.to_string(), "previous_scale":previous_scale,
        "map_scale":base.get_map_scale_all(), "head_scale":base.get_map_scale_head(),
        "wing_scale":base.get_map_scale_wing()
    }));
}

fn add_emblem_decorations(resolved: AssetTable_Result, emblem: AssetTable_Result) {
    use engage::app::assettable::{IAssetTable_AccessoryList, IAssetTable_AccessoryMethods, IAssetTable_ResultMethods};
    use engage::List_1Ext;
    let decorations = emblem.get_accessories();
    let accessories = resolved.get_accessories();
    if decorations.is_null() || accessories.is_null() { return; }
    let accessories = accessories.base();
    for decoration in decorations.base().iter().filter(|entry| !entry.is_null()) {
        let model = decoration.get_model();
        let locator = decoration.get_locator();
        if model.is_null() || locator.is_null() { continue; }
        let name = model.to_string();
        // Female Emblem Alear's long hair is itself an accessory. Keep the
        // class resolver's hair at that locator and copy the headband separately.
        if matches!(name.as_str(), "" | "null" | "uAcc_spine2_Hair053") { continue; }
        let locator = locator.to_string();
        let existing = accessories.iter().position(|entry| {
            !entry.is_null() && !entry.get_locator().is_null() && entry.get_locator().to_string() == locator
        });
        if let Some(index) = existing {
            accessories.set_item(index as i32, decoration);
        } else {
            accessories.add(decoration);
        }
    }
}

// Keep the native class rig, mount, equipment and ordered animations together.
pub(super) fn partner_model(base: AssetTable_Result, lead: Unit, peer: &Partner, iid: Option<&str>,
    conditions: Option<unity::Array<Il2CppString>>) -> AssetTable_Result {
    use engage::app::assettable::IAssetTable_ResultMethods;
    if base.is_null() { return base; }
    apply_companion_look(base, AssetTable_Modes::combat(), peer.look());
    let Some(visual) = partner_visual_unit(lead, peer) else { return base };
    let item = match iid {
        Some(id) => {
            let item = StructData_1::<ItemData>::try_get(id.into());
            if item.is_null() { return base; }
            item
        }
        None => ItemData::null(),
    };
    let resolved = match conditions {
        Some(keys) => AssetTable_Result::get_from_unit_2(AssetTable_Modes::combat(), visual, item, keys),
        None => AssetTable_Result::get_for_unit_info_2(visual, item),
    };
    if resolved.is_null() { return base; }
    let layers = resolved.get_body_anims();
    if layers.is_null() || layers.get_count() == 0 { return base; }
    add_emblem_decorations(resolved, base);
    apply_companion_look(resolved, AssetTable_Modes::combat(), peer.look());
    alear_hair::mark_partner_result(resolved);
    let names: Vec<_> = (0..layers.get_count()).map(|i| layers.get_item(i)).filter(|s| !s.is_null())
        .map(|s| s.to_string()).collect();
    let ride = resolved.get_ride_model();
    worker::log("engagelink_partner_motion", serde_json::json!({
        "job":peer.job, "iid":iid, "gender":peer.gender, "layers":names,
        "ride":(!ride.is_null()).then(||ride.to_string()), "preview":conditions.is_none()
    }));
    resolved
}

#[skyline::hook(offset = 0x1bb7980)]
fn combat_companion(mode: AssetTable_Modes, god: GodUnit, conditions: unity::Array<Il2CppString>,
    method: OptionalMethod) -> AssetTable_Result {
    if mode == AssetTable_Modes::combat() && !god.is_null() && !super::strike::cinematic_actor(god.get_parent()) {
        let lead = god.get_parent();
        if let Some(partner) = hud::with_link_partner(lead, Partner::clone) {
            let emblem = emblem_alear();
            if !emblem.is_null() {
                let base = with_companion(emblem, partner.gender, || AssetTable_Result::get_from_god_2(mode, emblem, false, conditions));
                return partner_model(base, lead, &partner, hud::combat_item(&partner), Some(conditions));
            }
        }
    }
    call_original!(mode, god, conditions, method)
}

// Native CreateFromGodUnit builds companions with a fixed appearance distance of one.
#[skyline::hook(offset = 0x2b0f460)]
fn companion_appearance(god: GodUnit, conditions: unity::Array<Il2CppString>,
    method: OptionalMethod) -> CharacterAppearance {
    if !god.is_null() && !super::strike::cinematic_actor(god.get_parent()) && (conditions.is_null()
        || !conditions.iter().any(|key| !key.is_null() && key.to_string() == "詳細")) {
        if let Some((_, Some(iid))) = hud::combat_loadout(god.get_parent()) {
            let item = StructData_1::<ItemData>::try_get(iid.as_str().into());
            if !item.is_null() && (matches!(item.get_kind().value, 4 | 6 | 7) || cannon_round(item)) && !emblem_alear().is_null() {
                let keys = CharacterAppearance::get_constions(conditions);
                let result = AssetTable_Result::get_from_god(AssetTable_Modes::combat(), god, keys);
                return CharacterAppearance::create_from_result(result, 2);
            }
        }
    }
    call_original!(god, conditions, method)
}

fn linked_ranged_weapon(companion: Character) -> Option<i32> {
    if companion.is_null() { return None; }
    let master = companion.get_master();
    if master.is_null() { return None; }
    let status = master.get_game_status();
    if status.is_null() { return None; }
    let (_, Some(iid)) = hud::combat_loadout(status.get_unit())? else { return None; };
    let item = StructData_1::<ItemData>::try_get(iid.as_str().into());
    if item.is_null() { return None; }
    let kind = item.get_kind().value;
    (matches!(kind, 4 | 6 | 7) || cannon_round(item)).then_some(kind)
}

#[skyline::hook(offset = 0x2afe5b0)]
fn appeared_from_beginning(actor: Character, method: OptionalMethod) -> bool {
    if call_original!(actor, method) { return true; }
    let master = actor.get_master();
    !master.is_null() && master.get_grandew().as_instance().as_ptr() == actor.as_instance().as_ptr()
        && linked_ranged_weapon(actor).is_some()
}

#[cfg(feature = "diagnostic-inspection")]
#[skyline::hook(offset = 0x2bc56b0)]
fn approach_available(companion: Character, arrival: f32, method: OptionalMethod) -> bool {
    let available = call_original!(companion, arrival, method);
    if let Some(kind) = linked_ranged_weapon(companion) {
        worker::log("engagelink_ranged_approach", serde_json::json!({
            "kind": kind, "available": available, "launcher": !companion.get_launcher().is_null(),
            "style": companion.get_weapon_style().value
        }));
    }
    available
}

pub(super) fn install() {
    skyline::install_hooks!(setup, can_change_engage, load_map, ringless_map, setup_companion, combat_companion, companion_appearance, import_combat_companion, details_has_companion, details_companion, appeared_from_beginning);
    #[cfg(feature = "diagnostic-inspection")]
    skyline::install_hooks!(approach_available);
}
