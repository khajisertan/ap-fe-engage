//! Apply build-reviewed edits to Engage's own Lua and XML buffers.
use engage::unity_engine::{object_2::IObject_2Methods, textasset::TextAsset};
use engage_ap_runtime::worker;
use engage::app::{textassetbundle::{ITextAssetBundleMethods, TextAssetBundle}, irawassetbundle_1::{IRawAssetBundle_1, IIRawAssetBundle_1Methods}};
use crate::runtime_patch_bytes::{apply, verify_output, Recipe};
use std::{collections::BTreeMap, sync::{Mutex, OnceLock}};
use unity::{Array, Cast, FromIlInstance, IlNull, OptionalMethod};

static PATCHES: OnceLock<BTreeMap<String, Recipe>> = OnceLock::new();
// Data files are fixed for the process lifetime. Never hold the cache lock
// across a native read: the bundle constructor can reenter our TextAsset hook.
static SCRIPTS: Mutex<BTreeMap<String, Result<(), String>>> = Mutex::new(BTreeMap::new());
static FAILED_ASSET: OnceLock<String> = OnceLock::new();

pub fn failure() -> Option<&'static str> {
    FAILED_ASSET.get().map(String::as_str)
}

pub fn ensure_scripts(cid: Option<&str>) -> Result<(), String> {
    let recipes = PATCHES.get().ok_or("AP script patcher unavailable")?;
    for name in crate::startup_policy::required_scripts(cid) {
        let key = format!("{}.txt", name.to_ascii_lowercase());
        let Some(recipe) = recipes.get(&key) else { continue };
        if let Some(result) = SCRIPTS.lock().unwrap().get(&key).cloned() {
            result?;
            continue;
        }
        let path = format!("Scripts/{name}.txt");
        let result = (|| {
            let bundle = TextAssetBundle::instantiate().ok_or("bundle allocation failed")?;
            ITextAssetBundleMethods::ctor(bundle, path.as_str());
            let bytes = bundle.get_bytes();
            let checked = if bytes.is_null() { Err("script data missing".to_string()) }
                else { verify_output(bytes.as_slice(), recipe) };
            let raw: IRawAssetBundle_1<TextAsset> = bundle.into();
            raw.dispose();
            checked
        })();
        worker::log("campaign_script_preflight", serde_json::json!({"asset":key,"error":result.as_ref().err()}));
        let result = result.map_err(|_| format!("AP script {name} is missing or incompatible. Check the installed campaign files and restart."));
        SCRIPTS.lock().unwrap().insert(key, result.clone());
        result?;
    }
    Ok(())
}

fn replacement(key: &str, input: Array<u8>) -> Option<Array<u8>> {
    let recipe = PATCHES.get()?.get(key)?;
    if !input.is_null() && crate::runtime_patch_bytes::unrelated_asset(key, input.as_slice()) {
        return None;
    }
    let result = if input.is_null() {
        Err("game returned no data".into())
    } else {
        apply(input.as_slice(), recipe)
    };
    let result = match result {
        Ok(Some(output)) => {
            let array = Array::from_slice(&output);
            array.map(Some).ok_or_else(|| "could not allocate patched bytes".to_string())
        }
        Ok(None) => Ok(None),
        Err(reason) => Err(reason),
    };
    match result {
        Ok(array) => {
            worker::log("runtime_asset_patch", serde_json::json!({"asset":key,"applied":array.is_some(),"already_patched":array.is_none()}));
            array
        }
        Err(reason) => {
            // A failed speculative chapter read is reported at Depart. A failure of
            // a previously verified script, or a loaded global table, invalidates admission.
            if !key.ends_with(".txt") || matches!(SCRIPTS.lock().unwrap().get(key), Some(Ok(()))) {
                FAILED_ASSET.get_or_init(|| format!("AP asset {key} failed verification. Check the installed campaign files and restart."));
            }
            worker::log("runtime_asset_patch_failed", serde_json::json!({"asset":key,"reason":reason}));
            println!("[Engage AP] skipped runtime patch {key}: {reason}");
            None
        }
    }
}

// The game's TextAssetBundle.OnLoad reads the Unity TextAsset here. Cobalt
// owns the bundle constructor and database imports. Let those run normally.
#[skyline::hook(offset = 0x3788c50)]
fn ap_read_text_bytes(asset: TextAsset, method: OptionalMethod) -> Array<u8> {
    let input = call_original!(asset, method);
    if asset.is_null() {
        return input;
    }
    let name = asset.get_name();
    if name.is_null() {
        return input;
    }
    let mut key = name.to_string().to_ascii_lowercase();
    if !matches!(key.as_str(), "assettable" | "item" | "job") {
        key.push_str(".txt");
    }
    replacement(&key, input).unwrap_or(input)
}

pub fn compatible() -> bool {
    TextAsset::get_bytes_method_info().method_ptr as usize == unity::module_base() + 0x3788c50
}

pub fn install() {
    let recipes = serde_json::from_str(include_str!("../patches/runtime/engage-2.0.0.json")).expect("build-verified patch recipes");
    if PATCHES.set(recipes).is_ok() {
        skyline::install_hooks!(ap_read_text_bytes);
    }
}
