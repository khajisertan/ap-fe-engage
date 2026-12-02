//! Fixture-only appearance override. Keep the accepted AssetTable intact.

use engage::app::{
    assettable::{AssetTable_Result, IAssetTable_ResultMethods},
    gameuserdata::{GameUserData, IGameUserDataMethods},
    itemdata::{IItemDataMethods, ItemData, ItemData_Kinds},
    jobdata::IJobDataMethods,
    persondata::IPersonDataMethods,
    singletonclass_1::ISingletonClass_1Methods,
    unit::{IUnitMethods, Unit},
};
use engage::system::collections::generic::list_1::IList_1Methods;
use engage_ap_runtime::worker;
use serde_json::json;
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU64, Ordering};
use unity::{Array, Cast, Il2CppString, OptionalMethod};

struct Outfit {
    pid: &'static str,
    job: &'static str,
    gender: i32,
    map_body: &'static str,
    map_mount: &'static str,
    map_animation: &'static str,
    wing_scale: Option<f32>,
    battle_dress: &'static str,
    mount_rig: &'static str,
    mount_dress: &'static str,
    flying_animations: Option<FlyingAnimations>,
}

struct FlyingAnimations {
    idle: &'static str,
    tome: &'static str,
    staff: &'static str,
}

const OUTFITS: [Outfit; 4] = [
    Outfit {
        pid: "PID_ヴェイル", job: "JID_リンドブルム", gender: 2,
        map_body: "oBody_Lnd1DF_c350", map_mount: "oBody_Lnd0DR_c350",
        map_animation: "UAS_Lnd1DF", wing_scale: Some(0.5),
        battle_dress: "uBody_Lnd1DF_c350", mount_rig: "uRig_DragR", mount_dress: "uBody_Lnd0DR_c350",
        flying_animations: Some(FlyingAnimations {
            idle: "Lnd1DF-No1_c350_N", tome: "Lnd1DF-Mg1_c350_M", staff: "Lnd1DF-Rd1_c350_N",
        }),
    },
    Outfit {
        pid: "PID_ラピス", job: "JID_スレイプニル", gender: 2,
        map_body: "oBody_Slp1EF_c351", map_mount: "oBody_Slp0ER_c351",
        map_animation: "UAS_Slp1EF", wing_scale: Some(0.6),
        battle_dress: "uBody_Slp1EF_c351", mount_rig: "uRig_PegaR", mount_dress: "uBody_Slp0ER_c351",
        flying_animations: Some(FlyingAnimations {
            idle: "Wng0EF-No1_c000_N", tome: "Slp1EF-Mg1_c351_M", staff: "Slp1EF-Rd1_c351_N",
        }),
    },
    Outfit {
        pid: "PID_リンデン", job: "JID_クピードー", gender: 1,
        map_body: "oBody_Cpd1BM_c400", map_mount: "oBody_Cpd0BR_c400",
        map_animation: "UAS_Cpd1BM", wing_scale: None,
        battle_dress: "uBody_Cpd1BM_c400", mount_rig: "uRig_HorsR", mount_dress: "uBody_Cpd0BR_c400",
        flying_animations: None,
    },
    Outfit {
        pid: "PID_グレゴリー", job: "JID_アヴニール", gender: 1,
        map_body: "oBody_Avn1BM_c100", map_mount: "oBody_Avn0BR_c100",
        map_animation: "UAS_Avn1BM", wing_scale: None,
        battle_dress: "uBody_Avn1BM_c100", mount_rig: "uRig_HorsR", mount_dress: "uBody_Avn0BR_c100",
        flying_animations: None,
    },
];

static ARMED: AtomicBool = AtomicBool::new(false);
static OBSERVED: AtomicU16 = AtomicU16::new(0);
static LOOKUPS: AtomicU64 = AtomicU64::new(0);

pub fn arm() {
    OBSERVED.store(0, Ordering::Relaxed);
    LOOKUPS.store(0, Ordering::Relaxed);
    ARMED.store(true, Ordering::Relaxed);
}

pub fn reset() {
    ARMED.store(false, Ordering::Relaxed);
}

