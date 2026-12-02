//! Seeded assignments for the selected save's permanent roster.
use crate::run::{Contract, Reward};
use crate::NetworkItem;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Swap {
    pub original: &'static str,
    pub replacement: &'static str,
}

const ALEAR: &str = "PID_リュール";

// PID, authored personal SID, requires adjacency to Alear, requires Fell Xenologue.
// Order is part of the seeded policy.
const SKILLS: &[(&str, &str, bool, bool)] = &[
    (ALEAR, "SID_神竜の結束", false, false), // Alear
    ("PID_ヴァンドレ", "SID_白の忠誠", true, false), // Vander
    ("PID_クラン", "SID_碧の信仰", true, false), // Clanne
    ("PID_フラン", "SID_緋い声援", true, false), // Framme
    ("PID_アルフレッド", "SID_自己研鑽", false, false), // Alfred
    ("PID_エーティエ", "SID_筋肉増強剤", false, false), // Etie
    ("PID_ブシュロン", "SID_涙腺崩壊", false, false), // Boucheron
    ("PID_セリーヌ", "SID_平和の花", false, false), // Celine
    ("PID_クロエ", "SID_絵になる二人", false, false), // Chloe
    ("PID_ルイ", "SID_花園の門番", false, false), // Louis
    ("PID_ユナカ", "SID_殺しの技術", false, false), // Yunaka
    ("PID_スタルーク", "SID_僕が守ります！", false, false), // Alcryst
    ("PID_シトリニカ", "SID_大盤振る舞い", false, false), // Citrinne
    ("PID_ラピス", "SID_戦果委譲", false, false), // Lapis
    ("PID_ディアマンド", "SID_真っ向勝負", false, false), // Diamant
    ("PID_アンバー", "SID_名乗り上げ", false, false), // Amber
    ("PID_ジェーデ", "SID_瞑想", false, false), // Jade
    ("PID_アイビー", "SID_執着", false, false), // Ivy
    ("PID_カゲツ", "SID_光彩奪目！", false, false), // Kagetsu
    ("PID_ゼルコバ", "SID_『次』はない", false, false), // Zelkov
    ("PID_フォガート", "SID_人たらし", false, false), // Fogado
    ("PID_パンドロ", "SID_大集会", false, false), // Pandreo
    ("PID_ボネ", "SID_料理再現", false, false), // Bunet
    ("PID_ミスティラ", "SID_ソルムの騒音", false, false), // Timerra
    ("PID_パネトネ", "SID_戦の血", false, false), // Panette
    ("PID_メリン", "SID_エスコート", false, false), // Merrin
    ("PID_オルテンシア", "SID_煌めく理力", false, false), // Hortensia
    ("PID_セアダス", "SID_神秘の踊り", false, false), // Seadall
    ("PID_ロサード", "SID_微笑み", false, false), // Rosado
    ("PID_ゴルドマリー", "SID_溜め息", false, false), // Goldmary
    ("PID_リンデン", "SID_歴戦の勘", false, false), // Lindon
    ("PID_ザフィーア", "SID_勝利への意思", false, false), // Saphir
    ("PID_ヴェイル", "SID_邪竜の救済", false, false), // Veyle
    ("PID_モーヴ", "SID_次への備え", false, false), // Mauvier
    ("PID_アンナ", "SID_一攫千金", false, false), // Anna
    ("PID_ジャン", "SID_努力の才", false, false), // Jean
    ("PID_エル", "SID_守護者", false, true), // Nel
    ("PID_ラファール", "SID_負けず嫌い", false, true), // Rafal
    ("PID_セレスティア", "SID_ムードメーカー", false, true), // Zelestia
    ("PID_グレゴリー", "SID_生存戦略", false, true), // Gregory
    ("PID_マデリーン", "SID_理想の騎士像", false, true), // Madeline
];

pub fn assignment(contract: &Contract, pid: &str) -> Option<Swap> {
    if !contract.randomize_personal_skills {
        return None;
    }
    let &(_, original, _, dlc) = SKILLS.iter().find(|row| row.0 == pid)?;
    let xenologue = contract.fell_xenologue();
    if dlc && !xenologue {
        return None;
    }
    let eligible = || SKILLS.iter().filter(|(_, sid, alear_adjacent, dlc)| {
        *sid != original && (pid != ALEAR || !alear_adjacent) && (xenologue || !dlc)
    });
    let mut hash = Sha256::new();
    hash.update(b"engage-personal-skill-v1\0");
    hash.update(contract.class_seed.as_bytes());
    hash.update(b"\0");
    hash.update(pid.as_bytes());
    let digest = hash.finalize();
    let roll = u64::from_be_bytes(digest[..8].try_into().unwrap());
    let replacement = eligible().nth((roll % eligible().count() as u64) as usize)?.1;
    Some(Swap { original, replacement })
}

pub fn owned_assignments<'a>(
    contract: &Contract,
    acknowledged: impl IntoIterator<Item = &'a NetworkItem>,
) -> BTreeMap<String, Swap> {
    if !contract.randomize_personal_skills {
        return BTreeMap::new();
    }
    let mut owned: BTreeSet<_> = contract.starting_characters.iter().cloned().collect();
    owned.extend(acknowledged.into_iter().filter_map(|item| match contract.reward(item.item) {
        Ok(Reward::Character { id }) => Some(id),
        _ => None,
    }));
    owned.into_iter().filter_map(|pid| assignment(contract, &pid).map(|swap| (pid, swap))).collect()
}
