//! On-demand Bond Blast simulation. None of these units enter the map or roster.
use super::*;
use engage::app::{
    battlecalculator::{BattleCalculator, IBattleCalculatorMethods},
    battleinfoside::{IBattleInfoSideMethods, BattleInfoSide_Status}, battleinfo::{BattleInfo, BattleInfo_Flags, IBattleInfoMethods},
    battlescene::{BattleScene, BattleScene_Kind, IBattleScene, IBattleSceneMethods},
    battleside::BattleSide_Type,
    godbondholder::{GodBondHolder, IGodBondHolder, IGodBondHolderMethods},
    godunit::IGodUnit, jobdata::JobData, pool::{IPool_List_1, Pool_List_1},
    random_2::Random_2, skilldata::{ISkillData, SkillData}, unit::{IUnit, Unit_Status},
    unititem::{IUnitItemMethods, UnitItem}, mapimage::{MapImage, IMapImageMethods}, mapimageunit::IMapImageUnitMethods, force::Force_Type,
};
use engage::system::collections::generic::list_1::IList_1Methods;
use std::cell::Cell;
use unity::{FromIlInstance, IlNull};

#[derive(Clone, Copy)]
struct StrikeWeapons {
    info: BattleInfo,
    lead: Unit,
    partner: Unit,
    lead_weapon: UnitItem,
    partner_weapon: UnitItem,
    skill: SkillData,
}
thread_local! { static STRIKES: Cell<Option<StrikeWeapons>> = const { Cell::new(None) }; }

#[skyline::hook(offset = 0x1a29830)]
fn strike_equip(unit: Unit, skill: SkillData, index: i32, method: OptionalMethod) -> UnitItem {
    if let Some(pair) = STRIKES.get() {
        if skill.as_instance().as_ptr() == pair.skill.as_instance().as_ptr() &&
            (unit.as_instance().as_ptr() == pair.lead.as_instance().as_ptr() || unit.as_instance().as_ptr() == pair.partner.as_instance().as_ptr()) {
            let lead = unit.as_instance().as_ptr() == pair.lead.as_instance().as_ptr();
            // Bond Blast orders are partner strike, lead strike, then the shared beam.
            let item = match (lead, index) {
                (false, 0) => pair.partner_weapon,
                (true, 1) => pair.lead_weapon,
                _ => call_original!(unit, skill, index, method),
            };
            let iid = if item.is_null() || item.is_empty() { None } else { Some(item.get_iid().to_string()) };
            worker::log("engagelink_strike_equip", serde_json::json!({"lead":lead,"index":index,"iid":iid}));
            return item;
        }
    }
    call_original!(unit, skill, index, method)
}

// CalcParam calls CalcChain before calculating the combat details. Supply the mock
// there so the native calculator sees its weapon and stats throughout the forecast.
#[skyline::hook(offset = 0x1e7b340)]
fn forecast_chain(info: BattleInfo, method: OptionalMethod) {
    call_original!(info, method);
    let Some(pair) = STRIKES.get() else { return; };
    if info.as_instance().as_ptr() != pair.info.as_instance().as_ptr() { return; }
    let slot = BattleSide_Type::chain_offense1();
    let mut side = info.get_side(slot);
    let occupied = !side.is_null() && !side.get_unit().is_null();
    if occupied && side.get_unit().as_instance().as_ptr() != pair.partner.as_instance().as_ptr() {
        worker::log("engagelink_forecast_support_occupied", serde_json::json!({}));
        return;
    }
    if !occupied {
        side = info.set_support_offense(slot, pair.partner, BattleInfoSide_Status::engage_link());
    }
    if !side.is_null() && side.get_unit().as_instance().as_ptr() == pair.partner.as_instance().as_ptr() {
        side.set_unit_item_2(pair.partner_weapon);
        let item = side.get_unit_item();
        worker::log("engagelink_forecast_support", serde_json::json!({
            "registered":!occupied,
            "iid":(!item.is_null() && !item.is_empty()).then(|| item.get_iid().to_string())
        }));
    }
}
pub(super) fn copy_unit(source: Unit) -> Unit {
    let copy = Unit::new(true);
    copy.clear();
    copy.copy_from(source);
    copy.set_m_force(source.m_force());
    copy
}

