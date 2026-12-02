//! Disposable H1/M5 observations. Does not create, remove or rewrite save proof.
//! Negative probes call the ordinary production entry points on an unbound or
//! foreign save and compare native state immediately before and after.
use engage::app::{
    gameuserdata::{GameUserData,IGameUserDataMethods}, gamevariable::IGameVariableMethods,
    singletonclass_1::ISingletonClass_1Methods, unit::{IUnit,IUnitMethods}, unitpool::UnitPool,
    persondata::IPersonDataMethods,jobdata::IJobDataMethods,
    transporter::Transporter,itemdata::ItemData,structdata_1::{StructData_1,IStructData_1Methods},
    chapterdata::{ChapterData,IChapterDataMethods},
};
use engage_ap_runtime::{general_network,worker};
use serde_json::{json,Value};
use sha2::{Digest,Sha256};
use std::{fs,collections::BTreeMap,sync::Mutex,time::{Duration,Instant}};
use unity::Cast;

const KEYS:[&str;4]=["G_APCampaignLedger","G_APFreshStartV1","G_APShopPendingV1","G_APMissionRewardsV1"];
static LAST:Mutex<Option<Instant>>=Mutex::new(None);
/// One-shot local history for exercising the real 128-event page boundary.
pub fn seed_chat_paging(key: &str) {
    let path = format!("{}/chat-paging-fixture.txt", crate::DIRECTORY);
    let Ok(target) = fs::read_to_string(&path) else { return };
    let Ok(binding) = serde_json::from_str::<engage_ap_campaign_core::run::Binding>(key) else { return };
    if target.trim() != format!("{}:{}:{}", binding.seed, binding.team, binding.slot) { return; }
    if fs::remove_file(path).is_err() { return; }
    let mut history = engage_ap_runtime::ap_log::state().lock().unwrap();
    for index in 1..=140 {
        history.push(key, &format!("Paging check {index:03} of 140"));
    }
}
fn fingerprint(bytes:&[u8])->Value {json!({"bytes":bytes.len(),"sha256":format!("{:x}",Sha256::digest(bytes))})}

pub(crate) fn snapshot()->Result<Value,String>{
    let user=GameUserData::get_instance();if user.is_null(){return Err("No native save".into());}
    let vars=user.get_variable();if vars.is_null(){return Err("Native save variables unavailable".into());}
    let mut markers=BTreeMap::new();
    for key in KEYS {let value=if vars.is_exist(key){let text=vars.get_string(key);if text.is_null(){return Err(format!("Unreadable {key}"));}Some(text.to_string())}else{None};markers.insert(key,value);}
    let pool=UnitPool::s_units();if pool.is_null(){return Err("Native unit pool unavailable".into());}
    let mut roster=BTreeMap::new();
    for unit in pool.iter().filter(|u|!u.is_null()&&matches!(u.get_force_type().value,0|3|4)){
        let person=unit.get_person();if person.is_null()||person.get_pid().is_null(){continue;}
        let job=unit.get_job();
        roster.insert(person.get_pid().to_string(),json!({"index":unit.get_index(),"force":unit.get_force_type().value,
            "class":if job.is_null(){String::new()}else{job.get_jid().to_string()},"level":unit.get_level(),"exp":unit.get_exp(),"sp":unit.get_skill_point(),"hp":unit.get_hp(),
            "capabilities":(0..11).map(|i|unit.get_capability(i,false)).collect::<Vec<_>>(),
            "inventory":fingerprint(&crate::native_inventory_snapshot::unit_bytes(unit.m_item_list())?)}));
    }
    let mut counts=BTreeMap::new();
    for (name,id) in [("Vulnerary","IID_傷薬"),("Second Seal","IID_チェンジプルフ")]{
        let data=StructData_1::<ItemData>::try_get(id.into());if data.is_null(){return Err("Fixture item metadata unavailable".into());}
        counts.insert(name,Transporter::get_item_count(data));
    }
    let mut funded=BTreeMap::new();
    for mission in [4u8,5,8,14,20]{
        let cid=format!("CID_M{mission:03}");let flag=format!("G_Cleared_M{mission:03}");
        let chapter=StructData_1::<ChapterData>::try_get(cid.as_str().into());
        if chapter.is_null(){return Err("Funded chapter metadata unavailable".into());}
        funded.insert(mission,json!({"cleared":vars.is_exist(flag.as_str())&&vars.get_bool(flag.as_str()),"recommended_level":chapter.get_recommended_level()}));
    }
    Ok(json!({"sequence":user.get_sequence().value,"active_mission":crate::routing::active_mission(),"markers":markers,"time_crystal":crate::time_crystal::qualification_snapshot(),"roster":roster,"convoy_counts":counts,"funded_chapters":funded,
        "resources":{"gold":user.get_gold(),"bond_fragments":user.get_piece_of_bond(),"iron":user.get_refine_iron(),"steel":user.get_refine_steel(),"silver":user.get_refine_silver()},
        "convoy":fingerprint(&crate::native_inventory_snapshot::convoy_bytes()?)}))
}

