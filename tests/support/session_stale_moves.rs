use std::cell::Cell;
mod model { pub mod scene { #[derive(Clone,Copy,PartialEq,Eq)] pub enum Scene { Training, Lobby } } }
use model::scene::Scene;
mod scene {
    use super::*;
    #[derive(Clone,Copy,PartialEq,Eq)] pub struct Session(pub u64, pub Scene);
    impl Session { pub fn scene(self) -> Scene { self.1 } }
    thread_local! { pub static SAMPLES: Cell<[Option<Session>;2]> = const { Cell::new([None;2]) }; }
    pub fn receipt() -> Option<Session> {
        SAMPLES.with(|samples| { let [before, after] = samples.get(); samples.set([after;2]); before })
    }
}
struct HookScope;
impl HookScope { fn enter() -> Self { Self } }
#[derive(Clone,Copy)] struct Register(usize);
impl Register { fn x(self) -> u64 { self.0 as u64 } }
struct InlineCtx { registers: [Register;32] }
// NATIVE_TOGGLE
#[test]
fn only_the_same_live_training_menu_receives_the_stale_moves_byte() {
    let a = Some(scene::Session(1, Scene::Training));
    let b = Some(scene::Session(2, Scene::Training));
    let waiting = Some(scene::Session(3, Scene::Lobby));
    let mut menu = vec![0u8; 0xb61];
    let mut ctx = InlineCtx { registers: [Register(0);32] };
    ctx.registers[22] = Register(menu.as_mut_ptr() as usize);
    for (sequence, expected) in [([None,None],0),([a,None],0),([a,b],0),([waiting,waiting],0),([b,b],1)] {
        menu[0xb60] = 0;
        scene::SAMPLES.with(|samples| samples.set(sequence));
        unsafe { stale_moves_toggle(&mut ctx); }
        assert_eq!(menu[0xb60],expected);
    }
}
