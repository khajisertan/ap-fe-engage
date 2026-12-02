//! Engage 2.0.0 texture regions in the player's mounted UnityFS bundles.
//! Coordinates and padding are in Unity's bottom-up mip-zero pixel space.
use astc_decode::{astc_decode_block, Footprint};
use sha2::{Digest, Sha256};
use std::io::Read;

pub struct Recipe {
    pub variant: &'static str,
    pub path: &'static str,
    bundle_sha256: &'static str,
    // Start of this texture's streamed data in the uncompressed UnityFS block stream.
    stream_offset: usize,
    pub atlas: [usize; 2],
    pub crop: [usize; 4],
    pub padding: [usize; 2],
    pub size: [usize; 2],
    encoding: Encoding,
}

#[derive(Clone, Copy)]
enum Encoding { Astc4x4, Astc8x8, Rgba32 }

pub const RECIPES: [Recipe; 5] = [
    Recipe {
        variant: "unit-name", path: "fe_assets_ui/common/textures/common.bundle",
        bundle_sha256: "f16801c38b6ef5156c3792fd1ca99b311eb086cdc36796e55781b0533097b028",
        stream_offset: 63460, atlas: [1024, 2048], crop: [392, 1068, 388, 82],
        padding: [0, 17], size: [388, 116], encoding: Encoding::Astc4x4,
    },
    Recipe {
        variant: "forecast-name", path: "fe_assets_ui/battle/battleinfo/textures/battleinfo.bundle",
        bundle_sha256: "acf66e29a8f377e1397ceb7ab59643e1dff3f93cda6c2a400dbecb452e46dcc7",
        stream_offset: 41856, atlas: [1024, 2048], crop: [0, 998, 678, 146],
        padding: [1, 7], size: [680, 160], encoding: Encoding::Astc4x4,
    },
    Recipe {
        variant: "combat-name", path: "fe_assets_ui/battle/combatgauge/textures/wdwcombatinfoblue.bundle",
        bundle_sha256: "f0111def79a00c58fb583472e9f75951723f3c6f990f6d8b91fc60be06b85c06",
        stream_offset: 11564, atlas: [388, 160], crop: [0, 0, 388, 160],
        padding: [0, 0], size: [388, 160], encoding: Encoding::Rgba32,
    },
    Recipe {
        variant: "map-hp", path: "fe_assets_map/textures/mapstatus/mapstatus.bundle",
        bundle_sha256: "76912f24d36b7aebada209f5cd400a522014661ac1cc6808fc63af5611131f2a",
        stream_offset: 161220, atlas: [1024, 1024], crop: [156, 562, 108, 6],
        padding: [0, 0], size: [108, 6], encoding: Encoding::Astc4x4,
    },
    Recipe {
        variant: "details-hp", path: "fe_assets_ui/common/unitinfo/textures/unitinfo.bundle",
        bundle_sha256: "689851d6fa6db9a9a13c8786a85ae4cac45d21464127cf0eb5c0e261419df4b2",
        stream_offset: 33568, atlas: [1024, 2048], crop: [640, 532, 108, 6],
        padding: [0, 0], size: [108, 6], encoding: Encoding::Astc4x4,
    },
];

pub const ALEAR_ATLASES: [Recipe; 2] = [
    alear_atlas(
        "oBody_Drg0AF_c051_Albedo",
        "fe_assets_unit/model/obody/drg0af/c051/prefabs/obody_drg0af_c051.bundle",
        "23c98dd7fd768d1a649e14f9868e1550e5f2e007489d6c10f2273ac6c7ccf363",
        295120,
    ),
    alear_atlas(
        "oBody_Drg0AM_c001_Albedo",
        "fe_assets_unit/model/obody/drg0am/c001/prefabs/obody_drg0am_c001.bundle",
        "aa2a351c7b1fda70189de9e95999a98e530bc956ee737fdc9829448abd79e52f",
        261036,
    ),
];

const fn alear_atlas(
    variant: &'static str,
    path: &'static str,
    bundle_sha256: &'static str,
    stream_offset: usize,
) -> Recipe {
    Recipe {
        variant, path, bundle_sha256, stream_offset,
        atlas: [128, 128], crop: [0, 0, 128, 128], padding: [0, 0],
        size: [128, 128], encoding: Encoding::Astc8x8,
    }
}

