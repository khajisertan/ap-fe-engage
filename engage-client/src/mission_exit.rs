//! Voluntary Retreat and non-victory hub exits for bound AP battles.
use engage::{
    app::{
        basicdialog::{BasicDialog, IBasicDialogMethods},
        basicdialogcontent::BasicDialogContent,
        basicdialogitem::IBasicDialogItem,
        basicdialogitemno::BasicDialogItemNo,
        basicmenu::{BasicMenu_Result,IBasicMenu},
        basicmenuitem::{BasicMenuItem, IBasicMenuItemMethods},
        sortietopmenu::SortieTopMenu_BackMenuItem,
        sortiesequence::SortieSequence_Label,
        chapterdata::IChapterDataMethods,
        gamemode::GameMode,
        gameuserdata::{GameUserData, IGameUserDataMethods},
        gameuserrestartdata::{GameUserRestartData, GameUserRestartData_Targtes},
        mainsequence::{MainSequence, MainSequence_Label},
        maprestartmenu::{MapRestartMenu, MapRestartMenu_ConfirmRestartItemYes as RetryItem, IMapRestartMenu_ConfirmRestartItemYes},
        mapsequence::{IMapSequence, MapSequence, MapSequence_Label},
        mapsequencehuman::MapSequenceHuman_Label,
        mapsituation::{IMapSituationMethods, MapSituation},
        procinst::{IProcInstMethods, ProcInst},
        singletonclass_1::ISingletonClass_1Methods,
        yesmenuitem::{IYesMenuItemMethods, YesMenuItem},
    },
    system::{action::Action, collections::generic::{list_1::List_1, IList_1Methods}, valuetype::ValueType},
};
use engage_ap_campaign_core::dlc_routes::is_xenologue;
use engage_ap_runtime::{campaign as ui, worker};
use serde_json::json;
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use unity::{Cast, ClassIdentity, FromIlInstance, IlInstance, IlNull, OptionalMethod, SystemObject};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cause {
    Retreat,
    PreparationRetreat,
    Defeat,
}

mod classic_retreat;
pub(crate) use classic_retreat::{record_retreat_roster,launch_roster};

struct Exit {
    casualties: Option<classic_retreat::Preview>,
    mission: u8,
    binding: String,
    attempt: u64,
    cause: Cause,
    map: usize,
    map_ended: bool,
    checkpoint_restored: bool,
}

struct DefeatReturn {
    mission: u8,
    attempt: (String, u64),
    restored: bool,
}
static DEFEAT_RETURN: Mutex<Option<DefeatReturn>> = Mutex::new(None);

static READY: AtomicBool = AtomicBool::new(false);
// The native checkpoint loader can run on a different thread from the menus.
static EXIT: Mutex<Option<Exit>> = Mutex::new(None);
thread_local! {
    static RESTART_DIALOG: Cell<bool> = const { Cell::new(false) };
}

pub fn reset() {
    DEFEAT_RETURN.lock().unwrap().take();
    EXIT.lock().unwrap().take();
    RESTART_DIALOG.set(false);
}

pub(crate) fn map_ancestor(mut proc: ProcInst) -> Option<MapSequence> {
    for _ in 0..24 {
        if proc.is_null() { break; }
        if proc.get_class().raw().get_name() == "MapSequence" {
            return Some(unsafe { proc.cast::<MapSequence>() });
        }
        proc = proc.get_super();
    }
    None
}

