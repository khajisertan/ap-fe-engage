//! Replay the Switch client's production patch interpreter against private reference files.
//! Arguments: input folder (scripts/, AssetTable.xml, Item.xml), expected outputs folder.
//! Expected output filenames are the recipe keys, e.g. m001.txt, assettable, item.
#[path = "../../engage-client/src/runtime_patch_bytes.rs"]
#[allow(dead_code)]
mod runtime_patch_bytes;

use runtime_patch_bytes::{apply, Recipe};
use std::{collections::BTreeMap, env, fs, path::PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args_os().skip(1).map(PathBuf::from);
    let inputs = args.next().ok_or("missing input folder")?;
    let expected = args.next().ok_or("missing expected outputs folder")?;
    if args.next().is_some() {
        return Err("expected two folders".into());
    }
    let recipes: BTreeMap<String, Recipe> = serde_json::from_str(include_str!(
        "../../engage-client/patches/runtime/engage-2.0.0.json"
    ))?;
    let mut paths = BTreeMap::from([
        ("assettable".to_owned(), inputs.join("AssetTable.xml")),
        ("item".to_owned(), inputs.join("Item.xml")),
    ]);
    for entry in fs::read_dir(inputs.join("scripts"))? {
        let path = entry?.path();
        if path.extension().and_then(|ext| ext.to_str()) == Some("lua") {
            let key = format!("{}.txt", path.file_stem().unwrap().to_string_lossy().to_lowercase());
            if paths.insert(key.clone(), path).is_some() {
                return Err(format!("ambiguous original for {key}").into());
            }
        }
    }
    for (key, recipe) in &recipes {
        let original = fs::read(paths.get(key).ok_or_else(|| format!("missing {key}"))?)?;
        let result = apply(&original, recipe)?.ok_or_else(|| format!("{key} already patched"))?;
        if result != fs::read(expected.join(key))? {
            return Err(format!("byte comparison failed for {key}").into());
        }
        if apply(&result, recipe)?.is_some() || apply(b"wrong source", recipe).is_ok() {
            return Err(format!("hash guards failed for {key}").into());
        }
    }
    println!("Verified {} byte-identical outputs, repeat loads and wrong-source rejection.", recipes.len());
    Ok(())
}
