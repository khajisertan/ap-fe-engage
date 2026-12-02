// Trade selects an ally before opening a cancellable inventory window.
// A completed exchange calls SetDone(Trade), which decides the command stack.
#[skyline::hook(offset = 0x1a277f0)]
fn decide_target(unit: Unit, redo: bool, method: OptionalMethod) {
    use engage::app::{mapmind::MapMind_Type, maptarget::{IMapTargetMethods, MapTarget}};
    if !redo && has_pending() {
        let target = MapTarget::get_instance();
        if target.is_null() || target.get_mind() != MapMind_Type::trade() {
            commit_pending(unit);
        }
    }
    call_original!(unit, redo, method);
}

#[skyline::hook(offset = 0x2187120)]
fn decide_stack(stack: MapMind_CommandStack, method: OptionalMethod) {
    if has_pending() {
        let mind = MapMind::get_instance();
        if !mind.is_null() && mind.get_stack().as_instance().as_ptr() == stack.as_instance().as_ptr() {
            commit_pending(mind.get_unit());
        }
    }
    call_original!(stack, method);
}

#[skyline::hook(offset = 0x2671850)]
fn cancel_move(human: MapSequenceHuman, method: OptionalMethod) {
    #[cfg(not(feature = "engagelink-preview-fixture"))]
    let staged_actor = pending_unit_id();
    discard_pending();
    #[cfg(not(feature = "engagelink-preview-fixture"))]
    if staged_actor.is_some() { if let Some(unit) = actor() { loans::sync(unit); } }
    call_original!(human, method);
    #[cfg(not(feature = "engagelink-preview-fixture"))]
    if let Some(actor) = staged_actor { refresh_map_name(actor); }
}

