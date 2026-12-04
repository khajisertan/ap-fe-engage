//! Optional pre-load bypass for AP mission and exploration scenes.
use engage::app::{gameskip::GameSkip, scriptsystem::ScriptSystem};
use engage::moon_sharp::interpreter::dynvalue::DynValue;
use engage_ap_runtime::worker;
use serde_json::json;
use std::sync::atomic::{AtomicBool, Ordering};
use unity::{Array, IlInstance, OptionalMethod};

static ENABLED: AtomicBool = AtomicBool::new(false);

pub(super) fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

pub(super) fn toggle() {
    let enabled = !ENABLED.fetch_xor(true, Ordering::Relaxed);
    worker::log("cutscene_bypass_setting", json!({"enabled": enabled}));
}

type Scenes = (
    &'static str,
    &'static [&'static str],
    &'static [&'static str],
);

const PARALOGUE_GROUPS: [&str; 14] = [
    "S001", "S002", "S003", "S004", "S005", "S006", "S007", "S008", "S009", "S010", "S011", "S012",
    "S013", "S014",
];
const EMBLEM_TRIAL_PUPPETS: &[&str] = &["MID_OP1", "MID_ED1", "MID_LC1"];
const DIVINE_PUPPETS: &[&str] = &["MID_OP1", "MID_OP2", "MID_ED1", "MID_ED2"];

