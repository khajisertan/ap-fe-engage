//! Dedicated AP stock in the two Somniel shop menus (Engage 2.0.0).
use engage::{
    app::{
        basicdialog::{BasicDialog, IBasicDialogMethods},
        basicdialogitemyes::BasicDialogItemYes,
        basicdialogitemno::BasicDialogItemNo,
        basicmenu::{BasicMenu, IBasicMenuMethods},
        basicmenuitemcontent::IBasicMenuItemContentMethods,
        basicmenuitem::{BasicMenuItem, BasicMenuItem_Attribute, IBasicMenuItemMethods},
        exchangeyesnodialog::{
            ExchangeYesNoDialog, ExchangeYesNoDialog_ItemParam, ExchangeYesNoDialog_MoneyParam,
            IExchangeYesNoDialog_ItemParam, IExchangeYesNoDialog_MoneyParam,
        },
        gameuserdata::{GameUserData, IGameUserDataMethods},
        gamevariable::IGameVariableMethods,
        itemdata::ItemData_Kinds,
        itemmenudetailsetter::{ItemMenuDetailSetter, IItemMenuDetailSetter},
        itemshopbuyroot::{IItemShopBuyRoot, ItemShopBuyRoot},
        weaponshopbuyroot::{IWeaponShopBuyRoot, WeaponShopBuyRoot},
        itemshopbuyemptymenuitem::ItemShopBuyEmptyMenuItem,
        itemshopbuymenu::*,
        itemshopbuymenuitemcontent::{IItemShopBuyMenuItemContent, IItemShopBuyMenuItemContentMethods, ItemShopBuyMenuItemContent},
        shopcontent::ShopContent,
        unit::Unit,
        unitinfo::{UnitInfo, UnitInfo_Side},
        ut::Ut,
        procinst::{IProcInstMethods, ProcInst},
        singletonclass_1::ISingletonClass_1Methods,
        weaponshopbuyemptymenuitem::WeaponShopBuyEmptyMenuItem,
        weaponshopbuymenu::*,
        weaponshopbuymenuitemcontent::{IWeaponShopBuyMenuItemContent, IWeaponShopBuyMenuItemContentMethods, WeaponShopBuyMenuItemContent},
    },
    system::collections::generic::{list_1::List_1, IList_1Methods},
    tm_pro::{textmeshprougui::TextMeshProUGUI, tmp_text::{ITMP_TextMethods, TMP_Text}},
    unity_engine::{
        color::Color,
        component::IComponentMethods,
        object_2::{Object_2, IObject_2Methods},
        transform::ITransformMethods,
        recttransform::{RectTransform, IRectTransformMethods},
        vector2::Vector2,
        ui::graphic::IGraphicMethods,
        gameobject::{GameObject, IGameObjectMethods},
        sprite::Sprite,
        ui::image::{IImageMethods, Image},
    },
    BasicMenuResult,
};
use engage_ap_campaign_core::{
    run::{Binding, Run},
    shops::{self, Availability, Debit, Purchase, PurchaseBackend, Shop, Stock},
};
use engage_ap_runtime::{campaign as ui, general_network, tracker, worker};
use serde_json::json;
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use unity::{Array, Cast, ClassIdentity, IlInstance, IlNull, OptionalMethod, SystemObject};

const PENDING: &str = "G_APShopPendingV1";
static READY: AtomicBool = AtomicBool::new(false);
// UI callbacks read a cached liability without accessing the run journal.
static DISPLAY_OWED: AtomicU32 = AtomicU32::new(0);
static DISPLAY_REPORTED: AtomicBool = AtomicBool::new(false);

pub fn ready() -> bool {
    READY.load(Ordering::Acquire)
}

struct Confirmation {
    dialog: usize,
    binding: String,
    code: i64,
    reward: tracker::CarriedReward,
}

thread_local! {
    static SELECTING: std::cell::Cell<Option<&'static Stock>> = const { std::cell::Cell::new(None) };
    // A Unity instance ID lets a deferred model callback resolve the live shop
    // without retaining a managed UnitItem across cursor changes or teardown.
    static WEAPON_BUY_ROOT: std::cell::Cell<Option<i32>> = const { std::cell::Cell::new(None) };
    static SHOP_REVISION: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    static CONFIRMATION: RefCell<Option<Confirmation>> = const { RefCell::new(None) };
    static LAST_OUTSTANDING: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

struct Save<'a> {
    user: GameUserData,
    binding: &'a Binding,
}

