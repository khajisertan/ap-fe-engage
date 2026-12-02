//! Native capture runs on the game thread. Only serialized equipment crosses to AP.
use engage::app::{
    bitfield32::IBitField32,
    gameuserdata::{GameUserData, IGameUserDataMethods},
    gamevariable::IGameVariableMethods,
    goddata::IGodDataMethods,
    itemdata::{IItemData, IItemDataMethods, ItemData, ItemData_Flags, ItemData_Kinds},
    jobdata::{IJobDataMethods, JobData},
    mapsequence::MapSequence,
    persondata::IPersonDataMethods,
    singletonclass_1::ISingletonClass_1Methods,
    structdata_1::{IStructData_1Methods, StructData_1},
    unit::{IUnit, IUnitMethods},
    unititem::{IUnitItem, IUnitItemMethods, UnitItem},
    unititemlist::IUnitItemList,
    unitpool::UnitPool,
};
use engage_ap_campaign_core::{run::Binding, mission_rewards::Ledger};
use engage_ap_runtime::{
    engagelink::{self, Build, Deployment, Equipment, Roster},
    worker,
};
use std::{
    cell::{Cell, RefCell},
    time::{Duration, Instant},
};
use unity::{Cast, OptionalMethod};

// Set only on local temporary equipment. A partner can never lend a loan onward.
pub(crate) const LOAN_FLAG: i32 = 1 << 24;

const KEY: &str = "G_APEngageLinkDeploymentV1";
const LEDGER: &str = "G_APMissionRewardsV1";

fn attempt(b: &Binding) -> Option<(u64, u8)> {
    let vars = GameUserData::get_instance().get_variable();
    if vars.is_null() || !vars.is_exist(LEDGER) {
        return None;
    }
    let body = vars.get_string(LEDGER);
    if body.is_null() {
        return None;
    }
    let current = Ledger::parse(&crate::mission_rewards::wire::unpack(&body.to_string(),b).ok()?, &b.key()).ok()?.current?;
    (!current.completed).then_some((current.id, current.mission))
}

pub(crate) fn notify_commit(slot: u32) {
    if let Some(binding) = crate::general_grants::loot_save_binding() {
        if let Some((attempt, mission)) = attempt(&binding) {
            engagelink::notify_commit(&binding, slot, attempt, mission);
        }
    }
}

fn saved(b: &Binding, id: (u64, u8)) -> Option<Roster> {
    let vars = GameUserData::get_instance().get_variable();
    if !vars.is_exist(KEY) {
        return None;
    }
    let body = vars.get_string(KEY);
    if body.is_null() {
        return None;
    }
    let d: Deployment = serde_json::from_str(&body.to_string()).ok()?;
    d.restore(b, id)
}

pub fn deployed(b: &Binding) -> Roster {
    // Older mid-battle saves have only their generated starters.
    attempt(b).and_then(|id| saved(b, id)).unwrap_or_default()
}

fn within_class_rank(item: ItemData, rank: i32) -> bool {
    let flags = item.get_flag();
    let ignores_rank = !flags.is_null()
        && flags.m_value() & ItemData_Flags::ignore_weapon_level().value != 0;
    ignores_rank || item.m_weapon_level().value <= rank
}

#[derive(PartialEq, serde::Serialize)]
struct CaptureItem {
    index: usize,
    iid: Option<String>,
    reason: &'static str,
    instance_flags: i32,
    item_flags: Option<i32>,
    kind: Option<i32>,
    required_rank: Option<i32>,
    standing_rank: Option<i32>,
    refine: i32,
}

#[derive(PartialEq, serde::Serialize)]
struct CaptureTrace {
    slot: u32,
    job: String,
    level: i32,
    force: i32,
    selected_weapon_mask: i32,
    class_weapon_mask: i32,
    live_weapon_mask: i32,
    items: Vec<CaptureItem>,
}

