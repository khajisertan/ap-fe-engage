//! Give reclassed Fell Children a valid transformed actor in cinematic combat.
use engage::app::{
    jobdata::IJobDataMethods,
    persondata::{IPersonDataMethods, PersonData},
    structdata_1::{IStructData_1Methods, StructData_1},
};
use engage::combat::{
    charactergamestatus::{CharacterGameStatus, ICharacterGameStatusMethods},
    combatrecord::CombatRecord,
};
use engage_ap_runtime::worker;
use skyline::hooks::InlineCtx;
use unity::{Cast, FromIlInstance, Il2CppString, IlInstance, SystemObject};

// Both 2.0.0 importers have finished building the dragon PID in x22 here.
// x20 is the current CharacterGameStatus. The next instructions load the
// method info, move x22 to x0 and call PersonData.Get for AssetTable.Setup.
// Replace only this lookup argument. Never edit the combatant or the save.
fn resolve(ctx: &mut InlineCtx, path: &str) {
    if crate::routing::active_mission() == 0 {
        return;
    }
    let status = CharacterGameStatus::from_il_instance(IlInstance::from_raw(
        ctx.registers[20].x() as *mut ()
    ));
    let requested =
        Il2CppString::from_il_instance(IlInstance::from_raw(ctx.registers[22].x() as *mut ()));
    if status.is_null() || requested.is_null() {
        return;
    }
    let job = status.get_job();
    if job.is_null() || job.get_jid().is_null() {
        return;
    }
    let job = job.get_jid().to_string();
    let Some(form) = crate::dragon_form_policy::fallback(&requested.to_string(), &job) else {
        return;
    };
    // Respect any existing personal dragon supplied by the game or another mod.
    if !StructData_1::<PersonData>::try_get(requested).is_null() {
        return;
    }
    let dragon = StructData_1::<PersonData>::try_get(form.into());
    if dragon.is_null() || dragon.get_pid().is_null() {
        return;
    }
    ctx.registers[22].set_x(dragon.get_pid().as_instance().as_ptr() as u64);
    worker::log(
        "combat_dragon_form",
        serde_json::json!({
            "path":path, "requested":requested.to_string(), "job":job, "form":form
        }),
    );
}

#[skyline::hook(offset = 0x2928984, inline)]
fn main_actor(ctx: &mut InlineCtx) {
    resolve(ctx, "main");
}

#[skyline::hook(offset = 0x2928e58, inline)]
fn chain_actor(ctx: &mut InlineCtx) {
    resolve(ctx, "chain");
}

pub fn install() {
    let base = unity::module_base();
    if CombatRecord::import_master_units_from_game_method_info().method_ptr as usize
        == base + 0x2927bd0
        && CombatRecord::import_chain_units_from_game_method_info().method_ptr as usize
            == base + 0x2927ca0
    {
        skyline::install_hooks!(main_actor, chain_actor);
    } else {
        worker::log(
            "combat_dragon_form_unavailable",
            serde_json::json!({"reason":"native method mismatch"}),
        );
    }
}