impl Save<'_> {
    fn read_account(&self, run: &Run) -> Result<shops::Account, &'static str> {
        let vars = self.user.get_variable();
        if vars.is_null() { return Err("Save variables unavailable."); }
        let body = if vars.is_exist(PENDING) {
            let value = vars.get_string(PENDING);
            if value.is_null() { return Err(shops::RECOVERY); }
            Some(value.to_string())
        } else { None };
        shops::Account::load(body.as_deref(), run)
    }

    fn current_run(&self) -> Result<Run, &'static str> {
        let run = general_network::snapshot().map_err(|_| shops::RECOVERY)?.ok_or(shops::RECOVERY)?;
        if &run.binding != self.binding { return Err(shops::RECOVERY); }
        Ok(run)
    }

    fn write_account(&self, account: &shops::Account) -> Result<(), &'static str> {
        #[cfg(feature="completion-loot-fixture")]
        if !account.has_pending()&&self.read_account(&self.current_run()?)?.has_pending(){
            crate::completion_loot_fixture::hit(crate::completion_loot_policy::Point::ShopAck,&self.binding.key(),0).map_err(|_|shops::RECOVERY)?;
        }
        self.write_pending(&serde_json::to_string(account).map_err(|_| shops::RECOVERY)?)
    }

    fn resolve(&mut self, run: &Run, account: &mut shops::Account) -> Result<(), &'static str> {
        let pending=account.clone();
        let before = self.gold()?;
        if let Some(after) = account.resolve_pending(run, before)? {
            if after != before {
                engage_ap_campaign_core::recovery::balance(before,after,|value|{
                    if let Some(value)=value{self.set_gold(value)?;}self.gold()
                },shops::RECOVERY)?;
            }
            for _ in 0..3 {
                let current=self.read_account(run)?;
                if &current==account{return Ok(());}
                if current!=pending || self.gold()?!=after{return Err(shops::RECOVERY);}
                let _=self.write_account(account);
                let observed=self.read_account(run)?;
                if &observed==account{return Ok(());}
                if observed!=pending{return Err(shops::RECOVERY);}
            }
            return Err(shops::RECOVERY);
        }
        Ok(())
    }

    fn write_pending(&self, body: &str) -> Result<(), &'static str> {
        let vars = self.user.get_variable();
        if vars.is_null() { return Err("Save variables unavailable."); }
        if vars.is_exist(PENDING) {
            vars.set_string(PENDING, body);
        } else if !vars.entry_2(PENDING, body) {
            return Err(shops::RECOVERY);
        }
        let value = vars.get_string(PENDING);
        if value.is_null() || value.to_string() != body {
            return Err(shops::RECOVERY);
        }
        Ok(())
    }
}

impl PurchaseBackend for Save<'_> {
    fn gold(&mut self) -> Result<u32, &'static str> {
        u32::try_from(self.user.get_gold()).map_err(|_| "Invalid gold balance.")
    }

    fn set_gold(&mut self, gold: u32) -> Result<(), &'static str> {
        let gold = i32::try_from(gold).map_err(|_| "Invalid gold balance.")?;
        self.user.set_gold(gold);
        Ok(())
    }

    fn begin_debit(&mut self, debit: Debit) -> Result<(), &'static str> {
        let mut account = self.read_account(&self.current_run()?)?;
        account.stage_purchase(debit)?;
        self.write_account(&account)
    }

    fn clear_debit(&mut self) -> Result<(), &'static str> {
        #[cfg(feature = "shop-recovery-fixture")]
        crate::shop_recovery_fixture::fault("after_check")?;
        let run = self.current_run()?;
        let mut account = self.read_account(&run)?;
        self.resolve(&run, &mut account)
    }

    fn record_check(&mut self, code: i64) -> Result<bool, &'static str> {
        #[cfg(feature = "shop-recovery-fixture")]
        crate::shop_recovery_fixture::fault("before_check")?;
        general_network::record_shop_purchase(self.binding, code).map_err(|error| {
            worker::log("shop_purchase_check_error", json!({"code":code,"reason":error.to_string()}));
            shops::RECOVERY
        })
    }
}

#[cfg(feature = "shop-recovery-fixture")]
pub fn fixture_account(user: GameUserData, run: &Run) -> Result<(u32, bool), &'static str> {
    let account = Save { user, binding: &run.binding }.read_account(run)?;
    Ok((account.outstanding(run), account.has_pending()))
}

/// Collect a missing payment before presenting spendable hub gold.
pub fn reconcile(user: GameUserData, run: &Run) -> Result<(), &'static str> {
    if !run.binding.contract.shopsanity() || user.is_null() { return Ok(()); }
    let mut save = Save { user, binding: &run.binding };
    let mut account = save.read_account(run)?;
    let had_pending = account.has_pending();
    let gold_before = save.gold()?;
    save.resolve(run, &mut account)?;
    while account.stage_settlement(run, save.gold()?)? {
        save.write_account(&account)?;
        save.resolve(run, &mut account)?;
    }
    let owed = account.outstanding(run);
    DISPLAY_OWED.store(owed, Ordering::Release);
    let previous_owed = LAST_OUTSTANDING.with(|last| last.replace(owed));
    if owed != previous_owed {
        ui::notice(&format!("AP shop payments updated. {owed} G outstanding."));
    }
    let gold = save.gold()?;
    if had_pending || gold != gold_before || owed != previous_owed {
        worker::log("shop_payment_reconciled", json!({
            "gold":gold,"owed":owed,"balance":i64::from(gold)-i64::from(owed)
        }));
        refresh_visible_gold();
    }
    Ok(())
}

