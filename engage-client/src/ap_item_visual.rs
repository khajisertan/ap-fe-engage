//! Read-only production presentation for exact authored carried-check identities.
use crate::guest_indicators::{ap_icon, ApIcon};
use engage::app::{
    godunit::GodUnit,
    helpparamsetter::{HelpParamSetter, IHelpParamSetter},
    infoutil::InfoUtil,
    itemdata::{IItemDataMethods, ItemData},
    unit::{IUnitMethods, Unit},
    unititem::{IUnitItem, IUnitItemMethods, UnitItem},
    unitring::UnitRing,
    ut::Ut,
};
use engage::root::mapinfogaugesublocatorroot::{
    IMapInfoGaugeSubLocatorRoot, MapInfoGaugeSubLocatorRoot,
};
use engage::tm_pro::tmp_text::ITMP_TextMethods;
use engage::unity_engine::{
    gameobject::{GameObject, IGameObjectMethods},
    ui::image::Image,
};
use engage_ap_campaign_core::run::Binding;
use engage_ap_runtime::worker;
use serde_json::json;
use std::sync::atomic::{AtomicBool, Ordering};
use unity::{Array, Cast, FromIlInstance, IlNull, OptionalMethod, SystemObject};
use engage::unity_engine::object_2::{Object_2, IObject_2Methods};
use engage::unity_engine::{component::IComponentMethods,transform::ITransformMethods};
use engage::tm_pro::tmp_text::TMP_Text;
use std::sync::{Mutex, OnceLock};
#[path="carried_refresh_policy.rs"] mod refresh;
static WATCHES: OnceLock<Mutex<refresh::Watches>> = OnceLock::new();
fn watches()-> &'static Mutex<refresh::Watches> { WATCHES.get_or_init(||Mutex::new(refresh::Watches::default())) }
pub fn forget_widget(id:i32) { watches().lock().unwrap().forget(id); }
// Scalars only: restore pooled widgets before ordinary item binding.
static ICON_SIZES:OnceLock<Mutex<std::collections::BTreeMap<i32,(f32,f32)>>>=OnceLock::new();
static TITLES:OnceLock<Mutex<std::collections::BTreeMap<i32,(i32,[f32;4])>>>=OnceLock::new();
type TextColors = std::collections::BTreeMap<i32, ([f32; 4], [f32; 4])>;
static LOAN_TEXT: OnceLock<Mutex<TextColors>> = OnceLock::new();

pub fn restore_loan_text(label: TMP_Text) {
    if label.is_null() { return; }
    let Some(colors) = LOAN_TEXT.get() else { return };
    let Some((native, applied)) = colors.lock().unwrap().remove(&label.get_instance_id()) else { return };
    let current = label.get_color();
    if [current.r, current.g, current.b, current.a] == applied {
        label.set_color(engage::unity_engine::color::Color { r:native[0], g:native[1], b:native[2], a:native[3] });
    }
}

pub fn tint_loan_text(label: TMP_Text) {
    if label.is_null() { return; }
    restore_loan_text(label);
    let c = label.get_color();
    let peak = c.r.max(c.g).max(c.b);
    let tint = engage::unity_engine::color::Color { r:0.86*peak, g:0.68*peak, b:peak, a:c.a };
    LOAN_TEXT.get_or_init(Default::default).lock().unwrap().insert(label.get_instance_id(),
        ([c.r,c.g,c.b,c.a], [tint.r,tint.g,tint.b,tint.a]));
    label.set_color(tint);
}

