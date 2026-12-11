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
use unity::{Array, Cast, FromIlInstance, Il2CppString, SystemObject};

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

// Engage 2.0.0's shop builder calls the IL2CPP write barrier after both
// reference stores. unity-nx's array and field setters only write the pointer.
unsafe fn write_barrier(slot: *const (), value: *mut ()) {
    let barrier: unsafe extern "C" fn(*const (), *mut ()) =
        unsafe { std::mem::transmute(unity::module_base() + 0x491fb0) };
    unsafe { barrier(slot, value) };
}

fn set_row(rows: Array<ShopContent>, index: usize, row: ShopContent) {
    rows.set(index, row);
    // The bounds-checked store above wrote this exact array slot.
    unsafe { write_barrier(rows.items().add(index).cast(), row.as_instance().as_ptr()) };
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
    // Rust heap storage is invisible to IL2CPP. Stage only static IDs and counts.
    let mut additions: Vec<(&'static str, i32)> = Vec::with_capacity(STONES.len());
    for stone in &STONES {
        // An authored or modded shop entry keeps ownership of its stock.
        if existing.iter().any(|iid| iid == stone.iid) {
            continue;
        }
        let iid: Il2CppString = stone.iid.into();
        if iid.is_null() {
            return original;
        }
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
        additions.push((stone.iid, count));
    }
    if additions.is_empty() {
        return original;
    }

    let base = original.len();
    let Some(rows) = Array::<ShopContent>::of_len(base + additions.len()) else {
        return original;
    };
    for (index, row) in original.iter().enumerate() {
        set_row(rows, index, row);
    }
    for (offset, (id, count)) in additions.into_iter().enumerate() {
        let Some(row) = ShopContent::instantiate() else {
            return original;
        };
        row.ctor();
        // Root the row before allocating its managed string or the next row.
        set_row(rows, base + offset, row);
        let iid = Il2CppString::new(id);
        if iid.is_null() {
            return original;
        }
        row.set_m_iid(iid);
        // ShopContent.m_Iid is the reference at +0x10 in the 2.0.0 binding.
        unsafe {
            write_barrier(
                row.as_instance().as_ptr().byte_add(0x10),
                iid.as_instance().as_ptr(),
            )
        };
        row.set_m_stock_num(count);
        row.set_m_new_arrival(false);
    }
    rows
}
