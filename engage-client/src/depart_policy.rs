//! Presentation grouping only; eligibility remains with the shared mission owner.
pub const GROUPS: &[(&str, &[u8])] = &[
 ("Opening", &[1,2,3]), ("Firene 1", &[4,5,6]), ("Brodia", &[7,8,9]),
 ("Elusia 1", &[10,11]), ("Solm 1", &[12,13,14]), ("Solm 2", &[15,16]),
 ("Firene 2", &[17]), ("Elusia 2", &[18,19,20]), ("Lythos", &[21,22]),
 ("Gradlon", &[23,24,25]), ("Paralogues", &[101,102,103,104,105,106,107,108,109,110,111,112,113,114,115]),
 ("Divine Paralogues", &[116,117,118,119,120,121]), ("Fell Xenologue", &[122,123,124,125,126,127]),
 ("Final Battle", &[26]),
];
pub fn enabled(mission:u8,divine:bool,xenologue:bool)->bool {
 match mission {1..=26|101..=115=>true,116..=121=>divine,122..=127=>xenologue,_=>false}
}

#[derive(Default, Clone, Copy)]
pub struct CheckProgress {
    pub total: usize,
    pub remaining: usize,
    pub ready: bool,
}

impl CheckProgress {
    pub fn include_mission(&mut self, total: usize, remaining: usize, accessible: bool) {
        self.total += total;
        self.remaining += remaining;
        self.ready |= accessible && remaining > 0;
    }

    pub fn complete(self) -> bool {
        self.total > 0 && self.remaining == 0
    }

    pub fn label(self, name: &str, checkmark: bool) -> String {
        if self.complete() {
            let mark = if checkmark { "✓" } else { "[Done]" };
            format!("{name} {mark}")
        } else if self.remaining > 0 {
            format!("{name} [{}]", self.remaining)
        } else {
            name.into()
        }
    }

    pub fn help(self) -> String {
        if self.total == 0 {
            "Choose a mission group.".into()
        } else if self.complete() {
            "All checks found.".into()
        } else if !self.ready {
            format!("Checks left: {}. All are in locked missions.", self.remaining)
        } else {
            format!("Checks left: {}. A mission is available.", self.remaining)
        }
    }
}
#[cfg(test)]mod tests{
 use super::*;use std::collections::BTreeSet;
 #[test]fn every_route_is_present_once(){
  let all:Vec<u8>=GROUPS.iter().flat_map(|(_,m)|m.iter().copied()).collect();
  let unique:BTreeSet<_>=all.iter().copied().collect();
  assert_eq!(all.len(),unique.len());assert_eq!(unique,(1..=26).chain(101..=127).collect());
 }
 #[test]fn independent_dlc_options_do_not_hide_other_routes(){
  for divine in [false,true]{for xenologue in [false,true]{
   assert!((1..=26).chain(101..=115).all(|m|enabled(m,divine,xenologue)));
   assert!((116..=121).all(|m|enabled(m,divine,xenologue)==divine));
   assert!((122..=127).all(|m|enabled(m,divine,xenologue)==xenologue));
  }}assert!(!enabled(0,true,true));
 }
}

// The group uses exactly the same access decisions as its mission rows.
pub fn group_access(missions:impl IntoIterator<Item=u8>,mut access:impl FnMut(u8)->Result<(),String>)->Result<(),String>{
 let mut first=None;
 for mission in missions{match access(mission){Ok(())=>return Ok(()),Err(reason)=>{if first.is_none(){first=Some(reason);}}}}
 Err(first.unwrap_or_else(||"No available missions.".into()))
}
pub fn lock_subtitle(reason:&str)->String{
 if let Some(key)=reason.strip_prefix("Receive and apply ").and_then(|s|s.strip_suffix(" before launching this mission")){
  format!("Requires {key}.")
 }else{reason.to_owned()}
}
pub fn mission_help(access:Result<(),String>)->String{
 match access{Ok(())=>"Launch this mission. Replays remain available.".into(),Err(reason)=>lock_subtitle(&reason)}
}
#[cfg(test)]mod access_tests{
 use super::*;
 #[test]fn partial_groups_remain_accessible(){assert!(group_access([7,8,9],|m|if m==8{Ok(())}else{Err("Locked".into())}).is_ok());}
 #[test]fn locked_group_uses_first_mission_requirement(){assert_eq!(group_access([7,8],|m|Err(format!("Locked {m}"))),Err("Locked 7".into()));assert!(group_access([],|_|Ok(())).is_err());}
 #[test]fn key_subtitles_preserve_stage_count(){assert_eq!(lock_subtitle("Receive and apply two Elusia Keys before launching this mission"),"Requires two Elusia Keys.");assert_eq!(lock_subtitle("Requires 5 story clears"),"Requires 5 story clears");}
 #[test]fn only_accessible_unfinished_missions_count_as_ready(){
  let mut progress=CheckProgress::default();
  assert!(!progress.complete());
  progress.include_mission(2,0,true);
  assert!(progress.complete());
  progress.include_mission(3,2,false);
  assert!(!progress.complete());
  assert!(!progress.ready);
  progress.include_mission(4,1,true);
  assert_eq!(progress.remaining,3);
  assert!(progress.ready);
 }
 #[test]fn labels_distinguish_pending_complete_and_no_checks(){
  let mut checks=CheckProgress::default();
  assert_eq!(checks.label("Chapter 4",true),"Chapter 4");
  checks.include_mission(2,1,false);
  assert_eq!(checks.label("Chapter 4",true),"Chapter 4 [1]");
  let complete=CheckProgress {total:2,remaining:0,ready:false};
  assert_eq!(complete.label("Chapter 4",true),"Chapter 4 ✓");
  assert_eq!(complete.label("Chapter 4",false),"Chapter 4 [Done]");
 }
}

#[test]
fn mission_help_reflects_each_access_snapshot(){
 let mut updates=[Err("Locked".to_string()),Ok(())].into_iter();
 assert_eq!(mission_help(updates.next().unwrap()),"Locked");
 assert_eq!(mission_help(updates.next().unwrap()),"Launch this mission. Replays remain available.");
}