pub fn destroyed_widget(id:i32){
 forget_widget(id);
 if let Some(colors)=LOAN_TEXT.get(){colors.lock().unwrap().remove(&id);}
 if let Some(s)=ICON_SIZES.get(){s.lock().unwrap().remove(&id);}
 if let Some(t)=TITLES.get(){t.lock().unwrap().retain(|image,(title,_)|*image!=id&&*title!=id);}
}
fn fit_icon(image:Image,ap:bool, size:f32){
 use engage::unity_engine::{recttransform::{RectTransform,IRectTransformMethods},vector2::Vector2};
 if image.is_null(){return;}let rect=image.get_game_object().get_component::<RectTransform>();if rect.is_null(){return;}
 let id=image.get_instance_id();let mut sizes=ICON_SIZES.get_or_init(||Mutex::new(Default::default())).lock().unwrap();
 if let Some((x,y))=sizes.remove(&id){rect.set_size_delta(Vector2{x,y});}
 if ap{let native=rect.get_size_delta();if sizes.len()<64{sizes.insert(id,(native.x,native.y));rect.set_size_delta(Vector2{x:size,y:size});}}
}
pub fn restore_title(title:TMP_Text){
 use engage::unity_engine::color::Color;
 if title.is_null(){return;}let id=title.get_instance_id();let mut titles=TITLES.get_or_init(||Mutex::new(Default::default())).lock().unwrap();
 let image=titles.iter().find(|(_,v)|v.0==id).map(|(k,_)|*k);
 if let Some(image)=image{if let Some((_,c))=titles.remove(&image){title.set_color(Color{r:c[0],g:c[1],b:c[2],a:c[3]});}}
}
fn blue_title(image:Image,title:TMP_Text){
 use engage::unity_engine::color::Color;
 if image.is_null()||title.is_null(){return;}let mut titles=TITLES.get_or_init(||Mutex::new(Default::default())).lock().unwrap();
 let c=title.get_color();if titles.len()<64{titles.entry(image.get_instance_id()).or_insert((title.get_instance_id(),[c.r,c.g,c.b,c.a]));title.set_color(Color{r:0.45,g:0.78,b:1.,a:c.a});}
}


/// Bind the equipped-name label to its inventory icon's existing hint watch.
pub fn equipped_title(unit: Unit, title: TMP_Text) {
    if unit.is_null() || title.is_null() { return; }
    let equipped = unit.get_item_equipped();
    if !equipped.is_null() && equipped.get_is_drop()
        && matches_item(equipped, ap_items(unit).completed.into_iter())
    {
        ordinary_item_title(title, equipped.m_item());
        return;
    }
    let watches = watches().lock().unwrap();
    if watches.0.is_empty() { return; }
    let mission = crate::routing::active_mission();
    let Some(binding) = crate::general_grants::loot_save_binding() else { return; };
    let key = binding.key();
    for (item, check) in visible_candidates(mission, unit) {
        if !item.get_is_equipped() || !item.is_weapon() || !crate::loot_checks::check_enabled(&binding, check) { continue; }
        let location = check.location.code;
        let Some(w) = watches.0.iter().rev().find(|w| w.body.is_none() && w.mission == mission && w.binding == key && w.location == location) else { continue; };
        let c = title.get_color();
        TITLES.get_or_init(||Mutex::new(Default::default())).lock().unwrap()
            .insert(w.image, (title.get_instance_id(), [c.r,c.g,c.b,c.a]));
        if engage_ap_runtime::tracker::carried_reward(&binding,location).is_some() {
            title.set_color(engage::unity_engine::color::Color{r:0.45,g:0.78,b:1.,a:c.a});
        }
        break;
    }
}

// The ordinary tooltip branch uses ItemData's active color palette. UnitItem's
// palette also reads its drop flag, which must remain set for loot processing.
fn ordinary_item_title(title: TMP_Text, data: ItemData) {
    if !title.is_null() && !data.is_null() {
        title.set_color(data.get_font_color(true));
    }
}

fn watch(frame:GameObject, unit:Unit, item:UnitItem, body:Option<TMP_Text>) {
    let image=artwork(frame);
    if image.is_null() {return;}
    forget_widget(image.get_instance_id());
    let Some(binding)=crate::general_grants::loot_save_binding() else{return;};
    let Some(location)=carried_location(unit,item,&binding) else{return;};
    let text=body.map(|b|b.get_text().to_string()).unwrap_or_default();
    watches().lock().unwrap().bind(refresh::Watch{image:image.get_instance_id(),body:body.map(|b|b.get_instance_id()),binding:binding.key(),mission:crate::routing::active_mission(),location,text});
}