fn available(cause: Cause) -> Option<u8> {
    let mission = crate::routing::active_mission();
    if !READY.load(Ordering::Relaxed)
        || !crate::missions::enabled()
        || !crate::general_grants::blocks_missions()
        || !crate::routing_policy::supported_battle(mission)
        || EXIT.lock().unwrap().is_some()
        || crate::mission_exit_audit::witnessed_victory(mission)
    {
        return None;
    }
    let user = GameUserData::get_instance();
    let situation = MapSituation::get_instance();
    if user.is_null() || user.get_chapter().is_null() || situation.is_null()
        || !(user.get_game_mode() == GameMode::casual() || (user.get_game_mode() == GameMode::classic() && (cause != Cause::Defeat || is_xenologue(mission) || GameUserRestartData::is_enable(GameUserRestartData_Targtes::sortie()))))
        || !(user.get_sequence().value == 3 || (cause == Cause::PreparationRetreat && user.get_sequence().value == 2))
        || user.get_chapter().get_cid().to_string() != engage_ap_campaign_core::mission::chapter_id(mission)
        || GameUserRestartData::get_target() != GameUserRestartData_Targtes::none()
        || situation.is_complete()
        || situation.is_game_over() != (cause == Cause::Defeat)
        || (cause == Cause::Retreat && !situation.is_human_player_2())
        || (is_xenologue(mission)
            && (!(user.is_evil_map() || user.is_recollection_map())
                || !GameUserRestartData::is_enable(GameUserRestartData_Targtes::chapter())))
    {
        return None;
    }
    Some(mission)
}

fn box_label<T: ClassIdentity>(value: i32) -> ValueType {
    unsafe {
        let box_enum: extern "C" fn(*const unity::il2cpp::Il2CppClass, *const i32) -> IlInstance =
            std::mem::transmute(unity::module_base() + 0x4921c0);
        ValueType::from_il_instance(box_enum(T::class().raw(), &value))
    }
}

fn accept(cause: Cause, parent: ProcInst) -> Result<(), String> {
    // Check before guest cleanup, checkpoint work, or native map teardown.
    // A failed AP loot conversion can have awarded an unsaved native fallback.
    
    if crate::loot_checks::recovery_blocked() {
        return Err("AP loot recovery failed. Close without saving and load before collecting it.".into());
    }
    let mission = available(cause).ok_or("AP return is unavailable at this point in battle")?;
    let map = map_ancestor(parent).ok_or("Active map process not found")?;
    if map.m_is_completed() {
        return Err("The map already completed".into());
    }
    let (binding, attempt) = crate::missions::exit_attempt(mission)?;
    let label = box_label::<MapSequence_Label>(MapSequence_Label::end().value);
    if label.is_null() {
        return Err("Native map exit label unavailable".into());
    }
    let map_proc: ProcInst = map.into();
    let mut child = map_proc.get_child();
    let mut human_exit = None;
    for _ in 0..24 {
        if child.is_null() { break; }
        if child.get_class().raw().get_name() == "MapSequenceHuman" {
            let end = box_label::<MapSequenceHuman_Label>(MapSequenceHuman_Label::end().value);
            if end.is_null() { return Err("Native player-turn exit label unavailable".into()); }
            human_exit = Some((child, end));
            break;
        }
        child = child.get_next();
    }
    if cause == Cause::PreparationRetreat {
        let sortie = sortie_ancestor(parent).ok_or("Active preparations process not found")?;
        let end = box_label::<SortieSequence_Label>(SortieSequence_Label::end().value);
        if end.is_null() { return Err("Native preparations exit label unavailable".into()); }
        human_exit = Some((sortie, end));
    }
    if cause == Cause::Retreat && human_exit.is_none() {
        return Err("Active player-turn process not found".into());
    }
    let casualties = classic_retreat::confirmed(cause,mission)?;
    crate::mission_exit_audit::restart(mission, "before_ap_hub_exit", json!({"cause":format!("{cause:?}"),"attempt_id":attempt}));
    if !crate::guest_runtime::before_transition(8) {
        return Err("Guest cleanup refused AP return. Close without saving.".into());
    }
    // Map teardown processes inventories of units still in the Dead force.
    // Restore ordinary-map casualties while they still carry their actual gear.
    // Xenologues replace the roster from a native checkpoint at the root.
    if let Some(preview) = &casualties {
        preview.log_inventory("before_map_end");
        if !is_xenologue(mission) { preview.settle()?; }
    }
    crate::recruits::restore_ally_actions();
    crate::mission_exit_audit::clear_victory();
    *EXIT.lock().unwrap() = Some(Exit {
        casualties, mission, binding, attempt, cause, map: map.as_instance().as_ptr() as usize,
        map_ended: false, checkpoint_restored: false,
    });
    // Native Surrender ends the human child before jumping its map parent.
    // A parent jump on its own leaves it waiting even after menus are closed.
    if let Some((human, end)) = human_exit {
        human.jump_2(end);
    }
    if !map_proc.try_jump(label) {
        reset();
        return Err("Native map teardown refused AP return. Close without saving.".into());
    }
    
    crate::death_link::end_battle();
    if matches!(cause, Cause::Retreat | Cause::PreparationRetreat) {
        if let Some((human, _)) = human_exit {
            let armed = parent.try_cast::<engage::app::basicmenu::BasicMenu>()
                .is_some_and(|menu| crate::menu_teardown::arm_until(menu, human));
            worker::log("ph11_retreat_menu_close_armed", json!({"armed":armed}));
        }
    }
    worker::log("ph11_hub_exit_queued", json!({"mission":mission,"attempt_id":attempt,"cause":format!("{cause:?}"),"human_end":human_exit.is_some()}));
    Ok(())
}

