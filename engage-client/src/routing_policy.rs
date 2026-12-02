/// Only AP-owned allied actors may enter the saved baseline. Authored NPCs
/// with the same canonical PID remain temporary and are not recruited by load.
pub fn baseline_force(force:i32,owned:bool,loaded:bool)->i32{if loaded&&owned&&force==2{3}else{force}}

// Retry restores a new native pool without SaveLoaded. Only a PID already in
// our captured baseline can re-index to a unique owned player/reserve actor.
pub fn refreshed_owned_index(previous:Option<i32>,owned:bool,candidates:impl IntoIterator<Item=(i32,i32)>)->Option<i32>{
    if !owned||previous.is_none_or(|i|i<0){return None;}
    let mut eligible=candidates.into_iter().filter(|(_,force)|matches!(*force,0|3));
    let (index,_)=eligible.next()?;
    (index>=0&&eligible.next().is_none()).then_some(index)
}

// Pure guards shared by the native hooks and host-side tests.
/// A pending battle return cannot own title or save-load recovery transitions.
pub fn recovery_destination(destination: i32) -> bool {
    matches!(destination, 2..=4 | 17..=23 | 28 | 29)
}

pub fn cancel_return_for_recovery<T>(destination: i32, pending: &mut Option<T>) -> bool {
    if !recovery_destination(destination) { return false; }
    pending.take();
    true
}

#[cfg(test)]
#[test]
fn abandoned_return_does_not_intercept_title_or_clean_load() {
    for recovery in [2, 3, 4, 17, 18, 19, 20, 21, 22, 23, 28, 29] {
        let mut pending = Some((4, "bound attempt"));
        assert!(!cancel_return_for_recovery(8, &mut pending));
        assert!(pending.is_some());
        assert!(cancel_return_for_recovery(recovery, &mut pending));
        assert!(pending.is_none());
        // A later root jump cannot revive the abandoned return.
        assert!(!cancel_return_for_recovery(8, &mut pending));
        assert!(pending.is_none());
    }
    for destination in [0, 5, 6, 8, 9, 12, 13, 14, 15, 16] {
        let mut pending = Some(4);
        assert!(!cancel_return_for_recovery(destination, &mut pending));
        assert_eq!(pending, Some(4));
    }
}

pub fn capture_party_slots(
    units: impl IntoIterator<Item = (String, i32, i32)>,
) -> Result<std::collections::BTreeMap<String, i32>, String> {
    let mut slots = std::collections::BTreeMap::new();
    for (pid, index, force) in units {
        if !matches!(force, 0 | 3) {
            continue;
        }
        if pid.is_empty() || index < 0 || slots.insert(pid.clone(), index).is_some() {
            return Err(pid);
        }
    }
    Ok(slots)
}
pub fn launch_allowed(chapter: u8, sequence: i32, active: u8, exiting: bool) -> bool {
    (1..=3).contains(&chapter) && sequence == 4 && active == 0 && !exiting
}

#[cfg(feature = "campaign")]
pub use engage_ap_campaign_core::mission::chapter_id;
#[cfg(not(feature = "campaign"))]
pub fn chapter_id(mission: u8) -> String { format!("CID_M{mission:03}") }

pub fn expanded_launch_allowed(chapter:u8,sequence:i32,active:u8,exiting:bool)->bool{
    supported_battle(chapter)&&sequence==4&&active==0&&!exiting
}

/// Shared native boundary for launch, mission exit, and DeathLink. AP contract
/// access checks still decide whether a particular run can enter the route.
pub fn supported_battle(mission: u8) -> bool {
    if (1..=26).contains(&mission) { return true; }
    #[cfg(feature = "campaign")]
    {
        engage_ap_campaign_core::locations::paralogue(mission).is_some()
            || engage_ap_campaign_core::dlc_routes::route(mission).is_some()
    }
    #[cfg(not(feature = "campaign"))]
    {
        matches!(mission, 101..=127)
    }
}

#[cfg(feature = "campaign")]
pub fn carried_loot_supported(mission: u8) -> bool {
    engage_ap_campaign_core::loot::catalogue().iter().any(|row| {
        row.location.mission == mission
            && (row.kind == engage_ap_campaign_core::loot::Kind::Drop
                || std::iter::once(&row.source).chain(&row.alternate_sources)
                    .any(|source| source.recovery_pid.is_some()))
    })
}

/// Native recollection teardown must finish before changing its destination.
#[cfg(feature = "mission-runtime")]
pub fn xenologue_return_allowed(mission: u8, cid: &str, completed: bool, recollection_active: bool, destination: i32, sequence: i32) -> bool {
    engage_ap_campaign_core::dlc_routes::is_xenologue(mission) && cid == chapter_id(mission) && completed && !recollection_active
        && (matches!(destination, 6 | 8) || (destination == 0 && sequence == 1))
}

