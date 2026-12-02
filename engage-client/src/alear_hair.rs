use super::{appearance, hair, hair_dye, NATIVE_ALEAR_HAIR};
use engage::app::{
    assettable::AssetTable_Result,
    jobdata::IJobDataMethods,
    persondata::IPersonDataMethods,
    unit::{IUnitMethods, Unit},
    unitmodel::{IUnitModel, UnitModel},
    unitpool::UnitPool,
};
use engage::combat::{
    characterappearance::{CharacterAppearance, ICharacterAppearance},
    characterassett_1::ICharacterAssetT_1,
};
use engage::List_1Ext;
use engage::unity_engine::{
    assetbundle::{AssetBundle, IAssetBundleMethods},
    color::Color,
    gameobject::GameObject,
    mesh::{IMeshMethods, Mesh},
    skinnedmeshrenderer::{ISkinnedMeshRendererMethods, SkinnedMeshRenderer},
    texture::ITextureMethods,
    material::{IMaterialMethods, Material},
    object_2::{IObject_2Methods, Object_2},
    texture2d::{ITexture2DMethods, Texture2D},
    textureformat::TextureFormat,
};
use std::{cell::{Cell, RefCell}, collections::VecDeque, sync::OnceLock};
use unity::{Array, Cast, Il2CppString, OptionalMethod, SystemObject, SystemType};

use crate::texture_source::ALEAR_ATLASES;
#[path = "tactical_outfit_mesh.rs"]
mod outfit_mesh;
use outfit_mesh::OUTFITS;

fn palette() -> Option<(hair::HairColors, [Option<u32>; 2])> {
    let binding = crate::general_grants::loot_save_binding()?;
    let colors = binding.contract.alear_hair;
    if colors.is_empty() {
        return None;
    }
    let random = hair::seeded_palette(&binding.seed, binding.team, binding.slot);
    Some((colors, colors.resolve(random, NATIVE_ALEAR_HAIR, false)))
}

pub(super) fn configured_colors() -> Option<[Option<u32>; 2]> {
    palette().map(|(_, colors)| colors)
}

fn split_colors(unit: Unit) -> Option<[Option<u32>; 2]> {
    if !appearance::is_local_alear(unit) || appearance::is_linked(unit) {
        return None;
    }
    let (settings, mut colors) = palette()?;
    let native = Some(hair::HairColor::Source(hair::HairSource::Native));
    let engaging = unit.is_engaging_2();
    if engaging || settings.primary == native {
        colors[0] = None;
    }
    if !engaging && settings.secondary == native {
        colors[1] = None;
    }
    Some(colors)
}

fn material_name(material: Material) -> Option<String> {
    if material.is_null() {
        return None;
    }
    let name = material.get_name();
    (!name.is_null()).then(|| name.to_string())
}

thread_local! {
    static PARTNER_RESULT: Cell<usize> = const { Cell::new(0) };
    static PARTNER_APPEARANCES: RefCell<VecDeque<(usize, usize)>> = const { RefCell::new(VecDeque::new()) };
}

pub(super) fn mark_partner_result(result: AssetTable_Result) {
    PARTNER_RESULT.with(|pending| pending.set(result.as_instance().as_ptr() as usize));
}

fn appearance_identity(model: CharacterAppearance) -> (usize, usize) {
    (model.as_instance().as_ptr() as usize, model.assets().as_instance().as_ptr() as usize)
}

// Keep recent model identities across asynchronous material loading. Each
// identity includes the asset array, so it need not retain managed objects.
#[skyline::hook(offset = 0x2b0ed80)]
fn partner_appearance(result: AssetTable_Result, distance: i32, method: OptionalMethod) -> CharacterAppearance {
    let marked = PARTNER_RESULT.with(|pending| {
        let id = pending.get();
        if id == 0 || id != result.as_instance().as_ptr() as usize { return false; }
        pending.set(0);
        true
    });
    let model = call_original!(result, distance, method);
    if !model.is_null() {
        let key = appearance_identity(model);
        PARTNER_APPEARANCES.with(|current| {
            let mut current = current.borrow_mut();
            current.retain(|(address, _)| *address != key.0);
            if marked {
                const RECENT_MODELS: usize = 8;
                if current.len() == RECENT_MODELS { current.pop_front(); }
                current.push_back(key);
            }
        });
    }
    model
}

type AtlasCache = Option<([Option<u32>; 2], i32)>;
thread_local! {
    static TACTICAL_ATLASES: Cell<[AtlasCache; 2]> = const { Cell::new([None; 2]) };
}