fn confirm(cause: Cause, item: YesMenuItem) -> BasicMenu_Result {
    match accept(cause, item.get_menu().into()) {
        Ok(()) => BasicMenu_Result::close_all_decide(),
        Err(error) => {
            ui::delivery_blocked(&error);
            worker::log("ph11_hub_exit_refused", json!({"reason":error,"cause":format!("{cause:?}")}));
            BasicMenu_Result::se_miss()
        }
    }
}

extern "C" fn retreat_yes(item: YesMenuItem, _: OptionalMethod) -> BasicMenu_Result {
    confirm(Cause::Retreat, item)
}

extern "C" fn defeat_yes(item: YesMenuItem, _: OptionalMethod) -> BasicMenu_Result {
    confirm(Cause::Defeat, item)
}
extern "C" fn prep_yes(item: YesMenuItem, _: OptionalMethod) -> BasicMenu_Result {
    confirm(Cause::PreparationRetreat, item)
}

fn choice(text: &str, cause: Cause) -> Option<BasicMenuItem> {
    let item = YesMenuItem::instantiate()?;
    IYesMenuItemMethods::ctor(item, Action::null());
    item.set_m_text(text.into());
    item.override_class().override_virtual_method("ACall", match cause {
        Cause::Retreat => unity::method_info!(retreat_yes, 0),
        Cause::PreparationRetreat => unity::method_info!(prep_yes, 0),
        Cause::Defeat => unity::method_info!(defeat_yes, 0),
    });
    Some(item.into())
}

pub fn retreat_available()->bool { available(Cause::Retreat).is_some() }

pub fn open_retreat(parent: ProcInst) -> bool {
    open_retreat_dialog(parent, Cause::Retreat)
}

fn open_retreat_dialog(parent: ProcInst, cause: Cause) -> bool {
    let Some(mission) = available(cause) else { return false; };
    if parent.is_null() || !parent.get_child().is_null() || map_ancestor(parent).is_none() {
        return false;
    }
    let warning = match classic_retreat::preview(cause, mission) {
        Ok(preview) => classic_retreat::remember(preview),
        Err(error) => { ui::delivery_blocked(&error); return false; }
    };
    let Some(retreat) = choice("Retreat", cause) else { return false; };
    let items = List_1::<BasicMenuItem>::new();
    items.add(retreat);
    // Keep the requested native-looking order; explicitly reserve the safe row.
    items.add(BasicDialogItemNo::new_2(if cause == Cause::PreparationRetreat { "Keep preparing" } else { "Keep fighting" }.into()).into());
    let dialog = BasicDialog::create_basic_dialog_bind(parent, items);
    if dialog.is_null() { return false; }
    dialog.set_m_reserved_select_index(1);
    dialog.set_m_reserved_scroll_index(0);
    dialog.set_text(if let Some(text) = warning.as_deref() { text } else if cause == Cause::PreparationRetreat {
        "Retreat to the Somniel? This attempt will end."
    } else if is_xenologue(mission) {
        "Retreat to the Somniel? Your permanent party will be restored. This attempt will end."
    } else {
        "Retreat to the Somniel? Earned rewards and used items carry over. This attempt will end."
    });
    true
}

