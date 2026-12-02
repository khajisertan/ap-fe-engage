//! Isolated qualification policy; not a production receipt or recovery adapter.
/// Return true only for a verified prior diagnostic grant. Missing/pending or
/// foreign state never authorizes recreation of an acknowledged permanent item.
pub fn linked_alear_existing(body:Option<&str>,binding:&str,native_exists:bool)->Result<bool,&'static str>{
    match body {
        None if !native_exists=>Ok(false),
        None=>Err("qualification_linked_untracked_object"),
        Some(body)=>{
            let expected=serde_json::json!({"schema":1,"binding":binding,"phase":"applied"});
            let state:serde_json::Value=serde_json::from_str(body).map_err(|_|"qualification_linked_state_corrupt")?;
            if state!=expected{return Err("qualification_linked_pending_or_foreign");}
            if !native_exists{return Err("qualification_linked_owned_object_missing");}
            Ok(true)
        }
    }
}
