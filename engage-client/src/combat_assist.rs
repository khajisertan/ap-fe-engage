//! Local, session-scoped combat assistance for playtesting.
use engage::app::{
    battlecalculator::{BattleCalculator, IBattleCalculatorMethods},
    battleinfo::IBattleInfoMethods,
    battleinfoside::{BattleInfoSide, IBattleInfoSideMethods},
    battlescene::BattleScene_Result,
    battleside::BattleSide_Type,
    gameuserdata::{GameUserData, IGameUserDataMethods},
    persondata::IPersonDataMethods,
    singletonclass_1::ISingletonClass_1Methods,
    unit::{IUnitMethods, Unit},
};
use engage_ap_runtime::worker;
use serde_json::json;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex,
};
use unity::{Cast, OptionalMethod, SystemObject};

const ATTACK_BONUS: i32 = 99;
static REPORTED_OUTGOING: AtomicBool = AtomicBool::new(false);
static REPORTED_INCOMING: AtomicBool = AtomicBool::new(false);
static REPORTED_BACKUP: AtomicBool = AtomicBool::new(false);
static REPORTED_FX4_OUTGOING: AtomicBool = AtomicBool::new(false);
static REPORTED_FX4_INCOMING: AtomicBool = AtomicBool::new(false);
static INSTALLED: AtomicBool = AtomicBool::new(false);

// Scope the HP hook to the defender of an ordinary attack calculation.
static TARGETS: Mutex<Vec<(usize, bool, bool)>> = Mutex::new(Vec::new());

static ENABLED: AtomicBool = AtomicBool::new(cfg!(feature = "combat-assist"));

pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

pub fn toggle() {
    ENABLED.fetch_xor(true, Ordering::Relaxed);
    worker::log("combat_assist_setting", json!({"enabled":enabled()}));
}

fn active() -> bool {
    if !enabled() || !crate::routing::enabled() || crate::routing::active_mission() == 0 {
        return false;
    }
    let user = GameUserData::get_instance();
    !user.is_null() && user.get_sequence().value == 3
}

pub fn gradlon_hazard_active() -> bool {
    matches!(crate::routing::active_mission(), 23 | 25) && active()
}

fn force(unit: Unit, expected: i32) -> bool {
    !unit.is_null() && unit.get_force_type().value == expected
}

fn fx4_yellow(unit: Unit) -> bool {
    // FX4 uses the engine's ally force slot for the hostile yellow army.
    crate::routing::active_mission() == 125 && force(unit, 2)
}

fn hostile(unit: Unit) -> bool {
    force(unit, 1) || fx4_yellow(unit)
}

fn protected_escort(unit: Unit) -> bool {
    let escort = match crate::routing::active_mission() {
        15 => engage_ap_campaign_core::guests::SEADALL,
        19 => engage_ap_campaign_core::guests::SAPHIR,
        _ => return false,
    };
    force(unit, 2)
        && !unit.get_person().is_null()
        && unit.get_person().get_pid().to_string() == escort
}

pub(super) fn with_attack(
    calculator: BattleCalculator,
    side: BattleSide_Type,
    original: impl FnOnce() -> bool,
) -> bool {
    if !active() {
        return original();
    }
    let reverse = if side == BattleSide_Type::offense() {
        BattleSide_Type::defense()
    } else if side == BattleSide_Type::defense() {
        BattleSide_Type::offense()
    } else {
        return original();
    };
    let defender = calculator.get_side_3(reverse);
    let target = if defender.is_null() {
        None
    } else {
        let attacker = calculator.get_unit_2(side);
        let target = defender.get_unit();
        let ptr = defender.as_instance().as_ptr() as usize;
        if force(attacker, 0) && hostile(target) {
            Some((ptr, true, fx4_yellow(target)))
        } else if hostile(attacker)
            && (force(target, 0) || protected_escort(target))
        {
            Some((ptr, false, fx4_yellow(attacker)))
        } else {
            None
        }
    };
    let Some(target) = target else {
        return original();
    };
    TARGETS.lock().unwrap().push(target);
    let result = original();
    let mut targets = TARGETS.lock().unwrap();
    if let Some(index) = targets.iter().rposition(|entry| *entry == target) {
        targets.remove(index);
    }
    result
}

// CommitHp consumes the damage field and clamps HP before the native defeat check.
#[skyline::hook(offset = 0x1e88580)]
fn commit_hp(defender: BattleInfoSide, method: OptionalMethod) -> i32 {
    let ptr = defender.as_instance().as_ptr() as usize;
    let target = TARGETS
        .lock()
        .unwrap()
        .iter()
        .rev()
        .find(|entry| entry.0 == ptr)
        .copied();
    let Some((_, outgoing, fx4_yellow)) = target else {
        return call_original!(defender, method);
    };
    let info = defender.get_info();
    if info.is_null() {
        return call_original!(defender, method);
    }

    let flags = info.get_scene_result().value;
    let hits = BattleScene_Result::hit().value | BattleScene_Result::critical().value;
    let guarded = BattleScene_Result::guard().value
        | BattleScene_Result::chain_guard().value
        | BattleScene_Result::dual_guard().value
        | BattleScene_Result::ignore().value;
    let before = defender.get_damage();
    if before >= 0 && flags & hits != 0 && flags & guarded == 0 {
        let after = if outgoing {
            before.saturating_add(ATTACK_BONUS)
        } else {
            0
        };
        let reported = match (outgoing, fx4_yellow) {
            (true, true) => &REPORTED_FX4_OUTGOING,
            (false, true) => &REPORTED_FX4_INCOMING,
            (true, false) => &REPORTED_OUTGOING,
            (false, false) => &REPORTED_INCOMING,
        };
        defender.set_damage(after);
        if after != before && !reported.swap(true, Ordering::Relaxed) {
            worker::log(
                "combat_assist_hit",
                json!({
                    "mission":crate::routing::active_mission(), "before":before, "after":after,
                    "fx4_yellow":fx4_yellow
                }),
            );
        }
    }
    call_original!(defender, method)
}

// The native function only runs backup attacks on the offense side.
#[skyline::hook(offset = 0x246f690)]
fn chain_attack(
    calculator: BattleCalculator,
    side: BattleSide_Type,
    method: OptionalMethod,
) -> bool {
    if active() && side == BattleSide_Type::offense() && hostile(calculator.get_unit_2(side)) && {
        let target = calculator.get_unit_2(BattleSide_Type::defense());
        force(target, 0) || protected_escort(target)
    } {
        if !REPORTED_BACKUP.swap(true, Ordering::Relaxed) {
            worker::log(
                "combat_assist_enemy_backup_suppressed",
                json!({
                    "mission":crate::routing::active_mission()
                }),
            );
        }
        return false;
    }
    call_original!(calculator, side, method)
}

pub fn install() {
    if INSTALLED.swap(true, Ordering::Relaxed) {
        return;
    }
    skyline::install_hooks!(commit_hp, chain_attack);
    worker::log(
        "combat_assist_ready",
        json!({
            "scope":"campaign_battles", "attack_bonus":ATTACK_BONUS, "incoming_cap":0
        }),
    );
}
