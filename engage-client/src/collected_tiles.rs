//! Read-only map HUD badges, owned by the map canvas. Native tile commands and
//! the map simulation never receive these objects.
use crate::tile_marker_policy::{available, Tile};
use engage::app::{
    gameui::{GameUI, GameUI_Priority}, map::Map,
    mapobject::MapObject_Actions, mapinspector::MapInspector_Kind, mapinspectors::MapInspectors,
    mapsight::{MapSight, IMapSightMethods}, singletonclass_1::ISingletonClass_1Methods,
};
use engage::root::{mapui::MapUI, mapuiicon::MapUIIcon};
use engage::unity_engine::{
    camera::{Camera, ICameraMethods}, component::IComponentMethods,
    gameobject::{GameObject, IGameObjectMethods}, object_2::{Object_2, IObject_2Methods},
    recttransform::{RectTransform, IRectTransformMethods}, time::Time, transform::ITransformMethods,
    ui::{graphic::IGraphicMethods, image::{Image, IImageMethods}}, vector2::Vector2, sprite::{Sprite, ISpriteMethods},
};
use engage_ap_campaign_core::loot::Kind;
use engage_ap_runtime::general_network;
use std::{cell::RefCell, sync::atomic::{AtomicBool, Ordering}, time::{Duration, Instant}};
use unity::{Cast, OptionalMethod};

struct Badge { tile: Tile, id: Option<i32>, eligible: bool, reported: bool }
#[derive(Default)]
struct Display {
    sprite_id: Option<i32>, mission: u8, badges: Vec<Badge>, loaded: bool, retry: Option<Instant>, last_frame: Option<i32>,
    next_tile_check: Option<Instant>,
}
thread_local! { static DISPLAY: RefCell<Display> = RefCell::default(); }
static RESET: AtomicBool = AtomicBool::new(false);
// Compile-time control for comparing otherwise identical native test fixtures.
const MARKERS_DISABLED: bool = cfg!(feature = "admission-fixture")
    && option_env!("ENGAGE_AP_TEST_WITHOUT_TILE_MARKERS").is_some();

pub fn reset() { RESET.store(true, Ordering::Release); }

fn object(id: i32) -> Option<GameObject> {
    let obj = Object_2::find_object_from_instance_id(id);
    if obj.is_null() { None } else { obj.try_cast::<GameObject>() }
}

impl Display {
    fn clear(&mut self) {
        for badge in self.badges.drain(..) {
            if let Some(obj) = badge.id.and_then(object) { Object_2::destroy_2(obj); }
        }
        if let Some(sprite) = self.sprite_id.and_then(sprite) {
            let texture = sprite.get_texture();
            if !texture.is_null() { Object_2::destroy_2(texture); }
            Object_2::destroy_2(sprite);
        }
        *self = Self::default();
    }

    fn load(&mut self, mission: u8) {
        let now = Instant::now();
        if self.loaded || self.retry.is_some_and(|time| now < time) { return; }
        self.retry = Some(now + Duration::from_secs(2));
        let Some(binding) = crate::general_grants::loot_save_binding() else { return };
        let Ok(Some(run)) = general_network::snapshot() else { return };
        if run.binding != binding { return; }
        let Ok(mut pending) = crate::missions::attempt_pending(&run, mission) else { return };
        let Ok(queued) = crate::loot_checks::queued_codes(&binding) else { return };
        pending.extend(queued);
        self.badges = available(&binding.contract, mission, &run.local_checks, &run.server_checks, &pending)
            .into_iter().map(|tile| Badge { tile, id: None, eligible: false, reported: false }).collect();
        engage_ap_runtime::worker::log("tile_markers_loaded",
            serde_json::json!({"mission": mission, "available": self.badges.len()}));
        self.loaded = true;
    }
}

fn sprite(id: i32) -> Option<Sprite> {
    let obj = Object_2::find_object_from_instance_id(id);
    if obj.is_null() { None } else { obj.try_cast::<Sprite>() }
}

fn badge(canvas: GameObject, logo: Sprite) -> GameObject {
    let obj = GameObject::new("AP available tile".into());
    obj.set_layer(canvas.get_layer());
    let rect = obj.add_component_2::<RectTransform>();
    rect.set_parent_2(canvas.get_transform(), false);
    rect.set_size_delta(Vector2 { x: 30., y: 30. });
    let image = obj.add_component_2::<Image>();
    image.set_sprite(logo);
    image.set_raycast_target(false);
    obj.set_active(false);
    obj
}

