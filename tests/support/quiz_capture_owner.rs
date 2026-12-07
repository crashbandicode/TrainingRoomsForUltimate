mod model {
    pub mod egg_names { #[derive(Debug)] pub struct Special { pub slot: u8, pub fighter: Option<(u64, u8)> } }
    pub mod frame_strip { pub enum Move { NeutralSpecial, SideSpecial, UpSpecial, DownSpecial, Other } }
    pub mod sites_pkg2 { pub const WORK_GET_INT_OFFSET: usize = 1; }
}
struct Table;
impl Table { fn attack(&self, _: i32) -> Option<model::frame_strip::Move> { Some(model::frame_strip::Move::UpSpecial) } }
struct Tables;
static IDS: Tables = Tables;
#[derive(Clone, Copy)] enum C { CustomNeutral, CustomSide, CustomUp, CustomDown }
const UNRESOLVED: i32 = -1;
mod cpu { pub fn konst(c: crate::C) -> i32 { c as i32 } }
mod game {
    pub fn granted(_: usize) -> bool { true }
    pub mod natives { pub fn get_int(body: usize, work: i32) -> i32 { assert_eq!(work, 2); [0,2,-1,3][body] } }
}
mod runtime { pub mod roster { pub mod character_roster { pub fn ui_chara_hash(kind: u32) -> Option<u64> { (kind == 72).then_some(90) } } } }
mod native { use super::*;
// SAMPLE_IDENTITY
}
impl Tables { fn try_lock(&self) -> Option<Option<Table>> { Some(Some(Table)) } }
// CLASSIFY
#[test]
fn captured_mii_is_independent_of_the_previous_mii_of_that_kind() {
    for (body, expected) in [(0,Some((90,0))), (1,Some((90,2))), (2,None), (3,None)] {
        let special = trace_special(80, |slot| unsafe { native::trace_identity(body, 72, slot, &|| true) }).unwrap();
        assert_eq!(special.slot, 2);
        assert_eq!(special.fighter, expected, "only the current Brawler's observed variant qualifies");
    }
    let retired = trace_special(80, |slot| unsafe { native::trace_identity(99, 72, slot, &|| false) }).unwrap();
    assert_eq!(retired.fighter, None);
}
