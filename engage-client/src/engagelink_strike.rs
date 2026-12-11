//! Active-link weapon choices and native three-order battle calculation.
use super::super::{blast, weapons};
use super::*;
use engage::{
    app::{
        basicitemmenucontent::{BasicItemMenuContent, IBasicItemMenuContentMethods},
        battlecalculator::{BattleCalculator, IBattleCalculatorMethods},
        battleinfo::{BattleInfo, BattleInfo_Flags, IBattleInfoMethods},
        battlescene::{BattleScene, BattleScene_Kind, IBattleScene, IBattleSceneMethods},
        battleside::BattleSide_Type,
        force::Force_Type,
        goddata::IGodDataMethods,
        godbondholder::{GodBondHolder, IGodBondHolder, IGodBondHolderMethods},
        mapimage::{IMapImageMethods, MapImage},
        mapimageunit::IMapImageUnitMethods,
        mapmind::MapMind_Type,
        mapsequencebattle::MapSequenceBattle,
        mapsequencetargetselect::{
            IMapSequenceTargetSelect, IMapSequenceTargetSelectMethods, MapSequenceTargetSelect,
        },
        maptarget::{
            IMapTargetMethods, IMapTarget_DataSetMethods, MapTarget, MapTarget_ActionMask,
        },
        mapunitcommandmenu::{
            IMapUnitCommandMenu_BaseMenuItemMethods, MapUnitCommandMenu_BaseMenuItem,
        },
        pool::{IPool_List_1, Pool_List_1},
        random_2::Random_2,
        skilldata::{ISkillData, ISkillDataMethods, SkillData},
        battleinfoside::{BattleInfoSide, IBattleInfoSide},
        unit::{IUnit, Unit_Status},
        unitedit::{IUnitEditMethods, UnitEdit},
        unititem::{IUnitItem, IUnitItemMethods, UnitItem},
        unititemlist::IUnitItemListMethods,
        unitpool::UnitPool,
    },
    BasicMenuExt,
};
use std::cell::Cell;
use unity::FromIlInstance;

const SPENT: &str = "AP_EngageLinkStrikeV1";
fn skill() -> SkillData {
    StructData_1::<SkillData>::try_get("SID_リュールエンゲージ技共同_汎用".into())
}

#[derive(Clone, Copy)]
struct Choice {
    context: MoveContext,
    slot: u32,
    lead: i32,
    partner: i32,
    enemy: i32,
}
thread_local! {
    static RETURN_SELECTOR: Cell<Option<(Choice, bool)>> = const { Cell::new(None) };
    static ATTACK_FLAG_OWNER: Cell<Option<usize>> = const { Cell::new(None) };
    static DRAFT: Cell<Option<Choice>> = const { Cell::new(None) };
    static AIM: Cell<Option<Choice>> = const { Cell::new(None) };
    static PREVIEW: Cell<Option<(Combat,BattleInfo,Unit)>> = const { Cell::new(None) };
    static READY: Cell<Option<(i32, LeadWeapon)>> = const { Cell::new(None) };
    static MAP_HP: Cell<Option<(usize, i32, i32)>> = const { Cell::new(None) };
    // Only scalar identities cross animation frames. The live lead and battle sides own the link.
    static PLAYBACK: Cell<Option<(usize,usize,usize)>> = const { Cell::new(None) };
    static CALC_LINK: Cell<Option<usize>> = const { Cell::new(None) };
    static HUD_SLOT: Cell<Option<(usize,i32)>> = const { Cell::new(None) };
    static CONFIRMED: Cell<Option<(Choice, LeadWeapon)>> = const { Cell::new(None) };
    static CALCULATING: Cell<Option<(Combat, Unit)>> = const { Cell::new(None) };
}
pub(super) fn aiming() -> bool { AIM.get().is_some() }

pub(crate) fn strike_map_hp(unit: Unit) -> Option<(i32, i32)> {
    let (target, before, after) = MAP_HP.get()?;
    (target == unit.as_instance().as_ptr() as usize).then_some((before, after))
}

pub(super) fn clear() {
    MAP_HP.set(None);
    finish_playback();
    RETURN_SELECTOR.set(None);
    AIM.set(None);
    READY.set(None);
    DRAFT.set(None);
    CONFIRMED.set(None);
}

fn peer_for(unit: Unit) -> Option<Partner> {
    let (slot, _) = hud::displayed_link(unit)?;
    ROSTER.with(|rows| rows.borrow().iter().find(|p| p.slot == slot).cloned())
}
fn targets(unit: Unit) -> Vec<Unit> {
    let map = MapImage::get_instance();
    if map.is_null() || map.get_unit().is_null() {
        return Vec::new();
    }
    let (x, z) = (unit.get_x(), unit.get_z());
    [(0, -1), (1, 0), (0, 1), (-1, 0)]
        .into_iter()
        .filter_map(|(dx, dz)| {
            if map.is_out_of_map(x + dx, z + dz) {
                return None;
            }
            let other = map.get_unit().get_unit(x + dx, z + dz);
            (!other.is_null()
                && !other.m_force().is_null()
                && other.get_force_type() == Force_Type::enemy()
                && other.get_hp() > 0)
                .then_some(other)
        })
        .collect()
}
const MEND: &str = "IID_リライブ";
const FREEZE: &str = "IID_フリーズ";
fn supported(data: ItemData) -> bool {
    !data.is_null() && (matches!(data.get_kind().value, 1..=6 | 8)
        || cannon_round(data)
        || (data.get_kind().value == 7 && matches!(data.get_iid().to_string().as_str(), MEND | FREEZE)))
}
fn available(unit: Unit, index: i32) -> Option<UnitItem> {
    if !(0..8).contains(&index) {
        return None;
    }
    let item = unit.get_item(index);
    (!item.is_null()
        && !item.is_empty()
        && supported(item.get_data())
        && unit.can_item_equip(item, item.is_rod(), true))
    .then_some(item)
}
fn borrowed(peer: &Partner, index: i32) -> Option<UnitItem> {
    let gear = peer.weapons.get(usize::try_from(index).ok()?)?;
    let data = StructData_1::<ItemData>::try_get(gear.iid.as_str().into());
    if !supported(data) {
        return None;
    }
    let item = UnitItem::instantiate()?;
    item.ctor_3(gear.iid.as_str());
    if item.is_empty() {
        return None;
    }
    item.set_refine_level(i32::from(gear.refine));
    if let Some(gid) = &gear.engraving {
        item.set_m_engrave(StructData_1::<GodData>::try_get(gid.as_str().into()));
    }
    Some(item)
}
extern "C" fn title(_: BasicMenuItem, _: OptionalMethod) -> Il2CppString {
    "Link Strike".into()
}
extern "C" fn help_text(_: BasicMenuItem, _: OptionalMethod) -> Il2CppString {
    "Strike an adjacent enemy together.".into()
}

fn strike_peer(unit: Unit) -> Option<Partner> {
    if charge_variables()?.is_exist(SPENT) { return None; }
    peer_for(unit)
}

fn extra_lead(unit: Unit, index: usize) -> Option<UnitItem> {
    loans::menus::preview(unit, index).filter(|item| supported(item.get_data())
        && unit.can_item_equip(*item, item.is_rod(), true))
}

