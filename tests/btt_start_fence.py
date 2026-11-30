"""Host regression: run the BTT placement/Ready decisions against a delayed course load."""
import os
from pathlib import Path
import subprocess
import tempfile


ROOT = Path(__file__).resolve().parents[1]


def item(text, start):
    at = text.index(start)
    depth = 0
    for end in range(text.index("{", at), len(text)):
        depth += (text[end] == "{") - (text[end] == "}")
        if not depth:
            return text[at:end + 1]
    raise ValueError(start)


def main():
    btt = (ROOT / "src/model/btt.rs").read_text()
    runtime = (ROOT / "src/runtime/features/btt.rs").read_text()
    # Exercise the same calls the poll makes. The workers/fighter are deliberately
    # not scheduled until after Plus and the following gameplay input.
    poll = item(runtime, "pub unsafe fn poll(")
    select = poll[poll.index("let hide = "):poll.index("    set_phase(")]
    dispatch = poll[poll.index("    dispatch("):poll.rindex("    hide")]
    functions = "\n".join(item(btt, name) for name in (
        "fn red(", "fn ready(", "fn restart(", "pub fn take_reload(",
        "pub fn feed(", "fn load(&mut self, pick:", "pub fn pass_indexed("))
    probe = r"""
use std::sync::atomic::{AtomicBool,Ordering};
#[derive(Clone,Copy,Debug,PartialEq)] enum Phase {Off,Placing,Ready,Running,Done}
#[derive(Default)] struct Pad { pressed:u16,held:u16,stick:[f32;2],save:bool,load:bool }
const PLUS:u8=12; const DEAD:f32=0.3;
fn bit(x:u8)->u16 {1<<x}
struct Streak;
impl Streak{fn enabled(&self)->bool{false}fn restart(&mut self,_:bool){}}
mod eggs {pub fn age<T>(_:&mut T,_:bool){}}
fn result_tick(_:&mut u16,_:bool)->bool{false}
#[derive(Clone,Copy)] struct Hot {id:u8,at:[[f32;2];2]}
#[derive(Debug,Copy,Clone,PartialEq)] enum Ask{Use(u8),Race(u32)}
struct Btt {phase:Phase,n:usize,purple:u64,broken:u64,at:[[f32;2];2],bursts:[Option<([f32;2],u16)>;2],
    frames:u32,left:u16,still:bool,reload:bool,was:u16,layout_pending:bool,msg:((),u16),streak:Streak,
    five:[Option<Hot>;1],ask:Option<Ask>}
impl Btt {
    fn take_ask(&mut self)->Option<Ask>{self.ask.take()}
    fn phase(&self)->Phase{self.phase}
    fn done(&mut self){self.phase=Phase::Done}
    fn none(&mut self){} fn say(&mut self,_:bool,_:std::fmt::Arguments){}
    fn apply(&mut self,h:Hot){self.at=h.at;}
    fn placing(&mut self,p:Pad,_:u16){let pressed=|x:u8|p.pressed&bit(x)!=0;
        PLUS_BRANCH
        if p.load{self.load(0)}
    }
    FUNCTIONS
}
const HEADER:&str=""; const DEFAULT_COLOR:[u8;4]=[0;4];
macro_rules! diagnostic{($($x:tt)*)=>{}}
fn diagnostic(_:std::fmt::Arguments){}
mod notices{pub fn post(_:&str,_:&str,_:u16,_:[u8;4]){}}
fn on()->bool{true}
struct Queue(std::sync::Mutex<Vec<Ask>>);
impl Queue{fn post(&self,a:Ask)->bool{self.0.lock().unwrap().push(a);true}}
static ASKS:Queue=Queue(std::sync::Mutex::new(Vec::new()));
struct CourseStart(std::sync::atomic::AtomicU32);
COURSE_IMPL
static COURSE:CourseStart=CourseStart::new();
DISPATCH_FN
static START_SAVE:AtomicBool=AtomicBool::new(true);
static LOAD_REQUEST:AtomicBool=AtomicBool::new(false);
mod states{use super::*;pub fn request_load(){LOAD_REQUEST.store(true,Ordering::Release);}}
struct Sample{held:u16,pressed:u16}
fn poll(mut mode:&mut Btt,held:u16,pressed:u16,load:bool){
    let sample=Sample{held,pressed};let stick=[0.,0.];let save=false;
    SELECT
    DISPATCH
}
fn main(){
    let mut b=Btt{phase:Phase::Placing,n:2,at:[[0.,0.],[20.,0.]],purple:0,broken:0,bursts:[None;2],
        frames:0,left:0,still:false,reload:false,was:0,layout_pending:false,msg:((),0),streak:Streak,
        five:[Some(Hot{id:42,at:[[70.,0.],[80.,0.]]})],ask:None};
    poll(&mut b,0,0,true);
    assert_eq!(b.at[0][0],70.);
    poll(&mut b,bit(PLUS),bit(PLUS),false);
    assert_eq!(b.phase,Phase::Ready);
    let stale_request=LOAD_REQUEST.load(Ordering::Acquire);
    poll(&mut b,1,1,false);
    b.pass_indexed(true,|_,_|false);
    assert_eq!((stale_request,b.phase,b.frames),(false,Phase::Ready,0),
        "the new course's bind is still outstanding; do not load the old slot or run its clock");
    let asks=ASKS.0.lock().unwrap();
    let [Ask::Use(42),Ask::Race(ticket)] = asks.as_slice() else{panic!("not in input order: {asks:?}")};
    for step in 0..3 {
        assert!(COURSE.advance(*ticket+step));
        poll(&mut b,1,1,false);
        assert_eq!(b.phase,Phase::Ready);
    }
    COURSE.finish(*ticket+3);
    poll(&mut b,1,1,false); b.pass_indexed(true,|_,_|false);
    assert_eq!((b.phase,b.frames),(Phase::Running,1));
}
"""
    for key, value in [("PLUS_BRANCH", item(btt, "if pressed(PLUS)")),
                       ("FUNCTIONS", functions), ("SELECT", select),
                       ("COURSE_IMPL", item(btt, "impl CourseStart {")),
                       ("DISPATCH_FN", item(runtime, "fn dispatch(")),
                       ("DISPATCH", dispatch.replace("super::states", "states"))]:
        probe = probe.replace(key, value)
    with tempfile.TemporaryDirectory() as tmp:
        d = Path(tmp)
        (d / "probe.rs").write_text(probe)
        subprocess.run([os.environ.get("RUSTC", "rustc"), "--edition=2021", "-Awarnings",
                        d / "probe.rs", "-o", d / "probe"], check=True)
        return subprocess.run([d / "probe"]).returncode


if __name__ == "__main__":
    raise SystemExit(main())
