use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

use engage::app::{
    chapterdata::IChapterDataMethods,
    eventscript::EventScript,
    gameuserdata::{GameUserData, IGameUserDataMethods},
    gamevariable::IGameVariableMethods,
    itemdata::{IItemDataMethods, ItemData, ItemData_Flags},
    persondata::IPersonDataMethods,
    scriptgame::ScriptGame,
    singletonclass_1::ISingletonClass_1Methods,
    transporter::Transporter,
    unit::{IUnit, IUnitMethods, Unit},
    unititem::{IUnitItem, IUnitItemMethods, UnitItem},
    unititemlist::{IUnitItemList, IUnitItemListMethods, UnitItemList},
    unitpool::UnitPool,
};
use engage::moon_sharp::interpreter::dynvalue::DynValue;
use engage_ap_campaign_core::{dlc_routes, mission};
use engage_ap_runtime::{campaign as ui, worker};
use serde_json::json;
use unity::{Array, Cast, OptionalMethod, SystemObject};

use crate::native_inventory_snapshot::{convoy_bytes, decode, encode};

const KEY: &str = "G_APRetryRewardsV1";
const ENGAGE: ItemData_Flags = ItemData_Flags { value: 0x80 };
const NO_DROP: ItemData_Flags = ItemData_Flags { value: 0x10 };

type Claims = (String, u64, BTreeSet<String>);

struct Context {
    claims: Claims,
    applied: BTreeSet<usize>,
    owned: BTreeSet<String>,
}

pub fn selected(mission: u8) -> bool {
    mission != 0 && !dlc_routes::is_xenologue(mission)
        && crate::general_grants::loot_save_selected()
}

fn context(mission: u8) -> Result<Context, String> {
    let user = GameUserData::get_instance();
    if user.is_null() || user.get_chapter().is_null()
        || user.get_chapter().get_cid().to_string() != mission::chapter_id(mission)
    {
        return Err("Retry retention has no matching native chapter".into());
    }
    let (run, save) = crate::general_grants::mission_snapshot(false)?;
    let attempt = crate::mission_rewards::current_attempt(&run)?;
    if attempt.mission != mission || attempt.completed || save.pending.is_some() {
        return Err("Retry retention has no matching unfinished AP attempt".into());
    }
    let binding = run.binding.id();
    let vars = user.get_variable();
    let mut claims = (binding.clone(), attempt.id, BTreeSet::new());
    if vars.is_exist(KEY) {
        let body = vars.get_string(KEY);
        if body.is_null() {
            return Err("Retry reward history is unreadable".into());
        }
        let saved: Claims = serde_json::from_str(&body.to_string()).map_err(|e| e.to_string())?;
        if saved.0 != binding {
            return Err("Retry reward history belongs to another AP campaign".into());
        }
        if saved.1 == attempt.id {
            claims = saved;
        }
    }
    Ok(Context {
        claims,
        applied: save.applied_indices(),
        owned: save.ownership(&run).map_err(str::to_owned)?.characters.into_iter().collect(),
    })
}

fn write_claims(claims: &Claims) -> Result<(), String> {
    let vars = GameUserData::get_instance().get_variable();
    let body = serde_json::to_string(claims).map_err(|e| e.to_string())?;
    if !vars.is_exist(KEY) {
        let empty = serde_json::to_string(&(&claims.0, claims.1, BTreeSet::<String>::new()))
            .map_err(|e| e.to_string())?;
        if !vars.entry_2(KEY, empty.as_str()) {
            return Err("Could not create Retry reward history".into());
        }
    }
    // GameVariable.SetString records the old value with MapHistory during
    // battle. Sortie restore writes while the map history is inactive.
    vars.set_string(KEY, body.as_str());
    let readback = vars.get_string(KEY);
    if readback.is_null() || readback.to_string() != body {
        return Err("Retry reward history failed readback".into());
    }
    Ok(())
}