fn trace_item(index: usize, item: UnitItem, reason: &'static str, standing_rank: Option<i32>) -> CaptureItem {
    let data = item.m_item();
    let mut trace = CaptureItem {
        index,
        iid: None,
        reason,
        instance_flags: item.m_flags().value,
        item_flags: None,
        kind: None,
        required_rank: None,
        standing_rank,
        refine: item.m_refine_level().into(),
    };
    if !data.is_null() {
        let iid = data.get_iid();
        trace.iid = (!iid.is_null()).then(|| iid.to_string());
        let flags = data.get_flag();
        trace.item_flags = (!flags.is_null()).then(|| flags.m_value());
        trace.kind = Some(data.get_kind().value);
        trace.required_rank = Some(data.m_weapon_level().value);
    }
    trace
}

fn log_capture(trace: CaptureTrace) {
    thread_local! {
        static LAST_CAPTURE: RefCell<Option<CaptureTrace>> = const { RefCell::new(None) };
    }
    LAST_CAPTURE.with(|last| {
        if last.borrow().as_ref() != Some(&trace) {
            worker::log("engagelink_lender_capture", serde_json::json!(trace));
            last.replace(Some(trace));
        }
    });
}

fn capture(slot: u32) -> Option<Build> {
    let pool = UnitPool::s_units();
    if pool.is_null() {
        return None;
    }
    let unit = pool.iter().find(|u| {
        !u.is_null()
            && !u.get_person().is_null()
            && u.get_person().is_hero()
            && matches!(u.get_force_type().value, 0 | 2 | 3)
    })?;
    let job = unit.get_job();
    let list = unit.m_item_list();
    if job.is_null() || job.get_jid().is_null() || list.is_null() || list.m_unit_items().is_null() {
        return None;
    }
    if list.m_unit_items().iter().count() != 8 {
        return None;
    }
    // The permanent class selection is separate from the live weapon mask,
    // which includes skill-granted access even during the victory callback.
    let selected_weapons = unit.get_selected_weapon_mask();
    let class_weapons = job.get_weapon_mask(job.get_weapon_mask_2(), selected_weapons).m_value();
    let mut equipment = Vec::new();
    let mut items = Vec::new();
    for (index, item) in list.m_unit_items().iter().take(8).enumerate() {
        if item.is_null() || item.m_index() == 0 {
            continue;
        }
        let mut record = |reason, rank| items.push(trace_item(index, item, reason, rank));
        if item.m_flags().value & LOAN_FLAG != 0 {
            record("loan_flag", None);
            continue;
        }
        if item.m_item().is_null() {
            record("missing_item_data", None);
            continue;
        }
        if !item.m_god_unit().is_null() {
            record("emblem_owned", None);
            continue;
        }
        if !(item.is_weapon() || item.is_rod() || item.is_bullet()) {
            record("not_lendable_item_type", None);
            continue;
        }
        if item.is_range_engage_add() {
            record("engage_range_item", None);
            continue;
        }
        let data = item.m_item();
        let flags = data.get_flag();
        if !flags.is_null() && flags.m_value() & ItemData_Flags::engage().value != 0 {
            record("engage_item_flag", None);
            continue;
        }
        let iid = data.get_iid();
        if iid.is_null() {
            return None;
        }
        let iid = iid.to_string();
        if iid == "IID_エンゲージ枠" {
            record("engage_placeholder", None);
            continue;
        }
        let kind = data.get_kind();
        // Keep the native innate-aptitude rank bonus, but omit rank boosts
        // from the unit's current skills. Native equip checks still gate
        // personal weapons and other item-specific conditions.
        if !(1..=ItemData_Kinds::special().value).contains(&kind.value) {
            record("unsupported_weapon_kind", None);
            continue;
        }
        if class_weapons & (1 << kind.value) == 0 {
            record("class_weapon_mask", None);
            continue;
        }
        let standing_rank = unit.get_weapon_level(kind, false).value;
        if !within_class_rank(data, standing_rank) {
            record("standing_rank", Some(standing_rank));
            continue;
        }
        if !unit.can_item_equip(item, item.is_rod(), true) {
            record("native_can_item_equip", Some(standing_rank));
            continue;
        }
        record("accepted", Some(standing_rank));
        let engrave = item.m_engrave();
        equipment.push(Equipment {
            iid,
            refine: item.m_refine_level(),
            engraving: if engrave.is_null() {
                None
            } else {
                Some(engrave.get_gid().to_string())
            },
            uses: item.m_endurance().into(),
        });
    }
    let job = job.get_jid().to_string();
    let level = unit.get_level();
    log_capture(CaptureTrace {
        slot,
        job: job.clone(),
        level: level.into(),
        force: unit.get_force_type().value,
        selected_weapon_mask: selected_weapons.m_value(),
        class_weapon_mask: class_weapons,
        live_weapon_mask: unit.get_weapon_mask().m_value(),
        items,
    });
    Some(Build {
        gender: unit.get_gender().value.try_into().ok()?,
        job,
        level: level.try_into().ok()?,
        equipment,
    })
}

