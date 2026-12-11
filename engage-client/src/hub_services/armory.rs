use crate::dragonstone_stock::{self, Stock, STONES};
use engage::app::{
    dlcmanager::{DLCManager, DLCManager_Content},
    gameuserdata::{GameUserData, IGameUserDataMethods},
    gamevariable::{GameVariable, IGameVariableMethods},
    itemdata::ItemData,
    shopcontent::{IShopContent, IShopContentMethods, ShopContent},
    singletonclass_1::ISingletonClass_1Methods,
    structdata_1::{IStructData_1Methods, StructData_1},
    weaponshopdata::WeaponShopData,
};
use engage_ap_runtime::general_network;
use unity::{Array, Cast, FromIlInstance, Il2CppString};

struct Save(GameVariable);

impl Stock for Save {
    fn read(&self, key: &str) -> Option<i32> {
        self.0.is_exist(key).then(|| self.0.get_number(key))
    }

    fn write(&mut self, key: &str, value: i32) -> bool {
        if self.0.is_exist(key) {
            self.0.set_number(key, value);
        } else {
            self.0.entry(key, value);
        }
        self.read(key) == Some(value)
    }
}

pub(super) fn extend(original: Array<ShopContent>) -> Array<ShopContent> {
    let Ok(Some(run)) = general_network::snapshot() else {
        return original;
    };
    if !dragonstone_stock::available(
        run.binding.contract.fell_xenologue(),
        DLCManager::has_content(DLCManager_Content::e0()),
    ) {
        return original;
    }
    let user = GameUserData::get_instance();
    if user.is_null() {
        return original;
    }
    let mut save = Save(user.get_variable());
    if save.0.is_null() {
        return original;
    }
    let clears = run.distinct_story_clears();
    let existing: Vec<_> = original
        .iter()
        .filter(|row| !row.is_null() && !row.m_iid().is_null())
        .map(|row| row.m_iid().to_string())
        .collect();
    let mut rows: Vec<_> = original.iter().collect();
    for stone in &STONES {
        // An authored or modded shop entry keeps ownership of its stock.
        if existing.iter().any(|iid| iid == stone.iid) {
            continue;
        }
        let iid: Il2CppString = stone.iid.into();
        if StructData_1::<ItemData>::try_get(iid).is_null() {
            continue;
        }
        let key = WeaponShopData::get_stock_key_impl(iid);
        if key.is_null() {
            continue;
        }
        let Some(count) = stone.quantity(&mut save, &key.to_string(), clears) else {
            continue;
        };
        if count == 0 || WeaponShopData::get_stock_num(iid) != count {
            continue;
        }
        let Some(row) = ShopContent::instantiate() else {
            continue;
        };
        row.ctor();
        row.set_m_iid(iid);
        row.set_m_stock_num(count);
        row.set_m_new_arrival(false);
        rows.push(row);
    }
    if rows.len() == original.len() {
        return original;
    }
    Array::from_slice(&rows).unwrap_or(original)
}
