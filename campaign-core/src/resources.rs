//! Setter limits audited against the user's Engage 2.0.0 executable.
//! Generated SDK Max* static accessors are not used for these literal limits.
pub fn cap_200(id:&str)->Result<u32,&'static str> {
    match id {"gold"|"bond_fragments"=>Ok(9_999_999),"iron"|"steel"|"silver"=>Ok(9_999),_=>Err("catalogue_resource_unknown")}
}
pub fn add_200(id:&str,current:u32,amount:u32)->Result<u32,&'static str>{
    crate::catalogue::checked_resource_add(current,amount,cap_200(id)?)
}
