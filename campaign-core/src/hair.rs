use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HairSource {
    Native,
    Random,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum HairColor {
    Source(HairSource),
    Rgb(u32),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct HairColors {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub primary: Option<HairColor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub secondary: Option<HairColor>,
}

impl HairColors {
    pub fn is_empty(&self) -> bool {
        self.primary.is_none() && self.secondary.is_none()
    }

    pub fn valid(self) -> bool {
        [self.primary, self.secondary].into_iter().all(|color| {
            !matches!(color, Some(HairColor::Rgb(rgb)) if rgb > 0xff_ffff)
        })
    }

    pub fn resolve(self, random: [u32; 2], native: [u32; 2], borrowed: bool) -> [Option<u32>; 2] {
        let channel = |color, index: usize| match color {
            Some(HairColor::Source(HairSource::Random)) => Some(random[index]),
            Some(HairColor::Source(HairSource::Native)) => Some(native[index]),
            Some(HairColor::Rgb(rgb)) => Some(rgb),
            None if borrowed => Some(random[index]),
            None => None,
        };
        [channel(self.primary, 0), channel(self.secondary, 1)]
    }
}

pub fn seeded_palette(seed: &str, team: u32, slot: u32) -> [u32; 2] {
    static PALETTES: OnceLock<[(String, u32, u32); 16]> = OnceLock::new();
    let palettes = PALETTES.get_or_init(|| {
        serde_json::from_str(include_str!("../../worlds/fe_engage/hair_palettes.json"))
            .expect("bundled Alear hair palettes")
    });
    // Each block of 16 AP slots visits the same palettes with an odd stride.
    let index = slot.saturating_sub(1);
    let hash = Sha256::new()
        .chain_update(b"EngageLink/hair/v1\0")
        .chain_update(team.to_le_bytes())
        .chain_update((index / 16).to_le_bytes())
        .chain_update(seed.as_bytes())
        .finalize();
    let pick = (usize::from(hash[0]) + (index % 16) as usize * usize::from(hash[1] | 1)) % 16;
    let (_, primary, secondary) = palettes[pick];
    [primary, secondary]
}
