// Native reward attempts are updated in battle and participate in rewind.
use engage_ap_campaign_core::{run::Binding,mission_rewards::Ledger};

pub fn pack(body:&str, binding:&Binding)->Result<String,&'static str>{
    let mut ledger=Ledger::parse(body,&binding.key())?;
    ledger.binding=binding.id();
    serde_json::to_string(&ledger).map_err(|_|"mission_reward_serialize_failed")
}

pub fn unpack(body:&str, binding:&Binding)->Result<String,&'static str>{
    let key=binding.key();
    let mut ledger=Ledger::parse(body,&binding.id())?;
    ledger.binding=key;
    serde_json::to_string(&ledger).map_err(|_|"mission_reward_serialize_failed")
}

#[cfg(test)]
mod tests {
    use super::*;
    use engage_ap_campaign_core::run::Contract;
    #[test]
    fn native_reward_history_roundtrips_only_the_matching_slot(){
        let mut b=Binding{seed:"arrival".into(),team:0,slot:1,contract:Contract::current("arrival",Default::default()).unwrap()};
        let mut ledger=Ledger::new(b.key());
        ledger.begin(4,5,false).unwrap();
        let raw=serde_json::to_string(&ledger).unwrap();
        let compact=pack(&raw,&b).unwrap();
        assert!(compact.len()<raw.len());
        assert!(unpack(&raw,&b).is_err());
        assert_eq!(unpack(&compact,&b).unwrap(),raw);
        b.slot=2;
        assert!(unpack(&compact,&b).is_err());
        assert!(unpack(&raw,&b).is_err());
    }
}
