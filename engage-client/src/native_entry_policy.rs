//! Temporary AP-bound entry policy until world-map selection shares AP launch authority.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Entry { WorldMapDialog, Story, Encounter, Recollection, HubNextChapter }

/// A hub permit is issued only around the synchronous, already-validated AP
/// Route call. Native world-map entry never inherits a hub permit.
pub fn permits(ap_bound:bool,entry:Entry,permit:Option<u8>,requested:&str,completed_exploration:bool)->bool {
    if !ap_bound {return true;}
    entry==Entry::HubNextChapter && ((requested.is_empty() && completed_exploration) || permit.is_some_and(|mission| {
        ((1..=26).contains(&mission) || matches!(mission, 101..=121) || engage_ap_campaign_core::dlc_routes::is_xenologue(mission))
            && requested==engage_ap_campaign_core::mission::chapter_id(mission)
    }))
}
