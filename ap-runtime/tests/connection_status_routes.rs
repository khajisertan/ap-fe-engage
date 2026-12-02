use engage_ap_runtime::{campaign,connection_status as status};
#[test]
fn real_save_error_and_delivery_error_routes_both_clear_to_transport(){
    status::set_transport("Connected; campaign receipts synced");
    // SaveLoaded/missions::loaded uses delivery_status BEFORE the menu's
    // automatic delivery tick uses delivery_blocked. This was the missed path.
    let message=campaign::friendly_error("campaign_save_identity_mismatch");
    campaign::delivery_status(&message);
    campaign::delivery_blocked("campaign_save_identity_mismatch");
    assert_eq!(status::current(),message);
    campaign::clear_delivery_error();
    assert_eq!(status::current(),"Connected; campaign receipts synced");
    // A newer transport failure must survive a matching-save error clear.
    campaign::delivery_status(&message);
    status::set_transport("TLS failed: check hostname and certificate trust");
    campaign::clear_delivery_error();
    assert_eq!(status::current(),"TLS failed: check hostname and certificate trust");
    status::set_transport("Disconnected");
    campaign::delivery_status("Bind the matching save first");
    campaign::clear_delivery_error();
    assert_eq!(status::current(),"Disconnected");
}
