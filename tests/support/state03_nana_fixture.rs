#[derive(Clone, Copy)]
enum C {
    PopoPartner,
    KindNana,
    WorkIntEntryId,
}

pub struct Table;

impl Table {
    fn is(&self, constant: C, value: i32) -> bool {
        id(self, constant) == Some(value)
    }
}

fn id(_: &Table, constant: C) -> Option<i32> {
    Some(match constant {
        C::PopoPartner => 1,
        C::KindNana => 0x4c,
        C::WorkIntEntryId => 2,
    })
}

mod n {
    pub fn object_is_active(_: u32) -> bool {
        true
    }

    pub fn object_accessor(object: u32) -> usize {
        match object {
            1 => 101,
            2 => 0,
            3 => 103,
            _ => panic!("unexpected object {object}"),
        }
    }

    pub fn object_kind(accessor: usize) -> i32 {
        assert_ne!(accessor, 0, "native kind read on a null accessor");
        0x4c
    }
}

mod natives {
    pub fn get_int(accessor: usize, slot: i32) -> i32 {
        match slot {
            1 => i32::try_from(accessor).unwrap(),
            2 => i32::from(accessor == 103),
            _ => panic!("unexpected work int {slot}"),
        }
    }
}

mod model { pub mod state { // READ_WHILE_CURRENT
} }

#[derive(Clone, Copy)]
struct Actor { accessor: usize }
impl Actor {
    fn live(self) -> bool { self.accessor != 0 }
    fn related(self, id: u32) -> Option<Actor> {
        if !self.live() || !n::object_is_active(id) { return None; }
        let accessor = n::object_accessor(id);
        (accessor != 0).then_some(Actor { accessor })
    }
}

// NANA_LOOKUP

#[test]
fn accepts_the_same_entry_partner() {
    assert_eq!(unsafe { nana(Actor { accessor: 1 }, &Table).map_or(0, |a| a.accessor) }, 101);
}

#[test]
fn never_reads_a_missing_accessor() {
    assert_eq!(unsafe { nana(Actor { accessor: 2 }, &Table).map_or(0, |a| a.accessor) }, 0);
}

#[test]
fn rejects_a_partner_on_another_entry() {
    assert_eq!(unsafe { nana(Actor { accessor: 3 }, &Table).map_or(0, |a| a.accessor) }, 0);
}
