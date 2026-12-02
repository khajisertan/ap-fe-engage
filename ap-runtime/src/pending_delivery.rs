//! Read-only presentation. Never prepare receipts, write journals or infer grants.
use engage_ap_campaign_core::{run::{Run,Reward},catalogue,MAX_RECEIPTS};
use crate::general_delivery::SaveState;
use std::collections::BTreeMap;

#[derive(Default)]
pub struct Capacity {pub balances:BTreeMap<String,u32>,pub seal_free:BTreeMap<String,u32>,pub convoy_free:Option<u32>,pub unit_slots:Option<u32>}
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct Page {pub title:String,pub text:String}
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct View {pub identity:String,pub queued:usize,pub pages:Vec<Page>}
fn clean(text:&str)->String{text.chars().take(180).map(|c|match c{'<'|'>'|'\r'|'\n'=>' ',_=>c}).collect()}
fn resource_name(id:&str)->&str{match id{"bond_fragments"=>"Bond Fragments",_=>id}}
fn equipment_name(id:&str)->String{
    match id {
        "IID_スキルの書・守" => return "Novice Book".into(),
        "IID_スキルの書・破" => return "Adept Book".into(),
        "IID_スキルの書・離" => return "Expert Book".into(),
        _ => {}
    }
    catalogue::catalogue().equipment.iter().find(|e|e.id==id).and_then(|e|catalogue::item_name(e.code)).unwrap_or("Equipment").to_owned()
}
impl Capacity {
 fn seal_blocker(&self,id:&str,quantity:u32)->Option<String>{
    if !engage_ap_campaign_core::reward_policy::is_class_change_seal(id){return None;}
    let name=equipment_name(id);
    match self.seal_free.get(id){
        None=>Some(format!("{name} capacity unavailable.")),
        Some(&free) if free<quantity=>Some(format!("Use {} more {name} to receive this reward.",quantity-free)),
        _=>None,
    }
 }
}
impl View {
 pub fn unavailable(text:&str)->Self{Self{identity:String::new(),queued:0,pages:vec![Page{title:"Unavailable".into(),text:clean(text)}]}}
 pub fn build(run:&Run,body:Option<&str>,capacity:&Capacity,safe_scene:bool,connected:bool)->Result<Self,String>{
    if run.items.len()>MAX_RECEIPTS{return Err("Receipt history exceeds the supported limit".into());}
    let body=body.ok_or("Load a save from this AP run to view pending deliveries")?;
    let state=SaveState::reconcile(run,Some(body))?;
    let applied=state.applied_indices();
    let mut view=Self{identity:run.binding.key(),queued:run.eligible_count()-applied.len(),pages:vec![]};
    let mut summary=if connected{"Connected. ".to_owned()}else{"Disconnected: showing last received history. ".to_owned()};
    summary.push_str(if safe_scene{"Delivery runs automatically in Somniel."}else{"Return to idle Somniel to receive queued rewards."});
    view.pages.push(Page{title:format!("{} queued",view.queued),text:summary});
    for (index,item) in run.items.iter().enumerate().filter(|(i,_)|!applied.contains(i)&&!run.rejected.contains_key(i)){
        let title=format!("#{} {}",index+1,clean(&crate::campaign::general_item_name(item.item)));
        let reward=run.binding.contract.reward(item.item).map_err(str::to_owned)?;
        let mut lines=Vec::new();
        match reward{
            Reward::Cache{..}=>match run.cache_plans.get(&index){
                None=>lines.push("Contents will be fixed when delivery is prepared in Somniel.".into()),
                Some(plan)=>{
                    for (id,n) in &plan.resources{lines.push(format!("Contents: {n} {}",resource_name(id)));}
                    for (id,n) in &plan.equipment{lines.push(format!("Contents: {n} {}",equipment_name(id)));}
                    if safe_scene{
                        let seal_blockers:Vec<_>=plan.equipment.iter().filter_map(|(id,n)|capacity.seal_blocker(id,*n)).collect();
                        let seals_fit=seal_blockers.is_empty();
                        lines.extend(seal_blockers);
                        if plan.convoy_slots()==0||capacity.convoy_free.is_some(){
                            match plan.capacity_needs(&capacity.balances,capacity.convoy_free.unwrap_or(0)){
                                Ok(needs) if needs.is_empty() && seals_fit=>lines.push("Capacity available; waiting for the next delivery attempt.".into()),
                                Ok(needs)=>lines.extend(needs.into_iter().map(|n|n.explanation())),
                                Err(_)=>lines.push("Capacity unavailable; reopen this view in idle Somniel.".into()),
                            }
                        }else{lines.push("Convoy capacity unavailable; reopen in idle Somniel.".into());}
                    }
                }
            },
            Reward::Character{..}=>{
                if let Some(plan)=run.recruit_plans.get(&index){lines.push(format!("Prepared recruit: level {}.",plan.displayed_level));}
                else{lines.push("Recruit details will be fixed when delivery is prepared.".into());}
                if safe_scene&&capacity.unit_slots==Some(0){lines.push("No native unit slots are available. Delivery will retry automatically.".into());}
            },
            Reward::Equipment{id,quantity}=>{
                lines.push(format!("Contents: {quantity} item(s)."));
                if safe_scene{lines.extend(capacity.seal_blocker(&id,quantity));}
                if safe_scene && !engage_ap_campaign_core::reward_policy::is_class_change_seal(&id){match capacity.convoy_free{
                    Some(free) if free<quantity=>lines.push(format!("Free {} convoy slot(s); {quantity} needed, {free} available.",quantity-free)),
                    Some(_)=>lines.push("Convoy space available; waiting for delivery.".into()),
                    None=>lines.push("Convoy capacity unavailable.".into()),
                }}
            },
            _=>lines.push("Waiting for the next safe delivery attempt.".into()),
        }
        if !safe_scene{lines.push("Return to idle Somniel to receive this reward.".into());}
        // One row per receipt; its entire explanation belongs in the detail pane.
        view.pages.push(Page{title,text:lines.iter().map(|line|clean(line)).collect::<Vec<_>>().join("\n")});
    }
    Ok(view)
 }
}

