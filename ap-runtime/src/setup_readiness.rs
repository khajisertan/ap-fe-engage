//! Empty AP queues have no ReceivedItems reply, even after Sync.
//! Only a validated authentication with no cached prefix may use this path.
pub fn after(current:bool,stage:&str,cached_items:Option<u64>)->bool{
    match stage{
        "connection_attempt"|"connection_ended"|"diagnostic_stopped"|"attempt_limit_reached"=>false,
        "campaign_receipts"=>true,
        "campaign_empty_history_ready"=>cached_items==Some(0),
        _=>current,
    }
}