const ATLAS_SIZE: i32 = 128;
static ATLAS_PIXELS: [OnceLock<Vec<u8>>; 2] = [const { OnceLock::new() }; 2];
static OUTFIT_BUNDLES: [OnceLock<Vec<u8>>; OUTFITS.len()] = [const { OnceLock::new() }; OUTFITS.len()];

fn prepare_tactical_assets() {
    let spawn = std::thread::Builder::new()
        .name("ap-alear-textures".into())
        .stack_size(512 * 1024)
        .spawn(|| {
            for (recipe, slot) in ALEAR_ATLASES.iter().zip(&ATLAS_PIXELS) {
                match recipe.load(std::convert::identity) {
                    Ok(pixels) => { let _ = slot.set(pixels); }
                    Err(reason) => super::worker::log("alear_atlas_cpu_failed",
                        serde_json::json!({"atlas":recipe.variant,"reason":reason})),
                }
            }
            for (outfit, slot) in OUTFITS.iter().zip(&OUTFIT_BUNDLES) {
                match outfit.load() {
                    Ok(bytes) => { let _ = slot.set(bytes); }
                    Err(reason) => super::worker::log("tactical_outfit_mesh_failed",
                        serde_json::json!({"mesh":outfit.mesh,"reason":reason})),
                }
            }
        });
    if spawn.is_err() {
        super::worker::log("alear_atlas_cpu_failed", serde_json::json!({"reason":"start texture worker"}));
    }
}

#[derive(Clone, Copy)]
enum OutfitMesh {
    Pending,
    Loaded(i32),
    Failed,
}

thread_local! {
    static OUTFIT_MESHES: Cell<[OutfitMesh; OUTFITS.len()]> =
        const { Cell::new([OutfitMesh::Pending; OUTFITS.len()]) };
}

fn load_outfit_mesh(index: usize, bytes: &[u8]) -> Option<Mesh> {
    let binary = Array::from_slice(bytes)?;
    let mesh_type = SystemType::of::<Mesh>()?;
    let bundle = AssetBundle::load_from_memory(binary);
    if bundle.is_null() { return None; }
    let asset = bundle.load_asset(OUTFITS[index].asset, mesh_type);
    bundle.unload(asset.is_null());
    if asset.is_null() { return None; }
    let mesh = asset.try_cast::<Mesh>()?;
    (mesh.get_vertex_count() == OUTFITS[index].vertex_count).then_some(mesh)
}

fn apply_outfit_mesh(model: UnitModel) {
    if model.is_null() || !model.m_god_unit().is_null() { return; }
    let unit = model.m_unit();
    if unit.is_null() { return; }
    let person = unit.get_person();
    let job = unit.get_job();
    let renderers = model.m_renderers();
    if person.is_null() || person.is_hero() || job.is_null() || renderers.is_null() { return; }
    let jid = job.get_jid();
    if jid.is_null() { return; }
    let jid = jid.to_string();
    let Some(index) = OUTFITS.iter().position(|outfit| outfit.job == jid) else { return };
    let outfit = &OUTFITS[index];
    let Some(bytes) = OUTFIT_BUNDLES[index].get() else { return };

    for renderer in renderers.iter().filter(|renderer| !renderer.is_null()) {
        let Some(renderer) = renderer.try_cast::<SkinnedMeshRenderer>() else { continue };
        let mesh = renderer.get_shared_mesh();
        if mesh.is_null() { continue; }
        let name = mesh.get_name();
        if name.is_null() || name.to_string() != outfit.mesh { continue; }

        OUTFIT_MESHES.with(|cache| {
            let mut meshes = cache.get();
            match meshes[index] {
                OutfitMesh::Failed => return,
                OutfitMesh::Loaded(id) => {
                    let object = Object_2::find_object_from_instance_id(id);
                    if !object.is_null() {
                        if let Some(mesh) = object.try_cast::<Mesh>() {
                            renderer.set_shared_mesh(mesh);
                            return;
                        }
                    }
                }
                OutfitMesh::Pending => {}
            }
            if let Some(mesh) = load_outfit_mesh(index, bytes) {
                mesh.set_name(format!("AP_{}", outfit.mesh).as_str());
                renderer.set_shared_mesh(mesh);
                meshes[index] = OutfitMesh::Loaded(mesh.get_instance_id());
                super::worker::log("tactical_outfit_mesh_applied",
                    serde_json::json!({"job":outfit.job,"mesh":outfit.mesh}));
            } else {
                meshes[index] = OutfitMesh::Failed;
                super::worker::log("tactical_outfit_mesh_failed",
                    serde_json::json!({"mesh":outfit.mesh,"reason":"Unity could not load the derived mesh"}));
            }
            cache.set(meshes);
        });
        break;
    }
}

