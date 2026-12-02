//! One compatibility fingerprint over explicitly named data and policy inputs.
use sha2::{Digest,Sha256};
use std::sync::OnceLock;
pub const VERSION:u8=27;
pub const MANIFEST:&str=include_str!("../../worlds/fe_engage/contract_manifest.json");
include!(concat!(env!("OUT_DIR"),"/contract_inputs.rs"));

pub fn normalize(name:&str,body:&[u8])->Result<Vec<u8>,&'static str>{
    let text=std::str::from_utf8(body).map_err(|_|"contract_input_not_utf8")?;
    let text=text.replace("\r\n","\n").replace('\r',"\n");
    Ok(text.into_bytes())
}

pub fn calculate(manifest:&[u8],inputs:impl IntoIterator<Item=(&'static str,Vec<u8>)>)->Result<String,&'static str>{
    let mut hash=Sha256::new();hash.update(b"engage-contract-v1\0");
    for (name,body) in std::iter::once(("contract_manifest.json",manifest.to_vec())).chain(inputs) {
        let body=normalize(name,&body)?;
        hash.update((name.len() as u64).to_be_bytes());hash.update(name.as_bytes());
        hash.update((body.len() as u64).to_be_bytes());hash.update(body);
    }
    Ok(format!("{:x}",hash.finalize()))
}
pub fn current()->String{
    static HASH:OnceLock<String>=OnceLock::new();
    HASH.get_or_init(|| {
        calculate(MANIFEST.as_bytes(), INPUTS.iter().map(|(name, body)| (*name, body.to_vec())))
            .expect("embedded contract inputs")
    }).clone()
}
pub fn supported_scope(scope:&str)->bool{
    matches!(scope,"campaign"|"campaign-shopsanity"|"campaign-divine"|"campaign-divine-shopsanity"
        |"campaign-xenologue"|"campaign-xenologue-shopsanity"|"campaign-xenologue-divine"|"campaign-xenologue-divine-shopsanity")
}
