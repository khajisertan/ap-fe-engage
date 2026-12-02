//! Recovery warnings queued at failure and shown by the native modal UI.
//! Never changes save variables, receipt history, rewards, or recovery latches.
use crate::recovery_notice_policy::{Kind, PendingNotice};
use engage::app::{basicdialog::{BasicDialog, IBasicDialogMethods},
    basicdialogitemno::{BasicDialogItemNo, IBasicDialogItemNoMethods},
    basicmenu::{BasicMenu, BasicMenu_Result, IBasicMenu, IBasicMenuMethods},basicmenuitem::BasicMenuItem,
    mainmenusequence::MainMenuSequence_TopMenuSequence_Menu,
    mainsequence::MainSequence,procinst::{IProcInstMethods,ProcInst},
    gameuserdata::{GameUserData,IGameUserDataMethods},singletonclass_1::ISingletonClass_1Methods};
use engage::system::collections::generic::list_1::{List_1,IList_1Methods};
use engage_ap_runtime::worker;
use std::{fs,io::{Read,Write},sync::{Mutex,atomic::{AtomicBool,AtomicU8,Ordering}},time::{Instant,Duration}};
use unity::{Cast,FromIlInstance,OptionalMethod,SystemObject};

const FILE:&str="recovery-notice.json";
static STATE:Mutex<PendingNotice>=Mutex::new(PendingNotice::new());
static READY:AtomicBool=AtomicBool::new(false);
static LAST:Mutex<Option<Instant>>=Mutex::new(None);
static WAITING:Mutex<Option<String>>=Mutex::new(None);
// A still-active failure must not reopen its dialog every delivery tick after OK.
// Only a real save load/new game starts a new notification episode.
static SEEN:AtomicU8=AtomicU8::new(0);
fn path()->String{format!("{}/{FILE}",worker::directory())}
pub fn initialize(){
    if MainSequence::get_current_2_method_info().method_ptr as usize != unity::module_base()+0x1edd390 {
        worker::log("recovery_notice_ui_unavailable",serde_json::json!({"method":"MainSequence.GetCurrent"}));return;
    }
    let loaded=(||->std::io::Result<Option<Vec<u8>>>{
        let path=path();if !std::path::Path::new(&path).try_exists()?{return Ok(None);}
        let mut bytes=Vec::new();fs::File::open(path)?.take(1025).read_to_end(&mut bytes)?;Ok(Some(bytes))
    })();
    match loaded {
        Ok(Some(body))=>match PendingNotice::restore(&body){
            Ok(state)=>{
                if let Some(kind)=state.kind(){SEEN.fetch_or(1 << kind as u8,Ordering::Relaxed);}
                *STATE.lock().unwrap()=state;worker::log("recovery_notice_restored",serde_json::json!({}));
            },
            Err(error)=>worker::log("recovery_notice_file_invalid",serde_json::json!({"error":error})),
        },
        Ok(None)=>{},
        Err(error)=>worker::log("recovery_notice_read_failed",serde_json::json!({"error":error.to_string()})),
    }
    READY.store(true,Ordering::Release);
}
fn persist(bytes:Option<&[u8]>)->std::io::Result<()> {
    let Some(bytes)=bytes else {
        return match fs::remove_file(path()) {Err(error) if error.kind()==std::io::ErrorKind::NotFound=>Ok(()),result=>result};
    };
    fs::create_dir_all(worker::directory())?;let mut file=fs::File::create(path())?;
    file.write_all(bytes)?;file.sync_all()
}
fn queue(kind:Kind){
    let bit=1 << kind as u8;
    if SEEN.fetch_or(bit,Ordering::Relaxed)&bit!=0{return;}
    let bytes={let mut state=STATE.lock().unwrap();state.queue_kind(kind);state.encode().unwrap()};
    let saved=persist(Some(&bytes));
    worker::log("recovery_notice_queued",serde_json::json!({"kind":kind.name(),"persist_error":saved.err().map(|e|e.to_string())}));
}
pub fn chapter_clear_failed(){queue(Kind::ChapterClear);}
pub fn loot_failed(){queue(Kind::Loot);}
pub fn delivery_failed(){queue(Kind::Delivery);}
pub fn save_loaded(){
    SEEN.store(0,Ordering::Relaxed);
    STATE.lock().unwrap().presentation_reset();
}
extern "C" fn acknowledge(item:BasicDialogItemNo,_:OptionalMethod)->BasicMenu_Result{
    let result=unsafe{BasicDialogItemNo::a_call(item.as_instance())};
    let bytes={let mut state=STATE.lock().unwrap();state.acknowledge();state.encode()};
    let error=persist(bytes.as_deref()).err().map(|e|e.to_string());
    worker::log("recovery_notice_acknowledged",serde_json::json!({"notification_only":true,"remove_error":error}));
    result
}
fn title_menu(report_waiting:bool)->Option<BasicMenu>{
    let current=MainSequence::get_current_2();let mut classes=Vec::new();
    for parents in [true,false] {
        let mut proc=current;
        for _ in 0..24 {
            if proc.is_null(){break;}
            classes.push(format!("{}:{}",if parents{"parent"}else{"child"},proc.get_class().raw().get_name()));
            if let Some(menu)=proc.try_cast::<MainMenuSequence_TopMenuSequence_Menu>() {
                let menu=unsafe{menu.cast::<BasicMenu>()};
                let child=!menu.get_child().is_null();let content=!menu.m_menu_content().is_null();
                let opening=menu.is_opening();let closing=menu.is_closing();let closed=menu.is_closed();
                let ready=!child&&content&&!opening&&!closing&&!closed;
                if ready{return Some(menu);}
                classes.push(format!("menu_state:child={child},content={content},opening={opening},closing={closing},closed={closed}"));
                if report_waiting {waiting("title_menu_not_ready",classes);}return None;
            }
            proc=if parents{proc.get_super()}else{proc.get_child()};
        }
    }
    if report_waiting {waiting("waiting_for_title_menu",classes);}
    None
}
fn waiting(reason:&str,classes:Vec<String>){
    let detail=serde_json::json!({"reason":reason,"classes":classes});let text=detail.to_string();
    let mut last=WAITING.lock().unwrap();if last.as_ref()==Some(&text){return;}*last=Some(text);drop(last);
    worker::log("recovery_notice_waiting",detail);
}
fn gameplay_parent()->Option<ProcInst>{
    let user=GameUserData::get_instance();
    if user.is_null()||!matches!(user.get_sequence().value,2..=5){return None;}
    let mut proc=MainSequence::get_current_2();
    // Resolve the live tree each frame; retain no managed process/menu pointer.
    for depth in 0..24 {
        if proc.is_null(){return None;}
        let parent=proc.get_super();
        if parent.is_null(){break;}
        if depth==23{return None;}
        proc=parent;
    }
    let mut classes=Vec::new();let mut gameplay=false;
    for _ in 0..48 {
        if proc.is_null(){break;}
        let name=proc.get_class().raw().get_name();classes.push(name.to_string());
        if proc.try_cast::<BasicDialog>().is_some(){
            waiting("waiting_for_existing_dialog",classes);return None;
        }
        gameplay|=matches!(name.as_str(),"MapSequence"|"MapSequenceHuman"|"HubSequence"|"SortieSequence");
        if gameplay&&proc.get_child().is_null(){
            if let Some(menu)=proc.try_cast::<BasicMenu>() {
                if !menu.m_menu_content().is_null()&&!menu.is_opening()&&!menu.is_closing()&&!menu.is_closed(){return Some(proc);}
            } else if matches!(name.as_str(),"MapSequenceHuman"|"HubSequence") {
                return Some(proc);
            }
        }
        proc=proc.get_child();
    }
    waiting("waiting_for_gameplay_dialog_parent",classes);None
}
pub fn poll(){
    if !READY.load(Ordering::Acquire)||!STATE.lock().unwrap().wants_dialog(){return;}
    {let Ok(mut last)=LAST.try_lock()else{return;};if last.is_some_and(|t|t.elapsed()<Duration::from_millis(250)){return;}*last=Some(Instant::now());}
    let Some(kind)=STATE.lock().unwrap().kind()else{return;};
    // Use the established title parent there, but do not wait for title or a
    // manually opened menu in battle/hub. Wait only for native UI/script safety.
    let user=GameUserData::get_instance();
    let in_game=!user.is_null()&&matches!(user.get_sequence().value,2..=5);
    let (parent,at_title)=if let Some(menu)=title_menu(!in_game) {
        (unsafe{menu.cast::<ProcInst>()},true)
    } else if in_game {
        let Some(parent)=gameplay_parent()else{return;};(parent,false)
    } else {return;};
    let Some(item)=BasicDialogItemNo::instantiate()else{return;};
    IBasicDialogItemNoMethods::ctor_2(item,"OK");
    item.override_class().override_virtual_method("ACall",unity::method_info!(acknowledge,0));
    let items=List_1::<BasicMenuItem>::new();items.add(item.into());
    let dialog=BasicDialog::create_basic_dialog_bind(parent,items);
    if dialog.is_null(){return;}
    dialog.set_text(kind.message(at_title));
    STATE.lock().unwrap().dialog_created();
    worker::log("recovery_notice_dialog_created",serde_json::json!({"parent":parent.get_class().raw().get_name(),"kind":kind.name(),"at_title":at_title,"native_ack_required":true}));
}
