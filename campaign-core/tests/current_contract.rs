use engage_ap_campaign_core::{contract_digest as digest,run::Contract,catalogue::ClassOptions};

#[test]
fn only_current_version_scope_and_digest_are_accepted(){
    let contract=Contract::current("current-contract",ClassOptions::default()).unwrap();
    contract.validate().unwrap();
    for version in 0..=u8::MAX {
        if version==digest::VERSION{continue;}
        let mut other=contract.clone();other.contract_version=version;
        assert_eq!(other.validate(),Err("campaign_version_unsupported"));
    }
    let mut other=contract.clone();other.catalogue_sha256="0".repeat(64);
    assert_eq!(other.validate(),Err("campaign_version_unsupported"));
    let mut other=contract.clone();other.scope="unknown".into();
    assert_eq!(other.validate(),Err("campaign_version_unsupported"));
    let spec:serde_json::Value=serde_json::from_str(digest::MANIFEST).unwrap();
    assert_eq!(spec["contract_version"],digest::VERSION);
    for scope in spec["scopes"].as_array().unwrap(){
        let mut variant=contract.clone();variant.scope=scope.as_str().unwrap().into();variant.validate().unwrap();
    }
}

#[test]
fn every_declared_input_changes_the_fingerprint_and_crlf_does_not(){
    let original = digest::calculate(digest::MANIFEST.as_bytes(),
        digest::INPUTS.iter().map(|(name, body)| (*name, body.to_vec()))).unwrap();
    assert_eq!(digest::current(), original);
    for (changed,_) in digest::INPUTS {
        let inputs=digest::INPUTS.iter().map(|(name,body)|{
            let mut data=body.to_vec();if name==changed {data.push(b' ');}
            (*name,data)
        });
        assert_ne!(digest::calculate(digest::MANIFEST.as_bytes(),inputs).unwrap(),original,"{changed}");
    }
    let crlf=|body:&[u8]|String::from_utf8(body.to_vec()).unwrap().replace("\r\n","\n").replace('\n',"\r\n").into_bytes();
    assert_eq!(digest::calculate(&crlf(digest::MANIFEST.as_bytes()),digest::INPUTS.iter().map(|(name,body)|(*name,crlf(body)))).unwrap(),original);
    assert!(digest::normalize("invalid",&[255]).is_err());
}

#[test]
fn current_features_are_independent_and_starters_remain_exact(){
    let mut contract=Contract::current("current-contract",ClassOptions::default()).unwrap();
    assert!(!contract.shopsanity()&&!contract.divine_paralogues()&&!contract.fell_xenologue());
    contract.scope="campaign-shopsanity".into();assert!(contract.shopsanity()&&!contract.divine_paralogues());
    contract.scope="campaign-divine".into();assert!(!contract.shopsanity()&&contract.divine_paralogues()&&!contract.fell_xenologue());
    contract.scope="campaign-xenologue".into();assert!(contract.fell_xenologue()&&!contract.divine_paralogues());
    contract.validate().unwrap();contract.starting_characters.swap(1,2);
    assert_eq!(contract.validate(),Err("campaign_production_starters_conflict"));
}
