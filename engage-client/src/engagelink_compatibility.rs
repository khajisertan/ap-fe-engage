// Only the borrower's view is translated. Equipment order identifies an
// equipped loan across reloads, and the original job supplies the class bonus.
fn outfit_job(job: &str, pass: bool) -> &str {
    if pass { return job; }
    match job {
        "JID_エンチャント" => "JID_マスターモンク",
        "JID_マージカノン" => "JID_ジェネラル",
        "JID_裏邪竜ノ娘" | "JID_裏邪竜ノ子" => "JID_神竜ノ王",
        "JID_メリュジーヌ" | "JID_メリュジーヌ_味方" => "JID_ドラゴンナイト",
        _ => job,
    }
}

fn compatible_weapon(iid: &str, pass: bool, heroes: bool) -> Option<&'static str> {
    match iid {
        // Heroes promotion. Each steel equivalent is within one base might.
        "IID_フォルクヴァング" if !heroes => Some("IID_鋼の剣"),
        "IID_フェンサリル" if !heroes => Some("IID_鋼の槍"),
        "IID_ノーアトゥーン" if !heroes => Some("IID_鋼の斧"),
        _ if pass => None,
        // No base class uses dragonstones. Preserve attack type, reach or effectiveness.
        "IID_邪竜石" => Some("IID_鋼の槍"),
        "IID_真邪竜石" => Some("IID_手槍"),
        "IID_邪竜石_魔法攻撃" => Some("IID_サージ"),
        "IID_邪竜石_騎馬特効" => Some("IID_ナイトキラー"),
        "IID_邪竜石_飛行特効" => Some("IID_ショートボウ"),
        "IID_弾_物理" => Some("IID_APLoan_Arbalest"),
        "IID_弾_魔法" => Some("IID_APLoan_Fulgur"),
        "IID_弾_フリーズ" => Some("IID_APLoan_Rime"),
        "IID_弾_サイレス" => Some("IID_APLoan_Spellbind"),
        "IID_弾_ブレイク" => Some("IID_APLoan_Falter"),
        "IID_弾_毒" => Some("IID_APLoan_AddersFang"),
        "IID_弾_飛行特効" => Some("IID_APLoan_Crosswind"),
        "IID_弾_重装特効" => Some("IID_APLoan_Rivetbreaker"),
        "IID_弾_騎馬特効" => Some("IID_APLoan_Saddlethorn"),
        "IID_弾_竜特効" => Some("IID_APLoan_Scalesplitter"),
        "IID_弾_異形特効" => Some("IID_APLoan_Dawnstar"),
        "IID_弾_物理_強" => Some("IID_APLoan_Windlass"),
        "IID_弾_魔法_強" => Some("IID_APLoan_Fulminate"),
        "IID_弾_防御無視" => Some("IID_APLoan_Phasebolt"),
        _ => None,
    }
}

fn borrower_outfit(job: &str, pass: bool) -> &'static str {
    match job {
        "JID_ソードファイター" | "JID_神竜ノ王" => "AP_EngageLinkForm",
        "JID_アーチャー" | "JID_スナイパー" | "JID_ボウナイト" | "JID_ウルフナイト"
        | "JID_ティラユール下級" | "JID_ティラユール" => "AP_EngageLinkLyn",
        "JID_マージ" | "JID_フロラージュ下級" | "JID_フロラージュ" => "AP_EngageLinkCelica",
        "JID_ランスナイト" | "JID_ソードナイト" | "JID_アヴニール下級" | "JID_アヴニール" => "AP_EngageLinkSigurd",
        "JID_モンク" | "JID_グリフォンナイト" | "JID_ロイヤルナイト" | "JID_ハイプリースト"
        | "JID_シーフ" | "JID_スレイプニル下級" | "JID_スレイプニル" => "AP_EngageLinkMicaiah",
        "JID_ブレイブヒーロー" | "JID_スュクセサール下級" | "JID_スュクセサール" => "AP_EngageLinkRoy",
        "JID_ウォーリアー" => "AP_EngageLinkLeif",
        "JID_ソードマスター" => "AP_EngageLinkLucina",
        "JID_パラディン" | "JID_ランスファイター" | "JID_ハルバーディア"
        | "JID_ソードペガサス" | "JID_ランスペガサス" | "JID_アクスペガサス" => "AP_EngageLinkEirika",
        "JID_神竜ノ子" | "JID_邪竜ノ娘" | "JID_AP_FellScion" | "JID_裏邪竜ノ娘" | "JID_裏邪竜ノ子" => "AP_EngageLinkCorrin",
        "JID_マスターモンク" | "JID_ダンサー" => "AP_EngageLinkByleth",
        "JID_マージカノン" | "JID_アクスファイター" | "JID_ベルセルク"
        | "JID_ピッチフォーク下級" | "JID_ピッチフォーク" => "AP_EngageLinkIke",
        "JID_グレートナイト" | "JID_アクスナイト" => if pass { "AP_EngageLinkEdelgard" } else { "AP_EngageLinkLeif" },
        "JID_クピードー下級" | "JID_クピードー" => if pass { "AP_EngageLinkEdelgard" } else { "AP_EngageLinkLyn" },
        "JID_ジェネラル" | "JID_ソードアーマー" | "JID_ランスアーマー" | "JID_アクスアーマー" =>
            if pass { "AP_EngageLinkHector" } else { "AP_EngageLinkIke" },
        "JID_セイジ" => if pass { "AP_EngageLinkSoren" } else { "AP_EngageLinkCelica" },
        "JID_ドラゴンナイト" => if pass { "AP_EngageLinkCamilla" } else { "AP_EngageLinkSigurd" },
        "JID_リンドブルム下級" | "JID_リンドブルム" | "JID_メリュジーヌ" | "JID_メリュジーヌ_味方" =>
            if pass { "AP_EngageLinkCamilla" } else { "AP_EngageLinkCelica" },
        "JID_マージナイト" => if pass { "AP_EngageLinkChrom" } else { "AP_EngageLinkEirika" },
        "JID_エンチャント" => if pass { "AP_EngageLinkVeronica" } else { "AP_EngageLinkMicaiah" },
        _ => "AP_EngageLinkForm",
    }
}
