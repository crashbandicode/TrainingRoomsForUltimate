mod model {
    pub mod egg_names { #[derive(Debug)] pub struct Special { pub slot: u8, pub fighter: Option<(u64, u8)> } }
    pub mod frame_strip { pub enum Move { NeutralSpecial, SideSpecial, UpSpecial, DownSpecial, Other } }
    pub mod move_names {
        pub struct FighterId { pub chara: u64, pub specials: [u8; 4] }
        pub struct Cache;
        pub static PUBLISHED: Cache = Cache;
        impl Cache { pub fn player(&self) -> Option<(i32, FighterId)> { Some((72, FighterId { chara: 90, specials: [0; 4] })) } }
        pub fn recorded_identity(p: Option<(i32,FighterId)>, k: i32) -> Option<FighterId> {p.filter(|p| p.0 == k).map(|p| p.1)}
    }
}
struct Table;
impl Table { fn attack(&self, _: i32) -> Option<model::frame_strip::Move> { Some(model::frame_strip::Move::UpSpecial) } }
struct Tables;
static IDS: Tables = Tables;
fn captured(slot: usize) -> Option<(u64,u8)> { Some((90, [0,0,2,1][slot])) }
impl Tables { fn try_lock(&self) -> Option<Option<Table>> { Some(Some(Table)) } }
// CLASSIFY
#[test]
fn captured_mii_is_independent_of_the_previous_mii_of_that_kind() {
    let special = trace_special(80, 72).unwrap();
    assert_eq!(special.slot, 2);
    assert_eq!(special.fighter, captured(2), "the previous Brawler used variant zero; the captured body wears variant two");
}
