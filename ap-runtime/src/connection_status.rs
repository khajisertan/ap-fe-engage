//! Display-only delivery overlay. Transport ownership and error state stay intact.
pub struct Status {transport:String,delivery:Option<String>}
impl Status {
 pub const fn new()->Self{Self{transport:String::new(),delivery:None}}
 pub fn transport(&mut self,text:&str){self.transport=text.into();self.delivery=None;}
 pub fn delivery_error(&mut self,text:&str){self.delivery=Some(text.into());}
 pub fn clear_delivery(&mut self)->bool{self.delivery.take().is_some()}
 pub fn text(&self)->&str{self.delivery.as_deref().unwrap_or(&self.transport)}
}

// Shared by the native UI and host route tests so campaign reporters cannot
// accidentally overwrite the transport baseline through an SDK-only wrapper.
static STATE:std::sync::Mutex<Status>=std::sync::Mutex::new(Status::new());
pub fn set_transport(text:&str){STATE.lock().unwrap().transport(text);}
pub fn set_campaign(text:&str){STATE.lock().unwrap().delivery_error(text);}
pub fn clear_campaign()->bool{STATE.lock().unwrap().clear_delivery()}
pub fn current()->String{STATE.lock().unwrap().text().to_owned()}
