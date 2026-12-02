use engage_ap_campaign_core::{run::Binding, mission::Context};

/// A confirmed rewind can undo events in the current attempt. Only their
/// uncommitted checks may disappear from the saved mission context.
pub(crate) fn removed_checks(
    latest: &str, selected: &str, binding: &Binding, mission: u8,
) -> Result<usize, &'static str> {
    let key = binding.key();
    let mut latest = Context::parse(latest, &key)?;
    let selected = Context::parse(selected, &key)?;
    if mission == 0 || latest.mission != mission || latest.completed {
        return Err("Rewind mission is not the active attempt");
    }
    if !selected.pending_checks.is_subset(&latest.pending_checks) {
        return Err("Rewind introduced a pending check");
    }
    let locations = binding.contract.locations();
    if latest.pending_checks.iter().any(|id| !locations.iter().any(|l| l.mission == mission && l.code == *id)) {
        return Err("Rewind pending check is outside the active mission");
    }
    let count = latest.pending_checks.len() - selected.pending_checks.len();
    latest.pending_checks.clone_from(&selected.pending_checks);
    if latest != selected {
        return Err("Rewind changed protected mission state");
    }
    Ok(count)
}
