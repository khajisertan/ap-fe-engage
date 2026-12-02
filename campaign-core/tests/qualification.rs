use engage_ap_campaign_core::{diagnostics::linked_alear_existing as linked,resources,catalogue};

#[test]
fn linked_diagnostic_never_recreates_acknowledged_or_uncertain_objects(){
    let applied=serde_json::json!({"schema":1,"binding":"fixture","phase":"applied"}).to_string();
    assert_eq!(linked(None,"fixture",false),Ok(false));
    assert!(linked(None,"fixture",true).is_err());
    assert_eq!(linked(Some(&applied),"fixture",true),Ok(true));
    assert!(linked(Some(&applied),"fixture",false).is_err());
    assert!(linked(Some(&applied),"other",true).is_err());
    for body in ["{",r#"{"schema":1,"binding":"fixture","phase":"pending"}"#,
        r#"{"schema":1,"binding":"fixture","phase":"applied","recover":true}"#,
        r#"{"schema":2,"binding":"fixture","phase":"applied"}"#]{
        for exists in [false,true]{assert!(linked(Some(body),"fixture",exists).is_err());}
    }
}

#[test]
fn every_native_resource_cap_accepts_exact_boundary_and_rejects_overflow(){
    for row in &catalogue::catalogue().resources {
        let cap=resources::cap_200(&row.id).unwrap();let amount=row.diagnostic_quantity;
        assert_eq!(resources::add_200(&row.id,cap-amount,amount),Ok(cap));
        assert!(resources::add_200(&row.id,cap,amount).is_err());
        assert!(resources::add_200(&row.id,cap-amount+1,amount).is_err());
        assert!(resources::add_200(&row.id,cap+1,1).is_err());
        assert!(resources::add_200(&row.id,0,0).is_err());
    }
    assert!(resources::cap_200("unknown").is_err());
}
