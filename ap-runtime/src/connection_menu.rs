use crate::{
    connection,
    worker::{self, Config},
};
use engage::app::{
    basicmenu::{BasicMenu, IBasicMenuMethods},
    basicmenuitem::IBasicMenuItemMethods,
    procinst::ProcInst,
    softwarekeyboard::{SoftwareKeyboard, SoftwareKeyboard_Preset},
};
use engage::root::configbasicmenuitem::{
    ConfigBasicMenuItem, IConfigBasicMenuItem, IConfigBasicMenuItemMethods,
};
use engage::system::{action_1::Action_1, object::Object};
use engage::{BasicMenuResult, ConfigBasicMenuItemCommandMethods, ConfigBasicMenuItemExt};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex, OnceLock,
};
use unity::{Cast, FromIlInstance, Il2CppString, IlInstance, IntPtr, OptionalMethod, SystemObject};

#[cfg(feature="ap-start")]
type SetupPoll=extern "C" fn(BasicMenu,OptionalMethod)->BasicMenuResult;
#[cfg(feature="ap-start")]
static SETUP_POLL:Mutex<Option<(usize,SetupPoll)>>=Mutex::new(None);
#[cfg(feature="ap-start")]
pub(crate) fn forget_setup(menu:BasicMenu){
    let mut poll=SETUP_POLL.lock().unwrap();
    if poll.as_ref().is_some_and(|(id,_)|*id==menu.as_instance().as_ptr() as usize){*poll=None;}
}
#[cfg(feature="ap-start")]
fn poll_setup(menu:BasicMenu)->BasicMenuResult{
    let poll=*SETUP_POLL.lock().unwrap();
    if let Some((id,callback))=poll{if id==menu.as_instance().as_ptr() as usize{return callback(menu,None);}}
    BasicMenuResult::new()
}

static INITIALIZED: AtomicBool = AtomicBool::new(false);
static SETTINGS: OnceLock<Mutex<Config>> = OnceLock::new();
fn settings() -> &'static Mutex<Config> {
    SETTINGS.get_or_init(|| {
        let path = format!("{}/menu-settings.json", worker::directory());
        let config = crate::preferences::load(std::path::Path::new(&path))
            .ok()
            .map(|p| Config {
                enabled: false,
                server: p.server,
                slot: p.slot,
                password: p.password,
                trusted_ca_der: p.trusted_ca_der,
            });
        let mut config = config.unwrap_or(Config {
            enabled: false,
            server: "ws://127.0.0.1:38283/".into(),
            slot: "SwitchDiagnostic".into(),
            password: None,
            trusted_ca_der: None,
        });
        config.enabled = false;
        Mutex::new(config)
    })
}
fn save_settings() -> bool {
    let mut config = settings().lock().unwrap().clone();
    config.enabled = false;
    let root = worker::directory();
    let result = (|| -> std::io::Result<()> {
        std::fs::create_dir_all(&root)?;
        crate::preferences::save(
            std::path::Path::new(&format!("{root}/menu-settings.json")),
            &crate::preferences::Preferences {
                server: config.server,
                slot: config.slot,
                password: config.password,
                trusted_ca_der: config.trusted_ca_der,
            },
        )
    })();
    if let Err(error) = result {
        worker::log(
            "connection_preferences_failed",
            serde_json::json!({"kind":format!("{:?}",error.kind()),"raw_errno":error.raw_os_error()}),
        );
        connection::set_status("Settings not saved; current session still usable");
        false
    } else {
        worker::log("connection_preferences_saved", serde_json::json!({}));
        true
    }
}

extern "C" fn edited<const N: u8>(text: Il2CppString, _: OptionalMethod) {
    if text.is_null() {
        return;
    }
    worker::log("connection_field_submitted", serde_json::json!({"field":N}));
    let value = text.to_string();
    // SoftwareKeyboard invokes its callback on close, including empty cancellation
    // results. Server/slot cannot be empty: preserve their previous value.
    if value.is_empty() {
        connection::set_status("No change; use Clear password to remove a password");
        worker::log(
            "connection_field_empty_ignored",
            serde_json::json!({"field":N}),
        );
        return;
    }
    let mut config = settings().lock().unwrap();
    match N {
        0 => config.server = value,
        1 => config.slot = value,
        _ => config.password = if value.is_empty() { None } else { Some(value) },
    }
    drop(config);
    if save_settings() {
        connection::set_status("Settings updated; choose Connect");
    }
}
fn edit<const N: u8>(item: ConfigBasicMenuItem) -> bool {
    if connection::active() {
        return false;
    }
    let parent = item.get_menu().try_cast::<ProcInst>();
    let Some(parent) = parent else {
        return false;
    };
    let config = settings().lock().unwrap();
    // Password is never prefilled or included in help/status/logs.
    let (value, title, limit) = match N {
        0 => (config.server.clone(), "AP host (hostname:port)", 256),
        1 => (config.slot.clone(), "AP slot name", 128),
        _ => (String::new(), "AP room password", 128),
    };
    drop(config);
    let method = unity::method_info_for_fn(edited::<N> as *mut u8, 1);
    let callback = Action_1::<Il2CppString>::new(
        Object::from_il_instance(IlInstance::null()),
        IntPtr(method as *const _ as *mut ()),
    );
    worker::log("connection_keyboard_opened", serde_json::json!({"field":N}));
    SoftwareKeyboard::create_bind(
        parent,
        limit,
        value.as_str(),
        title,
        "",
        SoftwareKeyboard_Preset::default(),
        callback,
    );
    true
}

