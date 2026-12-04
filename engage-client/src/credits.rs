//! Save-local recruit arrivals and source-world credits in the ending battle record.
use engage::app::{
    battlerecordlinesetter::{BattleRecordLineSetter, IBattleRecordLineSetter},
    battlerecordsetter::{BattleRecordSetter, IBattleRecordSetter},
};
use engage::system::collections::generic::list_1::IList_1Methods;
use engage::tm_pro::tmp_text::ITMP_TextMethods;
use engage::unity_engine::{
    gameobject::{GameObject, IGameObjectMethods},
    object_2::Object_2,
    recttransform::{IRectTransformMethods, RectTransform},
};
use unity::{Cast, IlNull, OptionalMethod};

use engage::app::{
    chapterrecord::{IChapterRecordMethods, IChapterRecord_Record}, gameuserdata::{GameUserData, IGameUserDataMethods},
    gamevariable::{GameVariable, IGameVariableMethods}, gender::Gender,
    jobdata::JobData, persondata::{IPersonDataMethods, PersonData},
    singletonclass_1::ISingletonClass_1Methods, structdata_1::{IStructData_1Methods, StructData_1},
    uniticon::IUnitIconMethods, unititem::UnitItem,
};
use engage_ap_runtime::{campaign, tracker};
use engage_ap_campaign_core::run::Reward;
use engage::tm_pro::{textmeshprougui::TextMeshProUGUI, textoverflowmodes::TextOverflowModes};
use engage::unity_engine::{component::IComponentMethods, vector2::Vector2};
use std::collections::BTreeMap;
#[path = "credits_policy.rs"]
mod policy;

#[cfg(feature = "credits-row-fixture")]
#[path = "credits_row_fixture.rs"]
mod fixture;

// Stored inside this playthrough alongside the receipt ledger. Vector order is the
// actual join order even when a deferred AP receipt is applied out of order.
const JOINS: &str = "G_APCreditsJoins";
type Joins = Vec<(usize, i32)>;

fn read_joins(vars: GameVariable) -> Option<Joins> {
    if !vars.is_exist(JOINS) { return Some(Vec::new()); }
    let value = vars.get_string(JOINS);
    if value.is_null() { return None; }
    serde_json::from_str(&value.to_string()).ok()
}

pub fn record_join(vars: GameVariable, index: usize) {
    let user = GameUserData::get_instance();
    if user.is_null() { return; }
    let history = user.get_chapter_record();
    if history.is_null() { return; }
    let Some(mut joins) = read_joins(vars) else { return; };
    if !policy::add_join(&mut joins, index, history.get_count()) { return; }
    let Ok(body) = serde_json::to_string(&joins) else { return; };
    if vars.is_exist(JOINS) { vars.set_string(JOINS, body.as_str()); }
    else if !vars.entry_2(JOINS, body.as_str()) { println!("[Engage AP] Could not save recruit timeline"); }
}

#[derive(Clone)]
struct Recruit { name: String, pid: String, job: String }

enum Highlight {
    Mvp { recruit: Recruit, wins: usize, cid: String },
    Item(String),
}