fn can_start(unit: Unit, peer: &Partner) -> bool {
    peer.weapons.iter().any(|w| supported(StructData_1::<ItemData>::try_get(w.iid.as_str().into())))
        && ((0..8).any(|i| available(unit, i).is_some()) || (loans::menus::large(unit)
            && (0..peer.weapons.len()).any(|i| extra_lead(unit, i).is_some())))
        && !targets(unit).is_empty()
}

extern "C" fn visibility(_: BasicMenuItem, _: OptionalMethod) -> BasicMenuItemAttribute {
    let Some(unit) = actor() else { return BasicMenuItemAttribute::hide(); };
    let Some(peer) = strike_peer(unit) else { return BasicMenuItemAttribute::hide(); };
    if can_start(unit, &peer) {
        BasicMenuItemAttribute::enable()
    } else {
        BasicMenuItemAttribute::disable()
    }
}
pub(super) fn command() -> Option<BasicMenuItem> {
    let row: BasicMenuItem = MapUnitCommandMenu_BaseMenuItem::new().into();
    let class = row.override_class();
    let vtable = class.raw_mut().get_vtable_mut();
    // Use the slots from the Engage 2.0.0 bindings. The base command row can
    // have empty IL2CPP entries, so scanning it by method name is unsafe.
    let overrides = [
        (4, unity::method_info!(title, 0)),       // BasicMenuItem.GetName
        (8, unity::method_info!(visibility, 0)), // BasicMenuItem.BuildAttribute
        (18, unity::method_info!(open, 0)),       // BasicMenuItem.ACall
        (29, unity::method_info!(visibility, 0)), // GetMapAttribute
        (34, unity::method_info!(help_text, 0)),   // GetCommandHelp
    ];
    if overrides.iter().any(|(slot, _)| *slot >= vtable.len()) {
        worker::log("engagelink_strike_menu_unavailable", serde_json::json!({
            "vtable_len": vtable.len(),
        }));
        return None;
    }
    for (slot, method_info) in overrides {
        vtable[slot] = unity::il2cpp::VirtualInvoke {
            method_ptr: method_info.method_ptr,
            method_info,
        };
    }
    BasicItemMenuContent::load_prefab_async();
    Some(row)
}
fn menu(row: BasicMenuItem, unit: Unit, peer: &Partner, partner: bool) -> BasicMenuResult {
    let rows = List_1::<BasicMenuItem>::new();
    let callback = if partner {
        unity::method_info!(choose_partner, 0)
    } else {
        unity::method_info!(choose_lead, 0)
    };
    let mut selected = 0;
    for i in 0..if partner {
        peer.weapons.len() as i32
    } else {
        8
    } {
        if let Some(item) = if partner {
            // Only the selector uses a loan preview. Combat constructs its own weapon.
            borrowed(peer, i).map(|original| loans::menus::preview(unit, i as usize).unwrap_or(original))
        } else {
            available(unit, i)
        } {
            if DRAFT.get().is_some_and(|c| (if partner { c.partner } else { c.lead }) == i) {
                selected = rows.get_count();
            }
            rows.add(weapons::weapon_row(item, i, callback));
        }
    }
    if !partner && loans::menus::large(unit) {
        for index in 0..peer.weapons.len() {
            if (0..8).any(|slot| loans::ordinal(unit.get_item(slot)) == Some(index)) { continue; }
            if let Some(item) = extra_lead(unit, index) {
                rows.add(weapons::weapon_row(item, 8 + index as i32, callback));
            }
        }
    }
    if rows.get_count() == 0 {
        return BasicMenuResult::se_miss();
    }
    let content = BasicItemMenuContent::create();
    if content.is_null() {
        return BasicMenuResult::se_miss();
    }
    if partner {
        content.change_is_performance_only();
    }
    let owner = if partner {
        peer.name.clone()
    } else {
        unit.get_name().to_string()
    };
    content.set_menu_title(format!("{owner}'s weapon").as_str());
    let selector = <BasicMenu as BasicMenuExt>::build(rows, content.into());
    // Forecast cancellation disposes both selectors. The rebuilt guest picker has
    // the command menu as its parent, so restore the lead picker on its Back.
    if partner && row.m_menu().try_cast::<MapUnitCommandMenu>().is_some() {
        selector.override_class().override_virtual_method("BCall", unity::method_info!(back_to_lead, 0));
    }
    selector.create_bind(
        row.m_menu(),
        BasicMenuExt::create_default_desc(selector),
        "LinkStrikeWeapon",
    );
    selector.bind_parent_menu();
    selector.set_select_index(selected);
    weapons::show_detail(rows.get_item(selected), None);
    BasicMenuResult::se_decide()
}
extern "C" fn back_to_lead(_: BasicMenu, _: OptionalMethod) -> BasicMenuResult {
    if let Some((_, _, choice)) = current() {
        RETURN_SELECTOR.set(Some((choice, false)));
    }
    BasicMenuResult::close_cancel()
}
extern "C" fn open(row: BasicMenuItem, _: OptionalMethod) -> BasicMenuResult {
    let Some(unit) = actor() else {
        return BasicMenuResult::se_miss();
    };
    let (Some(context), Some(peer)) = (MoveContext::current(unit), strike_peer(unit)) else {
        return BasicMenuResult::se_miss();
    };
    if !can_start(unit, &peer) { return BasicMenuResult::se_miss(); }
    DRAFT.set(Some(Choice {
        context,
        slot: peer.slot,
        lead: -1,
        partner: -1,
        enemy: -1,
    }));
    menu(row, unit, &peer, false)
}
fn current() -> Option<(Unit, Partner, Choice)> {
    let unit = actor()?;
    let choice = DRAFT.get()?;
    let peer = peer_for(unit)?;
    (MoveContext::current(unit) == Some(choice.context)
        && peer.slot == choice.slot
        && !charge_variables()?.is_exist(SPENT))
    .then_some((unit, peer, choice))
}
extern "C" fn choose_lead(row: BasicMenuItem, _: OptionalMethod) -> BasicMenuResult {
    let Some((unit, peer, mut choice)) = current() else {
        return BasicMenuResult::se_miss();
    };
    let Ok(i) = row.m_name().to_string().parse() else {
        return BasicMenuResult::se_miss();
    };
    choice.lead = if i >= 8 {
        let Some(slot) = loans::menus::materialize(unit, (i - 8) as usize) else { return BasicMenuResult::se_miss() };
        slot
    } else { i };
    DRAFT.set(Some(choice));
    menu(row, unit, &peer, true)
}
extern "C" fn choose_partner(row: BasicMenuItem, _: OptionalMethod) -> BasicMenuResult {
    let Some((unit, peer, mut choice)) = current() else {
        return BasicMenuResult::se_miss();
    };
    let Ok(i) = row.m_name().to_string().parse() else {
        return BasicMenuResult::se_miss();
    };
    choice.partner = i;
    DRAFT.set(Some(choice));
    let target = MapTarget::get_instance();
    if target.is_null() || borrowed(&peer, i).is_none() {
        return BasicMenuResult::se_miss();
    }
    // Walk back to the owning command menu, whose native jump helper schedules MapSequenceMind.
    let mut parent = row.m_menu().get_super();
    while !parent.is_null() && parent.try_cast::<MapUnitCommandMenu>().is_none() {
        parent = parent.get_super();
    }
    if parent.is_null() {
        return BasicMenuResult::se_miss();
    }
    let Some(root) = parent.try_cast::<BasicMenu>() else {
        return BasicMenuResult::se_miss();
    };
    let entries = root.m_full_menu_item_list();
    if entries.is_null() {
        return BasicMenuResult::se_miss();
    }
    let Some(command) = (0..entries.get_count())
        .map(|i| entries.get_item(i))
        .find(|r| r.as_instance().as_ptr() as usize == COMMAND_ROW.get())
        .and_then(|r| r.try_cast::<MapUnitCommandMenu_BaseMenuItem>())
    else {
        return BasicMenuResult::se_miss();
    };
    target.reset_2(unit, MapMind_Type::attack(), SkillData::null());
    target.set_position(unit.get_x(), unit.get_z());
    target.set_action_mask_value(MapTarget_ActionMask::attack_only());
    if !set_strike_targets(target, unit, choice) { return BasicMenuResult::se_miss(); }
    let mind = MapMind::get_instance();
    mind.set_item_index(choice.lead);
    mind.set_mind(MapMind_Type::attack());
    READY.set(None);
    AIM.set(Some(choice));
    command.jump_sequence(MapSequenceHuman_Label::target_select());
    BasicMenuResult::se_decide().with_close_all(true)
}

