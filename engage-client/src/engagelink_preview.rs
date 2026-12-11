//! Native partner presentation shared by the release preview and combat fixture.
#[cfg(not(feature = "engagelink-preview-fixture"))]
#[path = "engagelink_partners.rs"]
mod partners;
#[cfg(not(feature = "engagelink-preview-fixture"))]
pub(crate) use partners::{RewindLoans, prepare_partner_commands, hud::refresh_gauge};
#[cfg(not(feature = "engagelink-preview-fixture"))]
pub(crate) use partners::{forecast_loan, map_loan_items, prepare_partner_name, reset_details_discs, guest_help, loan_disc, restore_loan_help, refresh_unit_details, end_lumera_round_one, strike_hud_item, strike_forecast_gear, strike_map_hp};
use self::state::*;
#[path = "engagelink_weapons.rs"]
mod weapons;
#[path = "engagelink_blast.rs"]
mod blast;
#[cfg(feature = "engagelink-preview-fixture")]
#[path = "engagelink_active.rs"]
mod active;
#[cfg(feature = "engagelink-preview-fixture")]
const ATTACK_NAME: &str = "Link Strike";
use engage::app::{
    assettable::{AssetTable_ConditionFlags, AssetTable_Result, IAssetTable_ConditionFlagsMethods},
    gameicon::GameIcon, gender::Gender, goddata::GodData, godunit::{GodUnit, IGodUnitMethods},
    itemdata::{IItemDataMethods, ItemData}, mapengageconfirmroot::{IMapEngageConfirmRoot, MapEngageConfirmRoot},
    mapmind::{IMapMindMethods, MapMind},
    mapsequenceengageconfirm::{IMapSequenceEngageConfirmMethods, MapSequenceEngageConfirm},
    mapsequencehuman::{MapSequenceHuman, MapSequenceHuman_Label}, procinst::IProcInstMethods,
    singletonprocinst_1::{ISingletonProcInst_1Methods, SingletonProcInst_1},
    mess::Mess, pad::Pad, persondata::IPersonDataMethods, singletonclass_1::ISingletonClass_1Methods,
    structdata_1::{IStructData_1Methods, StructData_1}, unit::{IUnitMethods, Unit},
};
use engage::nn::hid::npadbutton::NpadButton;
use engage::tm_pro::{textmeshprougui::TextMeshProUGUI, tmp_text::ITMP_TextMethods};
use engage::unity_engine::{component::IComponentMethods, gameobject::{GameObject, IGameObjectMethods},
    transform::ITransformMethods, ui::image::{Image, IImageMethods}};
use engage_ap_runtime::worker;
use std::sync::atomic::Ordering::Relaxed;
use unity::{Cast, OptionalMethod, SystemObject};
use engage::unity_engine::{
    object_2::{IObject_2Methods, Object_2},
};

mod state {
    use std::{cell::Cell, sync::atomic::AtomicUsize};
    // Scalar identities only. The native window owns its objects until close.
    pub static SEQUENCE: AtomicUsize = AtomicUsize::new(0);
    pub static RING_DATA: AtomicUsize = AtomicUsize::new(0);
    pub static PARTNER_GENDER: AtomicUsize = AtomicUsize::new(0);
    thread_local! { pub static MODEL: Cell<usize> = const { Cell::new(0) }; }
}

fn child(root: GameObject, path: &str) -> Option<GameObject> {
    let node = root.get_transform().find(path);
    if node.is_null() { None } else { Some(node.get_game_object()) }
}

fn visible(root: GameObject, path: &str, show: bool) {
    if let Some(node) = child(root, path) { node.set_active(show); }
}

fn label(root: GameObject, path: &str, value: &str) -> bool {
    let Some(node) = child(root, path) else { return false };
    let text = node.get_component::<TextMeshProUGUI>();
    if text.is_null() { return false; }
    text.set_text(value);
    true
}

#[cfg(feature = "engagelink-preview-fixture")]
#[skyline::hook(offset = 0x23ceaa0)]
fn link_open(seq: MapSequenceEngageConfirm, method: OptionalMethod) {
    let mind = MapMind::get_instance();
    if !mind.is_null() {
        let unit = mind.get_unit();
        if !unit.is_null() {
            let person = unit.get_person();
            let god = unit.get_god_unit();
            if !person.is_null() && person.is_hero() && !god.is_null() && !god.get_data().is_null() && !active::spent() {
                let gender = if unit.get_gender().value == 2 { 1 } else { 2 };
                weapons::reset(unit);
                PARTNER_GENDER.store(gender, Relaxed);
                RING_DATA.store(god.get_data().as_instance().as_ptr() as usize, Relaxed);
                SEQUENCE.store(seq.as_instance().as_ptr() as usize, Relaxed);
            }
        }
    }
    call_original!(seq, method);
}

