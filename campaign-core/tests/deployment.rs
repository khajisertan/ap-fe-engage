use engage_ap_campaign_core::{catalogue::catalogue,deployment::{Squad,ALEAR,REPLACED}};
use std::collections::BTreeSet;
fn fixture()->(Squad,BTreeSet<String>){
    let members:Vec<_>=catalogue().characters.iter().filter(|c|c.id!=ALEAR&&!REPLACED.contains(&c.id.as_str())).take(3).map(|c|c.id.clone()).collect();
    let s=Squad{schema:1,binding:"bound".into(),mission:2,members:members.try_into().unwrap()};
    let owned=s.members.iter().cloned().chain([ALEAR.into()]).collect();(s,owned)
}
#[test]fn placement_is_scoped_and_does_not_require_owning_replaced_characters(){
    let (s,owned)=fixture();let s=Squad::parse(&serde_json::to_string(&s).unwrap(),"bound",&owned).unwrap();
    for mission in 0..=26{for force in 0..=7{for (i,pid) in REPLACED.iter().enumerate(){
        assert_eq!(s.replacement(mission,force,pid),if mission==2&&force==0{Some(s.members[i].as_str())}else{None});
    }}}
    assert_eq!(s.replacement(2,0,ALEAR),Some(ALEAR));
    for mission in 0..=26{for force in 0..=7{assert_eq!(s.replacement(mission,force,ALEAR),if mission==2&&force==0{Some(ALEAR)}else{None});}}
    for pid in ["PID_M002_ルミエル","","PID_セリーヌ"]{assert_eq!(s.replacement(2,0,pid),None);}
}
#[test]fn explicit_placement_preserves_difficulty_and_never_enables_creation(){
    use engage_ap_campaign_core::deployment::placement_flags;
    for flags in 1..=7{let got=placement_flags(flags).unwrap();assert_eq!(got&7,flags);assert_eq!(got&0x300,0x100);assert_eq!(got&8,0);}
    for flags in [0,-1,8,15,135,263,519,775,1024,1031]{assert!(placement_flags(flags).is_err());}
}
#[test]fn malformed_wrong_binding_missing_duplicate_and_alear_substitution_fail(){
    let (s,owned)=fixture();let body=serde_json::to_string(&s).unwrap();
    assert!(Squad::parse(&body,"other",&owned).is_err());
    assert!(Squad::parse("{}","bound",&owned).is_err());
    for member in [ALEAR.to_string(),s.members[1].clone(),"PID_enemy".into()]{let mut bad=s.clone();bad.members[0]=member;assert!(Squad::parse(&serde_json::to_string(&bad).unwrap(),"bound",&owned).is_err());}
    let mut missing=owned.clone();missing.remove(&s.members[0]);assert!(Squad::parse(&body,"bound",&missing).is_err());
    missing=owned.clone();missing.remove(ALEAR);assert!(Squad::parse(&body,"bound",&missing).is_err());
    let mut extra=serde_json::to_value(&s).unwrap();extra["automatic_grant"]=true.into();assert!(Squad::parse(&extra.to_string(),"bound",&owned).is_err());
    for (schema,mission) in [(0,2),(1,1),(1,3)]{let mut bad=s.clone();bad.schema=schema;bad.mission=mission;assert!(Squad::parse(&serde_json::to_string(&bad).unwrap(),"bound",&owned).is_err());}
}