/// Called only on the native UI thread. Resolve live Unity IDs on metadata
/// changes; never retain managed pointers or rebuild native menus/selections.
pub fn poll() {
    use engage_ap_runtime::tracker;
    static SEEN:std::sync::atomic::AtomicU64=std::sync::atomic::AtomicU64::new(0);
    let revision=tracker::revision();
    if SEEN.swap(revision,Ordering::Relaxed)==revision {return;}
    let Some(binding)=crate::general_grants::loot_save_binding() else {watches().lock().unwrap().0.clear();return;};
    let pending={let mut w=watches().lock().unwrap();w.scope(&binding.key(),crate::routing::active_mission());w.0.clone()};
    let mut changed=0;
    for mut w in pending {
        let obj=Object_2::find_object_from_instance_id(w.image);
        if obj.is_null() {forget_widget(w.image);continue;}
        let image=Image::from_il_instance(obj.as_instance());
        if !crate::guest_indicators::owns_ap_icon(image) {forget_widget(w.image);continue;}
        let reward=tracker::carried_reward(&binding,w.location);
        let next=tracker::carried_description(reward.as_ref());
        if let Some(id)=w.body {
            let obj=Object_2::find_object_from_instance_id(id);
            if obj.is_null(){forget_widget(w.image);continue;}
            let body=TMP_Text::from_il_instance(obj.as_instance());
            if body.get_text().to_string()!=w.text {forget_widget(w.image);continue;}
            if next!=w.text {body.set_text(next.as_str());changed+=1;}
        }
        ap_icon(image,Some(if reward.is_some(){ApIcon::HintedItem}else{ApIcon::Item}));
        let parent=image.get_transform().get_parent();
        if !parent.is_null(){crate::guest_indicators::ap_frame(parent.get_game_object(),reward.is_some());}
        if reward.is_some(){
         let title=TITLES.get_or_init(||Mutex::new(Default::default())).lock().unwrap().get(&w.image).map(|v|v.0);
         if let Some(id)=title{let obj=Object_2::find_object_from_instance_id(id);if !obj.is_null(){blue_title(image,TMP_Text::from_il_instance(obj.as_instance()));}}
        }
        w.text=next;
        watches().lock().unwrap().bind(w);
    }
    if changed>0 {worker::log("ap_item_hint_refreshed",json!({"tooltips":changed,"revision":revision}));}
}

use engage::root::mapinfogaugesublocatorroot::{IMapInfoGaugeSubLocatorRootMethods, MapInfoGaugeSubLocatorRoot_Parts};

fn paint_item_icon(frame: GameObject, selected: bool, known: bool, size:f32) -> bool {
    crate::guest_indicators::ap_frame(frame,selected&&known);
    let image=artwork(frame);
    if !image.is_null(){forget_widget(image.get_instance_id());}
    let applied = ap_icon(artwork(frame), selected.then_some(if known { ApIcon::HintedItem } else { ApIcon::Item }));
    fit_icon(image,applied,size);
    applied
}

fn carried_reward(unit: Unit, item: UnitItem) -> Option<engage_ap_runtime::tracker::CarriedReward> {
    let binding = crate::general_grants::loot_save_binding()?;
    let location=carried_location(unit,item,&binding)?;
    engage_ap_runtime::tracker::carried_reward(&binding, location)
}
fn visible_candidates(mission: u8, unit: Unit) -> impl Iterator<Item = (UnitItem, &'static engage_ap_campaign_core::loot::Check)> {
    crate::loot_checks::carried_candidates(mission, unit)
        .chain(crate::retry_retention::stolen_chest_items(mission, unit))
}

use engage::app::unitstatussetter::{IUnitStatusSetter, IUnitStatusSetter_ItemSetter, UnitStatusSetter};

