//! Ephemeral DeathLink state shared by the AP worker and the game thread.
use serde_json::{json, Value};
use std::{collections::VecDeque, sync::Mutex, time::{SystemTime, UNIX_EPOCH}};

const TAG: &str = "DeathLink";
const SEEN_LIMIT: usize = 256;

#[derive(Clone, Debug, PartialEq)]
struct Event {
    source: String,
    time: f64,
}

#[derive(Default)]
struct State {
    setting: Option<Setting>,
    enabled: bool,
    battle: Option<String>,
    resolving: bool,
    pending: Option<Event>,
    sent_locally: bool,
    outbox: VecDeque<u8>,
    peer: Option<Peer>,
    seen_binding: Option<String>,
    seen: VecDeque<Event>,
    last_sent: f64,
}

struct Peer {
    binding: String,
    source: String,
}

static STATE: Mutex<State> = Mutex::new(State {
    setting: None, enabled: false, battle: None, resolving: false, pending: None, sent_locally: false,
    outbox: VecDeque::new(), peer: None, seen_binding: None, seen: VecDeque::new(), last_sent: 0.0,
});

pub fn enabled() -> bool {
    STATE.lock().unwrap().enabled
}

struct Setting {
    path: std::path::PathBuf,
    seed: bool,
    choice: Option<bool>,
}
impl Setting {
    fn load(path: std::path::PathBuf, seed: bool) -> std::io::Result<Self> {
        let choice = crate::general_store::read_snapshot(&path)?
            .map(|bytes| serde_json::from_slice(&bytes)).transpose()?;
        Ok(Self {path, seed, choice})
    }
    fn cycle(&mut self) -> std::io::Result<bool> {
        let next = match self.choice {
            None => Some(!self.seed),
            Some(value) if value != self.seed => Some(self.seed),
            Some(_) => None,
        };
        if let Some(value) = next {
            use std::io::Write;
            std::fs::create_dir_all(self.path.parent().unwrap())?;
            let mut file = std::fs::File::create(&self.path)?;
            file.write_all(if value { b"true" } else { b"false" })?;
            file.sync_all()?;
        } else {
            std::fs::remove_file(&self.path)?;
        }
        self.choice = next;
        Ok(next.unwrap_or(self.seed))
    }
}

pub(crate) fn select(binding: Option<&engage_ap_campaign_core::run::Binding>) {
    let mut state = STATE.lock().unwrap();
    let setting = binding.and_then(|binding| {
        let path = std::path::Path::new(&crate::worker::directory()).join("death-link").join(format!("{}.json",binding.id()));
        Setting::load(path, binding.contract.death_link).ok()
    });
    let enabled = setting.as_ref().is_some_and(|s| s.choice.unwrap_or(s.seed));
    if state.setting.as_ref().map(|s| &s.path) != setting.as_ref().map(|s| &s.path) {
        state.pending = None;
        state.outbox.clear();
    }
    state.setting = setting;
    apply(&mut state, enabled);
}

pub fn cycle_setting() -> std::io::Result<()> {
    let mut state = STATE.lock().unwrap();
    let setting = state.setting.as_mut().ok_or_else(|| std::io::Error::other("DeathLink settings unavailable"))?;
    let enabled = setting.cycle()?;
    apply(&mut state, enabled);
    Ok(())
}
pub fn setting_label() -> &'static str {
    let state = STATE.lock().unwrap();
    match (state.setting.as_ref().and_then(|s| s.choice), state.enabled) {
        (None,true) => "Seed (On)", (None,false) => "Seed (Off)",
        (Some(true),_) => "On", (Some(false),_) => "Off",
    }
}
#[cfg(test)]
fn set_enabled(enabled: bool) { apply(&mut STATE.lock().unwrap(),enabled); }

fn apply(state: &mut State, enabled: bool) {
    state.enabled = enabled;
    if !enabled {
        state.pending = None;
        state.outbox.clear();
    }
}

pub fn begin_battle(binding: String) {
    let mut state = STATE.lock().unwrap();
    state.battle = Some(binding);
    state.pending = None;
    state.resolving = false;
    state.sent_locally = false;
}