fn set_strike_targets(target: MapTarget, unit: Unit, choice: Choice) -> bool {
    let enemies = targets(unit);
    let data = target.get_datas();
    if data.is_null() {
        return false;
    }
    data.clear();
    if enemies.is_empty() { return false; }
    let mask = (0..8)
        .filter(|&i| available(unit, i).is_some())
        .fold(0u32, |mask, i| mask | (1 << i));
    let previous = enemies
        .iter()
        .copied()
        .find(|e| e.get_index() == choice.enemy);
    for enemy in enemies {
        data.new_data_2(enemy, enemy.get_x(), enemy.get_z(), mask, choice.lead);
    }
    target.sort();
    if let Some(enemy) = previous {
        target.set_select_unit(enemy);
    }
    target.set_select_item_index(choice.lead);
    true
}

// Native Attack temporarily equips its selection and enumerates again by weapon
// range. Link Strike has already chosen the weapons and has its own target list.
#[skyline::hook(offset = 0x1f36fc0)]
fn initial_target(seq: MapSequenceTargetSelect, method: OptionalMethod) {
    let Some(choice) = AIM.get() else { return call_original!(seq, method); };
    let target = MapTarget::get_instance();
    let unit = seq.get_unit();
    if target.is_null() || unit.is_null() || MoveContext::current(unit) != Some(choice.context) {
        return call_original!(seq, method);
    }
    if !set_strike_targets(target, unit, choice) { return; }
    let (first, _) = target.get_default_target();
    if !first.is_null() { seq.try_set_target(first, choice.lead); }
}

#[derive(Clone, Copy)]
struct Combat {
    lead: Unit,
    skills: Unit,
    partner: Unit,
    link: GodUnit,
    local: UnitItem,
    remote: UnitItem,
    skill: SkillData,
}
impl Combat {
    fn prepare(lead: Unit, peer: &Partner, choice: Choice) -> Option<Self> {
        let local = available(lead, choice.lead)?;
        let remote = borrowed(peer, choice.partner)?;
        let job = StructData_1::<JobData>::try_get(peer.job.as_str().into());
        let emblem = StructData_1::<GodData>::try_get("GID_リュール".into());
        let skill = skill();
        if job.is_null() || emblem.is_null() || skill.is_null() || skill.sync_skills().is_null() {
            return None;
        }
        let skills = blast::copy_unit(lead);
        if skills.m_private_skill().is_null()
            || skills.m_mask_skill().is_null()
            || skills.m_private_skill().as_instance().as_ptr()
                == lead.m_private_skill().as_instance().as_ptr()
            || skills.m_mask_skill().as_instance().as_ptr()
                == lead.m_mask_skill().as_instance().as_ptr()
        {
            return None;
        }
        skills.add_private_skill_2(skill);
        skills.add_private_skill_3(skill.sync_skills());
        let partner = Unit::new(true);
        partner.clear();
        let level = (lead.get_total_level() - i32::from(job.get_internal_level()).max(0))
            .clamp(1, i32::from(job.get_max_level()).max(1));
        partner.create(lead.get_person(), job, level, Random_2::new_2(17));
        let edit = UnitEdit::new();
        edit.set_gender(Gender {
            value: peer.gender as i32,
        });
        edit.set_name(peer.name.as_str());
        partner.set_m_edit(edit);
        let idx = partner.get_item_list().add_2(remote);
        if idx < 0 {
            return None;
        }
        partner.item_equip_2(idx, false);
        partner.set_m_force(lead.m_force());
        partner.set_m_x(lead.m_x());
        partner.set_m_z(lead.m_z());
        let bonds = GodBondHolder::new().build(emblem);
        if bonds.is_null() || bonds.m_bonds().is_null() || bonds.m_pool().is_null() {
            return None;
        }
        let link = GodUnit::new();
        link.set_m_data(emblem);
        link.set_m_bonds(bonds);
        link.set_m_parent(lead);
        link.set_m_child(partner);
        partner.set_m_god_link(link);
        partner.set_status(Unit_Status::engage_linked());
        // This guest exists only for Link Strike, including the targeting simulation.
        partner.set_status(Unit_Status::engage_attack());
        Some(Self {
            lead,
            skills,
            partner,
            link,
            local,
            remote,
            skill,
        })
    }
    fn scoped<T>(self, f: impl FnOnce() -> T) -> T {
        let previous = CALC_LINK.replace(Some(self.link.as_instance().as_ptr() as usize));
        let u = self.lead;
        let old = (
            u.m_god_link(),
            u.m_private_skill(),
            u.m_mask_skill(),
            u.not_status(Unit_Status::engage_linked()),
            u.not_status(Unit_Status::engage_attack()),
        );
        u.set_m_private_skill(self.skills.m_private_skill());
        u.set_m_mask_skill(self.skills.m_mask_skill());
        u.set_m_god_link(self.link);
        u.set_status(Unit_Status::engage_linked());
        u.set_status(Unit_Status::engage_attack());
        let result = f();
        u.set_m_god_link(old.0);
        u.set_m_private_skill(old.1);
        u.set_m_mask_skill(old.2);
        if old.3 {
            u.clear_status(Unit_Status::engage_linked());
        }
        if old.4 {
            u.clear_status(Unit_Status::engage_attack());
        }
        CALC_LINK.set(previous);
        result
    }
    fn setup(self, info: BattleInfo, enemy: Unit, flags: i32) -> bool {
        let opener = self.lead.get_skill_equip(self.skill, 0);
        if opener.is_null() || opener.is_empty() {
            return false;
        }
        blast::with_strikes(
            info,
            self.lead,
            self.partner,
            self.local,
            self.remote,
            self.skill,
            || {
                info.calc_simple_5(
                    self.lead,
                    opener,
                    self.lead.get_x(),
                    self.lead.get_z(),
                    enemy,
                    enemy.get_x(),
                    enemy.get_z(),
                    self.skill,
                    BattleInfo_Flags {
                        value: flags | BattleInfo_Flags::engage_attack().value,
                    },
                    0,
                );
            },
        );
        let side = info.get_side(BattleSide_Type::chain_offense1());
        !side.is_null()
            && side.get_unit().as_instance().as_ptr() == self.partner.as_instance().as_ptr()
    }
}

