//! Per-widget AP guest colors. Never changes faction, materials or shared assets.
use engage::app::{unit::{Unit,IUnit,IUnitMethods,Unit_Status},force::{Force,Force_Type,IForce},minimapcontroller::{MiniMapController,IMiniMapController},godunit::GodUnit,mapinfocircle::MapInfoCircle,unitinfoparamsetter::{UnitInfoParamSetter,IUnitInfoParamSetter}};
use engage::root::mapinfogaugesublocatorroot::{MapInfoGaugeSubLocatorRoot,IMapInfoGaugeSubLocatorRoot};
use engage::unity_engine::{color::Color,spritemeshtype::SpriteMeshType,ui::{graphic::{Graphic,IGraphicMethods},image::{Image,IImageMethods}},object_2::{Object_2,IObject_2Methods},texture2d::{Texture2D,ITexture2DMethods},texture::ITextureMethods,sprite::{Sprite,ISpriteMethods},rect::Rect,vector2::Vector2};
use engage_ap_runtime::worker;
use std::{collections::BTreeMap,sync::{Mutex,OnceLock,atomic::{AtomicBool,Ordering}}};
use unity::{OptionalMethod,Cast,IlNull,FromIlInstance,SystemObject};
#[path="guest_sprite.rs"] mod guest_sprite;
#[path="guest_indicator_policy.rs"]mod policy;
fn rgba(c:Color)->policy::Rgba{[c.r,c.g,c.b,c.a]}
fn color(c:policy::Rgba)->Color{Color{r:c[0],g:c[1],b:c[2],a:c[3]}}
fn record(flag:&AtomicBool,part:&str){if !flag.swap(true,Ordering::Relaxed){worker::log("guest_indicator_applied",serde_json::json!({"part":part}));}}
static RING:AtomicBool=AtomicBool::new(false);
static GAUGE:AtomicBool=AtomicBool::new(false);
static BANNER:AtomicBool=AtomicBool::new(false);
static NAME_TARGET:AtomicBool=AtomicBool::new(false);
static TINTS:OnceLock<Mutex<policy::Tints>>=OnceLock::new();
// Component overrideSprite roots each owned sprite/texture. Only scalar IDs
// survive callbacks. The original faction sprite is never replaced.
static ASSETS:OnceLock<Mutex<BTreeMap<i32,(i32,bool)>>>=OnceLock::new();
fn restore(image:Image){
    if image.is_null(){return;}
    let id=image.get_instance_id();
    AP_VARIANTS.get_or_init(||Mutex::new(BTreeMap::new())).lock().unwrap().remove(&id);
    let old=ASSETS.get_or_init(||Mutex::new(BTreeMap::new())).lock().unwrap().remove(&id);
    if let Some((sprite_id,texture_owned))=old{
        let sprite=image.get_override_sprite();
        if !sprite.is_null()&&sprite.get_instance_id()==sprite_id{
            image.set_override_sprite(Sprite::null());
            if texture_owned{let texture=sprite.get_texture();if !texture.is_null(){Object_2::destroy_2(texture);}}
            Object_2::destroy_2(sprite);
            worker::log("guest_indicator_widget_restored",serde_json::json!({"image_id":id,"owned_texture_released":texture_owned,"native_sprite_retained":true}));
        }
    }
    if let Ok(mut t)=TINTS.get_or_init(||Mutex::new(policy::Tints::default())).try_lock(){
        if let Some(c)=t.restore(id,rgba(image.get_color())){image.set_color(color(c));}
    }
}
fn style(image:Image,guest:bool,banner:bool){
    if image.is_null(){return;}
    if !guest{restore(image);return;}
    let id=image.get_instance_id();
    let assets=ASSETS.get_or_init(||Mutex::new(BTreeMap::new())).lock().unwrap();
    if let Some((expected,_))=assets.get(&id){
        let sprite=image.get_override_sprite();
        if !sprite.is_null()&&sprite.get_instance_id()==*expected{
            
            return;
        }
        // A foreign override displaced ours. Do not touch its assets.
        worker::log("guest_indicator_asset_displaced",serde_json::json!({"banner":banner}));return;
    }
    if assets.len()>=32{return;}
    // Respect an existing non-native override from another UI customization.
    let current=image.get_override_sprite();let native=image.get_sprite();
    if !current.is_null()&&(native.is_null()||current.get_instance_id()!=native.get_instance_id()){return;}
    drop(assets);
    let Some(sprite) = guest_sprite::create(native, banner) else { return; };
    image.set_override_sprite(sprite);
    let mut assets = ASSETS.get().unwrap().lock().unwrap();
    assets.insert(id, (sprite.get_instance_id(), true));
    worker::log("guest_indicator_widget_created",serde_json::json!({"banner":banner,"tracked_widgets":assets.len()}));
}


