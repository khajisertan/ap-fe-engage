use engage_ap_campaign_core::resources::{cap_200,add_200};
#[test]
fn audited_setter_limits_defer_whole_rewards_at_and_near_cap(){
    for (id,cap,quantity) in [("gold",9_999_999,1000),("bond_fragments",9_999_999,100),("iron",9_999,10),("steel",9_999,5),("silver",9_999,1)] {
        assert_eq!(cap_200(id).unwrap(),cap);assert_eq!(add_200(id,cap-quantity,quantity).unwrap(),cap);
        assert!(add_200(id,cap,quantity).is_err());assert!(add_200(id,cap-quantity+1,quantity).is_err());
        assert_eq!(add_200(id,0,quantity).unwrap(),quantity);
    }
    assert!(cap_200("unknown").is_err());assert!(add_200("gold",u32::MAX,1000).is_err());
}