#[skyline::hook(offset = 0x235de20)]
fn restart_menu(parent: ProcInst, method: OptionalMethod) {
    DEFEAT_RETURN.lock().unwrap().take();
    let offer = available(Cause::Defeat).is_some() && map_ancestor(parent).is_some();
    if is_xenologue(crate::routing::active_mission()) {
        worker::log("xenologue_defeat_menu", json!({"offer":offer,"map_parent":map_ancestor(parent).is_some(),
            "chapter_checkpoint":GameUserRestartData::is_enable(GameUserRestartData_Targtes::chapter()),
            "sortie_checkpoint":GameUserRestartData::is_enable(GameUserRestartData_Targtes::sortie())}));
    }
    let previous = RESTART_DIALOG.replace(offer);
    call_original!(parent, method);
    RESTART_DIALOG.set(previous);
}

#[skyline::hook(offset = 0x24533c0)]
fn dialog_ctor(this: BasicDialog, items: List_1<BasicMenuItem>, content: BasicDialogContent, method: OptionalMethod) {
    if RESTART_DIALOG.replace(false) && !items.is_null() {
        let mission = crate::routing::active_mission();
        if is_xenologue(mission) {
            // The permanent party belongs to the pre-Xenologue chapter checkpoint.
            // MapEnd and take_hub_exit already restore it on an unfinished exit.
            if let Some(item) = choice("Restore party and return to the Somniel", Cause::Defeat) {
                items.add(item);
                worker::log("xenologue_defeat_return_offered", json!({"mission":mission}));
            }
        } else if GameUserData::get_instance().get_game_mode() == GameMode::classic() {
            // Use the same native confirmation as the offered retention-aware Retry.
            let has_retry = (0..items.get_count()).any(|i| items.get_item(i).try_cast::<RetryItem>()
                .is_some_and(|retry| retry.m_keep_level()));
            if has_retry {
                let row = RetryItem::new("Restore party and return to the Somniel".into(), true);
                row.override_class().override_virtual_method("ACall", unity::method_info!(classic_defeat_return, 0));
                items.add(row.into());
                worker::log("classic_defeat_return_offered", json!({}));
            }
        } else if let Some(item) = choice("Return to the Somniel", Cause::Defeat) {
            items.add(item);
            worker::log("ph11_defeat_hub_choice_added", json!({}));
        }
    }
    call_original!(this, items, content, method);
}

extern "C" fn classic_defeat_return(row: RetryItem, _: OptionalMethod) -> BasicMenu_Result {
    let Some(mission) = available(Cause::Defeat) else { return BasicMenu_Result::se_miss(); };
    let Ok(attempt) = crate::missions::exit_attempt(mission) else { return BasicMenu_Result::se_miss(); };
    *DEFEAT_RETURN.lock().unwrap() = Some(DefeatReturn { mission, attempt, restored: false });
    let result = unsafe { RetryItem::a_call(row.as_instance()) };
    if GameUserRestartData::get_target() != GameUserRestartData_Targtes::sortie() {
        DEFEAT_RETURN.lock().unwrap().take();
    }
    result
}

// RestartLoad restores save data and clears the native Retry target. Its
// MapSequence still owns the transition and has not resumed the battlefield.
#[skyline::hook(offset = 0x236f680)]
fn defeat_return_after_restart_load(map: MapSequence, method: OptionalMethod) {
    call_original!(map, method);
    let Some(request) = DEFEAT_RETURN.lock().unwrap().take() else { return; };
    if let Err(reason) = leave_restored_map(map, request) {
        worker::log("classic_defeat_return_stopped", json!({"reason":reason}));
        ui::delivery_blocked(&format!("Somniel return stopped. {reason}"));
    }
}

