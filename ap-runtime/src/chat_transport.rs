//! Optional presentation traffic attached to an authenticated WebSocket decoder.
//! No receipt, check, contract, authentication or reconnect authority lives here.
use crate::{ap_log, general_network, io_budget::{Budget, Operation}, protocol::{self, Stream}};
use std::{io, time::Duration};

#[derive(Default)]
pub(crate) struct Session { connection: Option<ap_log::Connection>, link: Option<crate::engagelink::LinkSession> }

pub(crate) fn install() { protocol::presentation_factory(|| Box::<Session>::default()); }

impl protocol::Presentation for Session {
    // This is a post-authentication notification, never a Connected-packet handler.
    fn authenticated(&mut self) {
        if self.connection.is_some() || !general_network::enabled() || !general_network::worker_is_current() { return; }
        if let (Ok(Some(run)), Ok(epoch)) = (general_network::snapshot(), general_network::worker_epoch()) {
            self.connection = Some(ap_log::Connection::open(run.binding.key(), epoch));
            let metadata = crate::tracker::snapshot(&run.binding);
            if !run.binding.contract.engagelink_partners.is_empty() || metadata.games.iter()
                .any(|(slot,game)| *slot != run.binding.slot && game == "Fire Emblem Engage") {
                self.link = Some(crate::engagelink::LinkSession::open(run.binding));
            }
        }
    }

    fn pump(&mut self, stream: &mut dyn Stream, budget: &Budget) -> io::Result<()> {
        let Some(session) = &self.connection else { return Ok(()); };
        if !general_network::worker_is_current() { return Ok(()); }
        if let Some(link) = self.link.as_mut() {
            let packets = link.packets();
            if !packets.is_empty() {
                let _write = budget.scope(Operation::Write, Duration::from_secs(8));
                budget.check()?;
                protocol::send(stream, 1, serde_json::to_string(&packets)?.as_bytes())?;
            }
        }
        let message = ap_log::state().lock().unwrap().take(&session.key, session.epoch);
        if let Some(message) = message {
            let result = write_say(stream, budget, &message);
            ap_log::state().lock().unwrap().sent(&session.key, session.epoch, &message, result.is_ok());
            // A partial frame write makes the socket unusable. Never retry chat.
            result?;
        }
        Ok(())
    }

    fn observe(&mut self, text: &str) {
        let Some(session) = &self.connection else { return; };
        if !general_network::worker_is_current() { return; }
        let Ok(Some(run)) = general_network::snapshot() else { return; };
        if run.binding.key() != session.key { return; }
        let Ok(packets) = serde_json::from_str::<Vec<serde_json::Value>>(text) else { return; };
        let metadata = crate::tracker::snapshot(&run.binding);
        for packet in packets {
            if let Some(link) = &self.link { link.observe(&packet); }
            if let Some(text) = ap_log::packet_text(&packet, &metadata) {
                ap_log::chat(&session.key, &text);
            }
        }
    }
}

fn write_say(stream: &mut dyn Stream, budget: &Budget, text: &str) -> io::Result<()> {
    let _write = budget.scope(Operation::Write, Duration::from_secs(8));
    budget.check()?;
    let packet = serde_json::json!([{"cmd":"Say","text":text}]);
    protocol::send(stream, 1, packet.to_string().as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::Presentation;
    use std::io::Cursor;

    #[test]
    fn unauthenticated_adapter_cannot_send_or_observe_packets() {
        let mut session = Session::default();
        let mut stream = Cursor::new(Vec::new());
        session.pump(&mut stream, &Budget::new()).unwrap();
        session.observe(r#"[{"cmd":"Connected"},{"cmd":"Print","text":"untrusted"}]"#);
        assert!(stream.into_inner().is_empty());
        assert!(session.connection.is_none());
    }

    #[test]
    fn outbound_text_is_one_say_packet_not_arbitrary_protocol() {
        let mut stream = Cursor::new(Vec::new());
        let text = "\"},{\"cmd\":\"LocationChecks\"}";
        write_say(&mut stream, &Budget::new(), text).unwrap();
        let frame = stream.into_inner();
        assert_eq!(frame[0], 0x81);
        assert_ne!(frame[1] & 0x80, 0);
        let count = (frame[1] & 127) as usize;
        assert!(count < 126);
        assert_eq!(frame.len(), count + 6);
        let body: Vec<_> = frame[6..].iter().enumerate().map(|(i,b)| b ^ frame[2+i%4]).collect();
        let packet: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(packet, serde_json::json!([{"cmd":"Say","text":text}]));
    }
}
