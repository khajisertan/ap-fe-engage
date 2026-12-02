//! Bounded presentation state; contains no credentials or managed references.
use std::collections::VecDeque;
#[derive(Default)]
pub struct Feedback {
    pub received: usize,
    pub applied: Option<usize>,
    pub rejected: usize,
    events: VecDeque<String>,
    last_error:Option<String>,
}
impl Feedback {
    pub fn notice(&mut self,text:&str) {
        let text:String=text.chars().take(160).collect();
        if self.events.back()==Some(&text) {return;}
        if self.events.len()==8 {self.events.pop_front();}
        self.events.push_back(text);
    }
    pub fn items(&self)->String {
        let status = match self.applied {
            Some(n) if self.rejected > 0 => format!("{n} applied; {} queued",self.received.saturating_sub(self.rejected+n)),
            Some(n)=>format!("{n}/{} applied; {} queued",self.received,self.received.saturating_sub(n)),
            None=>format!("{} received; save not verified",self.received),
        };
        if self.rejected == 0 { status } else { format!("{status}; {} rejected",self.rejected) }
    }
    pub fn latest(&self)->String { self.events.back().cloned().unwrap_or_else(||"No campaign events yet".into()) }
    pub fn history(&self)->String { self.events.iter().rev().cloned().collect::<Vec<_>>().join("\n") }
    pub fn error(&mut self,text:&str)->bool {
        if self.last_error.as_deref()==Some(text) {return false;}
        self.last_error=Some(text.into());self.notice(text);true
    }
    pub fn clear_error(&mut self) {self.last_error=None;}
}
