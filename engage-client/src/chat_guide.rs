//! A scene-owned Log / Chat row in the native exploration and free-cursor guide.
use engage::app::{
    keyhelp::{IKeyHelp, IKeyHelp_UI, KeyHelp}, resourcemanager_2::ResourceManager_2,
    singletonclass_1::ISingletonClass_1Methods,
};
use engage::system::action_1::Action_1;
use engage::tm_pro::{textmeshprougui::TextMeshProUGUI, tmp_text::ITMP_TextMethods};
use engage::unity_engine::{
    component::IComponentMethods, gameobject::{GameObject, IGameObjectMethods},
    recttransform::{RectTransform, IRectTransformMethods}, vector2::Vector2,
    object_2::{Object_2, IObject_2Methods}, time::Time, transform::ITransformMethods,
    u2d::spriteatlas::{ISpriteAtlasMethods, SpriteAtlas}, ui::image::{Image, IImageMethods},
};
use std::{cell::RefCell, sync::atomic::{AtomicBool, Ordering}, time::{Duration, Instant}};
use unity::{Cast, FromIlInstance, IlInstance};

const ATLAS: &str = "UI/Icon/ButtonOutline/Button_Filled";
static LAYOUT_CHANGED: AtomicBool = AtomicBool::new(true);
const ROW: &str = "ArchipelagoLogChat";

#[derive(Default)]
struct Guide {
    frame: Option<i32>,
    next_refresh: Option<Instant>,
    row_id: Option<i32>,
    requested: bool,
    sprite_id: Option<i32>,
}
thread_local! { static GUIDE: RefCell<Guide> = RefCell::default(); }

fn child(root: GameObject, name: &str) -> Option<GameObject> {
    let transform = root.get_transform().find(name);
    (!transform.is_null()).then(|| transform.get_game_object())
}

impl Guide {
    fn refresh(&mut self) {
        let help = KeyHelp::get_instance();
        if help.is_null() { return; }
        let ui = help.m_ui();
        if ui.is_null() { return; }
        let root = ui.m_game_object();
        if root.is_null() || !root.get_active_in_hierarchy() { return; }
        let transform = root.get_transform();
        let existing = child(root, ROW);
        let mut leftmost: Option<Vector2> = None;
        for i in 0..transform.get_child_count() {
            let sibling = transform.get_child(i).get_game_object();
            if !sibling.get_active_self() || existing.is_some_and(|r| r.get_instance_id() == sibling.get_instance_id()) { continue; }
            let rect = sibling.get_component::<RectTransform>();
            if rect.is_null() { continue; }
            let pos = rect.get_anchored_position();
            let left = pos.x - rect.get_pivot().x * rect.get_size_delta().x;
            if leftmost.is_none_or(|edge| left < edge.x) {
                leftmost = Some(Vector2 { x: left, y: pos.y });
            }
        }
        // Stock guide rows share a top-right anchor. Our right pivot sits one
        // native guide interval before the left edge of the first visible row.
        let position = leftmost.map(|edge| Vector2 { x: edge.x - 10.0, y: edge.y });
        if let Some(row) = existing {
            if let Some(pos) = position {
                row.get_component::<RectTransform>().set_anchored_position(pos);
            }
            row.set_active(position.is_some());
            self.row_id = Some(row.get_instance_id());
            return;
        }
        let Some(position) = position else { return; };
        let Some(template) = child(root, "StickRPush") else { return; };
        if ResourceManager_2::is_loading_2(ATLAS) { return; }
        let atlas = ResourceManager_2::get_asset::<SpriteAtlas>(ATLAS);
        if atlas.is_null() { return; }
        let clone = Object_2::instantiate_5(template, root.get_transform(), false);
        let Some(row) = clone.try_cast::<GameObject>() else { return; };
        let Some((icon, label)) = child(row, "Icon").zip(child(row, "Text")) else {
            Object_2::destroy_2(row); return;
        };
        let icon = icon.get_component::<Image>();
        let label = label.get_component::<TextMeshProUGUI>();
        if icon.is_null() || label.is_null() { Object_2::destroy_2(row); return; }
        let cached = self.sprite_id.and_then(|id| {
            let object = Object_2::find_object_from_instance_id(id);
            if object.is_null() { None } else { object.try_cast::<engage::unity_engine::sprite::Sprite>() }
        });
        let sprite = cached.unwrap_or_else(|| atlas.get_sprite("StickLPush"));
        if sprite.is_null() { Object_2::destroy_2(row); return; }
        self.sprite_id = Some(sprite.get_instance_id());
        icon.set_sprite(sprite);
        label.set_text("Log / Chat");
        row.set_name(ROW);
        let rect = row.get_component::<RectTransform>();
        let text_rect = ITMP_TextMethods::get_rect_transform(label);
        let height = rect.get_size_delta().y;
        let caption_width = label.get_preferred_width().ceil();
        text_rect.set_size_delta(Vector2 { x: caption_width, y: height });
        let width = text_rect.get_anchored_position().x + caption_width;
        rect.set_size_delta(Vector2 { x: width, y: height });
        rect.set_pivot(Vector2 { x: 1.0, y: 1.0 });
        rect.set_anchored_position(position);
        row.set_active(true);
        self.row_id = Some(row.get_instance_id());
        engage_ap_runtime::worker::log("ap_chat_guide_created", serde_json::json!({}));
    }
}

