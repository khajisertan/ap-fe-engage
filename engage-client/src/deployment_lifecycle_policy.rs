//! Do not write a replacement table using restoration data from an old map.
#[derive(Debug, PartialEq, Eq)]
pub enum Cleanup { Restore, RetireUnloaded, RetireReplaced, RefuseChanged }
pub fn cleanup(source:usize, live:Option<usize>, rows_match:bool)->Cleanup {
    match live {
        None=>Cleanup::RetireUnloaded,
        Some(id) if id!=source=>Cleanup::RetireReplaced,
        Some(_) if !rows_match=>Cleanup::RefuseChanged,
        Some(_)=>Cleanup::Restore,
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn unload_and_replacement_never_authorize_writes(){
        assert_eq!(cleanup(17,None,true),Cleanup::RetireUnloaded);
        assert_eq!(cleanup(17,Some(23),true),Cleanup::RetireReplaced);
    }
    #[test]fn same_table_requires_the_staged_rows_to_be_unchanged(){
        assert_eq!(cleanup(17,Some(17),false),Cleanup::RefuseChanged);
        assert_eq!(cleanup(17,Some(17),true),Cleanup::Restore);
    }
}
