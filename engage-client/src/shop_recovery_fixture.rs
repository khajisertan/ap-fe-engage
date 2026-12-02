//! Explicit commands for the isolated native shop recovery fixture.
//! This module is compiled only into the separately named fixture binary.
use engage::app::{
    gameuserdata::{GameUserData, IGameUserDataMethods},
    singletonclass_1::ISingletonClass_1Methods,
};
use engage_ap_runtime::{campaign as ui, worker};
use serde_json::json;
use std::{fs, sync::Mutex, time::{Duration, Instant}};
use unity::{Cast, ClassIdentity, SystemObject};
use engage::{
    tm_pro::tmp_text::{TMP_Text, ITMP_TextMethods},
    unity_engine::{component::IComponentMethods, object_2::{Object_2, IObject_2Methods}, transform::ITransformMethods},
};

static LAST: Mutex<Option<Instant>> = Mutex::new(None);
static FAULT: Mutex<Option<String>> = Mutex::new(None);

fn inspect_ui() -> Result<serde_json::Value, String> {
    let ty = unity::SystemType::from_il2cpp_type(TMP_Text::class().raw().get_type())
        .ok_or("Text type unavailable")?;
    let objects = Object_2::find_objects_of_type(ty);
    if objects.is_null() { return Err("Text objects unavailable".into()); }
    let mut rows = Vec::new();
    for object in objects.iter().take(2048) {
        let Some(text) = object.try_cast::<TMP_Text>() else { continue; };
        let value = text.get_text();
        if value.is_null() { continue; }
        let value = value.to_string();
        if value != "0" && value != "-1500" { continue; }
        let mut transform = IComponentMethods::get_transform(text);
        let mut path = Vec::new();
        for _ in 0..12 {
            if transform.is_null() { break; }
            let name = transform.get_name();
            path.push(if name.is_null() { String::new() } else { name.to_string() });
            transform = transform.get_parent();
        }
        rows.push(json!({"text":value,"path":path,"address":text.as_instance().as_ptr() as usize}));
        if rows.len() == 64 { break; }
    }
    let result = json!({"labels":rows});
    worker::log("shop_fixture_active_text", result.clone());
    Ok(result)
}

struct Request {
    nonce: String,
    binding: String,
    expected_gold: i32,
    expected_owed: u32,
    operation: String,
}

impl Request {
    fn parse(body: &[u8]) -> Result<Self, String> {
        let value: serde_json::Value = serde_json::from_slice(body).map_err(|error| error.to_string())?;
        let object = value.as_object().ok_or("Invalid shop fixture object")?;
        if object.len() != 5 { return Err("Invalid shop fixture fields".into()); }
        Ok(Self {
            nonce: value["nonce"].as_str().ok_or("Missing fixture nonce")?.into(),
            binding: value["binding"].as_str().ok_or("Missing fixture binding")?.into(),
            expected_gold: value["expected_gold"].as_i64().and_then(|gold| i32::try_from(gold).ok()).ok_or("Invalid expected gold")?,
            expected_owed: value["expected_owed"].as_u64().and_then(|gold| u32::try_from(gold).ok()).ok_or("Invalid expected debt")?,
            operation: value["operation"].as_str().ok_or("Missing fixture operation")?.into(),
        })
    }
}

pub fn fault(stage: &str) -> Result<(), &'static str> {
    let mut fault = FAULT.lock().map_err(|_| "Shop fixture unavailable")?;
    if fault.as_deref() == Some(stage) {
        *fault = None;
        worker::log("shop_fixture_fault", json!({"stage":stage}));
        return Err("Injected shop fixture interruption");
    }
    Ok(())
}

fn execute(request: &Request) -> Result<serde_json::Value, String> {
    if request.nonce.is_empty() || request.nonce.len() > 80 || !crate::campaign::idle() {
        return Err("Invalid shop fixture request or scene".into());
    }
    let run = crate::general_grants::shop_snapshot()?;
    if run.binding.id() != request.binding || !run.binding.contract.shopsanity() {
        return Err("Shop fixture campaign mismatch".into());
    }
    let user = GameUserData::get_instance();
    let (owed, pending) = crate::shopsanity::fixture_account(user, &run)?;
    if pending || owed != request.expected_owed || user.get_gold() != request.expected_gold {
        return Err("Shop fixture balance or transaction changed".into());
    }
    match request.operation.as_str() {
        "inspect_ui" => { return inspect_ui(); },
        "status" => {},
        "set_500" | "set_2500" => {
            if !run.shop_purchases.is_empty() || owed != 0 {
                return Err("Setup gold requires a run with no tracked purchases".into());
            }
            let amount = if request.operation == "set_500" { 500 } else { 2500 };
            user.set_gold(amount);
            if user.get_gold() != amount { return Err("Fixture gold readback failed".into()); }
        }
        "income_1800" => {
            let amount = user.get_gold().checked_add(1800).ok_or("Fixture gold overflow")?;
            if amount > engage_ap_campaign_core::resources::cap_200("gold")? as i32 {
                return Err("Fixture gold exceeds native cap".into());
            }
            user.set_gold(amount);
            if user.get_gold() != amount { return Err("Fixture income readback failed".into()); }
            crate::shopsanity::reconcile(user, &run)?;
        }
        "before_check" | "after_check" => {
            let mut fault = FAULT.lock().map_err(|_| "Shop fixture unavailable")?;
            if fault.is_some() { return Err("Shop fixture fault already armed".into()); }
            *fault = Some(request.operation.clone());
        }
        _ => return Err("Unknown shop fixture operation".into()),
    }
    let (owed, pending) = crate::shopsanity::fixture_account(user, &run)?;
    crate::shopsanity::refresh_visible_gold();
    let display = inspect_ui()?;
    Ok(json!({"gold":user.get_gold(),"owed":owed,"pending":pending,"operation":request.operation,"display":display}))
}

pub fn tick() {
    {
        let Ok(mut last) = LAST.try_lock() else { return; };
        if last.is_some_and(|last| last.elapsed() < Duration::from_millis(500)) { return; }
        *last = Some(Instant::now());
    }
    let path = format!("{}/shop-fixture-request.json", crate::DIRECTORY);
    if !std::path::Path::new(&path).try_exists().unwrap_or(false) { return; }
    // Save loading can reach idle Somniel before its campaign is selected.
    // Keep a queued request intact until a store is available.
    if !matches!(engage_ap_runtime::general_network::snapshot(), Ok(Some(_))) {
        return;
    }
    let result = (|| -> Result<serde_json::Value, String> {
        let body = fs::read(&path).map_err(|error| error.to_string())?;
        // Consume before any mutation. A failed or missing response must be
        // investigated rather than resubmitted with the same intent.
        fs::remove_file(&path).map_err(|error| error.to_string())?;
        if body.len() > 2048 { return Err("Shop fixture request too large".into()); }
        let request = Request::parse(&body)?;
        let result = execute(&request);
        Ok(json!({"nonce":request.nonce,"result":result.as_ref().ok(),"error":result.as_ref().err()}))
    })();
    let body = match result {
        Ok(body) => body,
        Err(error) => json!({"error":error}),
    };
    worker::log("shop_fixture_command", body.clone());
    let _ = fs::write(format!("{}/shop-fixture-response.json", crate::DIRECTORY), body.to_string());
    if body.get("error").is_some_and(|error| !error.is_null()) {
        ui::notice("Shop fixture command failed. Stop for log review.");
    } else {
        ui::notice("Shop fixture command applied.");
    }
}
