//! Current campaign protocol. No fallback into retired opening authority.
use std::io;
use serde_json::Value;
use crate::general_network;
pub fn preload()->io::Result<()> {general_network::retry_failed_initialization()?;general_network::snapshot()?;crate::chat_transport::install();Ok(())}
pub fn connected(seed:&str,packet:&Value)->io::Result<()> {general_network::connected(seed,packet)}
pub fn confirm(packet:&Value)->io::Result<()> {general_network::confirm(packet)}
pub fn receive(index:usize,items:&[Value])->io::Result<usize> {general_network::receive(index,items)}
pub fn received_count()->io::Result<usize> {Ok(general_network::snapshot()?.map(|r|r.items.len()).unwrap_or(0))}
pub fn pending_checks()->io::Result<Vec<i64>> {general_network::pending_checks()}
pub fn local_checks()->io::Result<Vec<i64>> {Ok(general_network::snapshot()?.map(|r|r.local_checks.into_iter().collect()).unwrap_or_default())}
