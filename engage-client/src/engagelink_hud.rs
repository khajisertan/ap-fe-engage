use super::*;
use engage::app::singletonmonobehaviour_1::ISingletonMonoBehaviour_1Methods;
use engage::root::{
    mapinfogaugesublocatorroot::{IMapInfoGaugeSubLocatorRoot, IMapInfoGaugeSubLocatorRootMethods, MapInfoGaugeSubLocatorRoot as Gauge, MapInfoGaugeSubLocatorRoot_Parts as Part},
    mapuigauge::{IMapUIGauge, IMapUIGaugeMethods, MapUIGauge, MapUIGauge_IconIndex as Icon},
};
use engage::unity_engine::ui::graphic::IGraphicMethods;

#[derive(Default)]
struct HudRoster {
    state_key: (usize, usize),
    peers: Vec<Partner>,
}
thread_local! { static HUD: RefCell<HudRoster> = RefCell::new(HudRoster::default()); }

pub(super) fn clear() { HUD.with(|h| *h.borrow_mut() = HudRoster::default()); }

#[derive(Clone, Copy)]
enum Face { Ring, Partner { gender: usize, turns: i32, slot: u32 } }

pub(super) fn displayed_link(unit: Unit) -> Option<(u32, i32)> {
    if let Some((context, slot)) = PENDING.with(|pending| pending.get()) {
        if MoveContext::current(unit) == Some(context) { return Some((slot, 3)); }
    }
    committed_link().filter(|(_, turns)| *turns > 0)
}

pub(in crate::engagelink_preview) fn partner_gender(unit: Unit) -> Option<usize> {
    match presentation(unit) {
        Some(Face::Partner { gender, .. }) => Some(gender),
        _ => None,
    }
}

pub(super) fn with_link_partner<T>(unit: Unit, render: impl FnOnce(&Partner) -> T) -> Option<T> {
    let Face::Partner { slot, .. } = presentation(unit)? else { return None };
    HUD.with(|cache| cache.borrow().peers.iter().find(|peer| peer.slot == slot).map(render))
}

pub(super) fn borrower_form(unit: Unit) -> &'static str {
    with_link_partner(unit, |peer| peer.borrower_form).unwrap_or("AP_EngageLinkForm")
}

pub(super) fn map_look(unit: Unit) -> Option<GuestLook> {
    with_link_partner(unit, Partner::look)
}

pub(super) fn combat_item(peer: &Partner) -> Option<&str> {
    let index = if peer.weapons.len() > 3 { loans::weapon_index() } else { 0 };
    peer.weapons.get(index).map(|item| item.iid.as_str())
}

pub(super) fn combat_loadout(unit: Unit) -> Option<(GuestLook, Option<String>)> {
    with_link_partner(unit, |peer| (peer.look(), combat_item(peer).map(str::to_owned)))
}

fn presentation(unit: Unit) -> Option<Face> {
    if unit.is_null() || unit.get_person().is_null() || !unit.get_person().is_hero() { return None; }
    let vars = charge_variables()?;
    if !vars.is_exist("G_APCampaignLedger") { return None; }
    let body = vars.get_string("G_APCampaignLedger");
    if body.is_null() { return None; }
    // The saved delivery string is replaced when a receipt or binding changes.
    // Only scalar identity and owned Rust data survive the UI callback.
    HUD.with(|cache| {
        let mut cache = cache.borrow_mut();
        let deployment = if vars.is_exist("G_APEngageLinkDeploymentV1") {
            vars.get_string("G_APEngageLinkDeploymentV1").as_instance().as_ptr() as usize
        } else { 0 };
        let key = (body.as_instance().as_ptr() as usize, deployment);
        if cache.state_key != key {
            cache.peers = partners().unwrap_or_default();
            cache.state_key = key;
        }
        if cache.peers.is_empty() { return None; }
        METER_OWNER.with(|owner| owner.set(unit.as_instance().as_ptr() as usize));
        if let Some((slot, turns)) = displayed_link(unit) {
            let peer = cache.peers.iter().find(|peer| peer.slot == slot)?;
            return Some(Face::Partner { gender: peer.gender, turns, slot });
        }
        unit.get_god_unit().is_null().then_some(Face::Ring)
    })
}