fn leave_restored_map(map: MapSequence, request: DefeatReturn) -> Result<(), String> {
    let mission = request.mission;
    let user = GameUserData::get_instance();
    if !request.restored || crate::guest_runtime::attempt_blocked() || crate::loot_checks::recovery_blocked()
        || map.is_null() || map.m_is_completed() || user.is_null() || user.get_sequence().value != 2
        || user.get_chapter().is_null() || user.get_chapter().get_cid().to_string() != crate::routing_policy::chapter_id(mission)
        || crate::routing::active_mission() != mission || crate::mission_exit_audit::witnessed_victory(mission)
        || GameUserRestartData::get_target() != GameUserRestartData_Targtes::none()
        || crate::missions::exit_attempt(mission)? != request.attempt {
        return Err("Could not verify the restored sortie checkpoint".into());
    }
    let end = box_label::<MapSequence_Label>(MapSequence_Label::end().value);
    if end.is_null() { return Err("Native map exit label unavailable".into()); }
    // Queue the label while this process is executing RestartLoad. It can
    // advance only after this callback returns. Reuse the normal MapEnd and
    // root handoff, including the extra chapter restore for recollections.
    let proc: ProcInst = map.into();
    if !crate::guest_runtime::before_transition(MainSequence_Label::hub().value) {
        return Err("Guest cleanup refused the restored checkpoint. Close without saving.".into());
    }
    crate::recruits::restore_ally_actions();
    if !proc.try_jump(end) { return Err("Native map refused the exit label. Close without saving.".into()); }
    let (binding, attempt) = request.attempt;
    *EXIT.lock().unwrap() = Some(Exit {
        casualties: None, mission, binding, attempt, cause: Cause::Defeat,
        map: map.as_instance().as_ptr() as usize, map_ended: false, checkpoint_restored: false,
    });
    worker::log("classic_defeat_return_skip_battlefield", json!({"mission":mission,"attempt":attempt}));
    Ok(())
}

#[skyline::hook(offset = 0x236a190)]
fn map_end(this: MapSequence, method: OptionalMethod) {
    call_original!(this, method);
    if let Some(exit) = EXIT.lock().unwrap().as_mut() {
        if exit.map == this.as_instance().as_ptr() as usize && !this.m_is_completed() {
            exit.map_ended = true;
            if !is_xenologue(exit.mission) {
                MainSequence::set_s_jump_label(MainSequence_Label::hub());
            }
            worker::log("ph11_hub_exit_map_end", json!({"mission":exit.mission}));
        }
    }
}

pub fn checkpoint_restored(mission: u8, target: i32, completed: bool) {
    if target == GameUserRestartData_Targtes::sortie().value && !completed {
        if let Some(request) = DEFEAT_RETURN.lock().unwrap().as_mut().filter(|r| r.mission == mission) {
            request.restored = true;
        }
    }
    if !is_xenologue(mission) || target != GameUserRestartData_Targtes::chapter().value || completed {
        return;
    }
    if let Some(exit) = EXIT.lock().unwrap().as_mut().filter(|exit| exit.mission == mission) {
        exit.checkpoint_restored = true;
        worker::log("xenologue_exit_checkpoint_restored", json!({"mission":mission,"attempt_id":exit.attempt}));
    }
}

