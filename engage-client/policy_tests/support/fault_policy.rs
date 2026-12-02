//! Opt-in diagnostic policy. It never decides campaign ownership or grants.
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub enum Mode { #[default] Normal,Hold,Unavailable,AfterPending,AfterMutation,BeforeAck }
impl Mode {
    pub fn next(self)->Self {match self {
        Self::Normal=>Self::Hold,Self::Hold=>Self::Unavailable,Self::Unavailable=>Self::AfterPending,
        Self::AfterPending=>Self::AfterMutation,Self::AfterMutation=>Self::BeforeAck,Self::BeforeAck=>Self::Normal,
    }}
    pub fn label(self)->&'static str {match self {
        Self::Normal=>"Normal",Self::Hold=>"Hold delivery",Self::Unavailable=>"Convoy unavailable (injected)",
        Self::AfterPending=>"Pause after pending",Self::AfterMutation=>"Pause after mutation",Self::BeforeAck=>"Fail acknowledgement write",
    }}
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Point { AfterPending,AfterMutation,BeforeAck }
#[derive(Default)]
pub struct Policy {pub mode:Mode,pub fired:bool}
impl Policy {
    pub fn set(&mut self,mode:Mode) {self.mode=mode;self.fired=false;}
    pub fn hit(&mut self,point:Point)->bool {
        let matching=matches!((self.mode,point),(Mode::AfterPending,Point::AfterPending)|
            (Mode::AfterMutation,Point::AfterMutation)|(Mode::BeforeAck,Point::BeforeAck));
        if !matching||self.fired {return false;}
        self.fired=true;true
    }
    pub fn preflight(&self,kind:&str,filling:bool)->Result<(),&'static str> {
        if filling {return Err("Convoy fixture is filling; delivery held");}
        if self.mode==Mode::Hold {return Err("Test hold active; set AP Test mode to Normal to apply");}
        if self.mode==Mode::Unavailable&&kind=="item" {return Err("Test convoy unavailable; item remains queued");}
        Ok(())
    }
}