#[cfg(feature = "engagelink-preview-fixture")]
pub(super) fn forecast(slot: i32, tome: &str) -> String {
    let mind = MapMind::get_instance();
    if mind.is_null() { return "Map unavailable".into(); }
    let source = mind.get_unit();
    if source.is_null() || !(0..8).contains(&slot) { return "Select a weapon".into(); }
    let image = MapImage::get_instance();
    if image.is_null() || image.get_unit().is_null() { return "Map unavailable".into(); }
    let occupants = image.get_unit();
    let shown = (mind.get_unit_x(), mind.get_unit_z());
    let current = (source.get_x(), source.get_z());
    let command = (mind.get_x(), mind.get_z());
    // MapMind.IsMoved compares the actor coordinates against the start of its route.
    // Verify the actor through the same occupancy lookup even during a tentative move.
    let origin = [current, shown, command].into_iter().find(|&(x,z)| {
        !image.is_out_of_map(x,z) &&
            occupants.get_unit_with_mind(x,z).as_instance().as_ptr() == source.as_instance().as_ptr()
    });
    let mut neighbors = Vec::new();
    let mut target = None;
    if let Some((x,z)) = origin {
        for (dx,dz) in [(0,-1),(1,0),(0,1),(-1,0)] {
            let (tx,tz) = (x+dx,z+dz);
            if image.is_out_of_map(tx,tz) { continue; }
            let unit = occupants.get_unit(tx,tz);
            if unit.is_null() || unit.m_force().is_null() { continue; }
            let force = unit.get_force_type();
            let hp = unit.get_hp();
            neighbors.push((tx,tz,force.value,hp));
            if target.is_none() && force == Force_Type::enemy() && hp > 0 {
                target = Some((unit,tx,tz));
            }
        }
    }
    worker::log("engagelink_target_lookup", serde_json::json!({
        "shown":shown,"current":current,"command":command,"origin":origin,
        "occupied_neighbors":neighbors,"slot":slot,"tome":tome
    }));
    let Some((x,z)) = origin else { return "Alear tile unavailable".into(); };
    let Some((enemy,tx,tz)) = target else { return "No adjacent enemy".into(); };
    let skill = StructData_1::<SkillData>::try_get("SID_リュールエンゲージ技共同_汎用".into());
    let sage = StructData_1::<JobData>::try_get("JID_セイジ".into());
    let emblem = StructData_1::<GodData>::try_get("GID_リュール".into());
    if skill.is_null() || sage.is_null() || emblem.is_null() { return "Missing fixture data".into(); }
    worker::log("engagelink_forecast_start",serde_json::json!({"x":x,"z":z,"target_x":tx,"target_z":tz,"slot":slot,"tome":tome}));
    let lead = copy_unit(source);
    let defender = copy_unit(enemy);
    let weapon = lead.get_item(slot);
    if weapon.is_null() || weapon.is_empty() || !weapon.is_weapon() { return "Select a weapon".into(); }
    if lead.m_status().as_instance().as_ptr() == source.m_status().as_instance().as_ptr() ||
        lead.get_base_capability().as_instance().as_ptr() == source.get_base_capability().as_instance().as_ptr() {
        return "Shared unit data".into();
    }
    let partner = Unit::new(true);
    partner.clear();
    partner.create(source.get_person(), sage, source.get_level().max(1), Random_2::new_2(17));
    partner.set_m_force(source.m_force());
    // Set only the scratch actor coordinates. Native support setup samples its terrain here.
    partner.set_m_x(x as i8);
    partner.set_m_z(z as i8);
    let Some(borrowed) = UnitItem::instantiate() else { return "Weapon unavailable".into(); };
    borrowed.ctor_3(tome);
    if borrowed.is_empty() { return "Weapon unavailable".into(); }
    let link = GodUnit::new();
    link.set_m_data(emblem);
    // The simulator queries the linked Emblem for its Engage count limit.
    // Give this preview its own bond storage, including the native dictionary and pool.
    let bonds = GodBondHolder::new().build(emblem);
    if bonds.is_null() || bonds.m_bonds().is_null() || bonds.m_pool().is_null() {
        return "Bond data unavailable".into();
    }
    link.set_m_bonds(bonds);
    link.set_m_parent(lead);
    link.set_m_child(partner);
    for unit in [lead, partner] {
        unit.set_m_god_unit(GodUnit::null());
        unit.set_m_god_link(link);
        unit.set_status(Unit_Status::engage_linked());
    }
    lead.add_base_capability(6, 3);
    lead.add_base_capability(7, 2);
    // CalcSimple uses its command argument to derive flags. Its setup scope
    // collects the actual combat skills from the attacking unit.
    let effects = skill.sync_skills();
    if effects.is_null() || lead.m_private_skill().is_null() || lead.m_mask_skill().is_null() ||
        lead.m_private_skill().as_instance().as_ptr() == source.m_private_skill().as_instance().as_ptr() ||
        lead.m_mask_skill().as_instance().as_ptr() == source.m_mask_skill().as_instance().as_ptr() {
        return "Strike skills unavailable".into();
    }
    lead.add_private_skill_2(skill);
    lead.add_private_skill_3(effects);
    // At distance one the native simulation rejects Iron Bow before it ever
    // enters a strike. Start with the command's own weapon for eligibility.
    // The scoped GetSkillEquip hook substitutes the chosen weapon at strike time.
    let opener = lead.get_skill_equip(skill, 0);
    if opener.is_null() || opener.is_empty() { return format!("{ATTACK_NAME} unavailable"); }
    let info = BattleInfo::new();
    let pair = StrikeWeapons { info, lead, partner, lead_weapon: weapon, partner_weapon: borrowed, skill };
    STRIKES.set(Some(pair));
    info.calc_simple_5(lead,opener,x,z,defender,tx,tz,skill,
        BattleInfo_Flags { value: BattleInfo_Flags::simulation().value | BattleInfo_Flags::engage_attack().value },0);
    let side = info.get_side(BattleSide_Type::chain_offense1());
    let status = if side.is_null() || side.get_unit().as_instance().as_ptr() != partner.as_instance().as_ptr() {
        worker::log("engagelink_forecast_unlinked",serde_json::json!({}));
        "Partner unavailable".into()
    } else {
        let calc = BattleCalculator::new(info);
        let offense = info.get_side(BattleSide_Type::offense());
        worker::log("engagelink_simulation_start", serde_json::json!({
            "command_weapon":opener.get_iid().to_string(),
            "selected_weapon":weapon.get_iid().to_string(),
            "lead_eligible":!offense.is_null() && calc.can_attack(offense)
        }));
        calc.calc_simulation();
        worker::log("engagelink_simulation_complete", serde_json::json!({}));
        let scenes = calc.get_scene_list();
        let mut trace = Vec::new();
        let mut lead_attacks = 0;
        let mut partner_attacks = 0;
        if !scenes.is_null() {
            let pool: Pool_List_1<BattleScene> = scenes.into();
            let list = pool.m_list();
            if !list.is_null() {
                for i in 0..list.get_count() {
                    let scene = list.get_item(i);
                    if scene.is_null() { continue; }
                    if scene.m_kind() == BattleScene_Kind::attack() {
                        if scene.m_side() == BattleSide_Type::offense() { lead_attacks += 1; }
                        if scene.m_side() == BattleSide_Type::chain_offense1() { partner_attacks += 1; }
                    }
                    let iid = if scene.m_item() > 0 {
                        let item = scene.get_item();
                        (!item.is_null()).then(|| item.get_iid().to_string())
                    } else { None };
                    trace.push(serde_json::json!({"kind":scene.m_kind().value,"side":scene.m_side().value,
                        "item":iid,"damage":(!scene.m_damages().is_null()).then(|| scene.get_damage(BattleSide_Type::defense()))}));
                }
            }
        }
        let hp = calc.get_hp(BattleSide_Type::defense());
        worker::log("engagelink_forecast_result", serde_json::json!({"lead":weapon.get_iid().to_string(),"partner":tome,"hp":hp,"lead_attacks":lead_attacks,"partner_attacks":partner_attacks,"scenes":trace}));
        calc.dispose();
        format!("Target HP {} to {}", enemy.get_hp(), hp)
    };
    STRIKES.set(None);
    info.dispose();
    status
}

pub(super) fn with_strikes<T>(info: BattleInfo, lead: Unit, partner: Unit, lead_weapon: UnitItem, partner_weapon: UnitItem, skill: SkillData, f: impl FnOnce() -> T) -> T {
    let previous = STRIKES.replace(Some(StrikeWeapons { info, lead, partner, lead_weapon, partner_weapon, skill }));
    let result = f();
    STRIKES.set(previous);
    result
}

pub(super) fn install() { skyline::install_hooks!(strike_equip, forecast_chain); }