// The visible currency labels belong to ContentTitleRoot, not App.TitleBar.
// Match their full hierarchy instead of retaining Unity pointers across scenes.
fn gold_label(text: TMP_Text) -> bool {
    if text.is_null() { return false; }
    let mut transform = IComponentMethods::get_transform(text);
    for expected in ["Value", "Coin", "Content", "Money", "Content", "*stock*", "Stock", "StockAll", "ContentTitleRoot(Clone)", "TitleBarRootCanvas"] {
        if transform.is_null() { return false; }
        let name = transform.get_name();
        if name.is_null() { return false; }
        let name = name.to_string();
        if if expected == "*stock*" { name != "Stock0" && name != "Stock1" } else { name != expected } {
            return false;
        }
        transform = transform.get_parent();
    }
    true
}

/// Refresh only the two observed currency controls after a transaction changes.
/// Never retain scene object pointers or enumerate objects on each UI frame.
pub(crate) fn refresh_visible_gold() {
    let user = GameUserData::get_instance();
    if user.is_null() { return; }
    let Some(ty) = unity::SystemType::from_il2cpp_type(TMP_Text::class().raw().get_type()) else { return; };
    let objects = Object_2::find_objects_of_type(ty);
    if objects.is_null() { return; }
    let balance = i64::from(user.get_gold()) - i64::from(DISPLAY_OWED.load(Ordering::Acquire));
    let mut count = 0;
    for object in objects.iter().take(2048) {
        let Some(text) = object.try_cast::<TMP_Text>() else { continue; };
        if gold_label(text) {
            text.set_text(formatted_gold(balance));
            count += 1;
        }
    }
    worker::log("shop_gold_display_refreshed", json!({"balance":balance,"labels":count}));
}

fn balance_text(text: TMP_Text, value: unity::Il2CppString) -> unity::Il2CppString {
    let owed = DISPLAY_OWED.load(Ordering::Acquire);
    if owed == 0 || value.is_null() { return value; }
    let original = value.to_string();
    // Avoid hierarchy traversal for ordinary menu labels and paragraphs.
    if original.is_empty() || original.len() > 16 || !original.bytes().all(|b| b.is_ascii_digit() || b == b',' || b == b'-') || !gold_label(text) {
        return value;
    }
    let user = GameUserData::get_instance();
    if user.is_null() { return value; }
    let balance = i64::from(user.get_gold()) - i64::from(owed);
    if !DISPLAY_REPORTED.swap(true, Ordering::AcqRel) {
        worker::log("shop_visible_balance_written", json!({"before":original,"balance":balance,"owed":owed}));
    }
    formatted_gold(balance)
}

fn formatted_gold(balance: i64) -> unity::Il2CppString {
    match i32::try_from(balance) {
        Ok(value) => Ut::to_string_with_comma(value),
        Err(_) => balance.to_string().into(),
    }
}

#[skyline::hook(offset = 0x2837690)]
fn gold_text(this: TMP_Text, value: unity::Il2CppString, sync: bool, method: OptionalMethod) {
    let value = balance_text(this, value);
    call_original!(this, value, sync, method);
}

#[skyline::hook(offset = (TMP_Text::set_text_method_info().method_ptr as usize) - unity::module_base())]
fn gold_text_property(this: TMP_Text, value: unity::Il2CppString, method: OptionalMethod) {
    let value = balance_text(this, value);
    call_original!(this, value, method);
}

fn context() -> Result<(GameUserData, Run), String> {
    let user = GameUserData::get_instance();
    if user.is_null() || user.get_sequence().value != 4 || crate::routing::active_mission() != 0 {
        return Err("Archipelago Stock is available in the Somniel.".into());
    }
    let run = crate::general_grants::shop_snapshot()?;
    if !run.binding.contract.shopsanity() {
        return Err("Shopsanity is disabled for this campaign.".into());
    }
    Ok((user, run))
}

pub fn reconcile_hub() {
    if let Ok((user, run)) = context() {
        if let Err(error) = reconcile(user, &run) {
            ui::delivery_blocked(error);
        }
    }
}

pub fn save_loaded() {
    WEAPON_BUY_ROOT.with(|root| root.set(None));
    CONFIRMATION.with(|intent| intent.replace(None));
    LAST_OUTSTANDING.with(|last| last.set(0));
    DISPLAY_OWED.store(0, Ordering::Release);
    DISPLAY_REPORTED.store(false, Ordering::Release);
    reconcile_hub();
}

fn buy_shop(menu: BasicMenu) -> Option<Shop> {
    if menu.is_null() { return None; }
    if menu.try_cast::<WeaponShopBuyMenu>().is_some() { return Some(Shop::Weapon); }
    if menu.try_cast::<ItemShopBuyMenu>().is_some() { return Some(Shop::Item); }
    None
}

fn refused(error: &str) -> BasicMenuResult {
    worker::log("shop_purchase_refused", json!({"reason":error}));
    ui::notice(error);
    BasicMenuResult::se_miss()
}

type Select = extern "C" fn(BasicMenuItem, OptionalMethod) -> BasicMenuResult;
const SELECT: [Select; 10] = [
    select::<0>, select::<1>, select::<2>, select::<3>, select::<4>,
    select::<5>, select::<6>, select::<7>, select::<8>, select::<9>,
];