enum Card {
    Recruit { recruit: Recruit, sender: String, game: String, check: String },
    Summary { sender: String, checks: usize, highlight: Option<Highlight> },
    #[cfg(feature = "credits-row-fixture")]
    Test(&'static str),
}

struct PlacedCard { gap: i32, card: Card }

fn campaign_cards(count: i32) -> Vec<PlacedCard> {
    let Ok((run, state)) = crate::general_grants::checked_network() else { return Vec::new(); };
    let names = tracker::snapshot(&run.binding);
    let applied = state.applied_indices();
    let user = GameUserData::get_instance();
    let vars = user.get_variable();
    let history = user.get_chapter_record();
    let mut records = Vec::new();
    if !history.is_null() {
        for i in 0..history.get_count() {
            let record = history.get_item(i);
            records.push(if record.is_null() || record.mvp_pid().is_null() || record.cid().is_null() {
                (String::new(), String::new())
            } else { (record.mvp_pid().to_string(), record.cid().to_string()) });
        }
    }
    let mut mvps = BTreeMap::new();
    let mut rows = Vec::new();
    for (index, gap) in read_joins(vars).unwrap_or_default() {
        if !applied.contains(&index) { continue; }
        let Some(plan) = run.recruit_plans.get(&index) else { continue; };
        let item = &run.items[index];
        let recruit = Recruit { name: campaign::general_item_name(item.item), pid: plan.pid.clone(), job: plan.class.clone() };
        let game = names.games.get(&item.player).cloned().unwrap_or_else(|| {
            if item.player == 0 { "Archipelago".into() } else { "Unknown game".into() }
        });
        let check = match item.location {
            -1 => "Cheat Console".into(),
            -2 => "Starting inventory".into(),
            id => names.names.get(&game).and_then(|n| n.locations.get(&id)).cloned()
                .unwrap_or_else(|| format!("Location {id}")),
        };
        if policy::is_check(item.player, item.location) {
            if let Some((wins, cid)) = policy::mvp_wins(&records, gap.max(0) as usize, &plan.pid) {
                if mvps.get(&item.player).is_none_or(|(best, _)| wins > *best) {
                    mvps.insert(item.player, (wins, Highlight::Mvp { recruit: recruit.clone(), wins, cid }));
                }
            }
        }
        rows.push(PlacedCard { gap: gap.clamp(0, count), card: Card::Recruit {
            recruit, sender: names.player(item.player), game, check,
        }});
    }
    rows.sort_by_key(|row| row.gap);
    // Queued receipts still came from completed checks.
    let mut items = BTreeMap::new();
    for (index, item) in run.items.iter().enumerate() {
        if !policy::is_check(item.player, item.location) || run.rejected.contains_key(&index) || mvps.contains_key(&item.player) { continue; }
        let Ok(reward) = run.binding.contract.reward(item.item) else { continue; };
        let rank = match reward {
            Reward::Emblem { .. } | Reward::TimeCrystal | Reward::EngageLinkRing => 5,
            Reward::RegionalKey { .. } => 4,
            Reward::Character { .. } => 3,
            Reward::BondRing { .. } => 2,
            _ if item.flags & 3 != 0 => 1,
            _ => 0,
        };
        let best = items.entry(item.player).or_insert((rank, item.item));
        if rank > best.0 { *best = (rank, item.item); }
    }
    for (slot, checks) in policy::check_counts(run.items.iter().map(|item| (item.player, item.location))) {
        rows.push(PlacedCard { gap: count, card: Card::Summary {
            sender: names.player(slot), checks, highlight: mvps.remove(&slot).map(|(_, highlight)| highlight)
                .or_else(|| items.remove(&slot).map(|(_, code)| Highlight::Item(campaign::general_item_name(code)))),
        }});
    }
    rows
}

fn fit_text(label: TextMeshProUGUI, text: &str, width: f32) {
    if label.is_null() { return; }
    let rect = ITMP_TextMethods::get_rect_transform(label);
    let size = rect.get_size_delta();
    rect.set_size_delta(Vector2 { x: size.x + width - rect.get_rect().m_width, y: size.y });
    label.set_rich_text(false);
    label.set_font_size_max(label.get_font_size());
    label.set_font_size_min(20.0);
    label.set_enable_auto_sizing(true);
    label.set_enable_word_wrapping(false);
    label.set_overflow_mode(TextOverflowModes::ellipsis());
    label.set_text(text);
}

fn right_column(line: BattleRecordLineSetter, heading: &str, value: &str, recruit: Option<&Recruit>) -> Option<()> {
    let panel = line.mvp_solo();
    let label = line.mvp_solo_unit();
    let icon = line.mvp_solo_img();
    if panel.is_null() || label.is_null() || icon.is_null() || line.info_mvp().is_null() { return None; }
    panel.set_active(true);
    fit_text(line.info_mvp(), heading, 420.0);
    fit_text(label, value, 450.0);
    icon.get_game_object().set_active(recruit.is_some());
    if let Some(recruit) = recruit {
        let person = StructData_1::<PersonData>::try_get(recruit.pid.as_str().into());
        let job = StructData_1::<JobData>::try_get(recruit.job.as_str().into());
        if !person.is_null() && !job.is_null() {
            icon.set_icon_2(person, job, person.get_gender().value == Gender::female().value, UnitItem::null());
        }
    }
    Some(())
}

fn label_row(object: GameObject, card: &Card) -> Option<(RectTransform, f32)> {
    let rect = object.get_component::<RectTransform>();
    let line = object.get_component::<BattleRecordLineSetter>();
    if rect.is_null() || line.is_null() || line.chapter_name().is_null() {
        return None;
    }
    let height = rect.get_rect().m_height;
    if !height.is_finite() || height <= 0.0 {
        return None;
    }
    let title = line.chapter_name();
    title.set_rich_text(false);
    for text in [line.chapter_number(), line.info_time(), line.time(), line.info_turn_count(),
                 line.turn_count(), line.info_mvp()] {
        if !text.is_null() { text.set_text(""); }
    }
    for panel in [line.mvp_solo(), line.mvp_duet()] {
        if !panel.is_null() { panel.set_active(false); }
    }
    match card {
        Card::Recruit { recruit, sender, game, check } => {
            title.set_text(format!("{} joined the army", recruit.name).as_str());
            // The native left labels have left-edge pivots. Use both full lines.
            fit_text(line.info_turn_count(), "Sent by", 505.0);
            right_column(line, game, check, Some(recruit))?;
            let sender_label = line.info_time();
            if sender_label.is_null() { return None; }
            sender_label.set_color(line.mvp_solo_unit().get_color());
            fit_text(sender_label, sender, 505.0);
        }
        Card::Summary { sender, checks, highlight } => {
            title.set_text(sender.as_str());
            if line.info_turn_count().is_null() || line.turn_count().is_null() { return None; }
            line.info_turn_count().set_text("Checks");
            line.turn_count().set_text(checks.to_string().as_str());
            match highlight {
                Some(Highlight::Mvp { recruit, wins, cid }) => {
                    right_column(line, &policy::mvp_label(*wins, cid), &recruit.name, Some(recruit))?;
                }
                Some(Highlight::Item(name)) => { right_column(line, "Notable item", name, None)?; }
                None => {}
            }
        }
        #[cfg(feature = "credits-row-fixture")]
        Card::Test(text) => title.set_text(*text),
    }
    Some((rect, height))
}

#[skyline::hook(offset = 0x1e8f150)]
fn ap_battle_record_credits(setter: BattleRecordSetter, method: OptionalMethod) {
    call_original!(setter, method);
    let list = setter.m_record_list();
    let parent = setter.records();
    let prefab = setter.record_prefab();
    let length = setter.m_record_length();
    let duration = setter.m_scroll_time();
    if list.is_null() || parent.is_null() || prefab.is_null()
        || !length.is_finite() || length <= 0.0 || !duration.is_finite() || duration <= 0.0 {
        return;
    }
    let count = list.get_count();
    #[cfg(feature = "credits-row-fixture")]
    let cards = fixture::cards(count);
    #[cfg(not(feature = "credits-row-fixture"))]
    let cards = campaign_cards(count);
    if cards.is_empty() { return; }
    let mut staged = Vec::new();
    let mut added_height = 0.0;
    for (offset, placed) in cards.iter().enumerate() {
        let index = placed.gap + offset as i32;
        let copy = Object_2::instantiate_5(prefab, parent.get_transform(), false);
        if copy.is_null() { break; }
        let Some(object) = copy.try_cast::<GameObject>() else {
            Object_2::destroy(copy, 0.0);
            break;
        };
        object.set_active(false);
        let Some((rect, height)) = label_row(object, &placed.card) else {
            Object_2::destroy(object, 0.0);
            break;
        };
        staged.push((object, rect, index));
        added_height += height;
    }
    if staged.len() != cards.len() {
        for (object, _, _) in staged { Object_2::destroy(object, 0.0); }
        println!("[Engage AP] Could not prepare Battle Data credits");
        return;
    }
    for (_, rect, index) in staged { list.insert(index, rect); }
    let extended = length + added_height;
    setter.set_m_record_length(extended);
    // Production cards share the native music window. Keep the placement fixture reproducible.
    #[cfg(feature = "credits-row-fixture")]
    setter.set_m_scroll_time(duration * (extended / length));
    println!("[Engage AP] Added {} credit rows around {count} mission records", cards.len());
}

pub fn install() {
    skyline::install_hooks!(ap_battle_record_credits);
}
