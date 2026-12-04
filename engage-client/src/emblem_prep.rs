use engage::app::{
    gameuserdata::{GameUserData, GameUserData_Sequences, IGameUserDataMethods},
    ringselectmenu::RingSelectMenu_RingMenuItem,
    singletonclass_1::ISingletonClass_1Methods,
};
use engage_ap_runtime::worker;
use serde_json::json;
use std::sync::atomic::{AtomicBool, Ordering};
use unity::Cast;

const HERO_BRANCH: usize = 0x1d61204;
const MARTH_COMPARE_SETUP: usize = 0x1d6134c;

fn in_ap_chapter22_prep() -> bool {
    if !crate::routing::enabled() || crate::routing::active_mission() != 22 {
        return false;
    }
    let user = GameUserData::get_instance();
    !user.is_null() && user.get_sequence().value == GameUserData_Sequences::sortie().value
}

// CalcAttribute has already matched the native Chapter 22 restriction here.
// Suppress its IsHero result so the existing eligibility checks still run.
#[skyline::hook(offset = 0x1d61204, inline)]
fn chapter22_hero_ring_lock(ctx: &mut skyline::hooks::InlineCtx) {
    if ctx.registers[0].w() & 1 == 0 || !in_ap_chapter22_prep() {
        return;
    }

    ctx.registers[0].set_w(0);
    static LOGGED: AtomicBool = AtomicBool::new(false);
    if !LOGGED.swap(true, Ordering::Relaxed) {
        worker::log("chapter22_prep_emblem_lock_bypassed", json!({}));
    }
}

// X0 holds the candidate GID for this comparison only. Comparing null
// against the Marth literal falls through to ordinary eligibility checks.
#[skyline::hook(offset = 0x1d6134c, inline)]
fn chapter22_marth_ring_lock(ctx: &mut skyline::hooks::InlineCtx) {
    if ctx.registers[0].x() == 0 || !in_ap_chapter22_prep() {
        return;
    }

    ctx.registers[0].set_x(0);
    static LOGGED: AtomicBool = AtomicBool::new(false);
    if !LOGGED.swap(true, Ordering::Relaxed) {
        worker::log("chapter22_prep_marth_lock_bypassed", json!({}));
    }
}

pub(super) fn install() {
    let base = unity::module_base();
    // BL PersonData.IsHero followed by TBNZ W0, #0, disabled.
    let hero_site = unsafe { ((base + HERO_BRANCH - 4) as *const [u32; 2]).read() };
    // Validate the literal setup, comparison call, and original back edge.
    let marth_site = unsafe { ((base + MARTH_COMPARE_SETUP) as *const [u32; 6]).read() };
    if RingSelectMenu_RingMenuItem::calc_attribute_method_info().method_ptr as usize
        != base + 0x1d60e90
        || hero_site != [0x940723ac, 0x370007e0]
        || marth_site
            != [
                0x900229a8, 0xf9443908, 0xf9400101, 0xaa1f03e2, 0x946841e5, 0x3607e500,
            ]
    {
        worker::log("chapter22_prep_emblem_hook_unavailable", json!({}));
        return;
    }

    skyline::install_hooks!(chapter22_hero_ring_lock, chapter22_marth_ring_lock);
}