// UnitInfo uses this model resolver for the right-hand Emblem. Resolve the
// real Emblem Alear table rows, including their hair/accessories and rig.
#[skyline::hook(offset = 0x1bb6de0)]
fn link_model(data: GodData, dark: bool, method: OptionalMethod) -> AssetTable_Result {
    if !data.is_null() && data.as_instance().as_ptr() as usize == RING_DATA.load(Relaxed) {
        let alear = StructData_1::<GodData>::try_get("GID_リュール".into());
        if !alear.is_null() {
            return MODEL.with(|scope| {
                let old = scope.replace(alear.as_instance().as_ptr() as usize);
                let result = call_original!(alear, false, method);
                scope.set(old);
                #[cfg(not(feature = "engagelink-preview-fixture"))]
                let result = partners::preview_model(result);
                worker::log("engagelink_mock_model", serde_json::json!({"resolved":!result.is_null()}));
                result
            });
        }
    }
    call_original!(data, dark, method)
}

#[skyline::hook(offset = 0x1bb10f0)]
fn link_model_gender(flags: AssetTable_ConditionFlags, data: GodData, method: OptionalMethod) {
    #[cfg(not(feature = "engagelink-preview-fixture"))]
    if let Some(gender) = partners::appearance::companion_gender(data) {
        flags.add_gender(gender, gender);
        return;
    }
    if !data.is_null() && MODEL.with(|scope| scope.get() == data.as_instance().as_ptr() as usize) {
        let gender = Gender { value: PARTNER_GENDER.load(Relaxed) as i32 };
        flags.add_gender(gender, gender);
        worker::log("engagelink_mock_model_gender", serde_json::json!({"gender":gender.value}));
        return;
    }
    call_original!(flags, data, method);
}

fn weapon(row: GameObject, iid: &str, refine: u8, engraving: Option<&str>) -> bool {
    let item = StructData_1::<ItemData>::try_get(iid.into());
    if item.is_null() || item.get_name().is_null() { return false; }
    let name = Mess::get(item.get_name());
    if name.is_null() { return false; }
    let mut title=name.to_string();
    if refine!=0 {title.push_str(&format!(" +{refine}"));}
    if let Some(gid) = engraving {
        use unity::FromIlInstance;
        use engage::app::unititem::{UnitItem, IUnitItem, IUnitItemMethods};
        let god = StructData_1::<GodData>::try_get(gid.into());
        if !god.is_null() {
            if let Some(gear) = UnitItem::instantiate() {
                gear.ctor_3(iid);
                gear.set_refine_level(i32::from(refine));
                gear.set_m_engrave(god);
                let native_name = gear.get_name(true);
                if !native_name.is_null() { title = native_name.to_string(); }
            }
        }
    }
    if !label(row,"Name",&title) {return false;}
    let Some(frame) = child(row, "Frame") else { return false };
    let Some(icon) = child(frame, "Icon") else { return false };
    // The stock Bond Effects panel binds only unlocked emblem weapons. Rows
    // reused for additional loans need the same native frame and name palette.
    let emblem = StructData_1::<ItemData>::try_get("IID_マルス_レイピア".into());
    if !emblem.is_null() {
        engage::app::infoutil::InfoUtil::try_set_item_icon_base(frame, emblem, true, false, false, false);
        if let Some(node) = child(row, "Name") {
            let text = node.get_component::<TextMeshProUGUI>();
            if !text.is_null() { text.set_color(emblem.get_font_color(true)); }
        }
    }
    let image = icon.get_component::<Image>();
    let sprite = GameIcon::try_get_item_2(item);
    if image.is_null() || sprite.is_null() { return false; }
    image.set_sprite(sprite);
    for path in ["Frame/Equip", "Cursor", "Count", "Efficacy"] { visible(row, path, false); }
    true
}

#[cfg(feature = "engagelink-preview-fixture")]
#[skyline::hook(offset = 0x1dbf2d0)]
fn link_setup(panel: MapEngageConfirmRoot, unit: Unit, god: GodUnit, method: OptionalMethod) {
    call_original!(panel, unit, god, method);
    if SEQUENCE.load(Relaxed) == 0 || panel.is_null() { return; }
    let root = panel.get_game_object();
    let name = panel.m_god_name();
    if !name.is_null() { name.set_text("MockPartner"); }
    let base = "WdwEngageList/Content/Viewport/Engage";
    visible(root, &format!("{base}/Item"), true);
    let mut shown = 0;
    for (i, iid) in ["IID_ボルガノン", "IID_エルサンダー"].iter().enumerate() {
        if let Some(row) = child(root, &format!("{base}/Item/Item{i}")) {
            row.set_active(true);
            shown += usize::from(weapon(row, iid, 0, None));
        }
    }
    visible(root, &format!("{base}/Item/Item2"), false);
    if let Some(skills) = child(root, &format!("{base}/Skill1")) {
        skills.set_active(true);
        for (i, text) in ["Sage", "Mag +3  Res +2", ATTACK_NAME].iter().enumerate() {
            if let Some(row) = child(skills, &format!("Skill{i}")) {
                row.set_active(true);
                visible(row, "Icon", false);
                label(row, "SkillName/Name", text);
            }
        }
        for i in 3..5 { visible(skills, &format!("Skill{i}"), false); }
    }
    weapons::attach(root);
    // Setup supplies the player's native confirm glyph.
    label(root, "Command/A/Command", "EngageLink");
    worker::log("engagelink_mock_preview", serde_json::json!({"weapons":shown,"partner_gender":PARTNER_GENDER.load(Relaxed)}));
}