/// Completion and matching post-battle exploration are required before allowing
/// native empty-CID continuation or consuming a world-map exit.
pub fn completed_exploration(active:u8,cid:&str,completed_save_seen:bool,sequence:i32)->bool{
    completed_save_seen && ((1..=25).contains(&active) || matches!(active, 101..=121)) && cid==chapter_id(active) && sequence==5
}
pub fn post_save_map_exit_allowed(active:u8,cid:&str,completed_save_seen:bool,destination:i32,sequence:i32)->bool{
    destination==6 && completed_exploration(active,cid,completed_save_seen,sequence)
}
/// These routes can finish without post-battle exploration. Their verified clear can
/// enter the hub or world map directly after the chapter-save prompt.
pub fn direct_clear_exit(active:u8,cid:&str,completed:bool,destination:i32)->bool{
    completed && matches!(active,10|11|21|22|101..=121) && cid==chapter_id(active) && matches!(destination,6|8)
}
/// The native root can also take label 0 and resolve to Somniel internally.
/// Retire the attempt once the game actually reports that hub sequence.
pub fn direct_completed_hub(active:u8,cid:&str,completed:bool,sequence:i32)->bool{
    sequence==4 && direct_clear_exit(active,cid,completed,8)
}
/// Chapters 10 and 21 resolve label 0 from sequence 1 into the next chapter
/// after the clear prompt. Intercept before it changes the current chapter.
pub fn chained_continue_exit(active: u8, cid: &str, completed: bool, destination: i32, sequence: i32) -> bool {
    matches!(active,10|21) && cid==format!("CID_M{active:03}") && completed && destination==0 && sequence==1
}
pub fn post_save_return_allowed(
    active: u8,
    cid: &str,
    completed_save_seen: bool,
    destination: i32,
    sequence: i32,
) -> bool {
    (matches!(destination,0|8)||(active==4&&destination==6)) && completed_exploration(active,cid,completed_save_seen,sequence)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn baseline_rejects_ambiguous_owned_units_but_excludes_map_guests_and_enemies() {
        let row = |index, force| ("same_pid".to_owned(), index, force);
        let slots = capture_party_slots([row(4, 3), row(5, 1), row(6, 2)]).unwrap();
        assert_eq!(slots.get("same_pid"), Some(&4));
        assert!(capture_party_slots([row(4, 3), row(5, 0)]).is_err());
        assert!(capture_party_slots([row(-1, 3)]).is_err());
    }
    #[test]
    fn each_mission_is_independent_but_only_from_idle_hub() {
        for chapter in 0..=26 {
            for sequence in 0..=7 {
                for active in 0..=3 {
                    for exiting in [false, true] {
                        assert_eq!(
                            launch_allowed(chapter, sequence, active, exiting),
                            [1, 2, 3].contains(&chapter)
                                && sequence == 4
                                && active == 0
                                && !exiting
                        );
                    }
                }
            }
        }
    }
    #[test]
    fn expanded_routes_keep_idle_hub_and_matching_completed_return_boundaries(){
        for m in 4..=25{
            assert!(!launch_allowed(m,4,0,false));assert!(expanded_launch_allowed(m,4,0,false));
            assert!(!expanded_launch_allowed(m,3,0,false));assert!(!expanded_launch_allowed(m,4,1,false));assert!(!expanded_launch_allowed(m,4,0,true));
            assert!(post_save_return_allowed(m,&format!("CID_M{m:03}"),true,8,5));
            assert!(!post_save_return_allowed(m,"CID_M001",true,8,5));assert!(!post_save_return_allowed(m,&format!("CID_M{m:03}"),false,8,5));
        }
        assert!(expanded_launch_allowed(26,4,0,false));
        assert!(!expanded_launch_allowed(27,4,0,false));
    }
    #[test]
    fn elusia_native_hub_retires_only_its_completed_attempt(){
        assert!(direct_completed_hub(11,"CID_M011",true,4));
        assert!(direct_completed_hub(10,"CID_M010",true,4));
        assert!(!direct_completed_hub(11,"CID_M011",true,1));
        assert!(!direct_completed_hub(11,"CID_M011",false,4));
        assert!(!direct_completed_hub(11,"CID_M010",true,4));
        assert!(!direct_completed_hub(9,"CID_M009",true,4));
    }
    #[test]
    fn chapter10_continuation_is_redirected_only_after_matching_clear_prompt() {
        assert!(chained_continue_exit(10, "CID_M010", true, 0, 1));
        assert!(!chained_continue_exit(10, "CID_M010", false, 0, 1));
        assert!(!chained_continue_exit(10, "CID_M010", true, 15, 0));
        assert!(!chained_continue_exit(10, "CID_M010", true, 0, 3));
        assert!(!chained_continue_exit(10, "CID_M011", true, 0, 1));
        assert!(!chained_continue_exit(11, "CID_M011", true, 0, 1));
        assert!(chained_continue_exit(21, "CID_M021", true, 0, 1));
        assert!(!chained_continue_exit(21, "CID_M021", false, 0, 1));
        assert!(!chained_continue_exit(21, "CID_M022", true, 0, 1));
        assert!(!chained_continue_exit(22, "CID_M022", true, 0, 1));
        assert!(direct_completed_hub(22, "CID_M022", true, 4));
        assert!(!direct_clear_exit(22, "CID_M022", false, 8));
    }
    #[test]
    fn return_waits_for_completed_save_prompt_and_matching_attempt() {
        assert!(!post_save_return_allowed(1, "CID_M001", false, 0, 5));
        assert!(!post_save_return_allowed(1, "CID_M001", true, 15, 0));
        assert!(!post_save_return_allowed(1, "CID_M002", true, 0, 5));
        assert!(!post_save_return_allowed(0, "CID_M000", true, 0, 5));
        for mission in 1..=3 {
            let cid = format!("CID_M{mission:03}");
            assert!(post_save_return_allowed(mission, &cid, true, 0, 5));
            assert!(post_save_return_allowed(mission, &cid, true, 8, 5));
            assert!(!post_save_return_allowed(mission, &cid, false, 8, 5));
            for sequence in [0, 1, 2, 3, 4, 6, 7] {
                assert!(!post_save_return_allowed(mission, &cid, true, 0, sequence));
            }
        }
    }
}

