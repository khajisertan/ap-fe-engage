//! AP commands in Cobalt's Plugin Settings menu.
use engage::app::pad::Pad;
use engage::nn::hid::npadbutton::NpadButton;
use engage::root::configbasicmenuitem::{
    ConfigBasicMenuItem, IConfigBasicMenuItem, IConfigBasicMenuItemMethods,
};
use engage::{BasicMenuResult, ConfigBasicMenuItemCommandMethods, ConfigBasicMenuItemExt};
use unity::OptionalMethod;

#[derive(Clone, Copy)]
enum Command {
    Sync = 0,
    BattleStatus = 41,
    DeathLink = 72,
    CombatAssist = 73,
    SkipCutscenes = 74,
}

impl Command {
    fn name(self) -> &'static str {
        match self {
            Self::Sync => "AP: Sync received items",
            Self::BattleStatus => "AP Diagnostic: Battle status",
            Self::DeathLink => "AP: DeathLink",
            Self::CombatAssist => "AP: Combat Assist",
            Self::SkipCutscenes => "AP: Skip Cutscenes",
        }
    }

    fn trace(self, stage: &str) {
        if !crate::diagnostic_trace::enabled() {
            return;
        }
        let body = serde_json::json!({
            "version": env!("CARGO_PKG_VERSION"),
            "chapter": self as u8,
            "stage": stage,
        })
        .to_string()
            + "\n";
        let _ = crate::diagnostic_trace::append("menu-trace.jsonl", body.as_bytes());
    }
}

trait Setting {
    const COMMAND: Command;
}

struct Sync;
impl Setting for Sync {
    const COMMAND: Command = Command::Sync;
}
struct BattleStatus;
impl Setting for BattleStatus {
    const COMMAND: Command = Command::BattleStatus;
}
struct DeathLink;
impl Setting for DeathLink {
    const COMMAND: Command = Command::DeathLink;
}
struct CombatAssist;
impl Setting for CombatAssist {
    const COMMAND: Command = Command::CombatAssist;
}

struct SkipCutscenes;
impl Setting for SkipCutscenes {
    const COMMAND: Command = Command::SkipCutscenes;
}

struct MenuItem<S>(std::marker::PhantomData<S>);
impl<S: Setting> ConfigBasicMenuItemCommandMethods for MenuItem<S> {
    fn init_content(_: ConfigBasicMenuItem) {
        S::COMMAND.trace("native_item_created");
    }

    extern "C" fn on_select(this: ConfigBasicMenuItem, _: OptionalMethod) {
        S::COMMAND.trace("on_select_begin");
        // Calling via virtual dispatch would recurse into this override.
        let method = ConfigBasicMenuItem::on_select_method_info();
        let native: extern "C" fn(ConfigBasicMenuItem, *const unity::MethodInfo) =
            unsafe { core::mem::transmute(method.method_ptr) };
        native(this, method as *const _);
        this.set_m_is_arrow(false);
        S::COMMAND.trace("on_select_complete");
    }

    extern "C" fn on_deselect(this: ConfigBasicMenuItem, _: OptionalMethod) {
        S::COMMAND.trace("on_deselect_begin");
        let method = ConfigBasicMenuItem::on_deselect_method_info();
        let native: extern "C" fn(ConfigBasicMenuItem, *const unity::MethodInfo) =
            unsafe { core::mem::transmute(method.method_ptr) };
        native(this, method as *const _);
        this.set_m_is_arrow(false);
        S::COMMAND.trace("on_deselect_complete");
    }

    // Cobalt command items dispatch through CustomCall.
    extern "C" fn custom_call(this: ConfigBasicMenuItem, _: OptionalMethod) -> BasicMenuResult {
        if !Pad::is_trigger(NpadButton::a()) {
            return BasicMenuResult::new();
        }
        let applied = match S::COMMAND {
            Command::Sync => crate::general_grants::apply_network(),
            Command::BattleStatus => crate::general_grants::battle_link_audit(),
            Command::DeathLink => crate::death_link::toggle(),
            Command::CombatAssist => {
                crate::combat_assist::toggle();
                true
            }
            Command::SkipCutscenes => {
                crate::cutscene_bypass::toggle();
                true
            }
        };
        if !applied {
            return BasicMenuResult::se_miss();
        }
        if matches!(S::COMMAND, Command::DeathLink | Command::CombatAssist | Command::SkipCutscenes) {
            Self::set_command_text(this, None);
            this.update_text();
        }
        BasicMenuResult::se_decide()
    }

    extern "C" fn set_command_text(this: ConfigBasicMenuItem, _: OptionalMethod) {
        let text = match S::COMMAND {
            Command::Sync => {
                S::COMMAND.trace("set_command_text");
                "Apply"
            }
            Command::BattleStatus => "Capture",
            Command::DeathLink => engage_ap_runtime::death_link::setting_label(),
            Command::CombatAssist => {
                if crate::combat_assist::enabled() {
                    "On"
                } else {
                    "Off"
                }
            }
            Command::SkipCutscenes => {
                if crate::cutscene_bypass::enabled() { "On" } else { "Off" }
            }
        };
        this.set_m_command_text(text.into());
    }

    extern "C" fn set_help_text(this: ConfigBasicMenuItem, _: OptionalMethod) {
        let text = match S::COMMAND {
            Command::Sync => {
                S::COMMAND.trace("set_help_text");
                "Synchronize received AP items in Somniel. Save afterward."
            }
            Command::BattleStatus => "Read-only battle snapshot. Use at the first controllable player phase with Alear on map. Records Engage+ eligibility without changing actions, HP or gauges.",
            Command::DeathLink => "Share mission defeats. Use the seed setting or save an On/Off override for this slot.",
            Command::CombatAssist => "Test aid for this game session. Boosts damage dealt and protects allies in combat.",
            Command::SkipCutscenes => "Skip selected mission cutscenes in AP play for this session.",
        };
        this.set_m_help_text(text.into());
    }
}

extern "C" fn make_item<S: Setting + 'static>() -> ConfigBasicMenuItem {
    S::COMMAND.trace("construct_begin");
    let item = ConfigBasicMenuItem::new_command::<MenuItem<S>>(S::COMMAND.name());
    S::COMMAND.trace("construct_complete");
    item
}

pub(super) fn install_toggles() {
    #[cfg(not(feature = "engagelink-preview-fixture"))]
    {
        crate::combat_assist::install();
        cobapi::install_game_setting(make_item::<CombatAssist>);
    }
    crate::death_link::install();
    cobapi::install_game_setting(make_item::<DeathLink>);
    if crate::cutscene_bypass::install() {
        cobapi::install_game_setting(make_item::<SkipCutscenes>);
    }
}

pub(super) fn install_sync() {
    if crate::campaign::enabled() {
        cobapi::install_game_setting(make_item::<Sync>);
    }
}

#[cfg(feature = "diagnostic-inspection")]
pub(super) fn install_battle_status() {
    cobapi::install_game_setting(make_item::<BattleStatus>);
}