// The region coordinates use the top-left origin of the inspected atlas.
fn hair_region(female: bool, x: usize, y: usize, c: Color) -> Option<usize> {
    let red = c.r > 80. / 255. && c.r > c.g * 2. && c.r > c.b * 1.5;
    let navy = c.b > 50. / 255. && c.b > c.r * 1.5;
    if female {
        if y < 70 && x < 70 && red { return Some(1); }
        if y >= 51 && x < 75 && navy { return Some(0); }
    } else {
        if (49..87).contains(&y) && x < 69 && navy { return Some(0); }
        if x >= 74 && y >= 64 && red { return Some(1); }
    }
    None
}

fn baked_tactical_hair(material: Material, colors: [Option<u32>; 2]) -> Option<&'static str> {
    if colors == [None, None] || !material.has_property_2("_BaseMap") {
        return None;
    }
    let source = material.get_texture("_BaseMap");
    if source.is_null() || source.get_width() != ATLAS_SIZE || source.get_height() != ATLAS_SIZE {
        return None;
    }
    let name = source.get_name();
    if name.is_null() { return None; }
    let name = name.to_string();
    let index = ALEAR_ATLASES.iter().position(|recipe| recipe.variant == name)?;
    let atlas = ALEAR_ATLASES[index].variant;
    let texture = TACTICAL_ATLASES.with(|cache| {
        let mut entries = cache.get();
        if let Some((previous, id)) = entries[index] {
            if previous == colors {
                let object = Object_2::find_object_from_instance_id(id);
                // Unity can unload the atlas while the Emblem model is active.
                // try_cast queries the managed class and panics on a null reference.
                if !object.is_null() {
                    if let Some(texture) = object.try_cast::<Texture2D>() {
                        return Some(texture);
                    }
                }
                super::worker::log("alear_tactical_atlas_cache_miss",
                    serde_json::json!({"atlas":atlas,"instance_id":id,"missing":object.is_null()}));
            }
        }
        let rgba = ATLAS_PIXELS[index].get()?;
        let size = ATLAS_SIZE as usize;
        let mut regions = [0; 2];
        let dyes = colors.map(|color| color.map(hair_dye));
        let mut pixels = Vec::with_capacity(size * size);
        for (i, rgba) in rgba.chunks_exact(4).enumerate() {
            let channel = |index: usize| f32::from(rgba[index]) / 255.;
            let mut c = Color { r: channel(0), g: channel(1), b: channel(2), a: channel(3) };
            if let Some(side) = hair_region(index == 0, i % size, size - 1 - i / size, c) {
                regions[side] += 1;
                if let Some(dye) = dyes[side] {
                    let shade = c.r.max(c.g).max(c.b);
                    c.r = dye.r * shade;
                    c.g = dye.g * shade;
                    c.b = dye.b * shade;
                }
            }
            pixels.push(c);
        }
        if regions.iter().any(|&count| count < 500) {
            super::worker::log("alear_atlas_cpu_failed", serde_json::json!({
                "atlas":atlas,"regions":regions,"reason":"unexpected hair regions",
            }));
            return None;
        }
        let pixels = Array::from_slice(&pixels)?;
        let texture = Texture2D::new_7(ATLAS_SIZE, ATLAS_SIZE, TextureFormat::rgba32(), true, false);
        if texture.is_null() { return None; }
        texture.set_pixels_4(pixels);
        texture.apply(true, true);
        texture.set_name(format!("AP_{atlas}").as_str());
        super::worker::log("alear_atlas_prepared", serde_json::json!({
            "atlas":atlas,"regions":regions,"source":"cpu",
        }));
        entries[index] = Some((colors, texture.get_instance_id()));
        cache.set(entries);
        Some(texture)
    })?;
    material.set_texture("_BaseMap", texture);
    Some(atlas)
}