#[derive(Default)]
pub struct Cursor {identity:String,index:usize}
impl Cursor {
 pub const fn new()->Self{Self{identity:String::new(),index:0}}
 pub fn page<'a>(&mut self,view:&'a View,advance:bool)->(usize,&'a Page){
    if self.identity!=view.identity{self.identity=view.identity.clone();self.index=0;}
    if advance{self.index+=1;}
    self.index%=view.pages.len();(self.index,&view.pages[self.index])
 }
}

/// Preserve the selected receipt through refresh, otherwise choose its successor
/// (or the previous last row). A different binding always returns to overview.
pub fn selection_after_refresh(old:&View,new:&View,index:usize)->usize{
 if old.identity!=new.identity{return 0;}
 old.pages.get(index).and_then(|p|new.pages.iter().position(|n|n.title==p.title))
    .unwrap_or(index.min(new.pages.len().saturating_sub(1)))
}

/// Native menu indices exclude the overview/header; -1 denotes an empty list.
pub fn delivery_selection_after_refresh(old:&View,new:&View,index:i32)->i32{
 if new.pages.len()<=1{return -1;}
 let page=selection_after_refresh(old,new,index.max(0) as usize+1).max(1);
 (page-1) as i32
}

/// Only membership/order changes require rebuilding the native receipt rows.
pub fn delivery_rows_changed(old:&View,new:&View)->bool{
 old.identity!=new.identity || !old.pages.iter().skip(1).map(|p|&p.title).eq(new.pages.iter().skip(1).map(|p|&p.title))
}
/// Keep the selected receipt at its old screen row, clamping at list edges.
pub fn delivery_scroll_after_refresh(old_index:i32,old_scroll:i32,index:i32,count:usize,visible:i32)->i32{
 if index<0||count==0{return 0;}
 let visible=visible.max(1);
 let screen_row=(old_index-old_scroll).clamp(0,visible-1);
 (index-screen_row).clamp(0,(count as i32-visible).max(0))
}
