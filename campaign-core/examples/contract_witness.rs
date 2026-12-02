fn main(){
    use engage_ap_campaign_core::contract_digest as digest;
    if let Some(path)=std::env::args().nth(1){
        let contracts:Vec<engage_ap_campaign_core::run::Contract>=serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        let result=contracts.into_iter().map(|c|{
            c.validate().unwrap();
            serde_json::json!({"scope":c.scope,"codes":c.locations().iter().map(|l|l.code).collect::<Vec<_>>()})
        }).collect::<Vec<_>>();
        println!("{}",serde_json::to_string(&result).unwrap());return;
    }
    println!("{}",serde_json::json!({"version":digest::VERSION,"digest":digest::current(),"inputs":digest::INPUTS.iter().map(|(name,_)|*name).collect::<Vec<_>>()}));
}