fn apply_map_hair(model: UnitModel, report: bool) {
    if model.is_null() || !model.m_god_unit().is_null() {
        return;
    }
    let Some(colors) = split_colors(model.m_unit()) else { return };
    let materials = model.m_materials();
    if materials.is_null() {
        return;
    }
    let mut readback = Vec::new();
    let mut names = Vec::new();
    for material in materials.iter() {
        let Some(name) = material_name(material) else { continue };
        if report && !names.contains(&name) { names.push(name.clone()); }
        let name = name.split(" (Instance)").next().unwrap_or(&name);
        if matches!(name, "MtoSkin" | "MtoDress") {
            if let Some(atlas) = baked_tactical_hair(material, colors) {
                if report { readback.push(serde_json::json!({"material": name, "atlas": atlas})); }
            }
        }
        let color = match name {
            "MtoHair" => colors[0],
            "MtoOdd" => colors[1],
            _ => None,
        };
        if let Some(rgb) = color {
            let mut tint = hair_dye(rgb);
            let property: Il2CppString = "_Color".into();
            if material.has_property_2(property) {
                if name == "MtoOdd" && material.has_property_2("_BaseMap") {
                    // The tactical red half has pigment baked into its albedo.
                    // Neutralize only that material so the tint can change hue.
                    // The separate mesh and lighting map still define the split.
                    let albedo = material.get_texture("_BaseMap");
                    if !albedo.is_null() {
                        let texture_name = albedo.get_name();
                        if !texture_name.is_null() && matches!(texture_name.to_string().as_str(),
                            "oHair_h001_Albedo" | "oHair_h051_Albedo") {
                            let white = Texture2D::get_white_texture();
                            if !white.is_null() {
                                material.set_texture("_BaseMap", white);
                            }
                        }
                    }
                }
                tint.a = material.get_color_2(property).a;
                material.set_color_2(property, tint);
                if report {
                    let actual = material.get_color_2(property);
                    readback.push(serde_json::json!({"material": name,
                        "requested_rgb": rgb, "color": [actual.r, actual.g, actual.b, actual.a]}));
                }
            }
        }
    }
    if report {
        super::worker::log("alear_tactical_hair", serde_json::json!({
            "engaging": model.m_unit().is_engaging_2(), "materials": names, "applied": readback,
        }));
    }
}

// CommitColor also runs inside CommitModel. Apply after the full native
// setup and after subsequent native color updates, such as Engage transitions.
#[skyline::hook(offset = 0x1fbc110)]
fn alear_map_hair_loaded(model: UnitModel, method: OptionalMethod) {
    call_original!(model, method);
    apply_outfit_mesh(model);
    apply_map_hair(model, true);
}

#[skyline::hook(offset = 0x1fbf550)]
fn alear_map_hair_updated(model: UnitModel, method: OptionalMethod) {
    call_original!(model, method);
    apply_map_hair(model, false);
}

#[skyline::hook(offset = 0x2b0cf90)]
fn alear_combat_hair(model: CharacterAppearance, object: GameObject, method: OptionalMethod) {
    call_original!(model, object, method);
    if model.is_null() {
        return;
    }
    let assets = model.assets();
    // Normal Alear's split materials are also used by the rendered partner.
    if assets.is_null() || !assets.iter().any(|asset| {
        if asset.is_null() {
            return false;
        }
        let name = asset.name_field();
        !name.is_null() && matches!(name.to_string().as_str(), "uHead_c001" | "uHead_c051")
    }) {
        return;
    }
    let colors = if PARTNER_APPEARANCES.with(|current| current.borrow().contains(&appearance_identity(model))) {
        [Some(model.hair_color()), Some(model.grad_color())]
    } else {
        let Some(colors) = split_colors(UnitPool::get_hero(false)) else { return };
        colors.map(|color| color.map(hair_dye))
    };
    let materials = model.m_instanced_materials();
    if materials.is_null() {
        return;
    }
    for material in materials.iter() {
        let Some(name) = material_name(material) else { continue };
        let color = match name.trim_end_matches(" (Instance)") {
            "MtHair" => colors[0],
            "MtOdd" => colors[1],
            _ => None,
        };
        if let Some(tint) = color {
            if material.has_property_2("_BaseColor") {
                material.set_color_2("_BaseColor", tint);
            }
            // Shade within each material separately instead of blending the
            // two configured colors across Alear's split.
            let mut shade = tint;
            shade.r *= 0.6;
            shade.g *= 0.6;
            shade.b *= 0.6;
            if material.has_property_2("_GradationColor") {
                material.set_color_2("_GradationColor", shade);
            }
        }
    }
}

pub(super) fn install() {
    prepare_tactical_assets();
    skyline::install_hooks!(alear_map_hair_loaded, alear_map_hair_updated, alear_combat_hair, partner_appearance);
}
