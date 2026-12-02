//! Presentation state only; no save or network authority.
use std::sync::Mutex;
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Result { Connected, Failed, ReceiptConflict }
impl Result {pub fn text(self)->&'static str{match self{Self::Connected=>"AP connected!",Self::Failed=>"AP failed to connect!",Self::ReceiptConflict=>"Item history mismatch. Check the original room."}}}
#[derive(Default)]
pub struct State {pub generation:u64,armed:bool,last:Option<Result>,pending:Option<Result>}
impl State {
 pub const fn new()->Self{Self{generation:0,armed:false,last:None,pending:None}}
 pub fn begin(&mut self,ap:bool){self.generation=self.generation.wrapping_add(1);self.armed=ap;self.last=None;self.pending=None;}
 pub fn report(&mut self,result:Result){if self.armed&&self.last!=Some(Result::ReceiptConflict)&&self.last!=Some(result){self.last=Some(result);self.pending=Some(result);}}
 pub fn history_verified(&mut self){
  if self.last==Some(Result::ReceiptConflict){self.last=None;self.report(Result::Connected);}
 }
 pub fn candidate(&self)->Option<(u64,Result)>{self.pending.map(|r|(self.generation,r))}
 pub fn shown(&mut self,key:(u64,Result)){if key.1!=Result::ReceiptConflict&&self.candidate()==Some(key){self.pending=None;}}
}
static STATE:Mutex<State>=Mutex::new(State::new());
pub fn begin(ap:bool){STATE.lock().unwrap().begin(ap);}
pub fn report(result:Result){STATE.lock().unwrap().report(result);}
pub fn candidate()->Option<(u64,Result)>{STATE.lock().unwrap().candidate()}
pub fn history_verified(){STATE.lock().unwrap().history_verified();}
pub fn generation()->u64{STATE.lock().unwrap().generation}
pub fn shown(key:(u64,Result)){STATE.lock().unwrap().shown(key);}