pub fn publish(b: &Binding) {
    if !engagelink::is_lending(b) { return; }
    if let Some(build) = capture(b.slot) {
        engagelink::publish(b, build);
    }
}

pub fn poll() {
    if !engagelink::requested() {
        return;
    }
    thread_local! {static LAST:Cell<Option<Instant>>=const{Cell::new(None)};}
    if LAST.with(|last| {
        if last
            .get()
            .is_some_and(|t| t.elapsed() < Duration::from_millis(500))
        {
            return true;
        }
        last.set(Some(Instant::now()));
        false
    }) {
        return;
    }
    let user = GameUserData::get_instance();
    if user.is_null() || !matches!(user.get_sequence().value, 3 | 4) {
        return;
    }
    if let Some(b) = crate::general_grants::loot_save_binding() {
        publish(&b);
    }
}

#[skyline::hook(offset = 0x2369270)]
fn map_begin(seq: MapSequence, method: OptionalMethod) {
    call_original!(seq, method);
    let Some(b) = crate::general_grants::loot_save_binding() else {
        return;
    };
    publish(&b);
    if b.contract.engagelink_partners.is_empty() {
        return;
    }
    let Some(id) = attempt(&b) else {
        return;
    };
    if saved(&b, id).is_some() {
        return;
    }
    let mut builds = engagelink::roster(&b);
    for build in builds.values_mut() {
        let job = StructData_1::<JobData>::try_get(build.job.as_str().into());
        if job.is_null() { continue; }
        // Old snapshots have only the job, so allow any native class variant
        // and innate rank bonus when filtering before ordinals are pinned.
        let (selectable, _) = job.get_selectable_weapon_mask();
        let possible = job.get_weapon_mask(job.get_weapon_mask_2(), selectable);
        build.equipment.retain(|gear| {
            let item = StructData_1::<ItemData>::try_get(gear.iid.as_str().into());
            if item.is_null() { return true; }
            let kind = item.get_kind().value;
            (1..=ItemData_Kinds::special().value).contains(&kind)
                && possible.m_value() & (1 << kind) != 0
                && within_class_rank(item, job.get_max_weapon_level_2(kind, possible).value)
        });
    }
    let d = Deployment {
        binding: b.id(),
        attempt: id.0,
        mission: id.1,
        builds,
    };
    let body = serde_json::to_string(&d).expect("typed deployment");
    let vars = GameUserData::get_instance().get_variable();
    if vars.is_exist(KEY) {
        vars.set_string(KEY, body.as_str());
    } else {
        vars.entry_2(KEY, body.as_str());
    }
    worker::log(
        "engagelink_deployment",
        serde_json::json!({"mission":id.1,"live":d.builds.len(),"saved":saved(&b,id).is_some()}),
    );
}
pub fn install() {
    skyline::install_hooks!(map_begin);
}