fn scenes(mission: u8) -> Option<Scenes> {
    // Only bypass reviewed presentation calls. The containing event still runs.
    Some(match mission {
        1 => ("M001", &["MID_OP2", "MID_OP3", "MID_ED1", "MID_ED3"], &["Scene01", "Scene02", "Scene03", "S04", "Scene04", "S05", "S06"]),
        2 => (
            "M002",
            &["MID_OP1", "MID_OP2", "MID_OP3", "MID_OP4", "MID_EV8_2", "MID_ED1", "MID_ED3", "MID_ED4"],
            &["Kengen01"],
        ),
        3 => (
            "M003",
            &["MID_OP1", "MID_ED1", "MID_ED4", "MID_ED5", "MID_ED6"],
            &["S07", "Scene05", "Scene30", "S09", "Scene06", "S08"],
        ),
        4 => ("M004", &["MID_OP1", "MID_ED1", "MID_ED2", "MID_ED3"], &["Scene07", "Kengen02", "S10"]),
        5 => (
            "M005",
            &["MID_OP1", "MID_OP3", "MID_OP4", "MID_ED1", "MID_ED2", "MID_ED3", "MID_ED4"],
            &["Scene08", "Scene09"],
        ),
        6 => ("M006", &["MID_OP1", "MID_OP2", "MID_OP3", "MID_ED1", "MID_ED2"], &["Kengen03"]),
        7 => (
            "M007",
            &["MID_OP1", "MID_OP2", "MID_OP2_2", "MID_ED1"],
            &["Scene10", "Scene11", "Scene12", "Scene13"],
        ),
        8 => (
            "M008",
            &["MID_OP1", "MID_OP2", "MID_OP3", "MID_OP4", "MID_OP5", "MID_EV7", "MID_ED1", "MID_ED2", "MID_ED3"],
            &["S11", "Kengen04", "S12", "Kengen05"],
        ),
        9 => ("M009", &["MID_OP1", "MID_ED1", "MID_TK1P", "MID_ED2"], &["S13", "Scene14"]),
        10 => (
            "M010",
            &["MID_OP1", "MID_OP2", "MID_ED1", "MID_ED2"],
            &["S14", "Scene15", "Scene16"],
        ),
        11 => ("M011", &["MID_ED1", "MID_ED2", "MID_ED3"], &["Kengen06", "Kengen07"]),
        12 => (
            "M012",
            &["MID_OP1", "MID_OP2", "MID_OP2_2", "MID_OP3", "MID_ED1", "MID_ED2", "MID_ED3"],
            &["Scene17"],
        ),
        13 => (
            "M013",
            &["MID_OP1", "MID_OP2", "MID_OP3", "MID_OP4", "MID_OP6", "MID_ED1"],
            &["S15", "Kengen08"],
        ),
        14 => (
            "M014",
            &["MID_OP1", "MID_OP2", "MID_OP3", "MID_OP4", "MID_ED1", "MID_ED2", "MID_ED3", "MID_ED4"],
            &["Kengen09"],
        ),
        15 => ("M015", &["MID_OP2", "MID_ED1", "MID_ED2"], &["Scene18", "Kengen10"]),
        16 => (
            "M016",
            &["MID_OP1", "MID_OP2", "MID_OP3", "MID_OP4", "MID_OP6", "MID_ED1", "MID_ED2"],
            &["Kengen11"],
        ),
        17 => ("M017", &["MID_OP1", "MID_OP2", "MID_ED1", "MID_ED3", "MID_ED4"], &["Scene19", "Scene20", "S16"]),
        18 => ("M018", &["MID_OP1", "MID_OP2", "MID_ED1", "MID_ED2"], &[]),
        19 => ("M019", &["MID_OP1", "MID_OP2", "MID_ED1", "MID_ED2"], &[]),
        20 => ("M020", &["MID_OP1", "MID_OP2", "MID_OP3", "MID_ED1", "MID_ED2", "MID_ED3", "MID_ED4"], &["Scene21"]),
        21 => (
            "M021",
            &[
                "MID_OP1",
                "MID_OP2",
                "MID_OP3",
                "MID_OP4",
                "MID_OP5",
                "MID_OP5_2",
                "MID_ED1",
                "MID_ED3",
            ],
            &["Scene22", "S17", "Scene23", "S18"],
        ),
        22 => (
            "M022",
            &[
                "MID_OP1", "MID_OP2", "MID_OP4", "MID_ED1", "MID_ED2", "MID_ED3",
            ],
            &["S19", "Scene24", "S20"],
        ),
        23 => ("M023", &["MID_OP1", "MID_OP2", "MID_ED1"], &["Scene25"]),
        24 => ("M024", &["MID_OP1", "MID_OP2", "MID_OP3", "MID_ED1", "MID_ED2", "MID_ED3", "MID_ED4"], &[]),
        25 => ("M025", &["MID_OP1", "MID_OP2", "MID_ED2"], &["Scene26", "Scene27"]),
        26 => (
            "M026",
            &[
                "MID_OP2", "MID_OP3", "MID_ED1", "MID_ED2", "MID_ED3", "MID_ED4",
            ],
            &["Scene32", "S21", "Scene28", "Scene29", "Scene31"],
        ),
        101 => ("S001", &["MID_OP1", "MID_ED4"], &[]),
        102 => ("S002", &["MID_OP1", "MID_ED1", "MID_ED2", "MID_ED3"], &[]),
        103..=114 => (
            PARALOGUE_GROUPS[(mission - 101) as usize],
            EMBLEM_TRIAL_PUPPETS,
            &[],
        ),
        115 => ("S015", &["MID_OP1", "MID_ED1"], &[]),
        116 => ("G001", DIVINE_PUPPETS, &["Kengen14"]),
        117 => ("G002", DIVINE_PUPPETS, &["Kengen15"]),
        118 => ("G003", &["MID_OP1", "MID_OP2", "MID_ED1"], &["Kengen19"]),
        119 => ("G004", DIVINE_PUPPETS, &["Kengen16"]),
        120 => ("G005", DIVINE_PUPPETS, &["Kengen17"]),
        121 => ("G006", DIVINE_PUPPETS, &["Kengen18"]),
        122 => (
            "E001",
            &[
                "MID_OP2", "MID_OP3", "MID_OP4", "MID_ED1", "MID_ED2", "MID_ED3",
            ],
            &["Narration01"],
        ),
        123 => (
            "E002",
            &["MID_OP2", "MID_OP3", "MID_ED1", "MID_ED2", "MID_ED3"],
            &["Narration02"],
        ),
        124 => (
            "E003",
            &["MID_OP2", "MID_OP3", "MID_ED1", "MID_ED2", "MID_ED3"],
            &["Narration03"],
        ),
        125 => (
            "E004",
            &[
                "MID_OP2", "MID_OP3", "MID_OP4", "MID_ED1", "MID_ED2", "MID_ED3", "MID_ED4",
            ],
            &["Narration04"],
        ),
        126 => (
            "E005",
            &[
                "MID_OP2", "MID_OP3", "MID_OP4", "MID_OP5", "MID_OP6", "MID_ED1", "MID_ED2",
                "MID_ED3", "MID_ED4", "MID_ED5", "MID_ED6",
            ],
            &["Narration05"],
        ),
        // FX6's later ending scenes run in the Somniel.
        127 => (
            "E006",
            &["MID_OP2", "MID_OP3", "MID_OP4", "MID_ED1"],
            &["Narration06"],
        ),
        _ => return None,
    })
}

