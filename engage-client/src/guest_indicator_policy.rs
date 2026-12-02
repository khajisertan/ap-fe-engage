//! Scalar presentation state only: no managed objects or game mutations.
use std::collections::BTreeMap;
pub type Rgba = [f32;4];
pub fn purple(c:Rgba)->Rgba {
    let value=c[0].max(c[1]).max(c[2]);
    [value*0.76,value*0.32,value,c[3]]
}
#[derive(Default)]
pub struct Tints {entries:BTreeMap<i32,(Rgba,Rgba)>}
impl Tints {
    pub fn restore(&mut self,id:i32,current:Rgba)->Option<Rgba>{
        let (original,applied)=self.entries.remove(&id)?;
        // Do not overwrite an animation or another system's newer color.
        (current==applied).then_some(original)
    }
    pub fn apply(&mut self,id:i32,original:Rgba)->Option<Rgba>{
        if self.entries.len()>=32{return None;}
        let applied=purple(original);self.entries.insert(id,(original,applied));Some(applied)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]fn pooled_banner_restores_without_compounding_or_overwriting_new_animation(){
        let mut t=Tints::default();let native=[1.,1.,1.,0.7];
        let first=t.apply(4,native).unwrap();assert_eq!(t.restore(4,first),Some(native));
        assert_eq!(t.apply(4,native),Some(first));
        assert_eq!(t.restore(4,[0.3,0.3,0.3,0.2]),None);
        assert_eq!(t.restore(4,first),None);
        assert_eq!(t.restore(99,first),None);
    }
    #[test]fn color_preserves_native_alpha_and_dimming(){
        assert_eq!(purple([0.,0.5,1.,0.4]),[0.76,0.32,1.,0.4]);
        assert_eq!(purple([0.,0.25,0.5,0.2]),[0.38,0.16,0.5,0.2]);
    }
}