fn ordinary_items(list: UnitItemList) -> Result<Vec<UnitItem>, String> {
    if list.is_null() || list.m_unit_items().is_null() || list.m_unit_items().len() != 8 {
        return Err("Unexpected native unit inventory layout".into());
    }
    let mut items = Vec::with_capacity(8);
    for item in list.m_unit_items().iter() {
        if item.is_null() {
            return Err("Missing native unit inventory slot".into());
        }
        if !engage_item(item) {
            items.push(item);
        }
    }
    Ok(items)
}

fn engage_item(item: UnitItem) -> bool {
    let data = item.m_item();
    !item.m_god_unit().is_null() || (!data.is_null() && data.is_flag(ENGAGE))
}

fn roster(ctx: &Context) -> Result<BTreeMap<String, Vec<UnitItem>>, String> {
    let pool = UnitPool::s_units();
    if pool.is_null() {
        return Err("Native unit pool unavailable".into());
    }
    let mut roster = BTreeMap::new();
    for unit in pool.iter().filter(|u| !u.is_null() && matches!(u.get_force_type().value, 0 | 3 | 4)) {
        let person = unit.get_person();
        if person.is_null() || person.get_pid().is_null() {
            continue;
        }
        let pid = person.get_pid().to_string();
        if ctx.owned.contains(&pid) && roster.insert(pid, ordinary_items(unit.m_item_list())?).is_some() {
            return Err("Owned roster inventory is ambiguous".into());
        }
    }
    if roster.len() != ctx.owned.len() {
        return Err("Owned roster inventory is incomplete".into());
    }
    Ok(roster)
}

fn item_bytes(item: UnitItem) -> Result<Vec<u8>, String> {
    #[cfg(feature = "battle-recovery-fixture")]
    crate::battle_recovery_fixture::serialization_fault("inventory")?;
    encode(512, |stream| item.serialize(stream))
}

fn read_item(item: UnitItem, bytes: &[u8]) -> Result<(), String> {
    decode(bytes, |stream| item.deserialize(stream))?;
    if item_bytes(item)? != bytes {
        return Err("Retry item image failed native readback".into());
    }
    Ok(())
}

fn read_convoy(bytes: &[u8]) -> Result<(), String> {
    decode(bytes, Transporter::deserialize)?;
    if convoy_bytes()? != bytes {
        return Err("Retry convoy image failed native readback".into());
    }
    Ok(())
}

pub struct Before {
    ctx: Context,
    gold: i32,
    party: BTreeMap<String, Vec<Vec<u8>>>,
    convoy: Vec<u8>,
}

pub fn capture(mission: u8) -> Result<Before, String> {
    preflight()?;
    let mut ctx = context(mission)?;
    // Any thief who still holds a chest reward is rewound along with the map.
    // Keep only the rewards that reached the player.
    ctx.claims.2.retain(|key| !key.starts_with("stolen:"));
    let mut party = BTreeMap::new();
    for (pid, mut items) in roster(&ctx)? {
        // Drop only trailing empty ordinary slots. The checkpoint owns the
        // reserved Engage slots and current Engage state.
        while items.last().is_some_and(|item| item.m_index() <= 0) {
            items.pop();
        }
        party.insert(pid, items.into_iter().map(item_bytes).collect::<Result<Vec<_>, _>>()?);
    }
    #[cfg(feature = "battle-recovery-fixture")]
    crate::battle_recovery_fixture::serialization_fault("convoy")?;
    Ok(Before { ctx, party, gold: GameUserData::get_instance().get_gold(), convoy: convoy_bytes()? })
}

pub fn preflight() -> Result<(), String> {
    let state = SOURCES.lock().unwrap();
    if state.failed || !state.gaining.is_empty() {
        return Err("Native reward recording is incomplete".into());
    }
    Ok(())
}