#[cfg(feature = "engagelink-preview-fixture")]
#[skyline::hook(offset = 0x23ced90)]
fn link_tick(seq: MapSequenceEngageConfirm, method: OptionalMethod) {
    if SEQUENCE.load(Relaxed) == seq.as_instance().as_ptr() as usize {
        // The native cancel branch ends the preview and jumps back to UnitCommand.
        if !seq.get_child().is_null() { return; }
        if Pad::is_trigger(NpadButton::plus()) {
            let (slot, tome) = weapons::selected();
            let status = blast::forecast(slot, tome);
            weapons::show_forecast(&status);
            return;
        }
        if Pad::is_trigger(NpadButton::x()) || Pad::is_trigger(NpadButton::y()) {
            weapons::open(seq, Pad::is_trigger(NpadButton::y()));
            return;
        }
        let cancel = Pad::is_trigger(NpadButton::b());
        if cancel || Pad::is_trigger(NpadButton::a()) {
            let human = SingletonProcInst_1::<MapSequenceHuman>::get_instance();
            if human.is_null() { return; }
            if !cancel {
                if let Err(message) = active::activate() {
                    weapons::show_forecast(message);
                    return;
                }
            }
            // Both exits dismiss the ring preview. Its native confirm branch starts
            // the equipped Emblem even when the right-hand portrait was substituted.
            seq.end("Cancel");
            human.jump(MapSequenceHuman_Label::unit_command().value);
        }
        return;
    }
    call_original!(seq, method);
}

#[skyline::hook(offset = 0x23cecc0)]
fn link_close(seq: MapSequenceEngageConfirm, method: OptionalMethod) {
    let ours = SEQUENCE.load(Relaxed) == seq.as_instance().as_ptr() as usize;
    #[cfg(not(feature = "engagelink-preview-fixture"))]
    let staged_actor = if ours { partners::pending_unit_id() } else { None };
    if ours {
        #[cfg(not(feature = "engagelink-preview-fixture"))]
        partners::restore_parent(seq);
        RING_DATA.store(0, Relaxed);
        SEQUENCE.store(0, Relaxed);
    }
    call_original!(seq, method);
    #[cfg(not(feature = "engagelink-preview-fixture"))]
    if let Some(actor) = staged_actor { partners::refresh_map_name(actor); }
}

#[cfg(feature = "engagelink-preview-fixture")]
pub(crate) fn end_battle() { active::discard_pending(); }

#[cfg(feature = "engagelink-preview-fixture")]
pub fn install() {
    blast::install();
    active::install();
    skyline::install_hooks!(link_open, link_model, link_model_gender, link_setup, link_tick, link_close);
}

#[cfg(not(feature = "engagelink-preview-fixture"))]
pub(crate) fn end_battle() {
    partners::clear();
    SEQUENCE.store(0, Relaxed);
    RING_DATA.store(0, Relaxed);
}

#[cfg(not(feature = "engagelink-preview-fixture"))]
pub fn install() {
    blast::install();
    partners::install();
    skyline::install_hooks!(link_model, link_model_gender, link_close);
}

#[cfg(not(feature = "engagelink-preview-fixture"))]
pub(crate) fn has_link_partner(unit: Unit) -> bool {
    partners::hud::partner_gender(unit).is_some()
}

#[cfg(not(feature = "engagelink-preview-fixture"))]
pub(crate) fn map_nameplate(unit: Unit, label: TextMeshProUGUI, emblem: TextMeshProUGUI) {
    partners::hud::nameplate(unit, label, emblem);
}

#[cfg(not(feature = "engagelink-preview-fixture"))]
pub(crate) fn nameplate_sprite(unit: Unit, root: GameObject) {
    use engage::app::uniticon::{UnitIcon, IUnitIconMethods};
    if root.is_null() { return; }
    let Some(gender) = partners::hud::partner_gender(unit) else { return; };
    let data = StructData_1::<GodData>::try_get("GID_リュール".into());
    let icon = root.get_component::<UnitIcon>();
    if icon.is_null() || data.is_null() { return; }
    root.set_active(true);
    icon.set_icon_6(data, gender == 2, false);
}

#[cfg(not(feature = "engagelink-preview-fixture"))]
pub(crate) fn refresh_appearance() {
    partners::strike::resume_guest();
    partners::appearance::poll();
}
