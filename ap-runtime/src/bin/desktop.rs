//! Runs the exact network worker on a desktop; no game/native bindings.
#[path="../connection_status.rs"] mod connection_status;
#[path = "../protocol.rs"]
mod protocol;
#[path = "../worker.rs"]
mod worker;
#[path="../receipt_policy.rs"] mod receipt_policy;
#[cfg(feature = "campaign")]
#[path = "../campaign.rs"]
mod campaign;
#[cfg(feature = "campaign")]
#[path = "../campaign_feedback.rs"]
mod campaign_feedback;
#[cfg(feature = "campaign")]
#[path = "../campaign_toasts.rs"]
mod campaign_toasts;
#[cfg(feature="campaign")]
#[path="../general_store.rs"] mod general_store;
#[cfg(feature="campaign")]
#[path="../general_sessions.rs"] mod general_sessions;
#[cfg(feature="campaign")]
#[path="../general_network.rs"] mod general_network;
#[cfg(feature="campaign")]
#[path="../general_delivery.rs"] mod general_delivery;
#[cfg(feature="campaign")]
#[path="../tracker.rs"] mod tracker;
#[cfg(feature="campaign")]
#[path="../ap_log.rs"] mod ap_log;
#[cfg(feature="campaign")]
#[path="../engagelink.rs"] mod engagelink;
#[cfg(feature = "campaign")]
#[path = "../chat_transport.rs"]
mod chat_transport;
#[cfg(feature="campaign")]
#[path="../campaign_protocol.rs"] mod campaign_protocol;
#[cfg(feature="death-link")]
#[path = "../death_link.rs"] mod death_link;
#[path = "../io_budget.rs"] mod io_budget;
#[path = "../resolver.rs"] mod resolver;
#[path = "../desktop_transport.rs"] mod desktop_transport;
#[cfg(feature = "aws-lc-provider")]
#[path = "../aws_lc_qualification.rs"] mod aws_lc_qualification;
fn main() {
    worker::log("desktop_started", serde_json::json!({}));
    worker::run();
}
