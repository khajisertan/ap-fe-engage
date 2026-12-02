//! Non-interrupting recruit announcements, emitted only after committed delivery.
use engage::app::{jobdata::{JobData,IJobDataMethods},structdata_1::{StructData_1,IStructData_1Methods}};
use engage_ap_runtime::{general_store::PreparedReceipt,ap_log,campaign};
use unity::Cast;
pub fn committed(r:&PreparedReceipt,already_owned:bool){
 if already_owned{return;}let Some(plan)=r.plan()else{return;};
 let name=campaign::general_item_name(r.item().item);
 let job=StructData_1::<JobData>::try_get(plan.class.as_str().into());
 // JobData.Name is a message label (MJID_*), not display text.
 let class=if job.is_null(){None}else{
  let label=job.get_name();
  if label.is_null(){None}else{
   let localized=engage::app::mess::Mess::get(label);
   if localized.is_null(){None}else{let text=localized.to_string();
    if text.is_empty()||text==label.to_string(){None}else{Some(text)}
   }
  }
 };
 let text=match class{Some(class)=>format!("{name} joined: {class}, Lv. {}.",plan.displayed_level),None=>format!("{name} joined: Lv. {}.",plan.displayed_level)};
 ap_log::recruit(r.binding(),r.index(),&plan.pid,&text);
}
