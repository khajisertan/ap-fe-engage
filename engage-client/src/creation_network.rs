//! Explicit-marker-gated pre-save AP setup and fresh-game handoff (Engage 2.0.0).

pub(crate) fn supports_start_mode(mode: engage::app::gamemode::GameMode) -> bool {
    use engage::app::gamemode::GameMode;
    mode == GameMode::casual() || mode == GameMode::classic()
}

mod native {
    use engage::app::{basicdialog::{BasicDialog,IBasicDialogMethods},basicdialogitem::IBasicDialogItem,basicmenu::{BasicMenu,IBasicMenu,IBasicMenuMethods},basicmenuitem::{BasicMenuItem,IBasicMenuItem,IBasicMenuItemMethods},
        procinst::{ProcInst,IProcInst,IProcInstMethods},proc::Proc,procdesc::IProcDesc,
        procvoidmethod::ProcVoidMethod,mainmenusequence::{MainMenuSequence,IMainMenuSequence,MainMenuSequence_Label,
        MainMenuSequence_NetworkServiceSelectMenuSequence_Menu_NoMenuItem,MainMenuSequence_NetworkServiceSelectMenuSequence_Menu_YesMenuItem,
        MainMenuSequence_FinalConfirmDialog_YesDialogItem,MainMenuSequence_FinalConfirmDialog_NoDialogItem,
        MainMenuSequence_HistoryInfo_Window,IMainMenuSequence_HistoryInfo_Window,MainMenuSequence_HistoryInfo_InfoKind,IMainMenuSequence_HistoryInfoMethods}};
    use engage::root::{configsequence::ConfigSequence,configmenu::{ConfigMenu,IConfigMenuMethods}};
    use engage::{BasicMenuResult,ProcVoidMethodExt,TitleBar};
    use engage::system::collections::generic::list_1::{List_1,IList_1Methods};
    use engage::tm_pro::tmp_text::ITMP_TextMethods;
    use engage_ap_campaign_core::fresh_start::{Plan,Intent};
    use engage_ap_runtime::{worker,create_setup_connection_menu,setup_connection_ready,setup_connection_host,setup_connection_refresh,setup_connection_cancel,general_network};
    use unity::{Cast,IlInstance,OptionalMethod,SystemObject};
    use std::sync::{Mutex,atomic::{AtomicUsize,Ordering}};
    static SETUP_STATE:AtomicUsize=AtomicUsize::new(usize::MAX);
    static HOST:Mutex<Option<String>>=Mutex::new(None);
    static INTENT:Mutex<Intent>=Mutex::new(Intent::new());
    static ERROR:Mutex<Option<String>>=Mutex::new(None);
    fn armed()->bool{engage_ap_runtime::general_network::enabled()}
    pub fn reset(){INTENT.lock().unwrap().clear();*HOST.lock().unwrap()=None;}
    fn owner(mut p:ProcInst)->Option<MainMenuSequence>{
        for _ in 0..8{if p.is_null(){return None;}if let Some(m)=p.try_cast::<MainMenuSequence>(){return Some(m);}p=p.get_super();}None
    }
    fn back(menu:BasicMenu)->BasicMenuResult{
        reset();setup_connection_cancel();
        if let Some(main)=owner(menu.into()){main.m_history_info().set_history_text(MainMenuSequence_HistoryInfo_InfoKind::network_service(),"Disconnected");}
        worker::log("creation_connection_back",serde_json::json!({"bind_or_grant":false,"native_network_choice_changed":false}));
        BasicMenuResult::close_cancel()
    }
    extern "C" fn b_call(this:BasicMenu,_:OptionalMethod)->BasicMenuResult{back(this)}
    extern "C" fn x_call(_this:BasicMenu,_:OptionalMethod)->BasicMenuResult{BasicMenuResult::new()}
    extern "C" fn initialize(this:ConfigMenu,_:OptionalMethod){
        this.on_initialize();
        let help=ERROR.lock().unwrap().clone().unwrap_or_else(||"Connect to continue. B returns to Network selection.".into());
        TitleBar::open_header("Archipelago",help.as_str(),"");
    }
    fn prepare()->Result<Plan,String>{
        crate::lua_bridge::ensure_ready()?;
        if !setup_connection_ready(){return Err("Connect and synchronize with your AP room first".into());}
        crate::runtime_patches::ensure_scripts(None)?;
        let plan = general_network::with_store(|s|s.prepare_fresh_start()).map_err(|e|e.to_string())?;
        if plan.binding.contract.shopsanity() && !crate::hub_services::shops_ready() {
            return Err("This campaign requires shopsanity, but the AP shop hooks are unavailable. Verify the installed game and AP plugin.".into());
        }
        if (plan.binding.contract.divine_paralogues()
            || plan.binding.contract.fell_xenologue() || plan.binding.contract.randomize_dlc_classes)
            && !engage::app::dlcmanager::DLCManager::has_content(engage::app::dlcmanager::DLCManager_Content::e0())
        {
            return Err("Install the Expansion Pass to start this DLC campaign".into());
        }
        Ok(plan)
    }
    extern "C" fn ap_name(_:BasicMenuItem,_:OptionalMethod)->unity::Il2CppString{"Archipelago".into()}
    extern "C" fn offline_select(this:BasicMenuItem,_:OptionalMethod)->engage::app::basicmenu::BasicMenu_Result{
        reset();setup_connection_cancel();
        unsafe{MainMenuSequence_NetworkServiceSelectMenuSequence_Menu_NoMenuItem::a_call(this)}
    }
    extern "C" fn ap_select(this:BasicMenuItem,_:OptionalMethod)->BasicMenuResult{
        reset();setup_connection_cancel();
        *ERROR.lock().unwrap()=None;
        let parent:ProcInst=this.get_menu().into();
        if let Some(main)=owner(parent){main.m_history_info().set_history_text(MainMenuSequence_HistoryInfo_InfoKind::network_service(),"Disconnected");}
        ConfigSequence::create_bind(parent);
        let child=parent.get_child();if child.is_null(){return BasicMenuResult::se_miss();}
        let descs=child.m_descs();
        if descs.is_null()||descs.len()<=4||descs.get(4).is_null()||descs.get(4).m_type().value!=10{return BasicMenuResult::se_miss();}
        let Some(callback)=ProcVoidMethod::from_fn(child,create_menu)else{return BasicMenuResult::se_miss();};
        descs.set(4,Proc::call_2(callback));
        BasicMenuResult::se_decide()
    }
    extern "C" fn finish_network(_:BasicMenu,_:OptionalMethod)->BasicMenuResult{
        if INTENT.lock().unwrap().armed(){BasicMenuResult::close_cancel()}else{BasicMenuResult::new()}
    }
    extern "C" fn setup_tick(menu:BasicMenu,_:OptionalMethod)->BasicMenuResult{
        setup_connection_refresh(menu);
        let ready=setup_connection_ready();let main=owner(menu.into());
        let state=usize::from(ready)|(usize::from(main.is_some())<<1);
        if SETUP_STATE.swap(state,Ordering::Relaxed)!=state{worker::log("creation_setup_poll",serde_json::json!({"ready":ready,"owner_found":main.is_some(),"source":"connection_row"}));}
        if !ready{return BasicMenuResult::new();}
        let Some(main)=main else{return BasicMenuResult::new();};
        let result=(||->Result<(),String>{
            if !super::supports_start_mode(main.m_game_mode()){return Err("Choose Casual or Classic for this Archipelago game.".into());}
            let plan=prepare()?;
            INTENT.lock().unwrap().arm(main.as_instance().as_ptr() as usize,&plan);
            let host=setup_connection_host();
            *HOST.lock().unwrap()=Some(host.to_string());
            main.set_m_is_network_service(false);main.set_m_is_network_login_once(false);
            main.set_m_next_sequence(MainMenuSequence_Label::final_confirm());
            main.m_history_info().set_history_text(MainMenuSequence_HistoryInfo_InfoKind::network_service(),"Archipelago");
            // Match native NoMenuItem::ACall: set text, then reveal the finished
            // history window (0x2304590 -> 0x24a9460; 0x23045a8 -> 0x24a93c0).
            main.m_history_info().show_window(MainMenuSequence_HistoryInfo_InfoKind::network_service());
            worker::log("fresh_start_intent_armed",serde_json::json!({"plan_id":plan.id(),"automatic_return":true}));Ok(())
        })();
        match result{
            Ok(())=>BasicMenuResult::close_cancel(),
            Err(e)=>{let mut last=ERROR.lock().unwrap();if last.as_ref()!=Some(&e){
                engage_ap_runtime::campaign::delivery_blocked(&e);
                worker::log("fresh_start_refused",serde_json::json!({"stage":"intent","reason":e}));*last=Some(e);
            }BasicMenuResult::new()}
        }
    }
    extern "C" fn create_menu(parent:ProcInst,_:OptionalMethod){
        let Some(menu)=create_setup_connection_menu(parent,setup_tick)else{worker::log("creation_connection_failed",serde_json::json!({"stage":"config_menu_unavailable"}));return;};
        menu.override_class().override_virtual_method("BCall",unity::method_info!(b_call,0));
        menu.override_class().override_virtual_method("XCall",unity::method_info!(x_call,0));
        SETUP_STATE.store(usize::MAX,Ordering::Relaxed);
        menu.override_class().override_virtual_method("OnInitialize",unity::method_info!(initialize,0));
        worker::log("creation_connection_menu_ready",serde_json::json!({"version":env!("CARGO_PKG_VERSION"),"rows":5,"native_login_used":false,"save_binding_used":false}));
    }
    #[skyline::hook(offset=0x1b68f00)]
    fn network_menu(parent:ProcInst,content:IlInstance,method:OptionalMethod){
        reset();call_original!(parent,content,method);
        if !armed()||!crate::native_toasts::gamedata_ready(){return;}
        let Some(menu)=parent.get_child().try_cast::<BasicMenu>()else{return;};
        let list=menu.m_full_menu_item_list();
        for i in 0..list.get_count(){let row=list.get_item(i);
            if row.try_cast::<MainMenuSequence_NetworkServiceSelectMenuSequence_Menu_YesMenuItem>().is_some(){
                row.override_class().override_virtual_method("GetName",unity::method_info!(ap_name,0));
                row.override_class().override_virtual_method("ACall",unity::method_info!(ap_select,0));
            }else if row.try_cast::<MainMenuSequence_NetworkServiceSelectMenuSequence_Menu_NoMenuItem>().is_some(){
                row.override_class().override_virtual_method("ACall",unity::method_info!(offline_select,0));
            }
        }
        menu.override_class().override_virtual_method("CustomCall",unity::method_info!(finish_network,0));
        worker::log("creation_native_network_choices",serde_json::json!({"rows":list.get_count()}));
    }
    #[skyline::hook(offset=0x1b686c0)]
    fn history_text(window:MainMenuSequence_HistoryInfo_Window,text:unity::Il2CppString,method:OptionalMethod){
        let host=if window.m_info_kind()==MainMenuSequence_HistoryInfo_InfoKind::network_service(){HOST.lock().unwrap().clone()}else{None};
        if let Some(host)=host{
            let widget=window.m_history_text();if !widget.is_null(){
                widget.set_rich_text(false);widget.set_enable_auto_sizing(true);
                widget.set_font_size_min(14.0);widget.set_enable_word_wrapping(false);
                widget.set_overflow_mode(engage::tm_pro::textoverflowmodes::TextOverflowModes::ellipsis());
            }
            let text:unity::Il2CppString=format!("Archipelago - {host}").as_str().into();call_original!(window,text,method);
        }else{call_original!(window,text,method);}
    }
    fn validate_start(this:MainMenuSequence,consume:bool)->Result<Plan,String>{
        if !super::supports_start_mode(this.m_game_mode()){return Err("Choose Casual or Classic for this Archipelago game".into());}
        let plan=prepare()?;
        let mut intent=INTENT.lock().unwrap();
        if !intent.take(this.as_instance().as_ptr() as usize,&plan).map_err(str::to_owned)?{
            return Err("AP start was cancelled. Choose Cancel and reconnect.".into());
        }
        if !consume{intent.arm(this.as_instance().as_ptr() as usize,&plan);}
        Ok(plan)
    }
    // Guard the actual Start button before native farewell animation/fade.
    // Resolve its native method through the generated metadata binding.
    #[skyline::hook(offset=MainMenuSequence_FinalConfirmDialog_YesDialogItem::a_call_method_info().method_ptr as usize - unity::module_base())]
    fn ap_final_start_guard(this:BasicMenuItem,method:OptionalMethod)->engage::app::basicmenu::BasicMenu_Result{
        if HOST.lock().unwrap().is_some(){
            let result=owner(this.get_menu().into()).ok_or_else(||"AP setup owner is unavailable".to_string())
                .and_then(|main|validate_start(main,false));
            if let Err(reason)=result{
                // Put recovery guidance directly in the visible confirmation,
                // not just the in-game delivery/status queue.
                if let Some(dialog)=this.get_menu().try_cast::<BasicDialog>(){
                    dialog.set_text("AP connection lost or changed.\nGo back and reconnect to start.");
                    let menu=this.get_menu();let old=menu.m_full_menu_item_list();
                    for i in 0..old.get_count(){
                        let row=old.get_item(i);
                        if let Some(back)=row.try_cast::<MainMenuSequence_FinalConfirmDialog_NoDialogItem>(){
                            // Retain the native Cancel action, but expose only Back.
                            back.set_m_text("Back".into());
                            let list=List_1::<BasicMenuItem>::new();list.add(row);
                            row.set_m_menu(menu);row.set_m_full_index(0);
                            menu.set_m_full_menu_item_list(list);
                            menu.set_m_reserved_select_index(0);menu.set_m_reserved_scroll_index(0);
                            menu.set_m_memory_display_index(0);menu.rebuild_instant(false);
                            menu.update_select_index_old();menu.update_scroll_index_old();
                            break;
                        }
                    }
                }
                engage_ap_runtime::campaign::delivery_blocked("AP start blocked. Choose Cancel, then Archipelago and reconnect.");
                worker::log("fresh_start_refused",serde_json::json!({"stage":"before_animation","reason":reason}));
                return BasicMenuResult::se_miss().0;
            }
        }
        call_original!(this,method)
    }
    #[skyline::hook(offset=0x1bfb080)]
    fn init_game(this:MainMenuSequence,method:OptionalMethod){reset();*ERROR.lock().unwrap()=None;call_original!(this,method);}
    #[skyline::hook(offset=0x1bfb180)]
    fn execute_game(this:MainMenuSequence,method:OptionalMethod){
        let has_intent={INTENT.lock().unwrap().armed() || HOST.lock().unwrap().is_some()};
        if !has_intent{
            // Ordinary starts must not inherit an AP map's observer/ownership
            // context or global personal-weapon edits from the previous game.
            crate::routing::fresh_game_reset();
            crate::general_grants::restore_personal_weapons();
            crate::personal_skills::reconcile(Default::default(), false);
            call_original!(this,method);
            crate::campaign::loaded();
            use engage::app::{gameuserdata::{GameUserData,IGameUserDataMethods},gamevariable::IGameVariableMethods,
                singletonclass_1::ISingletonClass_1Methods,mainsequence::MainSequence};
            let user=GameUserData::get_instance();
            if !user.is_null(){let vars=user.get_variable();worker::log("ordinary_start_handoff",serde_json::json!({
                "root_destination":MainSequence::s_jump_label().value,"active_mission":crate::routing::active_mission(),
                "ap_save_ledger":!vars.is_null()&&vars.is_exist("G_APCampaignLedger"),
                "fresh_start_marker":!vars.is_null()&&vars.is_exist("G_APFreshStartV1")}));}
            return;
        }
        let result=validate_start(this,true);
        let plan=match result{Ok(p)=>p,Err(e)=>{reset();*ERROR.lock().unwrap()=Some("AP start cancelled. Choose Archipelago and reconnect.".into());setup_connection_cancel();
            // A disconnect during the farewell animation is too late to return by
            // changing next_sequence: execution already passed that dispatch.
            // Re-enter the native title scene transition instead of falling through.
            let proc:ProcInst=this.into();proc.jump(MainMenuSequence_Label::change_scene_to_title().value);
            engage_ap_runtime::campaign::delivery_blocked("AP start cancelled after connection loss. Start New Game and reconnect.");worker::log("fresh_start_refused",serde_json::json!({"stage":"before_reset","reason":e,"recovery":"native_title_transition"}));return;}};
        // Native ResetForGame, difficulty, selected game mode, growth, avatar name/gender and
        // birthday all run BEFORE AP writes save variables or creates recruits.
        crate::routing::fresh_game_reset();
        crate::general_grants::restore_personal_weapons();
        crate::personal_skills::reconcile(Default::default(), false);
        call_original!(this,method);
        // Reset observers now, but do not admit the pristine native save as an
        // unbound loaded save: its AP ledger has not been written yet. Keep the
        // authenticated worker, then pin it to the completed fresh-save identity.
        crate::campaign::reset_local_state();
        match crate::general_grants::initialize_fresh_start(&plan)
            .and_then(|()|crate::general_grants::resume_saved_session()){
            Ok(())=>{
                use engage::app::{gameuserdata::{GameUserData,IGameUserDataMethods,GameUserData_Sequences},singletonclass_1::ISingletonClass_1Methods,mainsequence::{MainSequence,MainSequence_Label}};
                let user=GameUserData::get_instance();user.set_sequence(GameUserData_Sequences::hub());
                MainSequence::set_s_jump_label(MainSequence_Label::hub());
                if let Err(e)=crate::missions::refresh(){worker::log("fresh_start_ownership_refresh_failed",serde_json::json!({"reason":e}));}
                worker::log("fresh_start_hub_handoff",serde_json::json!({"plan_id":plan.id(),"root_destination":8,"story_clear_credit":false}));
            }
            Err(e)=>{*ERROR.lock().unwrap()=Some("New game stopped. Restart New Game; do not save.".into());this.set_m_next_sequence(MainMenuSequence_Label::network_service_select());engage_ap_runtime::campaign::delivery_blocked("New game initialization stopped; do not save. Restart New Game.");worker::log("fresh_start_refused",serde_json::json!({"stage":"after_reset","reason":e}));}
        }
    }
    pub fn install(){if armed(){skyline::install_hooks!(network_menu,history_text,ap_final_start_guard,init_game,execute_game);worker::log("campaign_start_hooks_ready",serde_json::json!({"version":env!("CARGO_PKG_VERSION"),"native_factory":"0x1b68f00","fresh_start":true}));}}
}
pub use native::{install,reset};