// The native empty-stock row has no ItemData or UnitItem and uses the game's
// empty preview path. Identify our instances by their own confirmation callback.
fn stock_for(item: BasicMenuItem) -> Option<&'static Stock> {
    if item.is_null() { return None; }
    // BasicMenuItem::ACall occupies vtable slot 18 in Engage 2.0.0.
    let method = item.get_class().raw().get_vtable().get(18)?;
    SELECT.iter().position(|callback| method.method_ptr as usize == *callback as usize)
        .and_then(|index| shops::catalogue().get(index))
}

fn configure(item: BasicMenuItem, index: usize) -> BasicMenuItem {
    let class = item.override_class();
    class.override_virtual_method("ACall", unity::method_info!(SELECT[index], 0));
    class.override_virtual_method("OnSelect", unity::method_info!(stock_selected, 0));
    class.override_virtual_method("Tick", unity::method_info!(stock_tick, 0));
    class.override_virtual_method("BuildAttribute", unity::method_info!(build_attribute, 0));
    item
}

fn add_stock(list: List_1<BasicMenuItem>, shop: Shop, make: impl Fn() -> BasicMenuItem) {
    if list.is_null() || context().is_err() { return; }
    // Vanilla may supply a single "no stock" row. AP stock replaces that
    // placeholder when present while preserving every ordinary buy row.
    if list.get_count() == 1 {
        let row = list.get_item(0);
        if row.try_cast::<ItemShopBuyEmptyMenuItem>().is_some()
            || row.try_cast::<WeaponShopBuyEmptyMenuItem>().is_some()
        {
            list.clear();
        }
    }
    let mut position = 0;
    for (index, stock) in shops::catalogue().iter().enumerate() {
        if stock.shop != shop { continue; }
        list.insert(position, configure(make(), index));
        position += 1;
    }
    worker::log("shop_ap_buy_rows", json!({"shop":format!("{shop:?}"),"checks":position,"rows":list.get_count()}));
}

#[skyline::hook(offset = 0x204a930)]
fn item_buy_rows(
    contents: Array<ShopContent>, unit: Unit, select: ItemShopBuyMenu_SelectEventHandler,
    decide: ItemShopBuyMenu_DecideEventHandler, previous: ItemShopBuyMenu_ChangeUnitToPrevEventHandler,
    next: ItemShopBuyMenu_ChangeUnitToNextEventHandler, flea_market: bool, method: OptionalMethod,
) -> List_1<BasicMenuItem> {
    reconcile_hub();
    let list = call_original!(contents, unit, select, decide, previous, next, flea_market, method);
    if !flea_market {
        add_stock(list, Shop::Item, || ItemShopBuyEmptyMenuItem::new(select).into());
    }
    list
}

#[skyline::hook(offset = 0x21cb730)]
fn weapon_buy_rows(
    contents: Array<ShopContent>, kind: ItemData_Kinds, unit: Unit,
    select: WeaponShopBuyMenu_SelectEventHandler, decide: WeaponShopBuyMenu_DecideEventHandler,
    previous: WeaponShopBuyMenu_ChangeUnitToPrevEventHandler, next: WeaponShopBuyMenu_ChangeUnitToNextEventHandler,
    method: OptionalMethod,
) -> List_1<BasicMenuItem> {
    reconcile_hub();
    let list = call_original!(contents, kind, unit, select, decide, previous, next, method);
    if kind == ItemData_Kinds::none() {
        add_stock(list, Shop::Weapon, || WeaponShopBuyEmptyMenuItem::new(select).into());
    }
    list
}

fn status(stock: &Stock) -> (Option<Availability>, bool) {
    let Ok((user, run)) = context() else { return (None, false); };
    let mut save = Save { user, binding: &run.binding };
    let availability = stock.availability(&run);
    let enabled = availability == Some(Availability::Available)
        && tracker::shop_reward(&run.binding, stock.location.code).is_some()
        && save.read_account(&run).is_ok_and(|account| !account.has_pending() && account.outstanding(&run) == 0)
        && save.gold().is_ok_and(|gold| gold >= stock.price);
    (availability, enabled)
}

const WAITING: &str = "Waiting for shop details";

extern "C" fn stock_selected(item: BasicMenuItem, _: OptionalMethod) {
    let Some(stock) = stock_for(item) else { return; };
    SELECTING.with(|current| {
        let previous = current.replace(Some(stock));
        unsafe {
            if stock.shop == Shop::Item {
                ItemShopBuyEmptyMenuItem::on_select(item.as_instance());
            } else {
                WeaponShopBuyEmptyMenuItem::on_select(item.as_instance());
            }
        }
        current.set(previous);
    });
}

