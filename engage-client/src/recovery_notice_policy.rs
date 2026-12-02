//! Notification lifetime is independent of native save and authority recovery.
use serde_json::{json, Value};

pub const CLEAR_FAILED: &str = "Chapter clear was not recorded. Restart the game, then load a save from before the clear. Keep your Archipelago data.";
pub const KIND: &str = "chapter_clear_commit_failed";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind { ChapterClear, Loot, Delivery }
impl Kind {
    pub fn name(self) -> &'static str { match self {
        Self::ChapterClear => KIND,
        Self::Loot => "loot_recovery_failed",
        Self::Delivery => "item_delivery_uncertain",
    }}
    fn parse(name: &str) -> Option<Self> { match name {
        KIND => Some(Self::ChapterClear),
        "loot_recovery_failed" => Some(Self::Loot),
        "item_delivery_uncertain" => Some(Self::Delivery),
        _ => None,
    }}
    pub fn message(self, at_title: bool) -> &'static str { match (self, at_title) {
        (Self::ChapterClear, true) => CLEAR_FAILED,
        (Self::ChapterClear, false) => "Archipelago could not record this chapter clear. Stop playing. Close the game without saving, then load a save from before the clear. Keep your Archipelago data.",
        (Self::Loot, true) => "Archipelago could not record collected loot. Restart the game, then load a save from before collecting it. Keep your Archipelago data.",
        (Self::Loot, false) => "Archipelago could not record this loot or save its recovery entry. Stop playing. Close the game without saving, then load a save from before collecting it. Keep your Archipelago data.",
        (Self::Delivery, true) => "Archipelago item delivery needs recovery. Restart the game, then load your last safe save from before the failed delivery. Keep your Archipelago data.",
        (Self::Delivery, false) => "Archipelago item delivery could not finish safely. Stop playing. Close the game without saving, then load your last safe save from before this delivery. Keep your Archipelago data.",
    }}
}

#[derive(Default)]
pub struct PendingNotice { pending: Option<Kind>, shown: Option<Kind> }
impl PendingNotice {
    pub const fn new() -> Self {Self{pending:None,shown:None}}
    pub fn restore(body: &[u8]) -> Result<Self, &'static str> {
        if body.len()>1024 {return Err("recovery_notice_too_large");}
        let value:Value=serde_json::from_slice(body).map_err(|_|"recovery_notice_corrupt")?;
        if value.as_object().is_none_or(|o|o.len()!=2)||value["schema"]!=1 {return Err("recovery_notice_invalid");}
        let kind=value["kind"].as_str().and_then(Kind::parse).ok_or("recovery_notice_invalid")?;
        Ok(Self{pending:Some(kind),shown:None})
    }
    pub fn queue_kind(&mut self, kind: Kind) -> bool {
        if self.pending==Some(kind) {return false;}
        self.pending=Some(kind);true
    }
    #[cfg(test)]
    pub fn queue(&mut self) { self.queue_kind(Kind::ChapterClear); }
    pub fn kind(&self) -> Option<Kind> {self.pending}
    pub fn wants_dialog(&self) -> bool {self.pending.is_some()&&self.shown.is_none()}
    pub fn dialog_created(&mut self) {self.shown=self.pending;}
    pub fn acknowledge(&mut self) {
        if self.shown==self.pending {self.pending=None;}
        self.shown=None;
    }
    pub fn presentation_reset(&mut self) {self.shown=None;}
    pub fn encode(&self) -> Option<Vec<u8>> {
        self.pending.map(|kind|serde_json::to_vec(&json!({"schema":1,"kind":kind.name()})).expect("fixed recovery notice"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn failed_ui_does_not_consume_notice_and_restart_reoffers_unacknowledged_notice() {
        let mut state=PendingNotice::default();assert!(!state.wants_dialog());state.queue();state.queue();
        assert!(state.wants_dialog());let bytes=state.encode().unwrap();
        // Merely trying to build a native dialog does not consume it.
        assert!(state.wants_dialog());state.dialog_created();assert!(!state.wants_dialog());
        state.queue();assert!(!state.wants_dialog());
        let mut reboot=PendingNotice::restore(&bytes).unwrap();assert!(reboot.wants_dialog());
        reboot.dialog_created();reboot.acknowledge();assert!(!reboot.wants_dialog());assert!(reboot.encode().is_none());
    }
    #[test]
    fn only_known_notification_data_loads_and_no_native_history_is_serialized() {
        assert!(PendingNotice::restore(br#"{"schema":1,"kind":"clear_history"}"#).is_err());
        assert!(PendingNotice::restore(br#"{"schema":1,"kind":"chapter_clear_commit_failed","instructions":"arbitrary"}"#).is_err());
        assert!(PendingNotice::restore(b"{torn").is_err());
        assert!(PendingNotice::restore(&vec![b' ';1025]).is_err());
        let mut state=PendingNotice::default();state.queue();let bytes=state.encode().unwrap();
        assert_eq!(serde_json::from_slice::<Value>(&bytes).unwrap(),json!({"schema":1,"kind":KIND}));
    }

    #[test]
    fn battle_failure_survives_restart_and_does_not_repeat_after_ack() {
        for kind in [Kind::Loot,Kind::Delivery] {
            let mut state=PendingNotice::new();
            assert!(state.queue_kind(kind));
            assert!(!state.queue_kind(kind));
            state.dialog_created();assert!(!state.wants_dialog());
            let mut restored=PendingNotice::restore(&state.encode().unwrap()).unwrap();
            assert_eq!(restored.kind(),Some(kind));assert!(restored.wants_dialog());
            restored.dialog_created();restored.acknowledge();
            assert!(restored.encode().is_none());assert!(!restored.wants_dialog());
        }
    }

    #[test]
    fn acknowledging_an_older_dialog_does_not_lose_a_different_failure() {
        let mut state=PendingNotice::new();state.queue_kind(Kind::Loot);state.dialog_created();
        state.queue_kind(Kind::Delivery);assert!(!state.wants_dialog());
        state.acknowledge();assert_eq!(state.kind(),Some(Kind::Delivery));assert!(state.wants_dialog());
        state.dialog_created();state.presentation_reset();assert!(state.wants_dialog());
    }
}