struct Entry<const N: u8>;
impl<const N: u8> ConfigBasicMenuItemCommandMethods for Entry<N> {
    fn init_content(_: ConfigBasicMenuItem) {}
    extern "C" fn on_select(this: ConfigBasicMenuItem, _: OptionalMethod) {
        let method = ConfigBasicMenuItem::on_select_method_info();
        let original: extern "C" fn(ConfigBasicMenuItem, *const unity::MethodInfo) =
            unsafe { core::mem::transmute(method.method_ptr) };
        original(this, method as *const _);
        crate::menu_refresh::arm(this.get_menu());
        this.set_m_is_arrow(false);
    }
    extern "C" fn on_deselect(this: ConfigBasicMenuItem, _: OptionalMethod) {
        let method = ConfigBasicMenuItem::on_deselect_method_info();
        let original: extern "C" fn(ConfigBasicMenuItem, *const unity::MethodInfo) =
            unsafe { core::mem::transmute(method.method_ptr) };
        original(this, method as *const _);
        this.set_m_is_arrow(false);
    }
    extern "C" fn custom_call(this: ConfigBasicMenuItem, _: OptionalMethod) -> BasicMenuResult {
        // Config rows own the active input callback. Poll only the registered
        // creation instance, before its field/button action, so readiness does
        // not depend on a separate menu-level CustomCall being dispatched.
        #[cfg(feature="ap-start")]
        {let result=poll_setup(this.get_menu());if result.bits()!=0{return result;}}
        // Also refresh async connection state while the player is on this row.
        Self::set_command_text(this, None);
        Self::set_help_text(this, None);
        this.update_text();
        if !engage::app::pad::Pad::is_trigger(engage::nn::hid::npadbutton::NpadButton::a()) {
            return BasicMenuResult::new();
        }
        let accepted = match N {
            0 | 11 => edit::<0>(this),
            1 => edit::<1>(this),
            2 => edit::<2>(this),
            3 => connection::connect(settings().lock().unwrap().clone()),
            9 => {if connection::active(){connection::disconnect();true}else{connection::connect(settings().lock().unwrap().clone())}},
            4 => {
                connection::disconnect();
                true
            }
            6 => {
                if connection::active() {
                    false
                } else {
                    settings().lock().unwrap().password = None;
                    if !save_settings() { return BasicMenuResult::se_miss(); }
                    connection::set_status("Saved password cleared");
                    worker::log("connection_password_cleared", serde_json::json!({}));
                    true
                }
            }
            _ => true,
        };
        if accepted {
            BasicMenuResult::se_decide()
        } else {
            BasicMenuResult::se_miss()
        }
    }
    extern "C" fn set_command_text(this: ConfigBasicMenuItem, _: OptionalMethod) {
        let config = settings().lock().unwrap();
        let value = match N {
            0 => config.server.clone(),
            11 => config.server.clone(),
            1 => config.slot.clone(),
            2 => if config.password.is_some() {
                "Saved"
            } else {
                "Not set"
            }
            .into(),
            3 => if connection::active() {
                "Running"
            } else {
                "Connect"
            }
            .into(),
            9 => if connection::active(){"Cancel"}else{"Connect"}.into(),
            4 => "Disconnect".into(),
            6 => "Clear".into(),
            #[cfg(feature="campaign")]
            7 => crate::campaign::items_text(),
            #[cfg(feature="campaign")]
            8 => crate::campaign::latest_text(),
            _ => connection::status(),
        };
        this.set_m_command_text(value.as_str().into());
    }
    extern "C" fn set_help_text(this: ConfigBasicMenuItem, _: OptionalMethod) {
        #[cfg(feature="campaign")]
        if N==8 { this.set_m_help_text(crate::campaign::history_text().as_str().into()); return; }
        #[cfg(feature="campaign")]
        if N==7 { this.set_m_help_text("Received from AP / applied to this save. Queued items wait for a bound save and idle Somniel settings menu.".into()); return; }
        if N==2 {this.set_m_help_text("Optional room password. Saved as plain text on the SD card.".into());return;}
        this.set_m_help_text(connection::status().as_str().into());
    }
}
extern "C" fn entry<const N: u8>() -> ConfigBasicMenuItem {
    let label = [
        "AP: Server",
        "AP: Slot",
        "AP: Password",
        "AP: Connect",
        "AP: Disconnect",
        "AP: Status",
        "AP: Clear password",
        "AP: Items",
        "AP: Recent event",
    ][N as usize];
    ConfigBasicMenuItem::new_command::<Entry<N>>(label)
}
pub fn initialize() {
    if INITIALIZED.swap(true, Ordering::AcqRel) {
        return;
    }
    let _ = settings();
    connection::set_status("Disconnected; configure server/slot then Connect");
    cobapi::install_game_setting(entry::<0>);
    cobapi::install_game_setting(entry::<1>);
    cobapi::install_game_setting(entry::<2>);
    cobapi::install_game_setting(entry::<3>);
    cobapi::install_game_setting(entry::<4>);
    cobapi::install_game_setting(entry::<5>);
    cobapi::install_game_setting(entry::<6>);
    #[cfg(feature="campaign")]
    { cobapi::install_game_setting(entry::<7>); cobapi::install_game_setting(entry::<8>); }
    worker::log("connection_menu_ready", serde_json::json!({}));
}