// Engage 2.0.0 AssetTable.Result.Setup(Mode, Unit, ItemData, Conditions).
#[skyline::hook(offset = 0x01bb2430)]
fn setup(
    this: AssetTable_Result,
    mode: i32,
    unit: Unit,
    equipped: ItemData,
    conditions: Array<Il2CppString>,
    method: OptionalMethod,
) -> AssetTable_Result {
    let result = call_original!(this, mode, unit, equipped, conditions, method);
    if !ARMED.load(Ordering::Relaxed) || result.is_null() || unit.is_null() {
        return result;
    }
    let user = GameUserData::get_instance();
    if user.is_null() {
        return result;
    }
    let person = unit.get_person();
    let job = unit.get_job();
    if person.is_null() || job.is_null() || person.get_pid().is_null() || job.get_jid().is_null() {
        return result;
    }
    let pid = person.get_pid().to_string();
    let jid = job.get_jid().to_string();
    let Some((index, outfit)) = OUTFITS.iter().enumerate()
        .find(|(_, outfit)| outfit.pid == pid && outfit.job == jid)
    else {
        return result;
    };
    let sequence = user.get_sequence().value;
    let force = unit.get_force_type().value;
    let gender = unit.get_dress_gender().value;
    let special_outfit = unit.is_engaging_2()
        || (!conditions.is_null() && conditions.iter().any(|flag| {
            !flag.is_null() && matches!(flag.to_string().as_str(),
                "私服" | "エンゲージ中" | "エンゲージ技" | "エンゲージ合体技")
        }));
    // Deployment can resolve reserve actors before they move to the player force.
    // The Somniel roster also requests combat-mode models for mounted previews.
    let supported_view = matches!((sequence, mode), (2 | 3, 1 | 2) | (4, 2));
    let apply = supported_view && matches!(force, 0 | 3) && gender == outfit.gender
        && !special_outfit;
    let flying_animation = outfit.flying_animations.as_ref().filter(|_| apply && mode == 2)
        .map(|animations| {
            let kind = if equipped.is_null() { ItemData_Kinds::none() } else { equipped.get_kind() };
            match kind {
                kind if kind == ItemData_Kinds::magic() => animations.tome,
                kind if kind == ItemData_Kinds::rod() => animations.staff,
                _ => animations.idle,
            }
        });
    if (0..4).contains(&mode) && (2..=4).contains(&sequence) {
        let bit = 1u64 << (index * 12 + (sequence as usize - 2) * 4 + mode as usize);
        if LOOKUPS.fetch_or(bit, Ordering::Relaxed) & bit == 0 {
            let dress = result.get_dress_model();
            let body = result.get_body_model();
            worker::log("mounted_outfit_lookup", json!({
                "pid": pid, "mode": mode, "sequence": sequence, "force": force,
                "gender": gender, "special_outfit": special_outfit, "apply": apply,
                "native_dress": (!dress.is_null()).then(|| dress.to_string()),
                "native_body": (!body.is_null()).then(|| body.to_string()),
                "flying_animation": flying_animation,
            }));
        }
    }
    if !apply {
        return result;
    }
    if mode == 1 {
        result.set_body_model(outfit.map_body);
        result.set_ride_model(outfit.map_mount);
        result.set_body_anim(outfit.map_animation);
        if let Some(scale) = outfit.wing_scale {
            result.set_map_scale_wing(scale);
        }
    } else {
        result.set_dress_model(outfit.battle_dress);
        result.set_ride_model(outfit.mount_rig);
        result.set_ride_dress_model(outfit.mount_dress);
        if let Some(animation) = flying_animation {
            // The inherited infantry animation has no tracks for the flying mount.
            result.set_body_anim(animation);
            let animations = result.get_body_anims();
            if !animations.is_null() {
                animations.clear();
                animations.add(animation.into());
            }
        }
    }
    let bit = 1 << (2 * index + (mode - 1) as usize);
    if OBSERVED.fetch_or(bit, Ordering::Relaxed) & bit == 0 {
        worker::log("mounted_outfit_override", json!({"pid": pid, "jid": jid, "mode": mode}));
    }
    result
}

pub fn install() {
    skyline::install_hooks!(setup);
}