pub fn restore(mission: u8, before: Before) -> Result<(), String> {
    let ctx = context(mission)?;
    let user = GameUserData::get_instance();
    let roster = roster(&ctx)?;
    if user.get_sequence().value != 2 || before.ctx.claims.0 != ctx.claims.0
        || before.ctx.claims.1 != ctx.claims.1 || before.ctx.applied != ctx.applied
        || before.party.keys().ne(roster.keys()) || before.gold < 0
    {
        return Err("Native Retry restored a different campaign, attempt, or owned roster".into());
    }
    let gold = user.get_gold();
    let convoy = convoy_bytes()?;
    let scratch = UnitItemList::new();
    let empty = ordinary_items(scratch)?.first().copied()
        .ok_or("Native inventory scratch has no ordinary item slot")?;
    let empty_image = item_bytes(empty)?;
    let mut edits = Vec::new();
    for (pid, images) in before.party {
        let slots = &roster[&pid];
        if images.len() > slots.len() {
            return Err(format!("Retry checkpoint has fewer ordinary slots for {pid}"));
        }
        for (i, &item) in slots.iter().enumerate() {
            let old = item_bytes(item)?;
            let new = images.get(i).unwrap_or(&empty_image);
            if old != *new {
                read_item(empty, new)?;
                edits.push((item, old, new.clone()));
            }
        }
    }
    let convoy_changed = before.convoy != convoy;
    let apply = (|| {
        for (item, _, new) in &edits {
            read_item(*item, new)?;
        }
        if convoy_changed {
            read_convoy(&before.convoy)?;
        }
        user.set_gold(before.gold);
        if user.get_gold() != before.gold {
            return Err("Retry gold failed readback".into());
        }
        write_claims(&before.ctx.claims)
    })();
    if let Err(error) = apply {
        for (item, old, _) in &edits {
            let _ = read_item(*item, old);
        }
        if convoy_changed {
            let _ = read_convoy(&convoy);
        }
        user.set_gold(gold);
        let _ = write_claims(&ctx.claims);
        return Err(error);
    }
    // Clear restored flags on already-spawned enemies. The award hook also
    // covers units spawned later and still leaves their weapon equipped.
    for unit in UnitPool::s_units().iter().filter(|u| !u.is_null() && u.get_force_type().value == 1) {
        for (item, key) in drop_sources(unit) {
            if before.ctx.claims.2.contains(&key) {
                item.set_is_drop(false);
            }
        }
    }
    worker::log("ph11_retry_retained", json!({
        "mission":mission, "attempt":ctx.claims.1, "gold":before.gold,
        "changed_slots":edits.len(), "convoy_changed":convoy_changed,
        "retained_sources":before.ctx.claims.2, "applied":ctx.applied,
    }));
    Ok(())
}

#[derive(Clone)]
struct Source {
    mission: u8,
    key: String,
    stolen: Option<String>,
}

struct Sources {
    script: Option<Source>,
    drops: BTreeMap<usize, Source>,
    gaining: BTreeMap<usize, Source>,
    failed: bool,
}

static SOURCES: Mutex<Sources> = Mutex::new(Sources {
    script: None, drops: BTreeMap::new(), gaining: BTreeMap::new(), failed: false,
});

pub fn reset() {
    let mut state = SOURCES.lock().unwrap();
    state.script = None;
    state.drops.clear();
    state.gaining.clear();
    state.failed = false;
}

fn fail(reason: &str) {
    SOURCES.lock().unwrap().failed = true;
    worker::log("ph11_retry_source_failed", json!({"reason":reason}));
    ui::delivery_blocked("A native reward could not be verified. Reload before using Retry.");
}

fn address(item: UnitItem) -> usize {
    item.as_instance().as_ptr() as usize
}

fn drop_sources(unit: Unit) -> Vec<(UnitItem, String)> {
    let person = unit.get_person();
    let list = unit.m_item_list();
    if person.is_null() || person.get_pid().is_null() || list.is_null() || list.m_unit_items().is_null() {
        return Vec::new();
    }
    let mut ordinal = 0;
    let mut drops = Vec::new();
    for item in list.m_unit_items().iter() {
        if item.is_null() || engage_item(item) {
            continue;
        }
        let slot = ordinal;
        ordinal += 1;
        let data = item.m_item();
        if !data.is_null() && !data.is_flag(NO_DROP) && item.get_is_drop() && !data.get_iid().is_null() {
            drops.push((item, format!("drop:{}:{},{}:{}:{}", person.get_pid(),
                unit.get_dispos_x(), unit.get_dispos_z(), slot, data.get_iid())));
        }
    }
    drops
}