#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ApIcon {
    Map,
    Item,
    HintedItem,
}
static AP_VARIANTS: OnceLock<Mutex<BTreeMap<i32, ApIcon>>> = OnceLock::new();
static AP_FRAMES: OnceLock<Mutex<BTreeMap<i32,([f32;4],[f32;4])>>> = OnceLock::new();
pub fn ap_frame(root:engage::unity_engine::gameobject::GameObject,known:bool) {
    use engage::unity_engine::gameobject::IGameObjectMethods;
    if root.is_null(){return;}
    let image=root.get_component::<Image>();if image.is_null(){return;}
    let id=image.get_instance_id();let mut colors=AP_FRAMES.get_or_init(||Mutex::new(BTreeMap::new())).lock().unwrap();
    if let Some((before,ours))=colors.remove(&id){if rgba(image.get_color())==ours{image.set_color(color(before));}}
    if !known{return;}
    let sprite=image.get_sprite();if sprite.is_null()||!sprite.get_name().to_string().starts_with("FrmItem"){return;}
    let before=rgba(image.get_color());let blue=[0.65,0.85,1.0,before[3]];
    image.set_color(color(blue));colors.insert(id,(before,blue));
}

pub fn owns_ap_icon(image: Image) -> bool {
    if image.is_null() { return false; }
    let id = image.get_instance_id();
    if !AP_VARIANTS.get_or_init(||Mutex::new(BTreeMap::new())).lock().unwrap().contains_key(&id) { return false; }
    let current = image.get_override_sprite();
    !current.is_null() && ASSETS.get_or_init(||Mutex::new(BTreeMap::new())).lock().unwrap()
        .get(&id).is_some_and(|(owned,_)| current.get_instance_id()==*owned)
}


pub fn ap_icon(image: Image, icon: Option<ApIcon>) -> bool {
    if image.is_null() {
        return false;
    }
    let Some(icon) = icon else {
        restore(image);
        return false;
    };
    let id = image.get_instance_id();
    let previous = AP_VARIANTS.get_or_init(|| Mutex::new(BTreeMap::new())).lock().unwrap().get(&id).copied();
    if previous.is_some_and(|old| old != icon) {
        // Release only our owned override; retain the native frame and sprite.
        restore(image);
    }
    let mut assets = ASSETS.get_or_init(|| Mutex::new(BTreeMap::new())).lock().unwrap();
    let current = image.get_override_sprite();
    if let Some((owned, _)) = assets.get(&id) {
        return !current.is_null() && current.get_instance_id() == *owned;
    }
    let native = image.get_sprite();
    if assets.len() >= 32 || (!current.is_null() &&
        (native.is_null() || current.get_instance_id() != native.get_instance_id())) {
        return false;
    }
    let Some(sprite) = make_ap_sprite(icon) else { return false; };
    image.set_override_sprite(sprite);
    assets.insert(id, (sprite.get_instance_id(), true));
    AP_VARIANTS.get_or_init(|| Mutex::new(BTreeMap::new())).lock().unwrap().insert(id, icon);
    true
}