pub fn clear_details(panel: UnitStatusSetter) {
    if panel.is_null() || panel.m_item().is_null() { return; }
    for row in panel.m_item().iter().filter(|row| !row.is_null()) {
        let image = artwork(row.m_icon());
        if !image.is_null() && crate::guest_indicators::owns_ap_icon(image) {
            restore_title(row.m_name().into());
            paint_item_icon(row.m_icon(), false, false, 48.);
        }
    }
}

pub fn details(panel: UnitStatusSetter, unit: Unit) {
    if panel.is_null() || panel.m_item().is_null() { return; }
    let checks = ap_items(unit);
    if checks.outstanding.is_empty() { return; }
    for (index, row) in panel.m_item().iter().enumerate() {
        let item = InfoUtil::get_unit_item(unit, index as i32);
        if row.is_null() || !matches_item(item, checks.outstanding.iter().copied()) { continue; }
        let known = carried_reward(unit, item).is_some();
        let frame = row.m_icon();
        if !paint_item_icon(frame, true, known, 48.) { continue; }
        let title = row.m_name();
        if !item.is_weapon() {
            if !title.is_null() { title.set_text("AP Item"); }
            if !row.m_count().is_null() { row.m_count().set_text(""); }
        }
        let image = artwork(frame);
        if !title.is_null() && !image.is_null() {
            let label: TMP_Text = title.into();
            let c = label.get_color();
            TITLES.get_or_init(Default::default).lock().unwrap().insert(
                image.get_instance_id(), (label.get_instance_id(), [c.r,c.g,c.b,c.a]));
            if known { blue_title(image, label); }
        }
        watch(frame, unit, item, None);
        observed(&DETAILS, "unit_details");
    }
}
fn carried_location(unit:Unit,item:UnitItem,binding:&Binding)->Option<i64> {
    visible_candidates(crate::routing::active_mission(), unit)
        .find(|(candidate, check)| matches_item(item, std::iter::once(*candidate)) && crate::loot_checks::check_enabled(binding, check))
        .map(|(_, check)| check.location.code)
}

#[derive(Default)]
struct CarriedItems {
    outstanding: Vec<UnitItem>,
    completed: Vec<UnitItem>,
}

fn ap_items(unit: Unit) -> CarriedItems {
    let mut result = CarriedItems::default();
    if !crate::loot_checks::ready() || unit.is_null() || unit.is_dead() {
        return result;
    }
    let mut checks = visible_candidates(crate::routing::active_mission(), unit).peekable();
    if checks.peek().is_none() {
        return result;
    }
    let Some(binding) = crate::general_grants::loot_save_binding() else { return result; };
    if let Some(completed) = crate::general_grants::completed_loot_locations() {
        for (item, check) in checks {
            if !crate::loot_checks::check_enabled(&binding, check) { continue; }
            if completed.contains(&check.location.code) {
                result.completed.push(item);
            } else {
                result.outstanding.push(item);
            }
        }
    }
    result
}

fn matches_item(item: UnitItem, checks: impl Iterator<Item = UnitItem>) -> bool {
    !item.is_null() && checks.into_iter().any(|check| item.as_instance().as_ptr() == check.as_instance().as_ptr())
}

fn artwork(root: GameObject) -> Image {
    if root.is_null() {
        return Image::null();
    }
    let icon = Ut::find_child_game_object_2(root, "Icon");
    if icon.is_null() {
        return Image::null();
    }
    let component = icon.get_component_3("Image");
    Image::from_il_instance(component.as_instance())
}

// The native renderer takes drop styling as an argument. Scope the override to
// these exact frame/item pairs during a UI bind and leave the native drop flag intact.
static COMPLETED_FRAMES: std::sync::Mutex<Vec<(usize, usize)>> = std::sync::Mutex::new(Vec::new());

fn frame_item(frame: GameObject, data: ItemData) -> (usize, usize) {
    (frame.as_instance().as_ptr() as usize, data.as_instance().as_ptr() as usize)
}

fn without_drop_background(frames: Vec<(usize, usize)>, bind: impl FnOnce()) {
    let previous = std::mem::replace(&mut *COMPLETED_FRAMES.lock().unwrap(), frames);
    bind();
    *COMPLETED_FRAMES.lock().unwrap() = previous;
}