pub fn refresh_rows(menu: BasicMenu) {
    let count = menu.get_menu_item_num().clamp(0, 128);
    for index in 0..count {
        let item = menu.get_menu_item(index);
        if item.is_null() {
            continue;
        }
        let Some(item) = item.try_cast::<ConfigBasicMenuItem>() else {
            continue;
        };
        let title = item.m_title_text();
        if title.is_null() {
            continue;
        }
        let n = match title.to_string().as_str() {
            "AP: Server" => 0,
            "Host" => 11,
            "AP: Slot" | "Slot" => 1,
            "AP: Password" | "Password" => 2,
            "AP: Connect" => 3,
            "Connect" => 9,
            "AP: Disconnect" => 4,
            "AP: Status" => 5,
            "AP: Clear password" | "Clear password" => 6,
            #[cfg(feature="campaign")]
            "AP: Items" => 7,
            #[cfg(feature="campaign")]
            "AP: Recent event" => 8,
            _ => continue,
        };
        let old = item.m_command_text();
        let old = if old.is_null() {
            String::new()
        } else {
            old.to_string()
        };
        match n {
            0 => Entry::<0>::set_command_text(item, None),
            1 => Entry::<1>::set_command_text(item, None),
            2 => Entry::<2>::set_command_text(item, None),
            3 => Entry::<3>::set_command_text(item, None),
            4 => Entry::<4>::set_command_text(item, None),
            5 => Entry::<5>::set_command_text(item, None),
            6 => Entry::<6>::set_command_text(item, None),
            9 => Entry::<9>::set_command_text(item, None),
            11 => Entry::<11>::set_command_text(item, None),
            #[cfg(feature="campaign")]
            7 => Entry::<7>::set_command_text(item,None),
            #[cfg(feature="campaign")]
            8 => Entry::<8>::set_command_text(item,None),
            _ => {},
        }
        if old != item.m_command_text().to_string() {
            item.update_text();
        }
    }
}

/// Populate an asset-loaded ConfigMenu with the same AP owner/rows used in game.
/// No Bind/Apply/Mission controls, and no native delivery tick in this instance.
#[cfg(feature = "ap-start")]
pub fn create_setup_menu(parent:ProcInst,poll:SetupPoll)->Option<BasicMenu>{
    use engage::{BasicMenuExt};
    use engage::app::basicmenu::IBasicMenu;
    use engage::root::configsequence::{ConfigSequence,IConfigSequenceMethods};
    use engage::app::procinst::IProcInstMethods;
    use engage::system::collections::generic::list_1::IList_1Methods;
    // Preserve the native GameObject reference and write barrier for teardown.
    parent.try_cast::<ConfigSequence>()?.create_config_menu();
    let child=parent.get_child();if child.is_null(){return None;}
    let menu=child.try_cast::<BasicMenu>()?;
    let list=menu.m_full_menu_item_list();if list.is_null(){return None;}
    list.clear();
    menu.add_item(ConfigBasicMenuItem::new_command::<Entry<11>>("Host"));
    menu.add_item(ConfigBasicMenuItem::new_command::<Entry<1>>("Slot"));
    menu.add_item(ConfigBasicMenuItem::new_command::<Entry<2>>("Password"));
    menu.add_item(ConfigBasicMenuItem::new_command::<Entry<9>>("Connect"));
    menu.add_item(ConfigBasicMenuItem::new_command::<Entry<6>>("Clear password"));
    *SETUP_POLL.lock().unwrap()=Some((menu.as_instance().as_ptr() as usize,poll));
    crate::menu_refresh::arm_creation(menu);
    worker::log("creation_connection_rows_ready",serde_json::json!({"rows":5,"delivery_tick":false,"shared_connection_owner":true}));
    Some(menu)
}

#[cfg(feature="ap-start")]
pub fn setup_host()->String{settings().lock().unwrap().server.clone()}

pub(crate) fn select_profile(config:Config){*settings().lock().unwrap()=config;save_settings();}