pub fn eligible_frame() {
    GUIDE.with_borrow_mut(|g| {
        if !crate::log_overlay::has_binding() { return; }
        g.frame = Some(Time::get_frame_count());
        let now = Instant::now();
        if !g.requested || (g.row_id.is_none() && ResourceManager_2::is_loading_2(ATLAS)) { return; }
        let changed = LAYOUT_CHANGED.swap(false, Ordering::Relaxed);
        if !changed && g.next_refresh.is_some_and(|next| now < next) { return; }
        g.next_refresh = Some(now + Duration::from_millis(500));
        g.refresh();
        if g.row_id.is_none() { g.next_refresh = None; }
    });
}

pub fn after_frame() {
    GUIDE.with_borrow_mut(|g| {
        if !g.requested && crate::log_overlay::has_binding() && ResourceManager_2::file_exists(ATLAS) {
            g.requested = ResourceManager_2::try_load_global_async::<SpriteAtlas>(
                ATLAS, Action_1::<SpriteAtlas>::from_il_instance(IlInstance::null()));
        }
        if !g.frame.is_some_and(|f| Time::get_frame_count().wrapping_sub(f) > 1) { return; }
        if let Some(id) = g.row_id {
            let obj = Object_2::find_object_from_instance_id(id);
            if !obj.is_null() {
                if let Some(row) = obj.try_cast::<GameObject>() { row.set_active(false); }
            }
        }
        g.frame = None;
        g.next_refresh = None;
    });
}

// Both MapKeyHelp.Setup and HubSequence publish visibility after rebuilding the strip.
#[skyline::hook(offset=0x1bd90a0)]
fn guide_visible(show: bool, method: unity::OptionalMethod) {
    call_original!(show, method);
    LAYOUT_CHANGED.store(true, Ordering::Relaxed);
}

pub fn install() {
    if KeyHelp::set_visible_method_info().method_ptr as usize == unity::module_base() + 0x1bd90a0 {
        skyline::install_hooks!(guide_visible);
    }
}

pub fn leave_gameplay() {
    GUIDE.with_borrow_mut(|g| {
        for id in [g.row_id, g.sprite_id].into_iter().flatten() {
            let object = Object_2::find_object_from_instance_id(id);
            if !object.is_null() { Object_2::destroy_2(object); }
        }
        if g.requested { ResourceManager_2::try_release_global(ATLAS); }
        *g = Guide::default();
    });
}