pub fn end_battle() {
    let mut state = STATE.lock().unwrap();
    state.battle = None;
    state.pending = None;
    state.resolving = false;
    state.sent_locally = false;
}

pub fn local_game_over(chapter: u8) -> &'static str {
    let mut state = STATE.lock().unwrap();
    state.pending = None;
    if state.resolving {
        return "remote";
    }
    if state.sent_locally || state.battle.is_none() {
        return "ignored";
    }
    state.sent_locally = true;
    if state.enabled && state.peer.as_ref().is_some_and(|peer| Some(&peer.binding) == state.battle.as_ref()) {
        state.outbox.push_back(chapter);
        "queued"
    } else {
        "offline_or_disabled"
    }
}

pub fn take_pending() -> Option<String> {
    let mut state = STATE.lock().unwrap();
    let event = state.pending.take()?;
    state.resolving = true;
    Some(event.source)
}

pub fn resolving_remote_defeat() -> bool {
    STATE.lock().unwrap().resolving
}

/// A local defeat may open Time Crystal without constructing a new map.
/// Only a confirmed return to play rearms it. Ordinary rewinds leave a queued
/// remote event alone, and a remote defeat cannot use this recovery.
pub fn local_defeat_rewound() -> bool {
    let mut state = STATE.lock().unwrap();
    if !state.sent_locally || state.resolving || state.battle.is_none() {
        return false;
    }
    state.sent_locally = false;
    true
}

pub(crate) fn tags(enabled: bool) -> Value {
    if enabled { json!(["AP", TAG]) } else { json!(["AP"]) }
}

/// Lives only as long as the authenticated worker connection.
pub(crate) struct Connection;

impl Connection {
    pub(crate) fn open(binding: String, source: String) -> Self {
        let mut state = STATE.lock().unwrap();
        if state.seen_binding.as_ref() != Some(&binding) {
            state.seen.clear();
            state.seen_binding = Some(binding.clone());
        }
        state.peer = Some(Peer { binding, source });
        Self
    }

