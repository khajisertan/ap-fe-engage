//! Guest arrival and AP drop explanations in the native tutorial UI.
use engage::app::{
    gameuserdata::{GameUserData, IGameUserDataMethods},
    gamevariable::IGameVariableMethods,
    pad::Pad,
    procinst::IProcInstMethods,
    scriptutil::ScriptUtil,
    singletonclass_1::ISingletonClass_1Methods,
    tutorialdata::{TutorialData, TutorialData_Flags},
    tutorialsequence::{ITutorialSequence, TutorialSequence},
};
use engage::moon_sharp::interpreter::dynvalue::DynValue;
use engage::nn::hid::npadbutton::NpadButton;
use engage::root::wdwtutoriallocatorroot::{IWdwTutorialLocatorRoot, IWdwTutorialLocatorRootMethods, WdwTutorialLocatorRoot};

use engage::root::{
    tutoriallistroot::{ITutorialListRoot, ITutorialListRootMethods, TutorialListRoot},
    tutoriallistselectmenuitem::{ITutorialListSelectMenuItem, TutorialListSelectMenuItem},
};
use engage::system::collections::generic::list_1::{IList_1Methods, List_1};
use engage::unity_engine::{
    behaviour::IBehaviourMethods,
    imageconversion::ImageConversion,
    object_2::{IObject_2Methods, Object_2},
    rect::Rect,
    sprite::{ISpriteMethods, Sprite},
    texture2d::Texture2D,
    ui::image::{IImageMethods, Image},
    vector2::Vector2,
};
use engage_ap_runtime::worker;
use serde_json::json;
use std::sync::{atomic::{AtomicBool, Ordering}, Mutex};
use unity::{Array, Cast, Il2CppString, IlNull, OptionalMethod};

const SEEN: &str = "G_APGuestTutorialSeenV1";
const ID: &str = "TUTID_AP_TemporaryAllies";
const ENEMY_ITEM_DROPS: &str = "TUTID_ドロップアイコン";
const TITLE: &str = "Temporary Allies";
const GUEST_ART: Capture = Capture {
    name: "AP_TemporaryAllies_Capture",
    png: include_bytes!("../assets/tutorials/temporary_allies_art.png"),
};
const PAGES: [&str; 2] = [
    "Purple units are under your control. They leave after the mission\nwith their loan equipment and cannot trade or receive Emblems.",
    "If Archipelago sends you the character permanently,\nthey join under the usual rules without their guest progression.",
];
struct Capture {
    name: &'static str,
    png: &'static [u8],
}


const DROP_PAGES: [(&str, Capture); 2] = [
    (
        "An Archipelago logo marks an enemy carrying an AP check.\nDefeat that enemy to collect the check.",
        Capture { name: "AP_EnemyItemDrops_1", png: include_bytes!("../assets/tutorials/ap_items.png") },
    ),
    (
        "Inspect the enemy's items to see which drop is an AP Item.\nThat drop sends an Archipelago check in place of the item.",
        Capture { name: "AP_EnemyItemDrops_2", png: include_bytes!("../assets/tutorials/ap_items2.png") },
    ),
];
static READY: AtomicBool = AtomicBool::new(false);

#[derive(Default)]
struct Presentation {
    arrival: Option<String>,
    dialog: Option<String>,
    acknowledged: Option<String>,
}

static STATE: Mutex<Presentation> = Mutex::new(Presentation {
    arrival: None,
    dialog: None,
    acknowledged: None,
});

pub fn reset() {
    *STATE.lock().unwrap() = Presentation::default();
}

pub fn arrived() {
    let campaign = crate::guest_runtime::tutorial_campaign();
    let mut state = STATE.lock().unwrap();
    state.dialog = None;
    state.arrival = campaign;
}

fn acknowledge() {
    let Some(expected) = STATE.lock().unwrap().dialog.take() else {
        return;
    };
    if crate::guest_runtime::tutorial_campaign().as_ref() != Some(&expected) {
        return;
    }
    let variables = GameUserData::get_instance().get_variable();
    if variables.is_null() {
        return;
    }
    if !variables.is_exist(SEEN) {
        variables.entry_no_rewind(SEEN, 1);
    }
    let saved = variables.is_exist(SEEN) && variables.get_bool(SEEN);
    STATE.lock().unwrap().acknowledged = Some(expected);
    worker::log("guest_tutorial_acknowledged", json!({"save_variable_readback": saved}));
}