/// The caller owns the returned sprite and its texture.
pub fn make_ap_sprite(icon: ApIcon) -> Option<Sprite> {
    let (size, pixels): (i32, &[u8]) = match icon {
        ApIcon::Map => (48, include_bytes!("../../.tools/ap-item-ui-assets/ap-preview-48.rgba")),
        ApIcon::Item => (64, include_bytes!("../../.tools/ap-item-ui-assets/ap-item-64.rgba")),
        ApIcon::HintedItem => (64, include_bytes!("../../.tools/ap-item-ui-assets/ap-item-64.rgba")),
    };
    let pixels: Vec<_> = pixels.chunks_exact(4).map(|p| Color {
        r: p[0] as f32 / 255., g: p[1] as f32 / 255.,
        b: p[2] as f32 / 255., a: p[3] as f32 / 255.,
    }).collect();
    let Some(array) = unity::Array::from_slice(&pixels) else { return None; };
    let texture = Texture2D::new_9(size, size);
    if texture.is_null() {
        return None;
    }
    texture.set_pixels_3(array, 0);
    texture.apply_3();
    let sprite = Sprite::create_7(texture, Rect {
        m_x_min: 0., m_y_min: 0., m_width: size as f32, m_height: size as f32,
    }, Vector2 { x: 0.5, y: 0.5 }, 100.);
    if sprite.is_null() {
        Object_2::destroy_2(texture);
        return None;
    }
    Some(sprite)
}

