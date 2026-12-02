use engage::unity_engine::{
    color::Color,
    object_2::{IObject_2Methods, Object_2},
    rect::Rect,
    sprite::{ISpriteMethods, Sprite},
    spritemeshtype::SpriteMeshType,
    texture::ITextureMethods,
    texture2d::{ITexture2DMethods, Texture2D},
    vector2::Vector2,
};
use std::sync::OnceLock;
use unity::{Array, Cast};

use crate::texture_source::RECIPES;

static PIXELS: [OnceLock<Vec<u8>>; 5] = [const { OnceLock::new() }; 5];

fn guest_purple([r, g, b, a]: [u8; 4]) -> [u8; 4] {
    let lo = r.min(g).min(b);
    let hi = r.max(g).max(b);
    let red = lo + ((u16::from(hi - lo) * 76 + 50) / 100) as u8;
    [red, lo, hi, a]
}

// Only filesystem IO and CPU decoding run on this thread. Unity objects are
// created and released by the widget hooks on the game thread.
pub(super) fn prepare() {
    let spawn = std::thread::Builder::new()
        .name("ap-guest-textures".into())
        .stack_size(512 * 1024)
        .spawn(|| {
            use sha2::{Digest, Sha256};
            for (recipe, slot) in RECIPES.iter().zip(&PIXELS) {
                match recipe.load(guest_purple) {
                    Ok(pixels) => {
                        let digest = format!("{:x}", Sha256::digest(&pixels));
                        let _ = slot.set(pixels);
                        engage_ap_runtime::worker::log("guest_sprite_cpu_prepared",
                            serde_json::json!({"variant":recipe.variant,"rgba_sha256":digest}));
                    }
                    Err(reason) => engage_ap_runtime::worker::log("guest_sprite_cpu_failed",
                        serde_json::json!({"variant":recipe.variant,"reason":reason})),
                }
            }
        });
    if spawn.is_err() {
        engage_ap_runtime::worker::log("guest_sprite_cpu_failed",
            serde_json::json!({"reason":"start texture worker"}));
    }
}

pub(super) fn create(native: Sprite, banner: bool) -> Option<Sprite> {
    if native.is_null() {
        return None;
    }
    let name = native.get_name();
    if name.is_null() {
        return None;
    }
    let name = name.to_string();
    let rect = native.get_rect();
    let border = native.get_border();
    let index = match (
        banner,
        name.trim_end_matches("(Clone)"),
        rect.m_width,
        rect.m_height,
    ) {
        (true, "WdwNameBlue", 388., 116.) => 0,
        (true, "WdwNameBlue", 680., 160.) => 1,
        (true, "WdwCombatInfoBlue", 388., 160.) => 2,
        (false, "HPGaugeBlue", 108., 6.)
            if border.y == 0. && border.w == 0. && border.x == border.z =>
        {
            match border.x {
                8. => 3,
                20. => 4,
                _ => return None,
            }
        }
        _ => return None,
    };
    let atlas = native.get_texture();
    if atlas.is_null() {
        return None;
    }
    let recipe = &RECIPES[index];
    let aw = atlas.get_width();
    let ah = atlas.get_height();
    let uv = native.get_outer_u_vs();
    let inset = native.get_padding();
    let x = (uv.x * aw as f32).round() as i32;
    let y = (uv.y * ah as f32).round() as i32;
    let right = (uv.z * aw as f32).round() as i32;
    let top = (uv.w * ah as f32).round() as i32;
    if [aw, ah] != recipe.atlas.map(|n| n as i32)
        || [x, y, right - x, top - y] != recipe.crop.map(|n| n as i32)
        || [inset.x.round() as i32, inset.y.round() as i32] != recipe.padding.map(|n| n as i32)
        || (native.get_packed() != 0
            && (native.get_packing_rotation() != 0 || native.get_packing_mode() != 1))
    {
        return None;
    }
    let pixels = PIXELS[index].get()?;
    let colors = pixels
        .chunks_exact(4)
        .map(|p| Color {
            r: p[0] as f32 / 255.,
            g: p[1] as f32 / 255.,
            b: p[2] as f32 / 255.,
            a: p[3] as f32 / 255.,
        })
        .collect::<Vec<_>>();
    let array = Array::from_slice(&colors)?;
    let texture = Texture2D::new_9(rect.m_width as i32, rect.m_height as i32);
    if texture.is_null() {
        return None;
    }
    texture.set_pixels_3(array, 0);
    texture.apply_3();
    let pivot = native.get_pivot();
    let sprite = Sprite::create_4(
        texture,
        Rect {
            m_x_min: 0.,
            m_y_min: 0.,
            m_width: rect.m_width,
            m_height: rect.m_height,
        },
        Vector2 {
            x: pivot.x / rect.m_width,
            y: pivot.y / rect.m_height,
        },
        native.get_pixels_per_unit(),
        0u32,
        SpriteMeshType::full_rect(),
        border,
    );
    if sprite.is_null() {
        Object_2::destroy_2(texture);
        return None;
    }
    Some(sprite)
}