extern "C" fn stock_tick(item: BasicMenuItem, _: OptionalMethod) {
    unsafe { BasicMenuItem::tick(item.as_instance()); }
    let revision = tracker::revision();
    if !item.is_select() || SHOP_REVISION.with(|last| last.replace(revision)) == revision { return; }
    let menu = item.get_menu();
    if menu.is_null() { return; }
    for index in 0..menu.get_menu_item_num() {
        let row = menu.get_menu_item(index);
        if stock_for(row).is_some() { row.set_attribute(row.build_attribute()); }
    }
    item.on_select();
}

// Keep the AP description outside the native item-detail animator. Native empty rows
// have no UnitItem and the native panel may still contain the last weapon's stats.
fn stock_help(stock: Option<&Stock>, detail: ItemMenuDetailSetter, panel: GameObject) {
    if panel.is_null() || detail.is_null() { return; }
    let parent = panel.get_transform().get_parent();
    if parent.is_null() { return; }
    let existing = parent.find("APShopReward");
    let Some(stock) = stock else {
        if !existing.is_null() { existing.get_game_object().set_active(false); }
        return;
    };
    let donor = detail.m_contents_text();
    if donor.is_null() { return; }
    let card = if existing.is_null() {
        let card = GameObject::new("APShopReward".into());
        card.set_layer(panel.get_layer());
        let frame = card.add_component_2::<RectTransform>();
        frame.set_parent_2(parent, false);
        let source = ITMP_TextMethods::get_rect_transform(donor);
        let bounds = source.get_rect();
        frame.set_size_delta(Vector2 { x: bounds.m_width.max(300.0) + 32.0, y: 96.0 });
        // Match the source description's upper-left corner in the shop canvas.
        frame.set_pivot(Vector2 { x: 0.0, y: 1.0 });
        let corner = source.transform_point(engage::unity_engine::vector3::Vector3 {
            x: bounds.m_x_min - 16.0, y: bounds.m_y_min + bounds.m_height + 8.0, z: 0.0,
        });
        frame.set_position(corner);
        let background = card.add_component_2::<Image>();
        background.set_color(Color { r: 0.03, g: 0.07, b: 0.12, a: 0.97 });
        background.set_raycast_target(false);
        let clone = Object_2::instantiate_5(donor.get_game_object(), card.get_transform(), false);
        let Some(copy) = clone.try_cast::<GameObject>() else {
            Object_2::destroy_2(card);
            return;
        };
        copy.set_name("Reward");
        let rect = copy.get_component::<RectTransform>();
        rect.set_anchor_min(Vector2 { x: 0.0, y: 0.0 });
        rect.set_anchor_max(Vector2 { x: 1.0, y: 1.0 });
        rect.set_offset_min(Vector2 { x: 16.0, y: 6.0 });
        rect.set_offset_max(Vector2 { x: -16.0, y: -6.0 });
        copy.set_active(true);
        card
    } else { existing.get_game_object() };
    let help = context().ok().and_then(|(_, run)| tracker::shop_reward(&run.binding, stock.location.code))
        .map_or_else(|| WAITING.to_owned(), |r| format!("{}\nFor {}", r.item, r.recipient));
    panel.set_active(false);
    card.set_active(true);
    text(card.get_transform().find("Reward").get_game_object(), &help);
}

// Empty rows can select the same null UnitItem consecutively. Render from the
// row's own selection callback even when native skips refreshing its detail.
#[skyline::hook(offset = 0x204fa00)]
fn item_selected(root: ItemShopBuyRoot, unit_item: engage::app::unititem::UnitItem, method: OptionalMethod) {
    call_original!(root, unit_item, method);
    stock_help(SELECTING.with(|s| s.get()), root.m_item_menu_detail_setter(), root.m_detail_info_window_object());
}

#[skyline::hook(offset = 0x21d1650)]
fn weapon_selected(root: WeaponShopBuyRoot, unit_item: engage::app::unititem::UnitItem, method: OptionalMethod) {
    WEAPON_BUY_ROOT.with(|current| current.set(Some(root.get_instance_id())));
    call_original!(root, unit_item, method);
    stock_help(SELECTING.with(|s| s.get()), root.m_item_menu_detail_setter(), root.m_item_help_object());
}

fn tier_number(stock: &Stock) -> i64 {
    (stock.location.code - shops::catalogue()[0].location.code) / 2 + 1
}

extern "C" fn build_attribute(item: BasicMenuItem, _: OptionalMethod) -> BasicMenuItem_Attribute {
    if stock_for(item).is_some_and(|stock| status(stock).1) {
        BasicMenuItem_Attribute::enable()
    } else {
        BasicMenuItem_Attribute::disable()
    }
}

fn label(object: GameObject) -> Option<TextMeshProUGUI> {
    if object.is_null() { return None; }
    let component = object.get_component_3("TextMeshProUGUI");
    if component.is_null() { return None; }
    component.try_cast::<TextMeshProUGUI>()
}

fn text(object: GameObject, value: &str) {
    if let Some(label) = label(object) {
        label.set_text(value);
        object.set_active(true);
    }
}