#[skyline::hook(offset = 0x2913e00)]
fn icon_base(frame: GameObject, data: ItemData, valid: bool, equip: bool, drop: bool, enchant: bool, method: OptionalMethod) {
    let drop = drop && (frame.is_null() || data.is_null()
        || !COMPLETED_FRAMES.lock().unwrap().contains(&frame_item(frame, data)));
    call_original!(frame, data, valid, equip, drop, enchant, method);
}

static MAP: AtomicBool = AtomicBool::new(false);
static DETAILS: AtomicBool = AtomicBool::new(false);
static STRIP: AtomicBool = AtomicBool::new(false);
static HELP: AtomicBool = AtomicBool::new(false);
static WEAPON: AtomicBool = AtomicBool::new(false);

fn observed(flag: &AtomicBool, surface: &str) {
    if !flag.swap(true, Ordering::Relaxed) {
        worker::log("ap_item_visual_applied", json!({"surface": surface, "mission": crate::routing::active_mission()}));
    }
}

// SetIcon inlines SetDropItemIcon in the native gauge refresh.
#[skyline::hook(offset = 0x20767b0)]
fn map_drop(this: MapInfoGaugeSubLocatorRoot, unit: Unit, method: OptionalMethod) {
    // SetIcon draws the HP front, damage and shine layers in the same call.
    // Supply the selected target's calculated HP only for that native draw.
    #[cfg(not(feature = "engagelink-preview-fixture"))]
    let native_hp = crate::engagelink_preview::strike_map_hp(unit)
        .filter(|_| !this.is_null())
        .map(|(before, after)| {
            let native = (this.m_hp_before_battle(), this.m_hp_after_battle());
            this.set_hp_forecast(before, after);
            native
        });
    call_original!(this, unit, method);
    #[cfg(not(feature = "engagelink-preview-fixture"))]
    if let Some((before, after)) = native_hp {
        this.set_hp_forecast(before, after);
    }
    if this.is_null() {
        return;
    }
    let images = this.m_images();
    if images.is_null() {
        return;
    }
    #[cfg(not(feature = "engagelink-preview-fixture"))]
    crate::engagelink_preview::refresh_gauge(this, unit);
    if let Some(image) = images.iter().nth(8) {
        let checks = ap_items(unit);
        let badge = (!checks.outstanding.is_empty()).then_some(ApIcon::Map);
        if ap_icon(image, badge) {
            observed(&MAP, "map");
        }
        
        if checks.outstanding.is_empty() && !checks.completed.is_empty() && !(0..8).any(|slot| {
            let item = unit.get_item(slot);
            !item.is_null() && item.get_is_drop() && !matches_item(item, checks.completed.iter().copied())
        }) {
            this.set_active(MapInfoGaugeSubLocatorRoot_Parts::drop_item(), false);
        }
    }
}

#[skyline::hook(offset = 0x2912c40)]
fn icon_strip(frames: Array<GameObject>, unit: Unit, method: OptionalMethod) {
    let checks = ap_items(unit);
    let count = if checks.outstanding.is_empty() && checks.completed.is_empty() {
        0
    } else {
        InfoUtil::get_show_item_icon_num(unit).max(0) as usize
    };
    let completed = if frames.is_null() || checks.completed.is_empty() {
        Vec::new()
    } else {
        frames.iter().take(count).enumerate().filter_map(|(index, frame)| {
            let item = InfoUtil::get_unit_item(unit, index as i32);
            (!frame.is_null() && matches_item(item, checks.completed.iter().copied()))
                .then(|| frame_item(frame, item.m_item()))
        }).collect()
    };
    without_drop_background(completed, || call_original!(frames, unit, method));
    if frames.is_null() {
        return;
    }
    for (index, frame) in frames.iter().enumerate() {
        // Recompute after each native bind, including when equipment changes the
        // displayed slot order. Clear overrides on unused and ordinary slots.
        let selected = index < count && matches_item(InfoUtil::get_unit_item(unit, index as i32), checks.outstanding.iter().copied());
        let known = selected && carried_reward(unit, InfoUtil::get_unit_item(unit, index as i32)).is_some();
        if paint_item_icon(frame, selected, known, 56.) {
            observed(&STRIP, "inventory");
            watch(frame,unit,InfoUtil::get_unit_item(unit,index as i32),None);
        }
    }
}