#[cfg(test)]
mod v2_saved_allies{
    use super::*;
    #[test]fn retry_reindexes_unique_restored_owned_actor_despite_old_slot_reuse(){
        assert_eq!(refreshed_owned_index(Some(1),true,[(11,3),(9,2),(10,1)]),Some(11));
        assert_eq!(refreshed_owned_index(Some(1),true,[(4,0)]),Some(4));
    }
    #[test]fn stale_baseline_never_adopts_guests_duplicates_unowned_or_unknown_pids(){
        assert_eq!(refreshed_owned_index(Some(1),true,[(11,2)]),None);
        assert_eq!(refreshed_owned_index(Some(1),true,[(11,3),(12,0)]),None);
        assert_eq!(refreshed_owned_index(Some(1),false,[(11,3)]),None);
        assert_eq!(refreshed_owned_index(None,true,[(11,3)]),None);
        assert_eq!(refreshed_owned_index(Some(-1),true,[(11,3)]),None);
        assert_eq!(refreshed_owned_index(Some(1),true,[(-1,3)]),None);
    }
    #[test]
    fn owned_allies_restore_their_index_without_adopting_temporary_npcs(){
        assert_eq!(baseline_force(2,true,true),3);assert_eq!(baseline_force(2,false,true),2);assert_eq!(baseline_force(2,true,false),2);
        let rows=vec![("owned".into(),7,baseline_force(2,true,true)),("npc".into(),8,baseline_force(2,false,true))];
        let map=capture_party_slots(rows).unwrap();assert_eq!(map.len(),1);assert_eq!(map["owned"],7);
        assert!(capture_party_slots(vec![("same".into(),7,0),("same".into(),8,baseline_force(2,true,true))]).is_err());
    }
}

#[cfg(test)]
#[test]fn authored_world_map_exit_consumes_only_matching_completed_exploration(){
 assert!(post_save_map_exit_allowed(4,"CID_M004",true,6,5));
 assert!(!post_save_map_exit_allowed(4,"CID_M004",false,6,5));
 assert!(!post_save_map_exit_allowed(4,"CID_M005",true,6,5));
 assert!(!post_save_map_exit_allowed(4,"CID_M004",true,6,4));
 assert!(!post_save_map_exit_allowed(4,"CID_M004",true,8,5));
 assert!(!completed_exploration(0,"CID_M004",true,5));
}

#[cfg(test)]
#[test]fn chapter_four_world_map_exit_returns_to_somniel_only_after_verified_exploration(){
 assert!(post_save_return_allowed(4,"CID_M004",true,6,5));
 for (mission,cid,complete,destination,sequence) in [(4,"CID_M004",false,6,5),(4,"CID_M005",true,6,5),(4,"CID_M004",true,6,4),(5,"CID_M005",true,6,5)]{
  assert!(!post_save_return_allowed(mission,cid,complete,destination,sequence));
 }
}