fn refresh_name_color(item: BasicMenuItem, name: GameObject) {
    if stock_for(item).is_none() { return; }
    let Some(label) = label(name) else { return; };
    // Native empty rows skip the per-item tint update. A recycled widget can
    // therefore carry the blend of its previous row after a purchase rebuild.
    let color = if item.get_attribute() != BasicMenuItem_Attribute::enable() {
        Color { r: 0.53, g: 0.53, b: 0.53, a: 1.0 }
    } else if !item.get_menu().is_null() && item.is_select() {
        Color { r: 0.66, g: 0.91, b: 0.98, a: 1.0 }
    } else {
        Color { r: 1.0, g: 1.0, b: 1.0, a: 1.0 }
    };
    ITMP_TextMethods::set_color(label, color);
}

fn paint(stock: &Stock, name: GameObject, stock_count: GameObject, price: GameObject, currency: GameObject) -> Color {
    let (availability, enabled) = status(stock);
    let tier = tier_number(stock);
    let name_text = match availability {
        Some(Availability::Locked) => format!("AP Check {tier} ({} clears)", stock.story_clears),
        _ => format!("Archipelago Check {tier}"),
    };
    text(name, &name_text);
    text(stock_count, if availability == Some(Availability::SoldOut) { "0" } else { "1" });
    text(price, &stock.price.to_string());
    if !currency.is_null() { currency.set_active(true); }
    let value = if enabled { 1.0 } else { 0.53 };
    Color { r: value, g: value, b: value, a: 1.0 }
}

fn icon_image(icon: GameObject) -> Image {
    if icon.is_null() { return Image::null(); }
    let component = icon.get_component_3("Image");
    if component.is_null() { return Image::null(); }
    component.try_cast::<Image>().unwrap_or_else(Image::null)
}


fn restore_badge(icon: GameObject) {
    crate::guest_indicators::ap_icon(icon_image(icon), None);
}




fn paint_badge(frame: GameObject, icon: GameObject) {
    use engage::app::{
        infoutil::InfoUtil,
        itemdata::ItemData,
        structdata_1::{IStructData_1Methods, StructData_1},
    };
    use engage::unity_engine::ui::graphic::IGraphicMethods;
    use crate::guest_indicators::{ap_icon, ApIcon};
    let image = icon_image(icon);
    if ap_icon(image, Some(ApIcon::Item)) {
        if !frame.is_null() {
            frame.set_active(true);
            // The empty row skips native icon styling. Use a plain item to
            // initialize the standard frame; the AP override supplies the art.
            let display_item = StructData_1::<ItemData>::try_get("IID_傷薬".into());
            if !display_item.is_null() {
                InfoUtil::try_set_item_icon_base(frame, display_item, true, false, false, false);
            }
        }
        icon.set_active(true);
        image.set_color(Color { r: 1.0, g: 1.0, b: 1.0, a: 1.0 });
    }
}



fn dialog_sprite(item: BasicMenuItem) -> Sprite {
    let content = item.get_menu_item_content();
    if content.is_null() { return Sprite::null(); }
    let icon = if let Some(item_content) = content.try_cast::<ItemShopBuyMenuItemContent>() {
        item_content.m_kind_icon_object()
    } else if let Some(weapon_content) = content.try_cast::<WeaponShopBuyMenuItemContent>() {
        weapon_content.m_kind_icon_object()
    } else {
        return Sprite::null();
    };
    let image = icon_image(icon);
    if image.is_null() { Sprite::null() } else { image.get_override_sprite() }
}

#[skyline::hook(offset = (ItemShopBuyMenuItemContent::build_text_method_info().method_ptr as usize) - unity::module_base())]
fn item_buy_text(content: ItemShopBuyMenuItemContent, method: OptionalMethod) {
    let stock = stock_for(content.get_menu_item());
    if stock.is_none() { restore_badge(content.m_kind_icon_object()); }
    call_original!(content, method);
    if let Some(stock) = stock {
        let tint = paint(stock, content.m_name_object(), content.m_stock_value_object(),
            content.m_price_value_object(), content.m_price_g_object());
        IItemShopBuyMenuItemContentMethods::set_text_base_color(content, tint, tint);
        paint_badge(content.m_kind_frame_object(), content.m_kind_icon_object());
    }
}

#[skyline::hook(offset = (WeaponShopBuyMenuItemContent::build_text_method_info().method_ptr as usize) - unity::module_base())]
fn weapon_buy_text(content: WeaponShopBuyMenuItemContent, method: OptionalMethod) {
    let stock = stock_for(content.get_menu_item());
    if stock.is_none() { restore_badge(content.m_kind_icon_object()); }
    call_original!(content, method);
    if let Some(stock) = stock {
        let tint = paint(stock, content.m_name_object(), content.m_stock_value_object(),
            content.m_price_value_object(), content.m_price_g_object());
        IWeaponShopBuyMenuItemContentMethods::set_text_base_color(content, tint, tint);
        paint_badge(content.m_kind_frame_object(), content.m_kind_icon_object());
    }
}

#[skyline::hook(offset = (ItemShopBuyMenuItemContent::update_text_color_method_info().method_ptr as usize) - unity::module_base())]
fn item_buy_color(content: ItemShopBuyMenuItemContent, method: OptionalMethod) {
    call_original!(content, method);
    refresh_name_color(content.get_menu_item(), content.m_name_object());
}