#[skyline::hook(offset=0x20696a0)]
fn ring(this:MapInfoCircle,unit:Unit,check_fixed:bool,method:OptionalMethod)->Color{
    let native=call_original!(this,unit,check_fixed,method);
    if !crate::guest_runtime::indicator_guest(unit){return native;}
    record(&RING,"ring");color(policy::purple(rgba(native)))
}
#[skyline::hook(offset=0x207b4a0)]
fn hp(this:MapInfoGaugeSubLocatorRoot,unit:Unit,method:OptionalMethod){
    call_original!(this,unit,method);
    if this.is_null(){return;}
    let images=this.m_images();if images.is_null()||images.len()<=14{return;}
    // Native SetHpGauge loads image 14 for the HP front color/fill. Images
    // 15/16 are separate damage/heal overlays and remain entirely native.
    let guest=crate::guest_runtime::indicator_guest(unit);let Some(image)=images.iter().nth(14)else{return;};
    if guest&&!image.is_null(){record(&GAUGE,"hp_front");}
    style(image,guest,false);
}
#[skyline::hook(offset=0x1f9d320)]
fn name(this:UnitInfoParamSetter,unit:Unit,x:i32,z:i32,select_god:bool,god:GodUnit,method:OptionalMethod){
    if !this.is_null(){
        let image=this.m_frame_image();
        if !image.is_null(){
            if let Ok(mut t)=TINTS.get_or_init(||Mutex::new(policy::Tints::default())).try_lock(){
                if let Some(c)=t.restore(image.get_instance_id(),rgba(image.get_color())){image.set_color(color(c));}
            }
        }
    }
    #[cfg(not(feature = "engagelink-preview-fixture"))]
    if !this.is_null() { crate::engagelink_preview::map_loan_items(this, None); }
    if !this.is_null(){crate::ap_item_visual::restore_title(this.m_item_name().into());}
    call_original!(this,unit,x,z,select_god,god,method);
    if !this.is_null() && !select_god {crate::ap_item_visual::equipped_title(unit,this.m_item_name().into());}
    if this.is_null(){return;}
    #[cfg(not(feature = "engagelink-preview-fixture"))]
    {
        let linked = !select_god && crate::engagelink_preview::has_link_partner(unit);
        if linked || (!select_god && crate::guest_runtime::equipment_guest(unit)) { crate::engagelink_preview::map_loan_items(this, Some(unit)); }
        crate::engagelink_preview::prepare_partner_name(this.m_god_name(), this.m_god_name_root(), linked);
    }
    #[cfg(not(feature = "engagelink-preview-fixture"))]
    if !select_god {
        crate::engagelink_preview::map_nameplate(unit, this.m_chara_name(), this.m_god_name());
        crate::engagelink_preview::nameplate_sprite(unit, this.m_god_icon());
    }
    let guest=crate::guest_runtime::indicator_guest(unit);
    let image=this.m_frame_image();
    style(image,guest,true);
    let applied=if image.is_null(){false}else{
        let sprite=image.get_override_sprite();
        !sprite.is_null()&&ASSETS.get_or_init(||Mutex::new(BTreeMap::new())).lock().unwrap().get(&image.get_instance_id()).is_some_and(|(id,_)|*id==sprite.get_instance_id())
    };
    if guest&&!NAME_TARGET.swap(true,Ordering::Relaxed){
        worker::log("guest_name_panel_target",serde_json::json!({"frame_null":image.is_null(),"image_name":if image.is_null(){None}else{Some(image.get_name().to_string())},"select_god":select_god,"override_applied":applied}));
    }
    if guest&&applied{record(&BANNER,"unit_panel_native_style");}
}
#[skyline::hook(offset=(Graphic::on_destroy_method_info().method_ptr as usize)-unity::module_base())]
fn destroy(this:Graphic,method:OptionalMethod){
    if !this.is_null(){
        crate::ap_item_visual::destroyed_widget(this.get_instance_id());
        AP_FRAMES.get_or_init(||Mutex::new(BTreeMap::new())).lock().unwrap().remove(&this.get_instance_id());
        let tracked=ASSETS.get_or_init(||Mutex::new(BTreeMap::new())).lock().unwrap().contains_key(&this.get_instance_id());
        if tracked{restore(Image::from_il_instance(this.as_instance()));}
    }
    call_original!(this,method);
}
// Native UpdateUnitIcons enumerates forces 0..2 and skips status mask 0x1e000
// before incrementing its pooled marker index. Player force is first.
#[skyline::hook(offset=0x25de020)]
fn minimap(this:MiniMapController,method:OptionalMethod){
    call_original!(this,method);
    if this.is_null(){return;}
    use engage::List_1Ext;
    use engage::app::minimapcontroller::IMiniMapController_TImage_1;
    let symbols=this.m_unit_symbol_list();if symbols.is_null(){return;}
    let force=Force::get(Force_Type{value:0});if force.is_null(){return;}
    let mut unit=force.m_head();let mut index=0usize;let mut walked=0;
    while !unit.is_null()&&walked<512{
        walked+=1;
        if !unit.check_status(Unit_Status{value:0x1e000}){
            let Some(marker)=symbols.iter().nth(index)else{break;};index+=1;
            if !marker.is_null()&&crate::guest_runtime::indicator_guest(unit){
                let image=marker.image();if !image.is_null(){image.set_color(color(policy::purple(rgba(image.get_color()))));record(&MINIMAP,"minimap");}
            }
        }
        unit=unit.m_next();
    }
}
use engage::app::unitstatussetter::{IUnitStatusSetter, UnitStatusSetter};

#[skyline::hook(offset=0x1c65240)]
fn details(this: UnitStatusSetter, unit: Unit, method: OptionalMethod) {
    crate::ap_item_visual::clear_details(this);
    #[cfg(not(feature = "engagelink-preview-fixture"))]
    crate::engagelink_preview::reset_details_discs(this);
    call_original!(this, unit, method);
    if this.is_null() { return; }
    let guest = crate::guest_runtime::indicator_guest(unit);
    style(this.m_frame_image(), guest, true);
    style(this.m_hp_gauge_image(), guest, false);
    #[cfg(not(feature = "engagelink-preview-fixture"))]
    {
        crate::engagelink_preview::refresh_unit_details(this, unit);
        crate::engagelink_preview::map_nameplate(unit, this.m_unit_name(), this.m_god_name());
        crate::engagelink_preview::nameplate_sprite(unit, this.m_god_icon());
    }
    crate::ap_item_visual::details(this, unit);
}

