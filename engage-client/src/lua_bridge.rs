//! Function delegates must carry a DynValue return signature and invoker.
use engage::app::eventscript::{EventScript, EventScript_FunctionArgs, IEventScriptMethods};
use engage::moon_sharp::interpreter::dynvalue::DynValue;
use unity::{Array, Class, FromIlInstance, IlInstance, IntPtr, OptionalMethod};
use crate::lua_bridge_policy::{RegistrationState, UNAVAILABLE};
static STATE: RegistrationState = RegistrationState::new();
static REGISTERED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn registered() {
    REGISTERED.store(STATE.available(), std::sync::atomic::Ordering::Release);
}

pub fn require_registration() -> Result<(), String> {
    ensure_ready()?;
    if REGISTERED.load(std::sync::atomic::Ordering::Acquire) { Ok(()) }
    else { Err("AP Lua callbacks have not registered. Check the installed campaign files and restart.".into()) }
}

pub(crate) fn unavailable(reason: &str) {
    STATE.fail();
    println!("[Engage AP] Script adapter unavailable: {reason}");
    
    engage_ap_runtime::campaign::delivery_blocked(UNAVAILABLE);
}

fn classes() -> Result<(Class, Class), &'static str> {
    let system = Class::try_lookup("App", "ScriptSystem").map_err(|_| "ScriptSystem class missing")?;
    let delegate = Class::try_lookup("App", "EventScript.FunctionArgs").map_err(|_| "FunctionArgs class missing")?;
    if system.raw().get_method_from_name("TimeGetDelta", 1).is_none() {
        return Err("DynValue function donor missing");
    }
    Ok((system, delegate))
}

pub fn ensure_ready() -> Result<(), String> {
    if let Some(error) = crate::runtime_patches::failure() { return Err(error.into()); }
    if !STATE.available() { return Err(UNAVAILABLE.into()); }
    if let Err(reason) = classes() {
        unavailable(reason);
        return Err(UNAVAILABLE.into());
    }
    Ok(())
}

pub fn available() -> bool { STATE.available() && crate::runtime_patches::failure().is_none() }

pub fn before_transition(bound_save: bool, destination: i32) -> bool {
    if bound_save && !crate::routing_policy::recovery_destination(destination) {
        if let Some(error) = crate::runtime_patches::failure() {
            engage_ap_runtime::campaign::delivery_blocked(error);
            return false;
        }
    }
    if STATE.allows_transition(bound_save, destination) { return true; }
    
    engage_ap_runtime::campaign::delivery_blocked(UNAVAILABLE);
    false
}
#[unity::class(namespace = "App", name = "EventScript.FunctionArgs")]
pub struct FunctionDelegate {
    #[rename(name = "method_ptr")]
    pub method_ptr: IntPtr,
    #[rename(name = "m_target")]
    pub m_target: IlInstance,
    #[rename(name = "method")]
    pub method: IntPtr,
}
fn verify_callback(script: EventScript, name: &str) {
    use engage::moon_sharp::interpreter::{dynvalue::IDynValueMethods, script::IScript, table::ITableMethods};
    use unity::Cast;
    let globals = script.m_global_table();
    let callable = !globals.is_null() && {
        let value = globals.get(name);
        !value.is_null() && matches!(value.get_type().value, 5 | 10)
    };
    if !callable { unavailable(&format!("missing registered script callback {name}")); }
}

pub fn register_action(script: EventScript, name: &str, callback: extern "C" fn(Array<DynValue>, OptionalMethod)) {
    use engage::EventScriptExt;
    if !STATE.available() { return; }
    script.register_action(name, callback);
    verify_callback(script, name);
}

pub fn register(
    script: EventScript,
    name: &str,
    callback: extern "C" fn(Array<DynValue>, OptionalMethod) -> DynValue,
) {
    if !STATE.available() { return; }
    let (system, delegate_class) = match classes() {
        Ok(classes) => classes,
        Err(reason) => { unavailable(reason); return; }
    };
    let Some(donor) = system.raw().get_method_from_name("TimeGetDelta", 1) else {
        unavailable("DynValue function donor disappeared");
        return;
    };
    let Some(delegate) = FunctionDelegate::instantiate_with_class(delegate_class) else {
        unavailable("Function delegate allocation failed");
        return;
    };
    let mut method = *donor;
    method.method_ptr = callback as *mut u8;
    let method = Box::leak(Box::new(method));
    delegate.set_method_ptr(IntPtr(callback as *mut ()));
    delegate.set_m_target(IlInstance::null());
    delegate.set_method(IntPtr(method as *mut _ as *mut ()));
    script.regist_function(
        EventScript_FunctionArgs::from_il_instance(delegate.into()),
        name,
    );
    verify_callback(script, name);
}