#[skyline::hook(offset = (WeaponShopBuyMenuItemContent::update_text_color_method_info().method_ptr as usize) - unity::module_base())]
fn weapon_buy_color(content: WeaponShopBuyMenuItemContent, method: OptionalMethod) {
    call_original!(content, method);
    refresh_name_color(content.get_menu_item(), content.m_name_object());
}

#[skyline::hook(offset = 0x21d2750)]
fn weapon_closed(root: WeaponShopBuyRoot, method: OptionalMethod) {
    WEAPON_BUY_ROOT.with(|current| {
        if current.get() == Some(root.get_instance_id()) { current.set(None); }
    });
    call_original!(root, method);
}

fn restore_selected_weapon_pose() -> bool {
    let Some(id) = WEAPON_BUY_ROOT.with(|current| current.get()) else { return false; };
    let object = Object_2::find_object_from_instance_id(id);
    if object.is_null() { return false; }
    let Some(root) = object.try_cast::<WeaponShopBuyRoot>() else { return false; };
    if !root.get_game_object().get_active_in_hierarchy() { return false; }
    let item = root.m_unit_item();
    if item.is_null() { return false; }
    // Same two calls and arguments as the tail of the native model-ready callback.
    UnitInfo::update_offense_stand_by_anime(item, true);
    UnitInfo::set_weapon_shop_chara(UnitInfo_Side::left());
    true
}

const WEAPON_PREVIEW_READY: usize = 0x1b2a7d0;
const WEAPON_PREVIEW_CONTEXT: usize = 0x10;

#[skyline::hook(offset = WEAPON_PREVIEW_READY)]
fn weapon_preview_ready(callback: IlInstance, method: OptionalMethod) {
    // Engage 2.0.0's model-ready callback dereferences the object captured
    // at +0x10 before applying the weapon-shop pose. The Switch crash reports
    // show this field is null when that callback runs.
    let receiver = callback.as_ptr().cast::<u8>();
    if receiver.is_null() || unsafe {
        receiver.add(WEAPON_PREVIEW_CONTEXT).cast::<*const u8>().read().is_null()
    } {
        let restored = restore_selected_weapon_pose();
        worker::log("shop_weapon_preview_context_missing", json!({"restored_selected_weapon":restored}));
        return;
    }
    call_original!(callback, method);
}

pub fn install() {
    let stock = shops::catalogue();
    if stock.len() != SELECT.len() || shops::validate_callback_layout(stock).is_err() {
        worker::log("shop_ap_stock_layout_invalid", json!({}));
        return;
    }
    let base = unity::module_base();
    let buy_ready = ItemShopBuyMenu::create_menu_item_method_info().method_ptr as usize == base + 0x204a930
        && WeaponShopBuyMenu::create_menu_item_method_info().method_ptr as usize == base + 0x21cb730
        && ItemShopBuyRoot::on_select_menu_item_method_info().method_ptr as usize == base + 0x204fa00
        && WeaponShopBuyRoot::on_select_menu_item_method_info().method_ptr as usize == base + 0x21d1650
        && WeaponShopBuyRoot::close_method_info().method_ptr as usize == base + 0x21d2750;
    if buy_ready {
        skyline::install_hooks!(item_selected, weapon_selected, weapon_closed, item_buy_rows, weapon_buy_rows, item_buy_text, weapon_buy_text, item_buy_color, weapon_buy_color);
    } else {
        worker::log("shop_ap_buy_hooks_unavailable", json!({}));
    }
    // Check the faulting load pair before installing a hook at the audited offset.
    let loads = unsafe { ((base + WEAPON_PREVIEW_READY + 0x3c) as *const [u32; 3]).read() };
    let preview_ready = loads == [0xf9400a68, 0xf9400280, 0xf9403d13];
    if preview_ready {
        skyline::install_hooks!(weapon_preview_ready);
    } else {
        worker::log("shop_weapon_preview_hook_unavailable", json!({}));
    }
    if TMP_Text::set_text_2_method_info().method_ptr as usize == base + 0x2837690 {
        skyline::install_hooks!(gold_text, gold_text_property);
    } else {
        worker::log("shop_balance_display_hook_unavailable", json!({}));
    }
    READY.store(buy_ready && preview_ready, Ordering::Release);
}

extern "C" fn select<const INDEX: usize>(item: BasicMenuItem, _: OptionalMethod) -> BasicMenuResult {
    let Some(stock) = shops::catalogue().get(INDEX) else { return BasicMenuResult::se_miss(); };
    match open_confirmation(item, stock) {
        Ok(()) => BasicMenuResult::se_decide(),
        Err(error) => refused(&error),
    }
}