pub fn enemy_rewards(mission: u8, enemy: Unit) {
    if !selected(mission) {
        return;
    }
    SOURCES.lock().unwrap().drops.clear();
    let drops = drop_sources(enemy);
    if drops.is_empty() {
        return;
    }
    match context(mission) {
        Ok(ctx) => {
            let mut state = SOURCES.lock().unwrap();
            for (item, key) in drops {
                let prefix = format!("stolen:{key}:");
                let source = ctx.claims.2.range(prefix.clone()..)
                    .next().and_then(|entry| entry.strip_prefix(&prefix));
                let reward = source.unwrap_or(&key);
                // For a stolen chest, retain the exact tile's identity until
                // the player defeats the carrier. Equal item types can belong
                // to different locations.
                let chest = source.and_then(|s| s.strip_prefix("script:chest:"))
                    .filter(|key| key.starts_with("paralogue."));
                if ctx.claims.2.contains(reward) || chest.is_some_and(|key|
                    crate::loot_checks::convert_scripted_reward(mission, key)) {
                    item.set_is_drop(false);
                } else {
                    state.drops.insert(address(item), Source {
                        mission, key: reward.to_owned(), stolen: None,
                    });
                }
            }
        }
        Err(error) => fail(&error),
    }
}

/// Look up the same persisted pickup identity used on defeat. Check the
/// recorded attempt so a replay or a rewind cannot inherit an old marker.
pub(crate) fn stolen_chest_items(mission: u8, unit: Unit) -> Vec<(UnitItem, &'static engage_ap_campaign_core::loot::Check)> {
    use engage_ap_campaign_core::loot::{catalogue, Kind};
    if !(101..=121).contains(&mission) || unit.is_null() || unit.get_force_type().value != 1 {
        return Vec::new();
    }
    let drops = drop_sources(unit);
    let mut matches = Vec::new();
    for (item, drop) in drops {
        let iid = item.m_item().get_iid().to_string();
        for check in catalogue().iter().filter(|check| check.location.mission == mission
            && check.kind == Kind::Chest && check.source.iid == iid) {
            matches.push((item, check, format!("stolen:{drop}:script:chest:{}", check.location.key)));
        }
    }
    if matches.is_empty() { return Vec::new(); }
    // UI refreshes need only the saved claim and its attempt. Rebuilding the
    // permanent roster and reconciling the receipt journal here would put
    // reward processing on the map gauge's rendering path.
    let user = GameUserData::get_instance();
    if user.is_null() { return Vec::new(); }
    let vars = user.get_variable();
    if vars.is_null() || !vars.is_exist(KEY) { return Vec::new(); }
    let body = vars.get_string(KEY);
    if body.is_null() { return Vec::new(); }
    let Ok((owner, id, claims)) = serde_json::from_str::<Claims>(&body.to_string()) else { return Vec::new(); };
    matches.retain(|(_, _, key)| claims.contains(key));
    if matches.is_empty() { return Vec::new(); }
    let Some(binding) = crate::general_grants::loot_save_binding() else { return Vec::new(); };
    if binding.id() != owner || !crate::mission_rewards::bound_attempt(&binding)
        .is_ok_and(|a| a.id == id && a.mission == mission && !a.completed) { return Vec::new(); }
    matches.into_iter().map(|(item, check, _)| (item, check)).collect()
}