fn show() -> bool {
    if !READY.load(Ordering::Acquire) {
        return false;
    }
    let Some(expected) = STATE.lock().unwrap().arrival.take() else {
        return false;
    };
    if crate::guest_runtime::tutorial_campaign().as_ref() != Some(&expected) {
        return false;
    }
    let variables = GameUserData::get_instance().get_variable();
    if variables.is_null()
        || variables.is_exist(SEEN)
        || STATE.lock().unwrap().acknowledged.as_ref() == Some(&expected)
    {
        return false;
    }
    let parent = ScriptUtil::get_sequence();
    if parent.is_null() || !parent.get_child().is_null() {
        return false;
    }
    let pages = TutorialData::try_get_from_tutid(ENEMY_ITEM_DROPS);
    if pages.is_null() || pages.get_count() != PAGES.len() as i32 {
        return false;
    }
    TutorialSequence::create_bind(parent, ID);
    if parent.get_child().is_null() {
        return false;
    }
    STATE.lock().unwrap().dialog = Some(expected);
    worker::log("guest_tutorial_opened", json!({"mission": crate::routing::active_mission(), "pages": PAGES.len()}));
    true
}

pub extern "C" fn show_from_script(_: Array<DynValue>, _: OptionalMethod) -> DynValue {
    DynValue::new_boolean(show())
}

fn is_guest_tutorial(id: Il2CppString) -> bool {
    !id.is_null() && id.to_string() == ID
}

// The native sequence reads the page count and capture layout from its row list.
// Borrow the two drop-icon rows read-only, under our own tutorial ID.
#[skyline::hook(offset = 0x22ad300)]
fn tutorial_rows(id: Il2CppString, method: OptionalMethod) -> List_1<TutorialData> {
    let lookup = if is_guest_tutorial(id) { ENEMY_ITEM_DROPS.into() } else { id };
    call_original!(lookup, method)
}

#[skyline::hook(offset = 0x22ad920)]
fn tutorial_history(id: Il2CppString, flag: TutorialData_Flags, method: OptionalMethod) {
    // Native LoadData marks a tutorial read before the window opens. The AP
    // tutorial instead records acknowledgement in the bound campaign save.
    if !is_guest_tutorial(id) {
        call_original!(id, flag, method);
    }
}

fn artwork(art: &Capture) -> Sprite {
    let Some(png) = Array::from_slice(art.png) else { return Sprite::null(); };
    let texture = Texture2D::new_9(2, 2);
    if texture.is_null() {
        return Sprite::null();
    }
    if ImageConversion::load_image(texture, png, true) {
        let sprite = Sprite::create_7(texture, Rect {
            m_x_min: 0., m_y_min: 0., m_width: 512., m_height: 288.,
        }, Vector2 { x: 0.5, y: 0.5 }, 100.);
        if !sprite.is_null() {
            sprite.set_name(art.name);
            return sprite;
        }
    }
    Object_2::destroy_2(texture);
    Sprite::null()
}

fn release_art(capture: Image) {
    if capture.is_null() {
        return;
    }
    let sprite = capture.get_override_sprite();
    if sprite.is_null() {
        return;
    }
    let name = sprite.get_name().to_string();
    let mut owned = name == GUEST_ART.name;
    
    { owned |= DROP_PAGES.iter().any(|(_, art)| name == art.name); }
    if owned {
        capture.set_override_sprite(Sprite::null());
        let texture = sprite.get_texture();
        Object_2::destroy_2(sprite);
        if !texture.is_null() {
            Object_2::destroy_2(texture);
        }
    }
}

fn show_art(capture: Image, art: &Capture) -> bool {
    if capture.is_null() {
        return false;
    }
    let current = capture.get_override_sprite();
    if !current.is_null() && current.get_name().to_string() == art.name {
        return true;
    }
    release_art(capture);
    let sprite = artwork(art);
    if sprite.is_null() {
        return false;
    }
    capture.set_enabled(true);
    capture.set_override_sprite(sprite);
    true
}


fn drop_page(id: Il2CppString, page: i32) -> Option<&'static (&'static str, Capture)> {
    if id.is_null() || id.to_string() != ENEMY_ITEM_DROPS || !crate::general_grants::loot_save_selected() {
        return None;
    }
    DROP_PAGES.get(page as usize)
}