    pub(crate) fn receive(&self, packet: &Value) -> &'static str {
        if !packet["tags"].as_array().is_some_and(|tags| tags.iter().any(|tag| tag == TAG)) {
            return "untagged";
        }
        let data = &packet["data"];
        let Some(time) = data["time"].as_f64().filter(|v| v.is_finite() && *v > 0.0) else {
            return "invalid";
        };
        let Some(source) = data["source"].as_str().filter(|v| !v.is_empty() && v.len() <= 256 && !v.chars().any(char::is_control)) else {
            return "invalid";
        };
        let mut state = STATE.lock().unwrap();
        let Some(peer) = state.peer.as_ref() else { return "offline"; };
        if !state.enabled || source == peer.source {
            return "disabled_or_self";
        }
        let eligible = state.battle.as_ref() == Some(&peer.binding);
        let event = Event { source: source.to_owned(), time };
        if state.seen.contains(&event) {
            return "duplicate";
        }
        if state.seen.len() == SEEN_LIMIT {
            state.seen.pop_front();
        }
        state.seen.push_back(event.clone());
        if !eligible {
            return "outside_battle";
        }
        if state.pending.is_some() || state.resolving || state.sent_locally {
            return "coalesced";
        }
        state.pending = Some(event);
        "queued"
    }

    pub(crate) fn outgoing(&self) -> Option<Value> {
        let mut state = STATE.lock().unwrap();
        let chapter = state.outbox.pop_front()?;
        let source = state.peer.as_ref()?.source.clone();
        let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs_f64();
        let time = now.max(state.last_sent + 0.000_001);
        state.last_sent = time;
        Some(json!([{"cmd":"Bounce","tags":[TAG],"data":{
            "source":source,"time":time,"cause":format!("{source} fell in Chapter {chapter}.")
        }}]))
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        let mut state = STATE.lock().unwrap();
        state.peer = None;
        state.outbox.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slot_override_survives_reload_and_returns_to_seed() {
        let root = std::env::temp_dir().join(format!("engage-deathlink-{}", std::process::id()));
        let first = root.join("slot1.json");
        let second = root.join("slot2.json");
        let mut setting = Setting::load(first.clone(), true).unwrap();
        assert_eq!(setting.choice, None);
        assert!(!setting.cycle().unwrap());
        let mut restored = Setting::load(first.clone(), true).unwrap();
        assert_eq!(restored.choice, Some(false));
        assert_eq!(Setting::load(second, false).unwrap().choice, None);
        assert!(restored.cycle().unwrap());
        assert!(restored.cycle().unwrap());
        assert!(!first.exists());
        std::fs::remove_dir(root).unwrap();
    }

    fn bounced(source: &str, time: f64) -> Value {
        json!({"cmd":"Bounced","tags":[TAG],"data":{"source":source,"time":time}})
    }

    #[test]
    fn defeat_and_reconnect_are_scoped_to_the_active_attempt() {
        let peer = Connection::open("run".into(), "Alear".into());
        assert_eq!(peer.receive(&bounced("Peer", 1.0)), "disabled_or_self");
        set_enabled(true);
        assert_eq!(peer.receive(&bounced("Peer", 2.0)), "outside_battle");

        begin_battle("run".into());
        assert_eq!(peer.receive(&bounced("Alear", 3.0)), "disabled_or_self");
        assert_eq!(peer.receive(&bounced("Peer", 2.0)), "duplicate");
        assert_eq!(peer.receive(&bounced("Peer", 4.0)), "queued");
        assert_eq!(peer.receive(&bounced("Peer", 5.0)), "coalesced");
        drop(peer);
        assert_eq!(take_pending().as_deref(), Some("Peer"));
        assert_eq!(local_game_over(4), "remote");
        end_battle();

        let peer = Connection::open("run".into(), "Alear".into());
        begin_battle("run".into());
        assert!(take_pending().is_none());
        assert!(peer.outgoing().is_none());
        assert_eq!(peer.receive(&bounced("Peer", 5.0)), "duplicate");
        assert_eq!(local_game_over(4), "queued");
        assert_eq!(local_game_over(4), "ignored");
        let packet = peer.outgoing().unwrap();
        assert_eq!(packet[0]["cmd"], "Bounce");
        assert_eq!(packet[0]["data"]["source"], "Alear");
        assert!(peer.outgoing().is_none());

        // Confirmed local-loss rewind keeps the same map identity, but permits
        // another event. Duplicate callbacks before confirmation remain ignored.
        assert!(local_defeat_rewound());
        assert!(!local_defeat_rewound());
        assert_eq!(peer.receive(&bounced("Peer", 5.5)), "queued");
        // An ordinary tactical rewind must preserve the pending remote signal.
        assert!(!local_defeat_rewound());
        assert_eq!(take_pending().as_deref(), Some("Peer"));
        assert_eq!(local_game_over(4), "remote");
        assert!(!local_defeat_rewound());
        assert!(peer.outgoing().is_none());

        begin_battle("run".into());
        assert_eq!(local_game_over(4), "queued");
        assert!(local_defeat_rewound());
        assert_eq!(local_game_over(4), "queued");
        assert_eq!(local_game_over(4), "ignored");
        assert!(peer.outgoing().is_some());
        assert!(peer.outgoing().is_some());
        assert!(peer.outgoing().is_none());

        begin_battle("run".into());
        assert_eq!(peer.receive(&bounced("Peer", 6.0)), "queued");
        end_battle();
        begin_battle("run".into());
        assert!(take_pending().is_none());
        assert_eq!(peer.receive(&bounced("Peer", 6.0)), "duplicate");
        assert_eq!(local_game_over(4), "queued");
        drop(peer);
        let peer = Connection::open("run".into(), "Alear".into());
        assert!(peer.outgoing().is_none());
        begin_battle("another-run".into());
        assert_eq!(peer.receive(&bounced("Peer", 7.0)), "outside_battle");
        assert_eq!(local_game_over(4), "offline_or_disabled");
        set_enabled(false);
        end_battle();
    }
}