pub fn take_hub_exit(destination: i32) -> Result<Option<u8>, String> {
    // Native teardown may fall back to title. Discard only transient exit intent;
    // never let it intercept the main menu or a clean save load, and never clear
    // the loot/save recovery latch or alter persistent AP authority here.
    let recovery = {
        let mut pending = EXIT.lock().unwrap();
        let discarded = pending.is_some();
        crate::routing_policy::cancel_return_for_recovery(destination, &mut *pending)
            .then_some(discarded)
    };
    if let Some(discarded) = recovery {
        DEFEAT_RETURN.lock().unwrap().take();
        RESTART_DIALOG.set(false);
        if discarded {
            worker::log("ph11_hub_exit_cancelled_for_recovery", json!({"destination":destination}));
        }
        return Ok(None);
    }
    let needs_restore = {
        EXIT.lock().unwrap().as_ref().is_some_and(|exit| {
            is_xenologue(exit.mission) && exit.map_ended && !exit.checkpoint_restored
                && crate::routing::active_mission() == exit.mission
                && !crate::mission_exit_audit::witnessed_victory(exit.mission)
                && GameUserRestartData::get_target() == GameUserRestartData_Targtes::none()
        })
    };
    if needs_restore {
        // Jumping to End can skip the normal recollection result step. Use its
        // unfinished chapter restore at the root boundary, after map teardown.
        let user = GameUserData::get_instance();
        let chapter = GameUserRestartData_Targtes::chapter();
        if !user.is_null() && (user.is_evil_map() || user.is_recollection_map())
            && GameUserRestartData::is_enable(chapter)
        {
            let restored = GameUserRestartData::load(chapter, false, true, false);
            worker::log("xenologue_exit_checkpoint_requested", json!({"restored":restored,"destination":destination}));
        }
    }
    {
        let mut pending = EXIT.lock().unwrap();
        let Some(exit) = pending.as_ref() else { return Ok(None); };
        if !exit.map_ended || crate::routing::active_mission() != exit.mission
            || crate::mission_exit_audit::witnessed_victory(exit.mission)
            || GameUserRestartData::get_target() != GameUserRestartData_Targtes::none()
        {
            return Err("AP return reached an unexpected map exit. Close without saving.".into());
        }
        if is_xenologue(exit.mission) {
            let user = GameUserData::get_instance();
            if !exit.checkpoint_restored || user.is_null() || user.get_chapter().is_null()
                || user.get_sequence().value != 4 || user.is_evil_map() || user.is_recollection_map()
                || user.get_chapter().get_cid().to_string() != crate::routing_policy::chapter_id(exit.mission)
            {
                worker::log("xenologue_exit_restore_unverified", json!({
                    "mission":exit.mission, "checkpoint_restored":exit.checkpoint_restored,
                    "sequence":(!user.is_null()).then(|| user.get_sequence().value),
                    "evil_map":(!user.is_null() && !user.get_chapter().is_null()).then(|| user.is_evil_map()),
                    "recollection":(!user.is_null()).then(|| user.is_recollection_map())
                }));
                return Err("AP return could not verify Xenologue checkpoint restoration. Close without saving.".into());
            }
        }
        crate::mission_exit_audit::restart(exit.mission, "ap_hub_exit_after_native_end", json!({"destination":destination}));
        if let Some(preview) = &exit.casualties {
            if is_xenologue(exit.mission) { preview.settle()?; }
            preview.log_inventory("after_map_end");
        }
        crate::missions::abandon(exit.mission, &exit.binding, exit.attempt)?;
        let mission = exit.mission;
        worker::log("ph11_hub_exit_committed", json!({"mission":mission,"attempt_id":exit.attempt,"cause":format!("{:?}",exit.cause),"native_destination":destination}));
        *pending = None;
        Ok(Some(mission))
    }
}

fn sortie_ancestor(mut proc: ProcInst) -> Option<ProcInst> {
    for _ in 0..24 {
        if proc.is_null() { break; }
        if proc.get_class().raw().get_name() == "SortieSequence" { return Some(proc); }
        proc = proc.get_super();
    }
    None
}

pub(crate) fn bind_retreat(row: BasicMenuItem) {
    if !READY.load(Ordering::Relaxed) { return; }
    static RETREAT: std::sync::OnceLock<unity::Class> = std::sync::OnceLock::new();
    crate::menu_rows::bind::<SortieTopMenu_BackMenuItem, _>(row, &RETREAT, || [
        (SortieTopMenu_BackMenuItem::get_name_method_info(), unity::method_info!(prep_name, 0)),
        (SortieTopMenu_BackMenuItem::get_help_text_method_info(), unity::method_info!(prep_help, 0)),
        (SortieTopMenu_BackMenuItem::get_map_attribute_method_info(), unity::method_info!(prep_attribute, 0)),
        (SortieTopMenu_BackMenuItem::a_call_method_info(), unity::method_info!(prep_back, 0)),
    ]);
}

