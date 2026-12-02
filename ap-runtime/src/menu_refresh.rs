//! Instance-scoped menu callback: refresh AP rows even when another row is selected.
use engage::app::basicmenu::{BasicMenu, BasicMenu_Result};
use std::{collections::{BTreeMap,BTreeSet}, sync::Mutex};
static CREATION:Mutex<BTreeSet<usize>>=Mutex::new(BTreeSet::new());
use unity::{Cast, OptionalMethod, SystemObject};
static ORIGINAL: Mutex<BTreeMap<usize, [(usize, usize); 2]>> = Mutex::new(BTreeMap::new());
extern "C" fn tick(this: BasicMenu, _: OptionalMethod) -> BasicMenu_Result {
    #[cfg(feature="campaign")]
    if !CREATION.lock().unwrap().contains(&(this.as_instance().as_ptr() as usize)){crate::campaign::game_tick();}
    crate::connection_menu::refresh_rows(this);
    let key = this.as_instance().as_ptr() as usize;
    let entry = ORIGINAL.lock().unwrap().get(&key).copied();
    if let Some(entry) = entry {
        let original: extern "C" fn(BasicMenu, *const unity::MethodInfo) -> BasicMenu_Result =
            unsafe { core::mem::transmute(entry[0].0) };
        original(this, entry[0].1 as *const _)
    } else {
        BasicMenu_Result { value: 0 }
    }
}
extern "C" fn disposed(this: BasicMenu, _: OptionalMethod) {
    #[cfg(feature="ap-start")]
    crate::connection_menu::forget_setup(this);
    let key = this.as_instance().as_ptr() as usize;
    let entry = ORIGINAL.lock().unwrap().get(&key).copied();
    if let Some(entry) = entry {
        let original: extern "C" fn(BasicMenu, *const unity::MethodInfo) =
            unsafe { core::mem::transmute(entry[1].0) };
        original(this, entry[1].1 as *const _);
    }
    ORIGINAL.lock().unwrap().remove(&key);
    CREATION.lock().unwrap().remove(&key);
}
pub fn arm(menu: BasicMenu) {
    if menu.is_null() {
        return;
    }
    let key = menu.as_instance().as_ptr() as usize;
    if ORIGINAL.lock().unwrap().contains_key(&key) {
        return;
    }
    let class = menu.get_class();
    let Some(tick_entry) = class.raw().get_virtual_method("CustomCall") else {
        return;
    };
    let Some(dispose_entry) = class.raw().get_virtual_method("OnDispose") else {
        return;
    };
    let saved = [
        (
            tick_entry.method_ptr as usize,
            tick_entry.method_info as *const _ as usize,
        ),
        (
            dispose_entry.method_ptr as usize,
            dispose_entry.method_info as *const _ as usize,
        ),
    ];
    ORIGINAL.lock().unwrap().insert(key, saved);
    menu.override_class()
        .override_virtual_method("CustomCall", unity::method_info!(tick, 0));
    menu.override_class()
        .override_virtual_method("OnDispose", unity::method_info!(disposed, 0));
    crate::worker::log("connection_menu_refresh_armed", serde_json::json!({}));
}

#[cfg(feature = "ap-start")]
pub fn arm_creation(menu:BasicMenu){
    if menu.is_null(){return;}
    CREATION.lock().unwrap().insert(menu.as_instance().as_ptr() as usize);
    arm(menu);
}
