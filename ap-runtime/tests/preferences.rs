#[path = "../src/preferences.rs"]
mod preferences;
use preferences::{load, save, Preferences};
#[test]
fn password_roundtrip_clear_and_old_preferences_compatibility() {
    let path = std::env::temp_dir().join(format!("engage-prefs-{}.json", std::process::id()));
    let first = Preferences {
        server: "ws://first:1/".into(),
        slot: "first".into(),
        password: Some("disposable-test-password".into()),
        trusted_ca_der: None,
    };
    save(&path, &first).unwrap();
    assert_eq!(load(&path).unwrap().password, first.password);
    let second = Preferences {
        server: "wss://second:443/".into(),
        slot: "second".into(),
        password: None,
        trusted_ca_der: None,
    };
    save(&path, &second).unwrap();
    let restored = load(&path).unwrap();
    assert_eq!(restored.server, second.server);
    assert_eq!(restored.slot, second.slot);
    let body = std::fs::read_to_string(&path).unwrap();
    assert!(!body.contains("disposable-test-password"));
    assert!(restored.password.is_none());
    std::fs::write(&path, br#"{"server":"ws://old:1/","slot":"old","trusted_ca_der":null}"#).unwrap();
    assert!(load(&path).unwrap().password.is_none());
    std::fs::write(&path, b"{partial").unwrap();
    assert!(load(&path).is_err());
    std::fs::remove_file(path).unwrap();
}

#[test]fn authenticated_profiles_are_per_identity_and_missing_or_corrupt_profiles_are_optional(){
 let root=std::env::temp_dir().join(format!("engage-associated-{}",std::process::id()));std::fs::create_dir_all(&root).unwrap();
 let a="a".repeat(64);let b="b".repeat(64);
 let p=Preferences{server:"localhost:63193".into(),slot:"A".into(),password:Some("test".into()),trusted_ca_der:None};
 assert!(preferences::associated(&root,&a).is_err());preferences::remember(&root,&a,&p).unwrap();
 let mut q=p.clone();q.slot="B".into();q.server="other:1".into();preferences::remember(&root,&b,&q).unwrap();
 assert_eq!(preferences::associated(&root,&a).unwrap().slot,"A");assert_eq!(preferences::associated(&root,&b).unwrap().slot,"B");
 assert!(preferences::profile_path(&root,"../escape").is_err());std::fs::write(preferences::profile_path(&root,&a).unwrap(),b"{broken").unwrap();
 assert!(preferences::associated(&root,&a).is_err());assert!(preferences::associated(&root,&b).is_ok());std::fs::remove_dir_all(root).unwrap();
}
