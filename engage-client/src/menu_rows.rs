//! Bind native row callbacks before BasicMenu assigns parents and builds attributes.
use engage::app::{
    basicmenu::BasicMenu, basicmenuitem::BasicMenuItem, hubmenu::HubMenu,
    mapsystemmenu::MapSystemMenu, mapunitcommandmenu::MapUnitCommandMenu,
    sortietopmenu::SortieTopMenu,
};
use engage::system::collections::generic::list_1::{IList_1Methods, List_1};
use std::sync::OnceLock;
use unity::{Cast, Class, ClassIdentity, MethodInfo};

pub(crate) fn prepare(menu: BasicMenu, items: List_1<BasicMenuItem>) {
    if menu.is_null() || items.is_null() {
        return;
    }
    let bind: fn(BasicMenuItem) = if menu.is_instance_of::<MapUnitCommandMenu>() {
        #[cfg(not(feature = "engagelink-preview-fixture"))]
        crate::engagelink_preview::prepare_partner_commands(menu, items);
        crate::guest_runtime::bind_commands
    } else if menu.is_instance_of::<MapSystemMenu>() {
        crate::guest_save_guard::bind_suspend
    } else if menu.is_instance_of::<HubMenu>() {
        crate::guest_save_guard::bind_save
    } else if menu.is_instance_of::<SortieTopMenu>() {
        crate::mission_exit::bind_retreat
    } else {
        return;
    };
    for i in 0..items.get_count() {
        let row = items.get_item(i);
        if !row.is_null() {
            bind(row);
        }
    }
}

// Unity keeps cloned classes for the lifetime of the process. Share one clone
// per concrete stock type, never a menu or help component or the result of a policy check.
// Use the SDK method's own slot to disambiguate inherited help methods.
// Each callback delegates through the concrete SDK base call. Calling the
// virtual interface here would dispatch back into the override.
pub(crate) fn bind<T: ClassIdentity, const N: usize>(
    row: impl Cast,
    cache: &'static OnceLock<Class>,
    callbacks: impl FnOnce() -> [(&'static MethodInfo, &'static MethodInfo); N],
) {
    let native = T::class();
    if row.get_class() != native {
        return;
    }
    let class = cache.get_or_init(|| {
        let class = native.clone_for_override();
        let table = class.raw_mut().get_vtable_mut();
        for (original, replacement) in callbacks() {
            let entry = &mut table[original.slot as usize];
            entry.method_ptr = replacement.method_ptr;
            entry.method_info = replacement;
        }
        class
    });
    row.rebind_class(*class);
}