use engage::app::{
    battlecalculator::{BattleCalculator, IBattleCalculatorMethods},
    battleinfo::{BattleInfo, IBattleInfoMethods}, battleinfoside::IBattleInfoSideMethods, battlescenelist::BattleSceneList,
    battleside::BattleSide_Type, forcetexturesetter::{ForceTextureSetter, IForceTextureSetter},
    mapbattleinfoparamsetter::{IMapBattleInfoParamSetter, IMapBattleInfoParamSetterMethods, MapBattleInfoParamSetter},
};
use engage::root::combatgaugecontroller::{CombatGaugeController, ICombatGaugeController};
use engage::system::collections::generic::list_1::{List_1, IList_1Methods};

fn combat_frames(frames: List_1<ForceTextureSetter>, unit: Unit) {
    if frames.is_null() { return; }
    let guest = crate::guest_runtime::indicator_guest(unit);
    for i in 0..frames.get_count() {
        let setter = frames.get_item(i);
        if !setter.is_null() { style(setter.m_image(), guest, true); }
    }
}

#[skyline::hook(offset=0x1f03e40)]
fn forecast(panel: MapBattleInfoParamSetter, side: BattleSide_Type, show: bool, info: BattleInfo, scenes: BattleSceneList, method: OptionalMethod) {
    call_original!(panel, side, show, info, scenes, method);
    if panel.is_null() { return; }
    let current = panel.get_side();
    let unit = if info.is_null() || current.is_null() { Unit::null() } else { current.get_unit() };
    combat_frames(panel.m_force_texture(), unit);
    #[cfg(not(feature = "engagelink-preview-fixture"))]
    {
        crate::engagelink_preview::map_nameplate(unit, panel.m_chara_name(), panel.m_god_name());
        let linked = !unit.is_null() && crate::engagelink_preview::has_link_partner(unit);
        crate::engagelink_preview::prepare_partner_name(panel.m_god_name(), panel.m_god_name_root(), linked);
        crate::engagelink_preview::prepare_partner_name(panel.m_name_only_god_name(), panel.m_name_only_god_name_root(), linked);
        crate::engagelink_preview::map_nameplate(unit, panel.m_name_only_chara_name(), panel.m_name_only_god_name());
    }
}

#[cfg(not(feature = "engagelink-preview-fixture"))]
thread_local! { static FORECAST_WEAPON: std::cell::Cell<Option<engage::app::unititem::UnitItem>> = const { std::cell::Cell::new(None) }; }

#[cfg(not(feature = "engagelink-preview-fixture"))]
pub(crate) fn note_forecast_weapon(item: engage::app::unititem::UnitItem) {
    FORECAST_WEAPON.set(Some(item));
}

#[cfg(not(feature = "engagelink-preview-fixture"))]
#[skyline::hook(offset=0x1f09de0)]
fn forecast_weapon(panel: MapBattleInfoParamSetter, method: OptionalMethod) {
    let previous = FORECAST_WEAPON.replace(None);
    crate::engagelink_preview::forecast_loan(panel, None);
    call_original!(panel, method);
    if let Some(item) = FORECAST_WEAPON.replace(previous) {
        crate::engagelink_preview::forecast_loan(panel, Some((panel.get_unit(), item)));
    }
}

#[cfg(not(feature = "engagelink-preview-fixture"))]
thread_local! { static HUD_GUEST: std::cell::Cell<Option<Unit>> = const { std::cell::Cell::new(None) }; }