#[skyline::hook(offset = 0x215acf0)]
fn item_help(
    this: HelpParamSetter,
    frame: GameObject,
    data: ItemData,
    unit: Unit,
    god: GodUnit,
    ring: UnitRing,
    endurance: i32,
    item: UnitItem,
    enchant: bool,
    method: OptionalMethod,
) {
    #[cfg(all(feature = "release-profile", not(feature = "engagelink-preview-fixture")))]
    crate::engagelink_preview::restore_loan_help(this);
    if !this.is_null(){restore_title(this.m_content_name().into());}
    let checks = ap_items(unit);
    let collected = matches_item(item, checks.completed.iter().copied());
    let completed = if !this.is_null() && collected {
        vec![frame_item(this.m_item_icon(), data)]
    } else {
        Vec::new()
    };
    without_drop_background(completed, || call_original!(this, frame, data, unit, god, ring, endurance, item, enchant, method));
    if this.is_null() {
        return;
    }
    let check = matches_item(item, checks.outstanding.into_iter());
    let reward = if check { carried_reward(unit, item) } else { None };
    let icon_applied = paint_item_icon(this.m_item_icon(), check, reward.is_some(), 48.);
    if !check {
        if collected { ordinary_item_title(this.m_content_name().into(), data); }
        #[cfg(all(feature = "release-profile", not(feature = "engagelink-preview-fixture")))]
        crate::engagelink_preview::guest_help(this, unit, item);
        return;
    }
    let title = this.m_content_name();
    let body = this.m_contents_text();
    if title.is_null() || body.is_null() {
        return;
    }
    // Register even unknown titles so a live hint can recolor without reselection.
    let image=artwork(this.m_item_icon());
    if !image.is_null(){
     let c=title.get_color();TITLES.get_or_init(||Mutex::new(Default::default())).lock().unwrap().insert(image.get_instance_id(),(title.get_instance_id(),[c.r,c.g,c.b,c.a]));
     if reward.is_some(){blue_title(image,title.into());}
    }
    body.set_text(engage_ap_runtime::tracker::carried_description(reward.as_ref()));
    if icon_applied {watch(this.m_item_icon(),unit,item,Some(body.into()));}
    if item.is_weapon() {
        // Keep the native combat name, stats, range, equipment marker and uses.
        observed(&WEAPON, "weapon_tooltip");
    } else {
        title.set_text("AP Item");
        let uses = this.m_endurance();
        if !uses.is_null() { uses.set_text(""); }
    }
    if !HELP.swap(true, Ordering::Relaxed) {
        worker::log("ap_item_visual_applied", json!({"surface": "tooltip", "icon_applied": icon_applied, "mission": crate::routing::active_mission(), "catalogue": cfg!(feature = "loot-checks")}));
    }
}

pub fn install() {
    let methods = [
        (MapInfoGaugeSubLocatorRoot::set_icon_method_info().method_ptr as usize, 0x20767b0),
        (InfoUtil::try_set_item_icon_list_method_info().method_ptr as usize, 0x2912c40),
        (HelpParamSetter::set_item_data_method_info().method_ptr as usize, 0x215acf0),
        (InfoUtil::try_set_item_icon_base_method_info().method_ptr as usize, 0x2913e00),
    ];
    if methods.iter().all(|(actual, offset)| *actual == unity::module_base() + offset) {
        skyline::install_hooks!(map_drop, icon_strip, item_help, icon_base);
        worker::log("ap_item_visual_ready", json!({"catalogue": cfg!(feature = "loot-checks")}));
    } else {
        worker::log("ap_item_visual_skipped", json!({"reason": "native method mismatch"}));
    }
}