fn prep_parent(item: SortieTopMenu_BackMenuItem) -> Option<ProcInst> {
    let row: BasicMenuItem = unsafe { item.cast() };
    let parent: ProcInst = row.get_menu().into();
    ap_prep_parent(parent).then_some(parent)
}

fn ap_prep_parent(parent: ProcInst) -> bool {
    crate::missions::enabled()
        && crate::routing_policy::supported_battle(crate::routing::active_mission())
        && crate::general_grants::blocks_missions()
        && sortie_ancestor(parent).is_some()
        && map_ancestor(parent).is_some()
}

// SortieConfirmBackDialog.CreateBind is the world-map prompt used by the prep shortcut.
#[skyline::hook(offset = 0x1fe4ec0)]
fn prep_shortcut_dialog(parent: ProcInst, method: OptionalMethod) {
    if ap_prep_parent(parent) {
        let opened = open_retreat_dialog(parent, Cause::PreparationRetreat);
        worker::log("prep_shortcut_retreat", json!({"mission":crate::routing::active_mission(),"opened":opened}));
        return;
    }
    call_original!(parent, method)
}

extern "C" fn prep_name(item: SortieTopMenu_BackMenuItem, _: OptionalMethod) -> unity::Il2CppString {
    if prep_parent(item).is_some() { return "Retreat".into(); }
    unsafe { SortieTopMenu_BackMenuItem::get_name(item) }
}
extern "C" fn prep_help(item: SortieTopMenu_BackMenuItem, _: OptionalMethod) -> unity::Il2CppString {
    if prep_parent(item).is_some() { return "End this attempt and return to the Somniel.".into(); }
    unsafe { SortieTopMenu_BackMenuItem::get_help_text(item) }
}
extern "C" fn prep_attribute(item: SortieTopMenu_BackMenuItem, _: OptionalMethod) -> engage::app::basicmenuitem::BasicMenuItem_Attribute {
    use engage::app::basicmenuitem::BasicMenuItem_Attribute;
    if prep_parent(item).is_some() {
        return if available(Cause::PreparationRetreat).is_some() { BasicMenuItem_Attribute::enable() } else { BasicMenuItem_Attribute::disable() };
    }
    unsafe { SortieTopMenu_BackMenuItem::get_map_attribute(item) }
}
extern "C" fn prep_back(item: SortieTopMenu_BackMenuItem, _: OptionalMethod) -> BasicMenu_Result {
    if let Some(parent) = prep_parent(item) {
        return if open_retreat_dialog(parent, Cause::PreparationRetreat) { BasicMenu_Result::se_decide() } else { BasicMenu_Result::se_miss() };
    }
    unsafe { SortieTopMenu_BackMenuItem::a_call(item) }
}

pub fn install() {
    let base = unity::module_base();
    if MapRestartMenu::create_bind_method_info().method_ptr as usize != base + 0x235de20
        || BasicDialog::ctor_method_info().method_ptr as usize != base + 0x24533c0
        || MapSequence::restart_load_method_info().method_ptr as usize != base + 0x236f680
        || MapSequence::map_end_method_info().method_ptr as usize != base + 0x236a190
        || ProcInst::try_jump_method_info().method_ptr as usize != base + 0x281ed60
        || ProcInst::jump_2_method_info().method_ptr as usize != base + 0x281ec70
        || MapSequence::game_over_method_info().method_ptr as usize != base + 0x236ebb0
        || MapSequence::complete_method_info().method_ptr as usize != base + 0x236d880
        || GameUserRestartData::load_method_info().method_ptr as usize != base + 0x251ddb0
        || GameUserRestartData::is_enable_method_info().method_ptr as usize != base + 0x251dea0
    {
        worker::log("ph11_hub_exit_hooks_unavailable", json!({}));
        return;
    }
    skyline::install_hooks!(restart_menu, dialog_ctor, defeat_return_after_restart_load, map_end, prep_shortcut_dialog);
    READY.store(true, Ordering::Relaxed);
    worker::log("ph11_hub_exit_hooks_ready", json!({}));
}
