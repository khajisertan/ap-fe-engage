//! Produce private tactical mesh variants from the player's Engage 2.0.0 bundles.
use crate::texture_source::{read_native_bundle, unpack_range};
use sha2::{Digest, Sha256};
use std::ops::Range;

pub(super) struct Outfit {
    pub job: &'static str,
    pub mesh: &'static str,
    pub vertex_count: i32,
    pub asset: &'static str,
    bundle: &'static str,
    sha256: &'static str,
    cab: &'static str,
    archive_name: &'static str,
    file_size: usize,
    resource_size: usize,
    asset_info: usize,
    preload_index: i32,
    path_id: i64,
    dress_index_offset: usize,
    hair_triangles: &'static [Range<usize>],
}

pub(super) const OUTFITS: [Outfit; 2] = [
    Outfit {
        job: "JID_神竜ノ子",
        mesh: "Drg0AF_c051_Dress",
        vertex_count: 3341,
        asset: "Assets/Share/Addressables/Unit/Model/oBody/Drg0AF/c051/Prefabs/oBody_Drg0AF_c051.prefab",
        bundle: "fe_assets_unit/model/obody/drg0af/c051/prefabs/obody_drg0af_c051.bundle",
        sha256: "23c98dd7fd768d1a649e14f9868e1550e5f2e007489d6c10f2273ac6c7ccf363",
        cab: "90e04523af2d593c1c81a9fe64b138eb",
        archive_name: "62c20a395e5fd55a5ba2d69da0e5c1cb",
        file_size: 286928,
        resource_size: 16384,
        asset_info: 57376,
        preload_index: 94,
        path_id: 6685639274337169859,
        dress_index_offset: 59984,
        hair_triangles: &[62..604, 2774..2909],
    },
    Outfit {
        job: "JID_神竜ノ王",
        mesh: "Drg1AF_c051_Dress",
        vertex_count: 4284,
        asset: "Assets/Share/Addressables/Unit/Model/oBody/Drg1AF/c051/Prefabs/oBody_Drg1AF_c051.prefab",
        bundle: "fe_assets_unit/model/obody/drg1af/c051/prefabs/obody_drg1af_c051.bundle",
        sha256: "1a9cf20088c4cba778ba4d6245c7736788bde1bc01f20906806518d2f7735433",
        cab: "22737fcc96f6f09401d59d748db449df",
        archive_name: "702b8e0f787511b5cb227f5e6b92be1f",
        file_size: 347228,
        resource_size: 49152,
        asset_info: 48940,
        preload_index: 6,
        path_id: 1394703988004842776,
        dress_index_offset: 57680 + 336 * 2,
        hair_triangles: &[19..140, 2863..3357, 3637..3699],
    },
];

// Fixed-width IDs keep every serialized object and streamed offset intact.
fn replace_id(data: &mut [u8], original: &str, replacement: &str) {
    let mut offset = 0;
    while let Some(index) = data[offset..]
        .windows(original.len())
        .position(|bytes| bytes == original.as_bytes())
    {
        let start = offset + index;
        offset = start + original.len();
        data[start..offset].copy_from_slice(replacement.as_bytes());
    }
}

impl Outfit {
    pub(super) fn load(&self) -> Result<Vec<u8>, &'static str> {
        self.build(&read_native_bundle(self.bundle)?)
    }

    pub(super) fn build(&self, original: &[u8]) -> Result<Vec<u8>, &'static str> {
        if format!("{:x}", Sha256::digest(original)) != self.sha256 {
            return Err("unexpected native tactical outfit bundle digest");
        }
        let size = self.file_size + self.resource_size;
        let mut data = unpack_range(original, 0..size)?;
        let serialized = &mut data[..self.file_size];
        let cab = &self.sha256[..32];
        replace_id(serialized, self.cab, cab);
        replace_id(serialized, self.archive_name, &self.sha256[32..]);

        // Point the bundle's only address at the inline Mesh and preload just
        // that object. The live renderer already has the outfit's materials,
        // rig and textures from the game's original prefab.
        let info = &mut serialized[self.asset_info..self.asset_info + 20];
        info[..4].copy_from_slice(&self.preload_index.to_le_bytes());
        info[4..8].copy_from_slice(&1i32.to_le_bytes());
        info[12..].copy_from_slice(&self.path_id.to_le_bytes());

        // Preserve index counts, submesh bounds and vertex data. Repeating the
        // first index makes only the selected hair triangles zero-area.
        for range in self.hair_triangles {
            let start = self.dress_index_offset + range.start * 6;
            let end = self.dress_index_offset + range.end * 6;
            for triangle in serialized[start..end].chunks_exact_mut(6) {
                triangle.copy_within(0..2, 2);
                triangle.copy_within(0..2, 4);
            }
        }

        // UnityFS v7 with one uncompressed data block and the two original
        // file extents. Use a private CAB name so both variants can coexist.
        let mut directory = vec![0; 16];
        directory.extend(1u32.to_be_bytes());
        directory.extend((size as u32).to_be_bytes());
        directory.extend((size as u32).to_be_bytes());
        directory.extend(0u16.to_be_bytes());
        directory.extend(2u32.to_be_bytes());
        for (offset, length, flags, suffix) in
            [(0, self.file_size, 4u32, ""), (self.file_size, self.resource_size, 0, ".resS")]
        {
            directory.extend((offset as u64).to_be_bytes());
            directory.extend((length as u64).to_be_bytes());
            directory.extend(flags.to_be_bytes());
            directory.extend(format!("CAB-{cab}{suffix}\0").as_bytes());
        }
        let mut bundle = Vec::with_capacity(64 + directory.len() + size);
        bundle.extend_from_slice(&original[..30]);
        bundle.extend(((64 + directory.len() + size) as u64).to_be_bytes());
        bundle.extend((directory.len() as u32).to_be_bytes());
        bundle.extend((directory.len() as u32).to_be_bytes());
        bundle.extend(0x40u32.to_be_bytes());
        bundle.resize(64, 0);
        bundle.extend(directory);
        bundle.extend(data);
        Ok(bundle)
    }
}