fn save_kind(before:&Value,binding:&str)->String{
    let markers=&before["markers"];
    if let Some(body)=markers["G_APCampaignLedger"].as_str(){
        let saved:Value=serde_json::from_str(body).unwrap_or(Value::Null);
        return if saved["binding"].as_str()==Some(binding){"bound"}else{"foreign"}.into();
    }
    if KEYS[..2].iter().all(|key|markers[*key].is_null()){"unbound".into()}else{"partial".into()}
}

fn execute(request:&Value)->Result<Value,String>{
    if request.as_object().is_none_or(|o|o.len()!=5){return Err("Invalid admission fixture fields".into());}
    let nonce=request["nonce"].as_str().ok_or("Missing nonce")?;
    if nonce.is_empty()||nonce.len()>80{return Err("Invalid nonce".into());}
    let run=general_network::snapshot().map_err(|e|e.to_string())?.ok_or("Connect to the fixture room first")?;
    if request["seed"].as_str()!=Some(run.binding.seed.as_str()){return Err("Admission fixture room changed".into());}
    if !crate::campaign::idle()||request["sequence"].as_i64()!=Some(4){return Err("Wait for idle Somniel".into());}
    let operation=request["operation"].as_str().ok_or("Missing operation")?;
    let expected=request["kind"].as_str().ok_or("Missing save kind")?;
    let before=snapshot()?;let kind=save_kind(&before,&run.binding.key());
    if expected!="any"&&expected!=kind{return Err(format!("Expected {expected} save; observed {kind}"));}
    if operation=="snapshot"{return Ok(json!({"kind":kind,"binding":run.binding.id(),"received":run.items.len(),"local_checks":run.local_checks,"server_checks":run.server_checks,"distinct_story_clears":run.distinct_story_clears(),"native":before}));}
    if !matches!(kind.as_str(),"unbound"|"foreign"){return Err("Negative probes require an unbound or foreign save".into());}
    let accepted=match operation{
        "bind_probe"=>crate::general_grants::admission_probe(),
        "delivery_probe"=>crate::general_grants::apply_network(),
        _=>return Err("Unknown admission fixture operation".into()),
    };
    let after=snapshot()?;let unchanged=before==after;
    worker::log("admission_fixture_refusal",json!({"kind":kind,"operation":operation,"accepted":accepted,"native_unchanged":unchanged}));
    Ok(json!({"kind":kind,"accepted":accepted,"native_unchanged":unchanged,"before":before,"after":after,"binding":run.binding.id()}))
}

pub fn tick(){
    {let Ok(mut last)=LAST.try_lock()else{return;};if last.is_some_and(|t|t.elapsed()<Duration::from_millis(500)){return;}*last=Some(Instant::now());}
    if !crate::native_toasts::gamedata_ready(){return;}
    let path=format!("{}/admission-fixture-request.json",crate::DIRECTORY);
    if !std::path::Path::new(&path).try_exists().unwrap_or(false){return;}
    let result=(||->Result<Value,String>{
        let body=fs::read(&path).map_err(|e|e.to_string())?;fs::remove_file(&path).map_err(|e|e.to_string())?;
        if body.len()>2048{return Err("Admission request too large".into());}
        let request:Value=serde_json::from_slice(&body).map_err(|e|e.to_string())?;
        let result=execute(&request);Ok(json!({"nonce":request["nonce"],"result":result.as_ref().ok(),"error":result.as_ref().err()}))
    })();
    let response=result.unwrap_or_else(|error|json!({"error":error}));
    worker::log("admission_fixture_command",response.clone());
    let _=fs::write(format!("{}/admission-fixture-response.json",crate::DIRECTORY),response.to_string());
}