fn open_confirmation(item: BasicMenuItem, stock: &Stock) -> Result<(), String> {
    let menu = item.get_menu();
    if buy_shop(menu) != Some(stock.shop) || !menu.get_child().is_null() { return Err("Shop is busy.".into()); }
    let parent: ProcInst = menu.into();
    let (user, run) = context()?;
    reconcile(user, &run)?;
    let mut save = Save { user, binding: &run.binding };
    let gold = save.gold()?;
    let reward = tracker::shop_reward(&run.binding, stock.location.code).ok_or(WAITING)?;
    shops::quote(&run, stock, gold)?;
    let line = ExchangeYesNoDialog_ItemParam::new();
    line.set_name(reward.item.as_str().into());
    line.set_num(1);
    line.set_enabled_num(true);
    line.set_sprite(dialog_sprite(item));
    let items = List_1::<ExchangeYesNoDialog_ItemParam>::new();
    items.add(line);
    let cost = ExchangeYesNoDialog_MoneyParam::new();
    cost.set_num(i32::try_from(stock.price).map_err(|_| "Invalid shop price.")?);
    let yes = BasicDialogItemYes::new_2("Buy".into());
    yes.override_class().override_virtual_method("ACall", unity::method_info!(confirm, 0));
    // The native shop factory uses this same exchange dialog for item and gold.
    let dialog = ExchangeYesNoDialog::create_bind(
        parent, format!("Buy this item for {}?", reward.recipient).as_str(), "Item to Buy", items, ExchangeYesNoDialog_MoneyParam::null(),
        "Cost", List_1::<ExchangeYesNoDialog_ItemParam>::null(), cost, yes,
        BasicDialogItemNo::new_2("Cancel".into()),
    );
    if dialog.is_null() { return Err("Purchase confirmation could not open.".into()); }
    CONFIRMATION.with(|state| state.replace(Some(Confirmation {
        dialog: dialog.as_instance().as_ptr() as usize,
        binding: run.binding.id(),
        code: stock.location.code,
        reward,
    })));
    Ok(())
}

extern "C" fn confirm(item: BasicDialogItemYes, _: OptionalMethod) -> BasicMenuResult {
    let menu = item.get_menu();
    if menu.is_null() { return BasicMenuResult::se_miss(); }
    let dialog = menu.as_instance().as_ptr() as usize;
    let parent = menu.get_super().try_cast::<BasicMenu>();
    let mut attempted = None;
    let result = (|| -> Result<Purchase, String> {
        let intent = CONFIRMATION.with(|state| state.borrow_mut().take()).ok_or("Open purchase confirmation again.")?;
        let stock = shops::catalogue().iter().find(|row| row.location.code == intent.code)
            .ok_or("Unknown AP stock.")?;
        if intent.dialog != dialog || parent.and_then(buy_shop) != Some(stock.shop) {
            return Err("Open purchase confirmation again.".into());
        }
        let (user, run) = context()?;
        if run.binding.id() != intent.binding { return Err("AP campaign changed. Reopen the shop.".into()); }
        let current = tracker::shop_reward(&run.binding, stock.location.code).ok_or(WAITING)?;
        if current != intent.reward { return Err("Shop details changed. Reopen the confirmation.".into()); }
        reconcile(user, &run)?;
        attempted = Some((run.binding.id(), stock.location.code));
        shops::purchase(&run, stock, &mut Save { user, binding: &run.binding }).map_err(str::to_owned)
    })();
    match result {
        Ok(Purchase::Bought(debit)) => {
            worker::log("shop_ap_purchase_committed", json!({"debit":debit,"remaining":debit.after}));
            ui::notice(&format!("AP stock purchased. {} G remaining.", debit.after));
            refresh_visible_gold();
            if let Some(parent) = parent { parent.rebuild_instant(true); }
            BasicMenuResult::close_decide()
        }
        Ok(Purchase::SoldOut) => {
            ui::notice("This AP stock is sold out.");
            if let Some(parent) = parent { parent.rebuild_instant(true); }
            BasicMenuResult::close_decide()
        }
        Err(error) => {
            // An acknowledgement can fail after the durable debit or check.
            // Resolve that marker before deciding whether a reload is needed.
            if error == shops::RECOVERY {
                if let Some((binding, code)) = attempted {
                    if let Ok((user, run)) = context() {
                        if run.binding.id() == binding && reconcile(user, &run).is_ok() {
                            let save = Save { user, binding: &run.binding };
                            if save.read_account(&run).is_ok_and(|account| !account.has_pending()) {
                                let committed = run.shop_purchases.contains_key(&code);
                                let message = if committed {
                                    format!("Purchase recovered. {} G remaining. Close this dialog; the check is sold out.", user.get_gold())
                                } else {
                                    format!("Purchase canceled and refunded. {} G remaining. Close this dialog before trying again.", user.get_gold())
                                };
                                if let Some(parent) = parent { parent.rebuild_instant(true); }
                                refresh_visible_gold();
                                if let Some(dialog) = menu.try_cast::<BasicDialog>() { dialog.set_text(message.as_str()); }
                                worker::log("shop_purchase_recovered", json!({"code":code,"committed":committed,"gold":user.get_gold()}));
                                return BasicMenuResult::se_miss();
                            }
                        }
                    }
                }
            }
            if let Some(dialog) = menu.try_cast::<BasicDialog>() { dialog.set_text(error.as_str()); }
            refused(&error)
        }
    }
}
