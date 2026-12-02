use engage_ap_campaign_core::catalogue::{catalogue,plan,ClassOptions};
#[test]fn persisted_plan_cannot_point_to_an_unrelated_promotion_or_omit_it(){
    let c=catalogue();
    for person in &c.characters {
        let p=plan("promotion-integrity",0,&person.id,ClassOptions::default(),&[]).unwrap();
        let base=c.classes.iter().find(|j|j.id==p.base_class).unwrap();
        if base.max_level<=20{
            let mut missing=p.clone();missing.promoted_class=None;assert!(missing.validate().is_err());
            let unrelated=c.classes.iter().find(|j|j.tier==1&&!base.promotions.contains(&j.id)&&j.id!=person.native_class).unwrap();
            let mut bad=p.clone();bad.promoted_class=Some(unrelated.id.clone());assert!(bad.validate().is_err());
        }else{
            let mut bad=p.clone();bad.promoted_class=Some(c.classes.iter().find(|j|j.tier==1).unwrap().id.clone());assert!(bad.validate().is_err());
        }
    }
}
