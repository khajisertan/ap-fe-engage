//! Scalar UI registrations only. No managed objects survive a native callback.
#[derive(Clone)]
pub struct Watch {
    pub image: i32,
    pub body: Option<i32>,
    pub binding: String,
    pub mission: u8,
    pub location: i64,
    pub text: String,
}
#[derive(Default)]
pub struct Watches(pub Vec<Watch>);
impl Watches {
    pub fn forget(&mut self, id:i32) { self.0.retain(|w|w.image!=id && w.body!=Some(id)); }
    pub fn bind(&mut self, watch:Watch) {
        self.forget(watch.image);
        if let Some(body)=watch.body { self.forget(body); }
        if self.0.len()<32 { self.0.push(watch); }
    }
    pub fn scope(&mut self, binding:&str, mission:u8) {
        self.0.retain(|w|w.binding==binding && w.mission==mission);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn watch(image:i32,body:Option<i32>,location:i64)->Watch {Watch{image,body,binding:"run-a".into(),mission:3,location,text:"unknown".into()}}
    #[test] fn reused_icon_replaces_location(){let mut w=Watches::default();w.bind(watch(1,None,100));w.bind(watch(1,None,200));assert_eq!(w.0.len(),1);assert_eq!(w.0[0].location,200);}
    #[test] fn shared_tooltip_retires_previous_item(){let mut w=Watches::default();w.bind(watch(1,Some(9),100));w.bind(watch(2,Some(9),200));assert_eq!(w.0.len(),1);assert_eq!(w.0[0].image,2);w.forget(9);assert!(w.0.is_empty());}
    #[test] fn save_and_mission_switch_discard_stale_targets(){let mut w=Watches::default();w.bind(watch(1,None,100));w.scope("run-b",3);assert!(w.0.is_empty());w.bind(watch(1,None,100));w.scope("run-a",4);assert!(w.0.is_empty());}
    #[test] fn ordinary_rebind_removes_only_its_target(){let mut w=Watches::default();w.bind(watch(1,None,100));w.bind(watch(2,None,200));w.forget(1);assert_eq!(w.0.len(),1);assert_eq!(w.0[0].image,2);}
}
