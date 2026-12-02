//! Engage 2.0.0 pre-mutation entry guards for AP-bound saves.
use engage::app::{
    basicdialog::{BasicDialog,IBasicDialogMethods}, basicdialogitem::IBasicDialogItem,
    basicmenuitem::BasicMenuItem, bitfield32::IBitField32Methods, chapterdata::IChapterDataMethods,
    gameuserdata::{GameUserData,GameUserData_Statuses,IGameUserDataMethods,IGameUserData_StatusFieldMethods}, gmap::enterchapteryesnodialog::EnterChapterYesNoDialog_Type,
    gmapsequence::{GmapSequence,GmapSequence_EnterChapterSequence,IGmapSequenceMethods},
    gmapspot::{GmapSpot,IGmapSpotMethods}, hubsequence::HubSequence,
    procinst::{ProcInst,IProcInstMethods}, singletonclass_1::ISingletonClass_1Methods,
    yesmenuitem::{YesMenuItem,IYesMenuItemMethods},
};
use engage::system::{action::Action,collections::generic::list_1::{List_1,IList_1Methods},object::Object};
use engage_ap_runtime::{campaign as ui,worker};
use serde_json::json;
use std::cell::Cell;
use unity::{Cast,FromIlInstance,Il2CppString,IlNull,IntPtr,OptionalMethod};
use crate::native_entry_policy::{self as policy,Entry};

const MESSAGE:&str="Archipelago: Return to Somniel and use Depart to launch missions.";
thread_local! {static HUB_PERMIT:Cell<Option<u8>>=const{Cell::new(None)};}
/// Called only after AP Route validated the binding, key, roster and attempt.
/// This token cannot survive a return, cross threads, or authorize another CID.
pub fn queue_validated_hub_chapter(mission:u8){
    let user = GameUserData::get_instance();
    let status = user.get_status();
    // AP returns to the Somniel after native chained chapters. MapEnd has
    // already marked their continuation, which a standalone Depart cannot use.
    if user.is_continued_map() {
        status.clear(status.to_int(GameUserData_Statuses::continued_map()));
        worker::log("ap_depart_continued_map_cleared", json!({"mission": mission}));
    }
    if engage_ap_campaign_core::dlc_routes::is_xenologue(mission) {
        status.clear(status.to_int(GameUserData_Statuses::encount_map()));
        status.set(status.to_int(GameUserData_Statuses::recollection_map()));
    }
    struct Restore<'a>(&'a Cell<Option<u8>>,Option<u8>);
    impl Drop for Restore<'_>{fn drop(&mut self){self.0.set(self.1);}}
    HUB_PERMIT.with(|permit|{
        let _restore=Restore(permit,permit.replace(Some(mission)));
        HubSequence::next_chapter(engage_ap_campaign_core::mission::chapter_id(mission).as_str());
    });
}
fn world_refused(entry:Entry)->bool{
    !policy::permits(crate::general_grants::blocks_missions(),entry,None,"",false)
}
fn spot_cid(spot:GmapSpot)->Option<String>{
    if spot.is_null(){return None;}
    let chapter=spot.get_chapter();if chapter.is_null(){return None;}
    let cid=chapter.get_cid();if cid.is_null(){None}else{Some(cid.to_string())}
}
fn refuse(entry:Entry,requested:Option<String>,dialog_type:Option<i32>){
    let user=GameUserData::get_instance();
    let (cid,sequence)=if user.is_null(){(None,None)}else{
        let chapter=user.get_chapter();
        (if chapter.is_null()||chapter.get_cid().is_null(){None}else{Some(chapter.get_cid().to_string())},Some(user.get_sequence().value))
    };
    ui::notice(MESSAGE);
    worker::log("native_entry_refused",json!({"entry":format!("{entry:?}"),"requested_cid":requested,"dialog_type":dialog_type,"current_cid":cid,"sequence":sequence,"active_mission":crate::routing::active_mission(),"before_native_mutation":true}));
}
#[unity::callback]
extern "C" fn dismiss() {}
fn show_refusal(parent:ProcInst){
    if parent.is_null()||!parent.get_child().is_null(){return;}
    let Some(item)=YesMenuItem::instantiate() else{return;};
    item.ctor(Action::new(Object::null(),IntPtr(dismiss_method_info() as *const _ as *mut ())));
    item.set_m_text("Back".into());
    let items=List_1::<BasicMenuItem>::new();items.add(item.into());
    let dialog=BasicDialog::create_basic_dialog_bind(parent,items);
    if !dialog.is_null(){dialog.set_text(MESSAGE);worker::log("native_entry_refusal_shown",json!({}));}
}

