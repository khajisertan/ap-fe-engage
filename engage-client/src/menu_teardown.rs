//! Close nested menus through their existing native disposal handlers.
use engage::app::{
    basicmenu::{BasicMenu, IBasicMenu, IBasicMenuMethods},
    procinst::{IProcInstMethods, ProcInst},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Mutex,
};
use unity::{Cast, OptionalMethod, SystemObject};

static ORIGINAL: Mutex<BTreeMap<usize, (usize, usize)>> = Mutex::new(BTreeMap::new());
static LIFECYCLE: Mutex<BTreeMap<(usize, &'static str), (usize, usize)>> =
    Mutex::new(BTreeMap::new());
static CANCEL: Mutex<BTreeSet<usize>> = Mutex::new(BTreeSet::new());
extern "C" fn custom(
    this: BasicMenu,
    _: OptionalMethod,
) -> engage::app::basicmenu::BasicMenu_Result {
    let key = this.as_instance().as_ptr() as usize;
    if CANCEL.lock().unwrap().remove(&key) {
        let result = this.b_call();
        log(
            "native_cancel_result",
            vec![
                this.get_class().raw().get_name(),
                format!("result={}", result.value),
            ],
        );
        return result;
    }
    let handler = LIFECYCLE
        .lock()
        .unwrap()
        .get(&(key, "CustomCall"))
        .copied();
    let Some(handler) = handler else {
        log("menu_original_callback_missing", vec![this.get_class().raw().get_name()]);
        return engage::BasicMenuResult::se_miss().0;
    };
    let original: extern "C" fn(
        BasicMenu,
        *const unity::MethodInfo,
    ) -> engage::app::basicmenu::BasicMenu_Result = unsafe { core::mem::transmute(handler.0) };
    original(this, handler.1 as *const _)
}
fn status(event: &str, menu: BasicMenu) {
    use engage::app::bitfield32::{BitField32, IBitField32};
    let field = menu.m_status();
    let bits = if field.is_null() {
        -1
    } else {
        unsafe { field.cast::<BitField32>() }.m_value()
    };
    log(
        event,
        vec![
            menu.get_class().raw().get_name(),
            format!("status={bits:#x}"),
        ],
    );
}
fn lifecycle(this: BasicMenu, name: &'static str) {
    let key = this.as_instance().as_ptr() as usize;
    let handler = LIFECYCLE.lock().unwrap().get(&(key, name)).copied();
    status(&format!("{name}_before"), this);
    if let Some((pointer, method)) = handler {
        let original: extern "C" fn(BasicMenu, *const unity::MethodInfo) =
            unsafe { core::mem::transmute(pointer) };
        original(this, method as *const _);
    }
    status(&format!("{name}_after"), this);
}
extern "C" fn resumed(this: BasicMenu, _: OptionalMethod) {
    lifecycle(this, "OnResume");
}
extern "C" fn closed(this: BasicMenu, _: OptionalMethod) {
    lifecycle(this, "OnClose");
}
fn log(event: &str, classes: Vec<String>) {
    if !crate::diagnostic_trace::enabled() { return; }
    let body =
        serde_json::json!({"version":env!("CARGO_PKG_VERSION"),"event":event,"classes":classes})
            .to_string()
            + "\n";
    let _ = crate::diagnostic_trace::append("menu-teardown.jsonl", body.as_bytes());
}
fn root(name: &str) -> bool {
    matches!(name, "HubSequence" | "MainSequence")
}

pub fn arm(first: BasicMenu) -> bool {
    arm_chain(first, None)
}

pub fn arm_until(first: BasicMenu, boundary: ProcInst) -> bool {
    arm_chain(first, Some(boundary.as_instance().as_ptr() as usize))
}

fn arm_chain(first: BasicMenu, boundary: Option<usize>) -> bool {
    let mut proc = unsafe { first.cast::<ProcInst>() };
    let mut menus = Vec::new();
    let mut names = Vec::new();
    let mut seen = BTreeSet::new();
    let mut reached_root = false;
    for _ in 0..24 {
        if proc.is_null() {
            reached_root = boundary.is_none();
            break;
        }
        let key = proc.as_instance().as_ptr() as usize;
        if !seen.insert(key) {
            return false;
        }
        let name = proc.get_class().raw().get_name();
        if boundary.map_or_else(|| root(&name), |stop| key == stop) {
            reached_root = true;
            break;
        }
        names.push(name.clone());
        // Sequence wrappers finish unloading/restoring their parent after the
        // child menu disappears. Observe their disposal as well, rather than
        // requesting an ancestor close before that restoration has completed.
        let Some(entry) = proc.get_class().raw().get_virtual_method("OnDispose") else {
            return false;
        };
        if entry.method_ptr as usize == disposed as usize {
            log("menu_stale_disposal_callback", vec![name]);
            return false;
        }
        menus.push((proc, *entry));
        proc = proc.get_super();
    }
    if menus.is_empty() || !reached_root {
        return false;
    }
    let Ok(mut saved) = ORIGINAL.try_lock() else {
        return false;
    };
    if menus
        .iter()
        .any(|(menu, _)| saved.contains_key(&(menu.as_instance().as_ptr() as usize)))
    {
        return false;
    }
    for (menu, entry) in menus {
        let key = menu.as_instance().as_ptr() as usize;
        saved.insert(
            key,
            (
                entry.method_ptr as usize,
                entry.method_info as *const _ as usize,
            ),
        );
        menu.override_class()
            .override_virtual_method("OnDispose", unity::method_info!(disposed, 0));
        if let Some(basic) = menu.try_cast::<BasicMenu>() {
            for (name, replacement) in [
                ("OnResume", unity::method_info!(resumed, 0)),
                ("OnClose", unity::method_info!(closed, 0)),
                ("CustomCall", unity::method_info!(custom, 0)),
            ] {
                if let Some(entry) = basic.get_class().raw().get_virtual_method(name) {
                    LIFECYCLE.lock().unwrap().insert(
                        (key, name),
                        (
                            entry.method_ptr as usize,
                            entry.method_info as *const _ as usize,
                        ),
                    );
                    basic
                        .override_class()
                        .override_virtual_method(name, replacement);
                }
            }
            status("menu_armed_status", basic);
        }
    }
    log(if boundary.is_some() { "retreat_menu_chain_armed" } else { "launch_menu_chain_armed" }, names);
    true
}

extern "C" fn disposed(this: ProcInst, _: OptionalMethod) {
    let parent = this.get_super();
    log("process_disposing", vec![this.get_class().raw().get_name()]);
    let handler = ORIGINAL
        .try_lock()
        .ok()
        .and_then(|mut m| m.remove(&(this.as_instance().as_ptr() as usize)));
    if let Some((pointer, method)) = handler {
        let original: extern "C" fn(ProcInst, *const unity::MethodInfo) =
            unsafe { core::mem::transmute(pointer) };
        original(this, method as *const _);
    }
    let key = this.as_instance().as_ptr() as usize;
    CANCEL.lock().unwrap().remove(&key);
    LIFECYCLE
        .lock()
        .unwrap()
        .retain(|(object, _), _| *object != key);
    // Cobalt may reopen the parent during its handler. Request its normal close
    // afterward; never delete processes or jump out of an active child menu.
    if !parent.is_null() && ORIGINAL.lock().unwrap().contains_key(&(parent.as_instance().as_ptr() as usize)) {
        let name = parent.get_class().raw().get_name();
        if let Some(menu) = parent.try_cast::<BasicMenu>() {
            log("parent_menu_close_requested", vec![name]);
            status("close_request_before", menu);
            if menu.get_class().raw().get_name() == "SubSystemMenu" {
                CANCEL
                    .lock()
                    .unwrap()
                    .insert(menu.as_instance().as_ptr() as usize);
                log("native_cancel_queued", Vec::new());
            } else {
                menu.close();
            }
            status("close_request_after", menu);
        } else {
            log("awaiting_parent_process_disposal", vec![name]);
        }
        return;
    }
    log("menu_cascade_complete", Vec::new());
}
