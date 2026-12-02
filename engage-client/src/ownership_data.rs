//! Validated current-run ownership, populated from acknowledged AP receipts.
use std::collections::BTreeSet;
#[derive(Clone)]
pub struct Fixture {pub id:String,pub characters:BTreeSet<String>,pub emblems:BTreeSet<String>}