// The pinned UnityFS v7 bundles have a 64-byte aligned header, LZ4HC
// directory, and independent raw or LZ4 data blocks. Inflate only the blocks
// covering the requested byte range, excluding other atlases in the bundle.
pub(crate) fn unpack_range(bundle: &[u8], range: std::ops::Range<usize>) -> Result<Vec<u8>, &'static str> {
    let u32be = |bytes: &[u8]| u32::from_be_bytes(bytes[..4].try_into().unwrap()) as usize;
    let directory_len = u32be(&bundle[38..]);
    let mut cursor = 64 + directory_len;
    let directory = lz4_flex::block::decompress(&bundle[64..cursor], u32be(&bundle[42..]))
        .map_err(|_| "invalid UnityFS block directory")?;
    let mut position = 0;
    let mut output = Vec::with_capacity(range.len());
    for entry in directory[20..].chunks_exact(10).take(u32be(&directory[16..])) {
        let size = u32be(entry);
        let packed = u32be(&entry[4..]);
        let data = &bundle[cursor..cursor + packed];
        let start = range.start.saturating_sub(position);
        let end = (range.end - position).min(size);
        if start < end {
            match entry[9] & 0x3f {
                0 => output.extend_from_slice(&data[start..end]),
                2 | 3 => {
                    let block = lz4_flex::block::decompress(data, size)
                        .map_err(|_| "invalid UnityFS compressed block")?;
                    output.extend_from_slice(&block[start..end]);
                }
                _ => return Err("unsupported UnityFS codec"),
            }
        }
        position += size;
        cursor += packed;
        if position >= range.end { return Ok(output); }
    }
    Err("incomplete texture stream")
}

pub(crate) fn read_native_bundle(path: &str) -> Result<Vec<u8>, &'static str> {
    let path = format!("rom:/Data/StreamingAssets/aa/Switch/{path}");
    let file = std::fs::File::open(path).map_err(|_| "open native bundle")?;
    let mut bundle = Vec::new();
    file.take(1024 * 1024)
        .read_to_end(&mut bundle)
        .map_err(|_| "read native bundle")?;
    Ok(bundle)
}

// Tegra block-linear addressing. Each sector holds 16 bytes (one ASTC
// block or four RGBA pixels).
fn sector_offset(x: usize, y: usize, columns: usize, block_height: usize) -> usize {
    let rows = block_height * 8;
    let gob = ((y / rows * columns + x / 4) * block_height + y % rows / 8) * 512;
    gob + (x % 4 / 2) * 256 + (y % 8 / 2) * 64 + (x % 2) * 32 + (y % 2) * 16
}

impl Recipe {
    pub fn load(&self, map_pixel: fn([u8; 4]) -> [u8; 4]) -> Result<Vec<u8>, &'static str> {
        let bundle = read_native_bundle(self.path)?;
        self.decode(&bundle, map_pixel)
    }

    pub fn decode(&self, bundle: &[u8], map_pixel: fn([u8; 4]) -> [u8; 4]) -> Result<Vec<u8>, &'static str> {
        // All offsets, lengths, format and block heights below are qualified
        // only for these exact files. Reject changed content before parsing.
        if format!("{:x}", Sha256::digest(bundle)) != self.bundle_sha256 {
            return Err("unexpected native texture bundle digest");
        }
        let [x, y, width, height] = self.crop;
        let (sector_width, sector_height, block_height, footprint) = match self.encoding {
            Encoding::Astc4x4 => (4, 4, 16, Some(Footprint::ASTC_4X4)),
            Encoding::Astc8x8 => (8, 8, 2, Some(Footprint::ASTC_8X8)),
            Encoding::Rgba32 => (4, 1, 16, None),
        };
        let columns = self.atlas[0].div_ceil(sector_width * 4);
        let tile_range_x = x / sector_width..(x + width).div_ceil(sector_width);
        let tile_range_y = y / sector_height..(y + height).div_ceil(sector_height);
        let offset = |sx, sy| sector_offset(sx, sy, columns, block_height);
        let first = offset(tile_range_x.start, tile_range_y.start);
        let end = offset(tile_range_x.end - 1, tile_range_y.end - 1) + 16;
        let sectors = unpack_range(bundle, self.stream_offset + first..self.stream_offset + end)?;
        let mut output = vec![0; self.size[0] * self.size[1] * 4];
        for sy in tile_range_y {
            for sx in tile_range_x.clone() {
                let offset = offset(sx, sy) - first;
                let sector: &[u8; 16] = sectors[offset..offset + 16].try_into().unwrap();
                let mut write = |dx: u32, dy: u32, rgba: [u8; 4]| {
                    let px = sx * sector_width + dx as usize;
                    let py = sy * sector_height + dy as usize;
                    if px < x || px >= x + width || py < y || py >= y + height { return; }
                    let i = ((self.padding[1] + py - y) * self.size[0] + self.padding[0] + px - x) * 4;
                    output[i..i + 4].copy_from_slice(&map_pixel(rgba));
                };
                match footprint {
                    Some(footprint) => {
                        if !astc_decode_block(sector, footprint, write) {
                            return Err("invalid ASTC block");
                        }
                    }
                    None => {
                        for (dx, pixel) in sector.chunks_exact(4).enumerate() {
                            write(dx as u32, 0, pixel.try_into().unwrap());
                        }
                    }
                }
            }
        }
        Ok(output)
    }
}