fn apply_page(this: TutorialSequence) {
    let root = this.m_locator_root();
    if root.is_null() {
        return;
    }
    let page = this.m_page();
    let id = this.m_tutorial_id();
    if is_guest_tutorial(id) {
        let Some(copy) = PAGES.get(page as usize) else { return; };
        root.set_title(TITLE);
        root.set_text(*copy);
        let capture = root.m_capture_image();
        let shown = show_art(capture, &GUEST_ART);
        if !shown && !capture.is_null() {
            capture.set_enabled(false);
        }
        worker::log("guest_tutorial_page", json!({"page": page + 1, "artwork": shown}));
    }
    
    if let Some((copy, art)) = drop_page(id, page) {
        root.set_text(*copy);
        let shown = show_art(root.m_capture_image(), art);
        worker::log("ap_drop_tutorial_page", json!({"surface": "popup", "page": page + 1, "artwork": shown}));
    }
}

#[skyline::hook(offset = 0x1a00190)]
fn tutorial_init(this: TutorialSequence, method: OptionalMethod) {
    call_original!(this, method);
    apply_page(this);
}

#[skyline::hook(offset = 0x1a005a0)]
fn tutorial_tick(this: TutorialSequence, method: OptionalMethod) {
    let page = this.m_page();
    let updating = this.m_is_update();
    call_original!(this, method);
    if updating || page != this.m_page() {
        apply_page(this);
    }
}

#[skyline::hook(offset = 0x1a00da0)]
fn tutorial_close(this: TutorialSequence, method: OptionalMethod) -> bool {
    let closes = call_original!(this, method);
    if closes && is_guest_tutorial(this.m_tutorial_id())
        && this.m_page() == PAGES.len() as i32 - 1 && Pad::is_trigger(NpadButton::a())
    {
        acknowledge();
    }
    closes
}

#[skyline::hook(offset = 0x21c7900)]
fn tutorial_destroy(this: WdwTutorialLocatorRoot, method: OptionalMethod) {
    release_art(this.m_capture_image());
    call_original!(this, method);
}


#[skyline::hook(offset = 0x22b0cc0)]
fn tutorial_list_page(this: TutorialListSelectMenuItem, method: OptionalMethod) {
    call_original!(this, method);
    let root = this.m_root();
    if root.is_null() {
        return;
    }
    let capture = root.m_capture_image();
    let page = this.m_page();
    if let Some((copy, art)) = drop_page(this.m_tutorial_id(), page) {
        root.set_message_text(*copy);
        let shown = show_art(capture, art);
        worker::log("ap_drop_tutorial_page", json!({"surface": "list", "page": page + 1, "artwork": shown}));
    } else {
        release_art(capture);
    }
}


#[skyline::hook(offset = 0x22ae620)]
fn tutorial_list_disable(this: TutorialListRoot, method: OptionalMethod) {
    release_art(this.m_capture_image());
    call_original!(this, method);
}

pub fn install() {
    let methods = [
        (TutorialData::try_get_from_tutid_method_info().method_ptr as usize, 0x22ad300),
        (TutorialData::set_global_flags_method_info().method_ptr as usize, 0x22ad920),
        (TutorialSequence::init_method_info().method_ptr as usize, 0x1a00190),
        (TutorialSequence::tutorial_tick_method_info().method_ptr as usize, 0x1a005a0),
        (TutorialSequence::is_close_window_method_info().method_ptr as usize, 0x1a00da0),
        (WdwTutorialLocatorRoot::on_destroy_method_info().method_ptr as usize, 0x21c7900),
    ];
    if methods.iter().all(|(actual, offset)| *actual == unity::module_base() + offset) {
        skyline::install_hooks!(tutorial_rows, tutorial_history, tutorial_init, tutorial_tick, tutorial_close, tutorial_destroy);
        READY.store(true, Ordering::Release);
        
        if TutorialListSelectMenuItem::set_tutorial_text_method_info().method_ptr as usize == unity::module_base() + 0x22b0cc0
            && TutorialListRoot::on_disable_method_info().method_ptr as usize == unity::module_base() + 0x22ae620
        {
            skyline::install_hooks!(tutorial_list_page, tutorial_list_disable);
        } else {
            worker::log("ap_drop_tutorial_list_unavailable", json!({"reason": "native method mismatch"}));
        }
    } else {
        worker::log("guest_tutorial_unavailable", json!({"reason": "native method mismatch"}));
    }
}