pub fn cursor_tick() {
    if MARKERS_DISABLED { return; }
    let mission = crate::routing::active_mission();
    if mission == 0 { return; }
    DISPLAY.with_borrow_mut(|state| {
        if RESET.swap(false, Ordering::AcqRel) || state.mission != mission {
            state.clear();
            state.mission = mission;
        }
        state.load(mission);
        if state.badges.is_empty() { return; }
        let now = Instant::now();
        let frame = Time::get_frame_count();
        let resumed = state.last_frame.is_none_or(|last| frame.wrapping_sub(last) > 1);
        state.last_frame = Some(frame);
        // GetActionImpl obtains a list of map objects. Tile state changes on actions,
        // whereas the overhead-icon callback must follow camera motion every frame.
        if !resumed && state.next_tile_check.is_some_and(|next| now < next) { return; }
        state.next_tile_check = Some(now + Duration::from_secs(1));
        let canvas = GameUI::get_canvas(GameUI_Priority::map_ui());
        if canvas.is_null() { return; }
        let Some(logo) = state.sprite_id.and_then(sprite).or_else(||
            crate::guest_indicators::make_ap_sprite(crate::guest_indicators::ApIcon::Item)
        ) else { return };
        state.sprite_id = Some(logo.get_instance_id());
        let sight = MapSight::get_instance();
        for entry in &mut state.badges {
            let Tile { kind, x, z } = entry.tile;
            let kind = if kind == Kind::Chest { MapInspector_Kind::tbox() } else { MapInspector_Kind::visit() };
            let inspector = MapInspectors::get_poke_inspector_2(kind, x, z);
            // EventOpenObject -> Map.Open plays Done at this tile for either army.
            // GetCompleted also returns 1 on untouched Chapter 5 inspectors.
            let action = Map::get_action_impl(x, z);
            entry.eligible = !inspector.is_null() && action != MapObject_Actions::done()
                && !sight.is_null() && (!sight.get_is_usable() || sight.is_view_in(x, z));
            if entry.id.is_none() {
                engage_ap_runtime::worker::log("tile_marker_created", serde_json::json!({
                    "mission":mission, "x":x, "z":z, "object_action":action.value, "has_inspector":!inspector.is_null(), "eligible":entry.eligible
                }));
            }
            if entry.id.and_then(object).is_none() {
                let obj = badge(canvas, logo);
                entry.id = Some(obj.get_instance_id());
            }
        }
    });
}

fn position(entry: &Badge, obj: GameObject, camera: Camera, offset: Vector2) -> bool {
    if !entry.eligible {
        if obj.get_active_self() { obj.set_active(false); }
        return false;
    }
    let tile = entry.tile;
    let mut anchor = Map::cell_to_world_2(tile.x, tile.z);
    anchor.x += offset.x;
    anchor.z += offset.y;
    let point = camera.world_to_screen_point_2(anchor);
    let bounds = camera.get_pixel_rect();
    let visible = point.z > 0.
        && (bounds.m_x_min..=bounds.m_x_min + bounds.m_width).contains(&point.x)
        && (bounds.m_y_min..=bounds.m_y_min + bounds.m_height).contains(&point.y);
    if visible {
        // Same screen-pixel transform convention as MapInfoIconLocatorRoot.SetPosition.
        obj.get_transform().set_position(point);
    }
    if obj.get_active_self() != visible { obj.set_active(visible); }
    visible
}

// Sample the camera chosen by the overhead-icon UI when it refreshes wall
// and door locators. MapUI can select Camera.main independently of MapCamera.
#[skyline::hook(offset = 0x202a820)]
fn overhead_icons_updated(this: MapUIIcon, method: OptionalMethod) {
    call_original!(this, method);
    DISPLAY.with(|display| {
        let Ok(mut state) = display.try_borrow_mut() else { return };
        if state.last_frame.is_none() || RESET.load(Ordering::Acquire) { return; }
        let camera = MapUI::get_camera();
        if camera.is_null() { return; }
        // Rotate the inset with the camera. Keep it a quarter-cell from center
        // on the dominant grid axis, even when the camera faces diagonally.
        let right = camera.get_transform().get_right();
        let dx = right.x + right.z;
        let dz = right.z - right.x;
        let scale = 1.25 / dx.abs().max(dz.abs()).max(f32::EPSILON); // 5 world units per tile
        let offset = Vector2 { x: dx * scale, y: dz * scale };
        let mission = state.mission;
        for entry in &mut state.badges {
            if let Some(obj) = entry.id.and_then(object) {
                if position(entry, obj, camera, offset) && !entry.reported {
                    entry.reported = true;
                    engage_ap_runtime::worker::log("tile_marker_visible",
                        serde_json::json!({"mission":mission, "x":entry.tile.x, "z":entry.tile.z}));
                }
            }
        }
    });
}

pub fn after_frame() {
    if MARKERS_DISABLED { return; }
    DISPLAY.with_borrow_mut(|state| {
        if RESET.swap(false, Ordering::AcqRel) { state.clear(); return; }
        if state.last_frame.is_some_and(|last| Time::get_frame_count().wrapping_sub(last) > 1) {
            for entry in &state.badges {
                if let Some(obj) = entry.id.and_then(object) { obj.set_active(false); }
            }
            state.last_frame = None;
        }
    });
}

pub fn install() {
    if MARKERS_DISABLED {
        engage_ap_runtime::worker::log("tile_markers_disabled_for_comparison", serde_json::json!({}));
        return;
    }
    if MapUIIcon::update_method_info().method_ptr as usize == unity::module_base() + 0x202a820 {
        skyline::install_hooks!(overhead_icons_updated);
    } else {
        engage_ap_runtime::worker::log("tile_marker_camera_hook_unavailable", serde_json::json!({}));
    }
}