extern "C" fn scripted_gain(args: Array<DynValue>, _: OptionalMethod) -> DynValue {
    let mission = crate::routing::active_mission();
    let key = crate::ownership::string(args, 2);
    let values = args.as_slice();
    let Some(native) = values.get(..2).and_then(Array::from_slice) else {
        return DynValue::new_boolean(false);
    };
    if !selected(mission) || GameUserData::get_instance().get_sequence().value != 3 {
        ScriptGame::item_gain(native);
        return DynValue::new_boolean(true);
    }
    let key = format!("script:{key}");
    match context(mission) {
        Ok(ctx) if ctx.claims.2.contains(&key) => return DynValue::new_boolean(false),
        Ok(_) => {}
        Err(error) => {
            fail(&error);
            return DynValue::new_boolean(false);
        }
    }
    SOURCES.lock().unwrap().script = Some(Source { mission, key, stolen: None });
    ScriptGame::item_gain(native);
    SOURCES.lock().unwrap().script = None;
    DynValue::new_boolean(true)
}

pub fn register(script: EventScript) {
    crate::lua_bridge::register(script, "AP_RetryItemGain", scripted_gain);
}

pub fn gain_created(item: UnitItem, recipient: Unit) {
    if item.is_null() {
        return;
    }
    let mut state = SOURCES.lock().unwrap();
    let id = address(item);
    let source = state.drops.remove(&id).or_else(|| state.script.clone());
    let Some(mut source) = source else { return };
    if recipient.is_null() || recipient.get_force_type().value == 0 {
        state.gaining.insert(id, source);
    } else if recipient.get_force_type().value == 1 && source.key.starts_with("script:chest:") {
        source.stolen = Some(source.key.clone());
        state.gaining.insert(id, source);
    }
}

pub struct Gain {
    source: Source,
    data: ItemData,
    count: i32,
    amount: Option<i32>,
    existing_drops: BTreeSet<String>,
}

fn ordinary_count(data: ItemData, recipient: Unit) -> Option<i32> {
    // Currency and resource items use native counters. Their award may hit a
    // cap. The completed Gain, rather than the delta at the cap, is the claim.
    if data.is_inventory() || matches!(data.get_kind().value, 17 | 18) {
        return None;
    }
    let convoy = Transporter::get_item_count(data);
    Some(convoy + if recipient.is_null() || recipient.m_item_list().is_null() {
        0
    } else {
        recipient.m_item_list().get_item_count(data)
    })
}

pub fn gain_before(item: UnitItem, recipient: Unit, count: i32) -> Option<Gain> {
    if item.is_null() || item.m_item().is_null() || count <= 0 {
        return None;
    }
    let source = SOURCES.lock().unwrap().gaining.get(&address(item)).cloned()?;
    let data = item.m_item();
    let existing_drops = if source.stolen.is_some() {
        drop_sources(recipient).into_iter().map(|(_, key)| key).collect()
    } else {
        BTreeSet::new()
    };
    Some(Gain { source, data, count, amount: ordinary_count(data, recipient), existing_drops })
}

pub fn gain_after(gain: Gain, item: UnitItem, recipient: Unit, count: i32, allowed: bool) {
    if count > 0 {
        return;
    }
    SOURCES.lock().unwrap().gaining.remove(&address(item));
    if !allowed {
        return;
    }
    let key = if let Some(chest) = &gain.source.stolen {
        let mut new = drop_sources(recipient).into_iter().filter(|(item, key)| {
            item.m_item().as_instance().as_ptr() == gain.data.as_instance().as_ptr()
                && !gain.existing_drops.contains(key)
        });
        let Some((_, drop)) = new.next() else {
            fail("Thief chest pickup did not produce a marked item");
            return;
        };
        if new.next().is_some() {
            fail("Thief chest pickup produced ambiguous marked items");
            return;
        }
        format!("stolen:{drop}:{chest}")
    } else {
        gain.source.key
    };
    if gain.count != 1 || (gain.source.stolen.is_none()
        && gain.amount.is_some_and(|old| ordinary_count(gain.data, recipient) != Some(old + 1)))
    {
        fail("Reward insertion did not have a synchronous readback");
        return;
    }
    let result = context(gain.source.mission).and_then(|mut ctx| {
        ctx.claims.2.insert(key);
        write_claims(&ctx.claims)
    });
    if let Err(error) = result {
        fail(&error);
    }
}