// SetIcon refreshes both parts together. Match its readiness checks and
// clear a recycled AP portrait even when this unit has no Link presentation.
pub(crate) fn refresh_gauge(this: Gauge, unit: Unit) {
    if this.m_on_map_statuses().is_null() { return; }
    let atlas = MapUIGauge::get_instance();
    if atlas.is_null() || atlas.m_sprites().is_null() { return; }
    let face = presentation(unit);
    if let Some(face) = face {
        appearance::observe(unit.as_instance().as_ptr() as usize, matches!(face, Face::Partner { .. }));
        meter(this, unit, atlas, face);
    }
    portrait(this, atlas, face);
}

fn meter(this: Gauge, unit: Unit, atlas: MapUIGauge, face: Face) {
    let images = this.m_images();
    let Some(image) = images.iter().nth(Part::engage_count().value as usize) else { return; };
    if image.is_null() { return; }
    let index = match face {
        Face::Ring => Icon::engage_gauge7_0().value + charge(unit).clamp(0, RINGLESS_CAPACITY),
        Face::Partner { turns, .. } => Icon::engage_count0().value + 2 * turns,
    };
    let sprite = atlas.get_sprite(index);
    if sprite.is_null() { return; }
    image.set_sprite(sprite);
    image.set_color(this.m_base_color());
    this.set_active(Part::engage_count(), true);
    let shine = match face {
        Face::Ring if index == Icon::engage_gauge7_full().value => Some(Icon::engage_gauge7_shine().value),
        Face::Partner { .. } => Some(index + 1),
        _ => None,
    };
    this.set_active(Part::shine_engage_count(), shine.is_some());
    if let Some(index) = shine {
        use engage::unity_engine::animationcurve::IAnimationCurveMethods;
        let Some(layer) = images.iter().nth(Part::shine_engage_count().value as usize) else { return; };
        let curve = atlas.get_shine_curve();
        let sprite = atlas.get_sprite(index);
        if layer.is_null() || curve.is_null() || sprite.is_null() || curve.get_length() == 0 { return; }
        let period = curve.get_item(curve.get_length() - 1).m_time;
        if period > 0. {
            let mut tint = this.m_base_color();
            tint.a = curve.evaluate(atlas.get_time().rem_euclid(period));
            layer.set_sprite(sprite);
            layer.set_color(tint);
        }
    }
}

fn portrait(this: Gauge, atlas: MapUIGauge, face: Option<Face>) {
    let images = this.m_images();
    let Some(image) = images.iter().nth(Part::god_face().value as usize) else { return; };
    if image.is_null() { return; }
    use crate::guest_indicators::{ap_icon, ApIcon};
    match face {
        Some(Face::Ring) => {
            if !ap_icon(image, Some(ApIcon::Map)) { return; }
        }
        face => {
            if crate::guest_indicators::owns_ap_icon(image) { ap_icon(image, None); }
            let Some(Face::Partner { gender, .. }) = face else { return; };
            let icon = if gender == 2 { Icon::lueur_female() } else { Icon::lueur_male() };
            let sprite = atlas.get_sprite(icon.value);
            if sprite.is_null() { return; }
            image.set_sprite(sprite);
        }
    }
    image.set_color(this.m_base_color());
    this.set_active(Part::god_face(), true);
}

pub(in crate::engagelink_preview) fn nameplate(unit: Unit, label: TextMeshProUGUI, emblem: TextMeshProUGUI) {
    if label.is_null() { return; }
    let Some(Face::Partner { slot, .. }) = presentation(unit) else { return; };
    let local = unit.get_name();
    if local.is_null() { return; }
    HUD.with(|h| {
        if let Some(peer) = h.borrow().peers.iter().find(|p| p.slot == slot) {
            // All four HUD prefabs put the separator and emblem label in a
            // sibling group beside UnitName. Its own active flag is valid even
            // while the entire panel is hidden for setup or animation.
            if !emblem.is_null() {
                let group = IComponentMethods::get_transform(emblem).get_parent();
                if !group.is_null() && group.get_game_object().get_active_self() {
                    label.set_text(local);
                    emblem.set_text(peer.name.as_str());
                    return;
                }
            }
            label.set_text(format!("{} & {}", local.to_string(), peer.name).as_str());
        }
    });
}

// SetCountMaxEffect drives the native expanding and fading ring. Its renderer
// has a native ringless path once its visibility predicate permits the effect.
#[skyline::hook(offset = 0x2081ac0)]
fn full_effect(this: Gauge, unit: Unit, method: OptionalMethod) -> bool {
    match presentation(unit) {
        Some(Face::Ring) => charge(unit) == RINGLESS_CAPACITY,
        Some(Face::Partner { .. }) => false,
        None => call_original!(this, unit, method),
    }
}

pub(super) fn install() { skyline::install_hooks!(full_effect); }