// Unit.UpdateStateImpl saves the resolved attack from X0 to X19 here, then
// skips its implicit skill import on null. Animation resolves the attack separately.
#[skyline::hook(offset = 0x1a1693c, inline)]
fn strike_skip_skill_import(ctx: &mut skyline::hooks::InlineCtx) {
    let calculating = CALC_LINK.get();
    let playing = PLAYBACK.get().map(|(_, _, link)| link);
    if ctx.registers[0].x() == 0 || (calculating.is_none() && playing.is_none()) {
        return;
    }
    // The call at 0x1a1692c loaded its Unit receiver from [X29 - 0x18].
    let frame = ctx.registers[29].x() as usize;
    let receiver = unsafe { *((frame - 0x18) as *const *mut ()) };
    let unit = Unit::from_il_instance(unity::IlInstance::from_raw(receiver));
    let link = unit.m_god_link().as_instance().as_ptr() as usize;
    if calculating == Some(link) || playing == Some(link) {
        ctx.registers[0].set_x(0);
    }
}

// Confirmation can move an owned weapon or refill its former loan slot.
#[derive(Clone, Copy, PartialEq)]
enum LeadWeapon {
    Loan(usize),
    Owned { data: usize, refine: i32, engrave: usize, endurance: i32 },
}

impl LeadWeapon {
    fn from_item(item: UnitItem) -> Self {
        if let Some(index) = loans::ordinal(item) { return Self::Loan(index); }
        Self::Owned { data: item.get_data().as_instance().as_ptr() as usize,
            refine: item.get_refine_level(), engrave: item.m_engrave().as_instance().as_ptr() as usize,
            endurance: item.get_endurance() }
    }

    fn resolve(self, unit: Unit, hint: i32) -> Option<i32> {
        if let Self::Loan(index) = self { return loans::menus::materialize(unit, index); }
        std::iter::once(hint).chain(0..8).find(|&i| available(unit, i)
            .is_some_and(|item| Self::from_item(item) == self))
    }
}

