use engage_ap_campaign_core::{mission::Context,run::{Run,Contract,Binding},NetworkItem};
#[test]
fn active_and_completed_context_resume_only_matching_save_binding_chapter_and_sequence(){
    let contract=Contract::current("mission-context",Default::default()).unwrap();
    for mission in 1..=3{
        let c=Context::start("bound".into(),&contract,mission).unwrap();let cid=format!("CID_M{mission:03}");
        let body=c.encode().unwrap();let restored=Context::parse(&body,"bound").unwrap();
        for seq in [1,2,3,5,7]{assert_eq!(restored.resume(&cid,seq),Ok(mission));}
        assert!(restored.resume(&cid,4).is_err());assert!(restored.resume("CID_M026",3).is_err());assert!(Context::parse(&body,"foreign").is_err());
        let mut won=restored;won.completed=true;assert_eq!(won.resume(&cid,4),Ok(0));assert_eq!(won.resume(&cid,5),Ok(mission));
    }
    for mission in [0,27,122]{assert!(Context::start("bound".into(),&contract,mission).is_err());}
    assert_eq!(Context::idle("bound".into()).resume("CID_M003",4),Ok(0));assert!(Context::idle("bound".into()).resume("CID_M003",3).is_err());
    assert!(Context::parse(r#"{"schema":1,"binding":"bound","mission":0,"completed":true}"#,"bound").is_err());
    assert!(Context::parse(r#"{"schema":1,"binding":"bound","mission":1,"completed":false,"recover":true}"#,"bound").is_err());
}
#[test]
fn mission_ownership_uses_only_acknowledged_prefix_not_newly_received_unlocks(){
let mut run=Run::new(Binding{seed:"mission".into(),team:0,slot:1,contract:engage_ap_campaign_core::run::Contract{contract_version:27,catalogue_version:2,catalogue_sha256:engage_ap_campaign_core::contract_digest::current(),scope:"campaign".into(),stat_policy:"personal-class-rounded-v1".into(),randomize_dlc_classes:false,..engage_ap_campaign_core::run::Contract::current(&("mission"),Default::default()).unwrap()}}).unwrap();
    run.receive(0,&[6300007,6300113,6300007,6300113].map(|item|NetworkItem{item,location:-1,player:2,flags:0})).unwrap();
    assert_eq!(run.ownership(0).unwrap().characters.len(),4);assert_eq!(run.ownership(0).unwrap().emblems.len(),1);
    assert_eq!(run.ownership(1).unwrap().characters.len(),5);assert_eq!(run.ownership(1).unwrap().emblems.len(),1);
    assert_eq!(run.ownership(2).unwrap(),run.ownership(4).unwrap());assert!(run.ownership(5).is_err());
}