fn active_scenes() -> Option<(u8, Scenes)> {
    if !crate::routing::enabled() {
        return None;
    }
    let mission = crate::routing::active_mission();
    scenes(mission).map(|scenes| (mission, scenes))
}

fn bypass(mission: u8, kind: &str, scene: &str) -> bool {
    let enabled = enabled();
    worker::log(
        "cutscene_bypass_command",
        json!({"mission": mission, "kind": kind, "scene": scene, "bypassed": enabled}),
    );
    enabled
}

#[skyline::hook(offset = 0x1ed8e20)]
fn puppet_demo(args: Array<DynValue>, method: OptionalMethod) {
    if let Some((mission, (group, puppets, _))) = active_scenes() {
        if crate::ownership::string(args, 0) == group {
            let scene = crate::ownership::string(args, 1);
            if puppets.contains(&scene.as_str()) && bypass(mission, "puppet", &scene) {
                return;
            }
        }
    }
    call_original!(args, method);
}

#[skyline::hook(offset = 0x1ed8ef0)]
fn movie(args: Array<DynValue>, method: OptionalMethod) {
    if let Some((mission, (_, _, movies))) =
        active_scenes().filter(|(_, (_, _, movies))| !movies.is_empty())
    {
        let scene = crate::ownership::string(args, 0);
        if movies.contains(&scene.as_str()) && bypass(mission, "movie", &scene) {
            // Keep the native Movie command's skip-state reset.
            GameSkip::escape();
            return;
        }
    }
    call_original!(args, method);
}

#[skyline::hook(offset = 0x24e06a0)]
fn load_puppet_scene(sequence: IlInstance, method: OptionalMethod) {
    log_scene_load("puppet");
    call_original!(sequence, method);
}

#[skyline::hook(offset = 0x2780320)]
fn load_movie_scene(sequence: IlInstance, method: OptionalMethod) {
    log_scene_load("movie");
    call_original!(sequence, method);
}

fn log_scene_load(kind: &str) {
    if let Some((mission, _)) = active_scenes() {
        worker::log(
            "cutscene_scene_load",
            json!({"mission": mission, "kind": kind}),
        );
    }
}

pub(super) fn install() -> bool {
    let base = unity::module_base();
    if ScriptSystem::puppet_demo_method_info().method_ptr as usize != base + 0x1ed8e20
        || ScriptSystem::movie_method_info().method_ptr as usize != base + 0x1ed8ef0
        || GameSkip::escape_method_info().method_ptr as usize != base + 0x2286470
    {
        worker::log("cutscene_bypass_hooks_unavailable", json!({}));
        return false;
    }
    skyline::install_hooks!(puppet_demo, movie, load_puppet_scene, load_movie_scene);
    worker::log("cutscene_bypass_hooks_ready", json!({}));
    true
}
