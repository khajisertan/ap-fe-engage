use std::{env, fs, path::PathBuf};

fn main() {
    let root=PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap()).parent().unwrap().to_path_buf();
    let manifest=root.join("worlds/fe_engage/contract_manifest.json");
    println!("cargo:rerun-if-changed={}",manifest.display());
    let value:serde_json::Value=serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    let policy_path=root.join("worlds/fe_engage/receipt_policy.json");
    let policy:serde_json::Value=serde_json::from_slice(&fs::read(&policy_path).unwrap()).unwrap();
    assert_eq!(policy["schema"],1);
    let receipts=policy["max_receipts"].as_u64().unwrap();
    let bytes=policy["max_journal_bytes"].as_u64().unwrap();
    assert!(receipts>0&&bytes>0);
    println!("cargo:rerun-if-changed={}",policy_path.display());
    let mut output=format!("pub const MAX_RECEIPTS: usize = {receipts};\npub const MAX_JOURNAL_BYTES: usize = {bytes};\npub const INPUTS: &[(&str, &[u8])] = &[\n");
    let mut previous=String::new();
    for entry in value["inputs"].as_array().expect("contract input list") {
        let name=entry.as_str().expect("contract input name");
        assert!(name>previous.as_str()&&!name.contains("..")&&!name.contains('\\')&&!name.starts_with('/'),"contract inputs must be unique, sorted relative paths");
        let path=root.join(name);assert!(path.is_file(),"missing contract input {name}");
        println!("cargo:rerun-if-changed={}",path.display());
        output.push_str(&format!("({name:?}, include_bytes!({:?})),\n",path.to_str().unwrap()));
        previous=name.into();
    }
    output.push_str("];\n");
    fs::write(PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("contract_inputs.rs"),output).unwrap();
}