#[skyline::hook(offset = 0x23b3fb0)]
fn battle(seq: MapSequenceBattle, method: OptionalMethod) {
    let selected = CONFIRMED.take().and_then(|(mut choice, weapon)| {
        let u = actor()?;
        let enemy = MapMind::get_instance().get_target_unit();
        if enemy.is_null()
            || enemy.get_index() != choice.enemy
            || MoveContext::current(u) != Some(choice.context)
        {
            return None;
        }
        let peer = peer_for(u)?;
        if peer.slot != choice.slot {
            return None;
        }
        choice.lead = weapon.resolve(u, choice.lead)?;
        Some((Combat::prepare(u, &peer, choice)?, enemy, choice.lead))
    });
    if let Some((combat, enemy, slot)) = selected {
        // CalcEngageStyle reads Unit.Status.EngageAttack separately from EngageLinked.
        if combat.lead.not_status(Unit_Status::engage_attack()) {
            combat.lead.set_status(Unit_Status::engage_attack());
            ATTACK_FLAG_OWNER.set(Some(combat.lead.as_instance().as_ptr() as usize));
        }
        HUD_SLOT.set(Some((combat.lead.as_instance().as_ptr() as usize, slot)));
        combat.scoped(|| {
            CALCULATING.set(Some((combat, enemy)));
            blast::with_strikes(
                BattleInfo::null(),
                combat.lead,
                combat.partner,
                combat.local,
                combat.remote,
                combat.skill,
                || call_original!(seq, method),
            );
            CALCULATING.set(None);
        });
        // The animation resolves its second actor after both calculators have returned.
        if combat.lead.m_god_link().is_null()
            && combat.lead.not_status(Unit_Status::engage_linked())
        {
            combat.lead.set_m_god_link(combat.link);
            combat.lead.set_status(Unit_Status::engage_linked());
            PLAYBACK.set(Some((
                combat.lead.as_instance().as_ptr() as usize,
                combat.partner.as_instance().as_ptr() as usize,
                combat.link.as_instance().as_ptr() as usize,
            )));
        }
        if let Some(vars) = charge_variables() {
            vars.entry(SPENT, 1);
        }
        worker::log(
            "engagelink_strike_resolved",
            serde_json::json!({"target":enemy.get_index(),"lead":combat.local.get_iid().to_string(),"partner":combat.remote.get_iid().to_string()}),
        );
    } else {
        call_original!(seq, method);
    }
}
#[skyline::hook(offset = 0x23b4ab0)]
fn setup_battle(
    seq: MapSequenceBattle,
    info: BattleInfo,
    warmup: bool,
    sim: bool,
    method: OptionalMethod,
) {
    if let Some((combat, enemy)) = CALCULATING.get() {
        let flags = (if warmup {
            BattleInfo_Flags::warmup().value
        } else {
            0
        }) | (if sim {
            BattleInfo_Flags::simulation().value
        } else {
            0
        });
        combat.setup(info, enemy, flags);
    } else {
        call_original!(seq, info, warmup, sim, method);
    }
}
fn trace_orders(stage: &str, calc: BattleCalculator, combat: Combat, enemy: Unit) {
    if !crate::diagnostic_trace::enabled() {
        return;
    }
    let hp = calc.get_hp(BattleSide_Type::defense());
    let scenes = calc.get_scene_list();
    let mut hits = Vec::new();
    let mut skills = Vec::new();
    if !scenes.is_null() {
        let pool: Pool_List_1<BattleScene> = scenes.into();
        let list = pool.m_list();
        if !list.is_null() {
            for i in 0..list.get_count() {
                let scene = list.get_item(i);
                if scene.is_null() {
                    continue;
                }
                if scene.m_skill() > 0 {
                    let effect = scene.get_skill();
                    if !effect.is_null() {
                        skills.push(serde_json::json!({"index":i,"side":scene.m_side().value,
                            "kind":scene.m_kind().value,"sid":effect.get_sid().to_string()}));
                    }
                }
                if scene.m_kind() != BattleScene_Kind::attack() {
                    continue;
                }
                let item = if scene.m_item() > 0 {
                    Some(scene.get_item())
                        .filter(|i| !i.is_null())
                        .map(|i| i.get_iid().to_string())
                } else {
                    None
                };
                let damage = (!scene.m_damages().is_null())
                    .then(|| scene.get_damage(BattleSide_Type::defense()));
                hits.push(
                    serde_json::json!({"index":i,"side":scene.m_side().value,"iid":item,"damage":damage,
                        "break":scene.is_result(BattleScene_Result::r#break())}),
                );
            }
        }
    }
    worker::log(
        "engagelink_strike_orders",
        serde_json::json!({"stage":stage,"target":enemy.get_index(),"before":enemy.get_hp(),"after":hp,"lead":combat.local.get_iid().to_string(),"partner":combat.remote.get_iid().to_string(),"hits":hits,
            "skills":skills,"partner_str":combat.partner.get_str(), "partner_mag":combat.partner.get_magic(),
            "partner_refine":combat.remote.get_refine_level(), "partner_might":combat.remote.get_power(),
            "partner_engrave":(!combat.remote.m_engrave().is_null()).then(|| combat.remote.m_engrave().get_gid().to_string())}),
    );
}

// Capture the source skill before its GiveSids are reduced to individual status effects.
#[cfg(feature = "diagnostic-inspection")]
#[skyline::hook(offset = 0x246e770)]
fn strike_status_source(calc: BattleCalculator, source: SkillData, current: BattleInfoSide,
    target: BattleInfoSide, method: OptionalMethod) -> BattleScene_Result {
    let result = call_original!(calc, source, current, target, method);
    if (PREVIEW.get().is_some() || CALCULATING.get().is_some())
        && !source.is_null() && !current.is_null() && !target.is_null()
        && !source.give_skills().is_null() {
        worker::log("engagelink_strike_status_source", serde_json::json!({
            "sid":source.get_sid().to_string(),"side":current.m_side_type().value,
            "target_side":target.m_side_type().value,"result":result.value,
            "break":result.value & BattleScene_Result::r#break().value != 0
        }));
    }
    result
}

// Staff orders participate in the same scene list as both weapon orders and
// the shared beam. Only calculator-side HP changes during forecast construction.
use engage::app::{battlescenelist::IBattleSceneListMethods, battlescene::BattleScene_Result};

fn strike_order_item(calc: BattleCalculator, side: BattleSide_Type) -> Option<UnitItem> {
    if side != BattleSide_Type::offense() && side != BattleSide_Type::chain_offense1() {
        return None;
    }
    let info = calc.get_info();
    if info.is_null() { return None; }
    let lead = info.get_side(BattleSide_Type::offense());
    let guest = info.get_side(BattleSide_Type::chain_offense1());
    if lead.is_null() || guest.is_null() || guest.get_unit().is_null() { return None; }
    let borrower = lead.get_unit();
    let (local, remote) = if let Some((combat, _)) = CALCULATING.get() {
        if combat.lead.as_instance().as_ptr() != borrower.as_instance().as_ptr()
            || combat.partner.as_instance().as_ptr() != guest.get_unit().as_instance().as_ptr() { return None; }
        (combat.local, combat.remote)
    } else {
        let choice = AIM.get()?;
        let link = guest.get_unit().m_god_link();
        if link.is_null() || link.get_parent().as_instance().as_ptr() != borrower.as_instance().as_ptr()
            || link.get_child().as_instance().as_ptr() != guest.get_unit().as_instance().as_ptr()
            || MoveContext::current(borrower) != Some(choice.context) { return None; }
        (available(borrower, choice.lead)?, guest.get_unit_item())
    };
    let item = if side == BattleSide_Type::offense() { local } else { remote };
    if item.is_null() || item.is_empty() { return None; }
    let scenes = calc.get_scene_list();
    // The second offense-side order is the shared beam.
    (!scenes.is_null() && scenes.get_count_2(side, BattleScene_Kind::attack()) == 0).then_some(item)
}

#[skyline::hook(offset = 0x2471060)]
fn staff_order(calc: BattleCalculator, side: BattleSide_Type, method: OptionalMethod) -> bool {
    crate::combat_assist::with_attack(calc, side, || {
        if CALCULATING.get().is_none() && AIM.get().is_none() { return call_original!(calc, side, method); }
        if side == BattleSide_Type::chain_offense1() {
            let guest = calc.get_side_3(side);
            if !guest.is_null() && !guest.get_unit().is_null() {
                let item = guest.get_unit_item();
                if !item.is_null() && !item.is_empty() {
                    worker::log("engagelink_guest_hit", serde_json::json!({
                        "stage":if AIM.get().is_some() { "forecast" } else { "combat" },
                        "iid":item.get_iid().to_string(), "refine":item.get_refine_level(),
                        "engraving":(!item.m_engrave().is_null()).then(|| item.m_engrave().get_gid().to_string()),
                        "might":item.get_power(), "attack":guest.get_attack(),
                        "str":guest.get_unit().get_str(), "mag":guest.get_unit().get_magic()
                }));
            }
        }
    }
    let Some(item) = strike_order_item(calc, side) else { return call_original!(calc, side, method); };
    if item.get_iid().to_string() == "IID_APLoan_Phasebolt" {
        let previous = PHASEBOLT_ORDER.replace(Some((calc.as_instance().as_ptr() as usize, side)));
        let result = call_original!(calc, side, method);
        PHASEBOLT_ORDER.set(previous);
        return result;
    }
    if !item.is_rod() || !supported(item.get_data()) { return call_original!(calc, side, method); }
    let scenes = calc.get_scene_list();
    let caster = calc.get_side_3(side);
    let borrower = calc.get_side_3(BattleSide_Type::offense());
    let target = calc.get_side_3(BattleSide_Type::defense());
    let iid = item.get_iid().to_string();
    let before = borrower.get_hp();
    let scene = scenes.create_3(BattleScene_Kind::attack(), caster, target);
    if scene.is_null() { return false; }
    let mut amount = 0;
    if iid == MEND {
        amount = caster.get_unit().get_rod_heal_power(item).clamp(0, (borrower.get_max_hp() - before).max(0));
        borrower.commit_hp_2(0, amount);
        scene.add_hp(BattleSide_Type::offense(), amount);
        scene.set_damage(BattleSide_Type::offense(), -amount);
    }
    // The native forecast reads the HP snapshot and signed damage on the scene.
    let flags = BattleScene_Result { value: BattleScene_Result::hit().value | BattleScene_Result::engage_attack().value };
    scene.set_result(flags);
    let mut immune = false;
    if iid == FREEZE {
        let effect = StructData_1::<SkillData>::try_get("SID_移動不可".into());
        if !effect.is_null() {
            immune = !BattleCalculator::find_ignore_skill(target, effect).is_null();
            calc.add_give_scene_2(effect, caster, target);
        }
    }
    worker::log("engagelink_staff_order", serde_json::json!({"side":side.value,"iid":iid,"before":before,"healing":amount,"after":borrower.get_hp(),"immune":immune,"target_hp":target.get_hp()}));
    calc.calc_attack_post(side, 0, flags)
    })
}

thread_local! {
    static PHASEBOLT_ORDER: Cell<Option<(usize, BattleSide_Type)>> = const { Cell::new(None) };
}

// CalcAttackHit reads SimplePower and SimpleCritical from this order's
// BattleDetail. Set them before native HP, lethal checks and scene creation.
#[skyline::hook(offset = 0x24723a0)]
fn strike_hit(calc: BattleCalculator, current: BattleInfoSide, reverse: BattleInfoSide,
    crit_chance: *mut i32, method: OptionalMethod) -> BattleScene_Result {
    use engage::app::{battledetail::IBattleDetailMethods, battleparam::IBattleParam};
    if !current.is_null() && PHASEBOLT_ORDER.get() == Some((calc.as_instance().as_ptr() as usize, current.m_side_type())) {
        let detail = current.get_detail();
        if !detail.is_null() {
            let power = detail.get_simple_power();
            let crit = detail.get_simple_critical();
            if !power.is_null() && !crit.is_null() {
                let params = [(power, 12.0), (crit, 0.0)];
                let saved = params.map(|(p, _)| (p.value(), p.add(), p.scale()));
                for (p, value) in params { p.set_value(value); p.set_add(0.0); p.set_scale(1.0); }
                let result = call_original!(calc, current, reverse, crit_chance, method);
                for ((p, _), (value, add, scale)) in params.into_iter().zip(saved) {
                    p.set_value(value); p.set_add(add); p.set_scale(scale);
                }
                return result;
            }
        }
    }
    call_original!(calc, current, reverse, crit_chance, method)
}

#[cfg(feature = "diagnostic-inspection")]
#[skyline::hook(offset = 0x24697b0)]
fn resolved(calc: BattleCalculator, method: OptionalMethod) -> BattleCalculator {
    let result = call_original!(calc, method);
    if let Some((combat, enemy)) = CALCULATING.get() {
        trace_orders("combat", calc, combat, enemy);
    }
    result
}

// Bond Blast promotes its chain participant into the paired choreography only
// after checking a passive skill packet. The AP strike supplies the partner
// explicitly. Limit that identity to this record and this one native check.
use engage::combat::{combatrecord::{CombatRecord, ICombatRecordMethods},
    charactergamestatus::ICharacterGameStatusMethods, skillstack::SkillStack};
thread_local! {
    static PAIRED_STACK: Cell<Option<usize>> = const { Cell::new(None) };
}
#[skyline::hook(offset = 0x2940b90)]
fn has_record_skill(stack: SkillStack, name: Il2CppString, method: OptionalMethod) -> bool {
    let native = call_original!(stack, name, method);
    if PAIRED_STACK.get() == Some(stack.as_instance().as_ptr() as usize) {
        PAIRED_STACK.set(None);
        worker::log("engagelink_strike_record_skill", serde_json::json!({"native":native,"name":name.to_string()}));
        return true;
    }
    native
}

#[skyline::hook(offset = 0x2923540)]
fn paired_record(record: CombatRecord, method: OptionalMethod) {
    use engage::app::battleinfoside::IBattleInfoSideMethods;
    if CALCULATING.get().is_none() && PLAYBACK.get().is_none() {
        return call_original!(record, method);
    }
    let calc = record.get_calculator();
    if calc.is_null() || calc.get_info().is_null() { return call_original!(record, method); }
    let support = BattleSide_Type::chain_offense1();
    let side = calc.get_info().get_side(support);
    let lead_side = calc.get_info().get_side(BattleSide_Type::offense());
    if side.is_null() || lead_side.is_null() { return call_original!(record, method); }
    let guest = side.get_unit();
    if guest.is_null() || cinematic_guest(guest).is_none_or(|u| u.as_instance().as_ptr() != lead_side.get_unit().as_instance().as_ptr()) {
        return call_original!(record, method);
    }
    let chain = record.get_game_status_chain_atk();
    let entry = (!chain.is_null()).then(|| chain.iter().next()).flatten();
    let mut matched = false;
    if let Some(status) = entry.filter(|s| !s.is_null()) {
        if status.get_unit().is_null() {
            status.import_4(4 + i32::from(record.get_is_enemy_attack()), calc, support, record.get_map_distance1or2());
        }
        matched = status.get_unit().as_instance().as_ptr() == guest.as_instance().as_ptr();
    }
    let stack = record.get_passive_skills();
    let previous = PAIRED_STACK.replace((matched && !stack.is_null()).then(|| stack.as_instance().as_ptr() as usize));
    call_original!(record, method);
    PAIRED_STACK.set(previous);
    let actors = record.get_game_status();
    let promoted = !actors.is_null() && actors.iter().nth(2).is_some_and(|s| !s.is_null() && s.get_unit().as_instance().as_ptr() == guest.as_instance().as_ptr());
    worker::log("engagelink_strike_record", serde_json::json!({"matched":matched,"promoted":promoted}));
}
pub(super) fn cinematic_guest(unit: Unit) -> Option<Unit> {
    let id = unit.as_instance().as_ptr() as usize;
    if let Some((combat, _)) = CALCULATING.get() {
        if combat.partner.as_instance().as_ptr() as usize == id {
            return Some(combat.lead);
        }
    }
    let (_, partner, _) = PLAYBACK.get()?;
    if id != partner {
        return None;
    }
    let link = unit.m_god_link();
    (!link.is_null()).then(|| link.get_parent())
}

// BattleCalc snapshots persistent map units. The second Alear exists only
// for this combat and has no deployment identity to resolve after loading.
#[skyline::hook(offset = 0x1b6aea0)]
fn history_participant(data: engage::app::maphistory::MapHistory_Rewind_BattleCalcData,
                       unit: Unit, method: OptionalMethod) {
    if !unit.is_null() && cinematic_guest(unit).is_some() {
        worker::log("engagelink_history_guest_excluded", serde_json::json!({}));
        return;
    }
    call_original!(data, unit, method);
}

// Older records include the transient guest. At the end of the preceding
// participant the native reader is exactly at the guest ID. Recognize the
// empty UnitRecord/skill list written for our generated combatant. Advance
// over that participant only; the game still processes terrain and RNG.
#[skyline::hook(offset = 0x271fbd0, inline)]
fn legacy_history_guest(ctx: &mut skyline::hooks::InlineCtx) {
    use engage::app::maphistory::{IMapHistory_Base_1, MapHistory_Rewind};
    use engage::app::stream_2::{IStream_2Methods, Stream_2};
    if ctx.registers[24].w() != 2 { return; }
    let reader = Stream_2::from_il_instance(unity::IlInstance::from_raw(ctx.registers[0].x() as *mut ()));
    let Ok(pos) = usize::try_from(reader.get_position()) else { return };
    let buffer = reader.get_m_buffer();
    if buffer.is_null() { return; }
    const LEN: usize = 29;
    let Some(row) = buffer.as_slice().get(pos..pos + LEN) else { return };
    let guest_flags = Unit_Status::join_here().value | Unit_Status::engage_attack().value
        | Unit_Status::engage_linked().value;
    if row[1..9] != guest_flags.to_le_bytes() || row[12..16] != [0, 1, 0, 0]
        || row[16..].iter().any(|&b| b != 0) { return; }
    let hero = UnitPool::get_hero(false);
    let pool = UnitPool::s_units();
    if hero.is_null() || pool.is_null() || !charge_variables().is_some_and(|v| v.is_exist(USED))
        || pool.iter().any(|u| !u.is_null() && u.get_map_history_index() == i32::from(row[0])) {
        return;
    }
    let history = MapHistory_Rewind::from_il_instance(unity::IlInstance::from_raw(ctx.registers[19].x() as *mut ()));
    let headers = history.m_commands();
    if headers.is_null() { return; }
    let paired = (Unit_Status::engage_attack().value | Unit_Status::engage_linked().value) as u64;
    let matches_record = headers.iter().take(history.m_num_command().max(0) as usize).any(|h| {
        if h.m_type != 28 || h.m_offset < 0 { return false; }
        let start = h.m_offset as usize;
        if start + 10 > pos || pos + LEN + 2 > start + usize::from(h.m_size) { return false; }
        let lead = &buffer.as_slice()[start..start + 10];
        lead[0] == 3 && i32::from(lead[1]) == hero.get_map_history_index()
            && u64::from_le_bytes(lead[2..10].try_into().unwrap()) & paired == paired
    });
    if !matches_record { return; }
    reader.set_position((pos + LEN) as i32);
    ctx.registers[24].set_w(1);
    worker::log("engagelink_legacy_history_guest_skipped", serde_json::json!({"history_index":row[0]}));
}
pub(super) fn cinematic_actor(unit: Unit) -> bool {
    if let Some((combat, _)) = CALCULATING.get() {
        if [combat.lead, combat.partner]
            .iter()
            .any(|u| u.as_instance().as_ptr() == unit.as_instance().as_ptr())
        {
            return true;
        }
    }
    let id = unit.as_instance().as_ptr() as usize;
    PLAYBACK
        .get()
        .is_some_and(|(lead, partner, _)| id == lead || id == partner)
}
pub(crate) fn strike_hud_item(unit: Unit) -> Option<UnitItem> {
    let (lead, slot) = HUD_SLOT.get()?;
    if unit.is_null() || unit.as_instance().as_ptr() as usize != lead {
        return None;
    }
    let item = unit.get_item(slot);
    (!item.is_null() && !item.is_empty()).then_some(item)
}
fn finish_playback() {
    HUD_SLOT.set(None);
    if let Some(lead) = ATTACK_FLAG_OWNER.take() {
        let pool = UnitPool::s_units();
        if !pool.is_null() {
            if let Some(unit) = pool
                .iter()
                .find(|u| !u.is_null() && u.as_instance().as_ptr() as usize == lead)
            {
                unit.clear_status(Unit_Status::engage_attack());
            }
        }
    }
    if let Some((lead, _, link)) = PLAYBACK.take() {
        let pool = UnitPool::s_units();
        if !pool.is_null() {
            if let Some(u) = pool.iter().find(|u| {
                !u.is_null()
                    && u.as_instance().as_ptr() as usize == lead
                    && u.m_god_link().as_instance().as_ptr() as usize == link
            }) {
                u.set_m_god_link(GodUnit::null());
                u.clear_status(Unit_Status::engage_linked());
            }
        }
    }
}
#[skyline::hook(offset = 0x23b7a20)]
fn commit(seq: MapSequenceBattle, method: OptionalMethod) {
    finish_playback();
    call_original!(seq, method);
}
#[skyline::hook(offset = 0x23b3f00)]
fn strike_mind_end(seq: MapSequenceBattle, method: OptionalMethod) {
    finish_playback();
    call_original!(seq, method);
}
#[skyline::hook(offset = 0x1f3a1c0)]
fn display(seq: MapSequenceTargetSelect, method: OptionalMethod) {
    MAP_HP.set(None);
    let Some(mut choice) = AIM.get() else {
        return call_original!(seq, method);
    };
    READY.set(None);
    if seq.m_target_data().is_null() {
        return call_original!(seq, method);
    }
    let unit = seq.get_unit();
    let index = seq.m_item_index();
    if unit.is_null() || available(unit, index).is_none() {
        return call_original!(seq, method);
    }
    choice.lead = index;
    AIM.set(Some(choice));
    let enemy = seq.get_target_unit();
    let info = seq.get_battle_info();
    if !unit.is_null()
        && !enemy.is_null()
        && !info.is_null()
        && MoveContext::current(unit) == Some(choice.context)
    {
        if let Some(combat) = peer_for(unit)
            .filter(|p| p.slot == choice.slot)
            .and_then(|p| Combat::prepare(unit, &p, choice))
        {
            return combat.scoped(|| {
                blast::with_strikes(
                    info,
                    unit,
                    combat.partner,
                    combat.local,
                    combat.remote,
                    combat.skill,
                    || {
                        PREVIEW.set(Some((combat, info, enemy)));
                        call_original!(seq, method);
                        PREVIEW.set(None);
                        let calc = seq.m_battle_calc();
                        if READY.get().map(|(target, _)| target) == Some(enemy.get_index()) && !calc.is_null()
                            && calc.get_info().as_instance().as_ptr() == info.as_instance().as_ptr()
                        {
                            MAP_HP.set(Some((enemy.as_instance().as_ptr() as usize,
                                enemy.get_hp(), calc.get_hp(BattleSide_Type::defense()).max(0))));
                            trace_orders("forecast", calc, combat, enemy);
                        }
                    },
                )
            });
        }
    }
    call_original!(seq, method);
}
#[skyline::hook(offset = 0x1e79380)]
fn preview_calc(
    info: BattleInfo,
    u: Unit,
    item: UnitItem,
    x: i32,
    z: i32,
    enemy: Unit,
    revenge: UnitItem,
    tx: i32,
    tz: i32,
    skill: SkillData,
    flags: BattleInfo_Flags,
    count: i32,
    method: OptionalMethod,
) {
    if let Some((combat, expected, target)) = PREVIEW.get() {
        if expected.as_instance().as_ptr() == info.as_instance().as_ptr()
            && u.as_instance().as_ptr() == combat.lead.as_instance().as_ptr()
            && enemy.as_instance().as_ptr() == target.as_instance().as_ptr()
        {
            PREVIEW.set(None);
            if combat.setup(info, enemy, flags.value) {
                READY.set(Some((enemy.get_index(), LeadWeapon::from_item(combat.local))));
            }
            return;
        }
    }
    call_original!(info, u, item, x, z, enemy, revenge, tx, tz, skill, flags, count, method);
}
#[skyline::hook(offset = 0x1f38f40)]
fn decide(seq: MapSequenceTargetSelect, method: OptionalMethod) {
    if let Some(mut choice) = AIM.get() {
        let enemy = seq.get_target_unit();
        let Some(unit) = actor() else { return };
        let Some((target, weapon)) = READY.get() else { return };
        if enemy.is_null()
            || MoveContext::current(unit) != Some(choice.context)
            || target != enemy.get_index()
            || !targets(unit)
                .iter()
                .any(|u| u.get_index() == enemy.get_index())
        {
            return;
        }
        choice.enemy = enemy.get_index();
        MAP_HP.set(None);
        AIM.set(None);
        READY.set(None);
        CONFIRMED.set(Some((choice, weapon)));
    }
    call_original!(seq, method);
}
#[skyline::hook(offset = 0x1f39230)]
fn cancel(seq: MapSequenceTargetSelect, method: OptionalMethod) {
    MAP_HP.set(None);
    if let Some(mut choice) = AIM.take() {
        if !seq.m_target_data().is_null() {
            let enemy = seq.get_target_unit();
            if !enemy.is_null() {
                choice.enemy = enemy.get_index();
            }
        }
        RETURN_SELECTOR.set(Some((choice, true)));
    }
    READY.set(None);
    let returning = RETURN_SELECTOR.get().is_some();
    call_original!(seq, method);
    if returning {
        // CancelNormal schedules the vanilla attack weapon picker on the human proc.
        // Replace that pending label once the target sequence has done its cleanup.
        let human = SingletonProcInst_1::<MapSequenceHuman>::get_instance();
        if !human.is_null() { human.jump(MapSequenceHuman_Label::unit_command().value); }
    }
}
// Let native Cancel finish returning to the command menu before binding a child.
// Resolve the parent from the live proc tree each time, never from the closed selector.
pub(in crate::engagelink_preview) fn resume_guest() {
    let Some((choice, partner)) = RETURN_SELECTOR.get() else {
        return;
    };
    let human = SingletonProcInst_1::<MapSequenceHuman>::get_instance();
    if human.is_null() {
        RETURN_SELECTOR.set(None);
        return;
    }
    let mut child = human.get_child();
    while !child.is_null() {
        if let Some(command) = child.try_cast::<MapUnitCommandMenu>() {
            let root: BasicMenu = command.into();
            if !child.get_child().is_null()
                || root.is_suspend()
                || root.is_closing()
                || root.is_opening()
                || root.is_closed()
            {
                return;
            }
            RETURN_SELECTOR.set(None);
            DRAFT.set(Some(choice));
            let Some((unit, peer, _)) = current() else {
                return;
            };
            let entries = root.m_full_menu_item_list();
            if entries.is_null() {
                return;
            }
            if let Some(row) = (0..entries.get_count())
                .map(|i| entries.get_item(i))
                .find(|r| r.as_instance().as_ptr() as usize == COMMAND_ROW.get())
            {
                menu(row, unit, &peer, partner);
            }
            return;
        }
        child = child.get_child();
    }
}
pub(crate) fn strike_forecast_gear(unit: Unit) -> Option<UnitItem> {
    let choice = AIM.get()?;
    if unit.is_null()
        || MoveContext::current(unit) != Some(choice.context)
        || actor().is_none_or(|u| u.as_instance().as_ptr() != unit.as_instance().as_ptr())
    {
        return None;
    }
    available(unit, choice.lead)
}

// MapBattleInfoParamSetter.ShowWeapon has resolved its display UnitItem into
// X20. Its name, frame, engraving, uses and HelpItemUnitItem.SetData all read
// this same local. The battle side retains its paired attack weapon.
#[skyline::hook(offset = 0x1f0a010, inline)]
fn strike_show_weapon(ctx: &mut skyline::hooks::InlineCtx) {
    use engage::app::mapbattleinfoparamsetter::{IMapBattleInfoParamSetterMethods, MapBattleInfoParamSetter};
    if AIM.get().is_some() {
        let panel = MapBattleInfoParamSetter::from_il_instance(unity::IlInstance::from_raw(ctx.registers[19].x() as *mut ()));
        if let Some(item) = strike_forecast_gear(panel.get_unit()) {
            ctx.registers[20].set_x(item.as_instance().as_ptr() as u64);
        }
    }
    crate::guest_indicators::note_forecast_weapon(UnitItem::from_il_instance(
        unity::IlInstance::from_raw(ctx.registers[20].x() as *mut ())));
}
pub(super) fn install() {
    skyline::install_hooks!(
        history_participant,
        legacy_history_guest,
        strike_show_weapon,
        forecast_rows,
        battle,
        strike_skip_skill_import,
        setup_battle,
        initial_target,
        strike_hit,
        staff_order,
        paired_record,
        has_record_skill,
        display,
        preview_calc,
        decide,
        cancel,
        commit,
        strike_mind_end
    );
    #[cfg(feature = "diagnostic-inspection")]
    skyline::install_hooks!(strike_status_source, resolved);
}

use engage::app::{
    mapbattleinfosequence::{MapBattleInfoSequence, IMapBattleInfoSequence},
    mapbattleinfosequenceattack::IMapBattleInfoSequenceAttack,
    battlescenelist::BattleSceneList,
};
use engage::root::mapuigauge::{MapUIGauge, IMapUIGaugeMethods, MapUIGauge_IconIndex};
use engage::app::singletonmonobehaviour_1::ISingletonMonoBehaviour_1Methods;
use engage::unity_engine::{behaviour::IBehaviourMethods, ui::graphic::IGraphicMethods, color::Color};

#[skyline::hook(offset = 0x1f0bf60)]
fn forecast_rows(view: MapBattleInfoSequence, show: bool, info: BattleInfo, scenes: BattleSceneList, method: OptionalMethod) {
    call_original!(view, show, info, scenes, method);
    let rows = view.m_attack_list();
    if rows.is_null() { return; }
    let mut markers = Vec::new();
    for row in rows.iter() {
        if row.is_null() || row.m_defense_dead().is_null() { markers.push(None); continue; }
        let anchor = row.m_defense_dead();
        let parent = IComponentMethods::get_transform(anchor).get_parent();
        if parent.is_null() { markers.push(None); continue; }
        let old = parent.find("AP_LinkFreeze");
        if !old.is_null() { old.get_game_object().set_active(false); }
        markers.push(Some((row,anchor,parent,old)));
    }
    let Some(choice) = AIM.get() else { return; };
    if !show || info.is_null() || scenes.is_null() { return; }
    let lead = info.get_side(BattleSide_Type::offense());
    let target = info.get_side(BattleSide_Type::defense());
    if lead.is_null() || target.is_null() { return; }
    let unit = lead.get_unit();
    if unit.is_null() || MoveContext::current(unit) != Some(choice.context) { return; }
    let local = available(unit, choice.lead).is_some_and(|w| w.get_iid().to_string() == FREEZE);
    let guest = peer_for(unit).and_then(|p| p.weapons.get(choice.partner as usize).cloned()).is_some_and(|w| w.iid == FREEZE);
    if !local && !guest { return; }
    let effect = StructData_1::<SkillData>::try_get("SID_移動不可".into());
    if effect.is_null() { return; }
    let immune = !BattleCalculator::find_ignore_skill(target, effect).is_null();
    let atlas = MapUIGauge::get_instance();
    if atlas.is_null() { return; }
    let icon = atlas.get_sprite(MapUIGauge_IconIndex::no_move().value);
    let pool: Pool_List_1<BattleScene> = scenes.into();
    let list = pool.m_list();
    if icon.is_null() || list.is_null() { return; }
    let mut first_local = true;
    let attacks = (0..list.get_count()).map(|i| list.get_item(i)).filter(|s| !s.is_null() && s.m_kind() == BattleScene_Kind::attack());
    for (scene, marker) in attacks.zip(markers) {
        let applies = if scene.m_side() == BattleSide_Type::offense() {
            std::mem::replace(&mut first_local, false) && local
        } else { scene.m_side() == BattleSide_Type::chain_offense1() && guest };
        let Some((row,anchor,parent,old)) = marker else { continue; };
        if !applies { continue; }
        if immune {
            {
                let result = row.m_defense_result();
                if !result.is_null() {
                    result.set_text("Immune");
                    IComponentMethods::get_game_object(result).set_active(true);
                }
            }
            continue;
        }
        let go = if old.is_null() {
            let copy = Object_2::instantiate_5(IComponentMethods::get_game_object(anchor), parent, false);
            if copy.is_null() { continue; }
            let Some(go) = copy.try_cast::<GameObject>() else { continue; };
            go.set_name("AP_LinkFreeze"); go
        } else { old.get_game_object() };
        let image = go.get_component::<Image>();
        if image.is_null() { continue; }
        image.set_override_sprite(icon);
        image.set_color(Color {r:1.,g:1.,b:1.,a:1.});
        image.set_preserve_aspect(true);
        image.set_enabled(true);
        go.set_active(true);
    }
}