// All five native battle confirmation types share this proc constructor.
// Refuse before even creating its event/dialog; replace it with an inert Back
// dialog bound to the same parent. No supplied decision callback is invoked.
#[skyline::hook(offset=0x1ccf790)]
fn gmap_dialog(parent:ProcInst,spot:GmapSpot,kind:EnterChapterYesNoDialog_Type,decide:Action,method:OptionalMethod){
    if world_refused(Entry::WorldMapDialog){
        refuse(Entry::WorldMapDialog,spot_cid(spot),Some(kind.value));show_refusal(parent);return;
    }
    call_original!(parent,spot,kind,decide,method);
}
// Backstops for direct/native callbacks that bypass dialog construction.
#[skyline::hook(offset=0x2b407a0)]
fn gmap_story(this:GmapSequence,method:OptionalMethod){
    if world_refused(Entry::Story){refuse(Entry::Story,spot_cid(this.get_now_spot()),None);return;}
    call_original!(this,method);
}
#[skyline::hook(offset=0x2b40ba0)]
fn gmap_encounter(this:GmapSequence,method:OptionalMethod){
    if world_refused(Entry::Encounter){refuse(Entry::Encounter,spot_cid(this.get_now_spot()),None);return;}
    call_original!(this,method);
}
#[skyline::hook(offset=0x2b414f0)]
fn gmap_recollection(this:GmapSequence,method:OptionalMethod){
    if world_refused(Entry::Recollection){refuse(Entry::Recollection,spot_cid(this.get_now_spot()),None);return;}
    call_original!(this,method);
}
#[skyline::hook(offset=0x23f1d00)]
fn hub_next_chapter(cid:Il2CppString,method:OptionalMethod){
    let permit=HUB_PERMIT.with(Cell::take);
    if crate::general_grants::blocks_missions(){
        let requested=if cid.is_null(){None}else{Some(cid.to_string())};
        let completed_exit=crate::routing::completed_native_exploration();
        if !policy::permits(true,Entry::HubNextChapter,permit,requested.as_deref().unwrap_or(""),completed_exit){
            refuse(Entry::HubNextChapter,requested,None);return;
        }
        worker::log(if permit.is_some(){"native_entry_ap_route_permitted"}else{"native_entry_completed_exploration_exit_permitted"},json!({"mission":permit,"cid":requested}));
    }
    call_original!(cid,method);
}
pub fn install(){
    let expected=[
        (GmapSequence_EnterChapterSequence::create_bind_method_info().method_ptr as usize,0x1ccf790),
        (GmapSequence::enter_chapter_method_info().method_ptr as usize,0x2b407a0),
        (GmapSequence::enter_encount_method_info().method_ptr as usize,0x2b40ba0),
        (GmapSequence::enter_recollection_method_info().method_ptr as usize,0x2b414f0),
        (HubSequence::next_chapter_method_info().method_ptr as usize,0x23f1d00),
    ];
    if expected.iter().any(|(actual,offset)|*actual!=unity::module_base()+offset){
        worker::log("native_entry_guard_unavailable",json!({"reason":"Native method pointers differ from Engage 2.0.0 audit","offsets":expected.iter().map(|(a,o)|(a.saturating_sub(unity::module_base()),*o)).collect::<Vec<_>>()}));
        return;
    }
    skyline::install_hooks!(gmap_dialog,gmap_story,gmap_encounter,gmap_recollection,hub_next_chapter);
    worker::log("native_entry_guard_ready",json!({"world_map_dialog":true,"direct_story_encounter_recollection":true,"hub_scoped_permit":true,"browsing_unchanged":true}));
}