#[cfg(not(feature = "engagelink-preview-fixture"))]
#[skyline::hook(offset=0x1eaa540)]
fn combat_weapon(panel: CombatGaugeController, item: engage::app::unititem::UnitItem, method: OptionalMethod) {
    use engage::app::unititem::IUnitItem;
    crate::engagelink_preview::loan_disc(panel.m_item(), false);
    crate::ap_item_visual::restore_loan_text(panel.m_item_name().into());
    call_original!(panel, item, method);
    if HUD_GUEST.get().is_some_and(|unit| crate::guest_runtime::guest_battle_item(unit, item))
        || crate::guest_runtime::guest_loan_item(item)
        || (!item.is_null() && item.m_flags().value & crate::engagelink_sync::LOAN_FLAG != 0) {
        crate::engagelink_preview::loan_disc(panel.m_item(), true);
        crate::ap_item_visual::tint_loan_text(panel.m_item_name().into());
    }
}

#[skyline::hook(offset=0x1eac030)]
fn combat(panel: CombatGaugeController, side: BattleSide_Type, calc: BattleCalculator, method: OptionalMethod) {
    let unit = if calc.is_null() || side.value < 0 || calc.get_info().is_null() { Unit::null() } else {
        let current = calc.get_info().get_side(side);
        if current.is_null() { Unit::null() } else { current.get_unit() }
    };
    #[cfg(not(feature = "engagelink-preview-fixture"))]
    let previous = HUD_GUEST.replace(Some(unit));
    call_original!(panel, side, calc, method);
    #[cfg(not(feature = "engagelink-preview-fixture"))]
    HUD_GUEST.set(previous);
    if panel.is_null() || unit.is_null() { return; }
    combat_frames(panel.m_force_texture(), unit);
    #[cfg(not(feature = "engagelink-preview-fixture"))]
    {
        use engage::root::combatgaugecontroller::ICombatGaugeControllerMethods;
        crate::engagelink_preview::map_nameplate(unit, panel.m_chara_name(), panel.m_god_name());
        if let Some(item) = crate::engagelink_preview::strike_hud_item(unit) {
            panel.setup_item(item);
        }
    }
}
static MINIMAP:AtomicBool=AtomicBool::new(false);
pub fn install(){
    if MiniMapController::update_unit_icons_method_info().method_ptr as usize==unity::module_base()+0x25de020{skyline::install_hooks!(minimap);}

    let methods=[
        (MapInfoCircle::get_color_method_info().method_ptr as usize,0x20696a0),
        (MapInfoGaugeSubLocatorRoot::set_hp_gauge_method_info().method_ptr as usize,0x207b4a0),
        (MapBattleInfoParamSetter::set_battle_info_2_method_info().method_ptr as usize,0x1f03e40),
        (CombatGaugeController::setup_method_info().method_ptr as usize,0x1eac030),
        (UnitStatusSetter::set_data_impl_method_info().method_ptr as usize,0x1c65240),
        (UnitInfoParamSetter::set_unit_core_method_info().method_ptr as usize,0x1f9d320),
    ];
    let destroy_ptr=Graphic::on_destroy_method_info().method_ptr as usize;
    if methods.iter().all(|(actual,offset)|*actual==unity::module_base()+offset)&&destroy_ptr>=unity::module_base()&&destroy_ptr<unity::module_base()+0x6000000{
        guest_sprite::prepare();
        skyline::install_hooks!(ring,hp,name,details,forecast,combat,destroy);
        #[cfg(not(feature = "engagelink-preview-fixture"))]
        skyline::install_hooks!(forecast_weapon,combat_weapon);
        crate::ap_item_visual::install();
        worker::log("guest_indicators_ready",serde_json::json!({"scope":"active journal PID/class + guest status + player force","banner":"native-derived hue-only private sprite with original slicing","global_palette_changed":false,"graphic_destroy_offset":(Graphic::on_destroy_method_info().method_ptr as usize).saturating_sub(unity::module_base())}));
    }else{worker::log("guest_indicators_skipped",serde_json::json!({"reason":"native method pointer mismatch"}));}
}
