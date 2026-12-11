use std::cell::Cell;

thread_local! {
    static OWNER: Cell<(u8, u32)> = const { Cell::new((1, 10)) };
    static NEXT: Cell<(u8, u32)> = const { Cell::new((1, 10)) };
    static CHANGE_AT: Cell<usize> = const { Cell::new(0) };
    static JOINTS: Cell<u8> = const { Cell::new(0) };
    static DAMAGE_READS: Cell<u8> = const { Cell::new(0) };
}

mod model {
    pub mod eggs { pub use crate::eggs::Hit; }
    pub mod hash40 { pub fn hash40(s: &str) -> u64 { u64::from(s == "head") } }
    pub mod state {
        // READ
    }
}
mod natives {
    pub unsafe fn joint_position(at: usize, joint: u64, offset: &[f32; 3]) -> Option<[f32; 3]> {
        assert_eq!(super::OWNER.get(), (1, 10), "retired actor passed to native");
        super::JOINTS.set(super::JOINTS.get()+1);
        if super::CHANGE_AT.get() == 0 || super::CHANGE_AT.get() == at {
            super::OWNER.set(super::NEXT.get());
        }
        if at == 77 { Some([0., joint as f32, 0.]) } else { Some(*offset) }
    }
}
#[derive(Clone, Copy)]
struct Sphere { key: u32, joint: u64, pos: [f32; 3], scale: f32 }
impl Sphere { const NONE: Self = Self { key: 0, joint: 0, pos: [0.; 3], scale: 1. }; }
mod layout {
    pub const NODE: usize = 0;
    pub const SIZE: usize = 8;
    pub const POWER: usize = 12;
    pub const OFFSET: usize = 16;
    pub const OFFSET2: usize = 28;
}
mod trace_fields {
    pub unsafe fn read<T: Copy>(ptr: usize, offset: usize) -> Option<T> {
        assert_eq!(super::OWNER.get(), (1, 10));
        Some(((ptr + offset) as *const T).read_unaligned())
    }
}
mod hitbox {
    use super::Sphere;
    pub const SLOTS: i32 = 8;
    pub(super) unsafe fn object_hits_for(at: usize, live: &dyn Fn() -> bool) -> ([crate::eggs::Hit; 8], usize) {
        crate::object_hits_for(at, live)
    }
    pub trait AttackReader {
        fn active(&mut self, slot: i32) -> bool;
        fn data(&mut self, slot: i32) -> usize;
        fn read_u64(&mut self, at: usize) -> u64;
        fn read_f32(&mut self, at: usize) -> f32;
    }
    pub fn want_hitboxes(reader: &mut impl AttackReader, wants: &mut [Sphere], len: &mut usize) {
        if !reader.active(0) || reader.data(0) == 0 { return; }
        for (index, out) in wants[..2].iter_mut().enumerate() {
            *out = Sphere { key: (1 << 24) | index as u32, joint: 3, pos: [1. + index as f32; 3], scale: 4. };
        }
        *len = 2;
    }
}
use hitbox::AttackReader;
struct GameAttacks(usize);
impl AttackReader for GameAttacks {
    fn active(&mut self, slot: i32) -> bool { assert_eq!(OWNER.get(), (1, 10)); slot == 0 }
    fn data(&mut self, _: i32) -> usize { assert_eq!(OWNER.get(), (1, 10)); self.0 }
    fn read_u64(&mut self, _: usize) -> u64 { unreachable!() }
    fn read_f32(&mut self, _: usize) -> f32 {
        assert_eq!(OWNER.get(), (1, 10));
        DAMAGE_READS.set(DAMAGE_READS.get()+1);
        7.
    }
}
mod eggs {
    use super::Sphere;
    const KIND_HIT: u32 = 1;
    const SCALE: f32 = 1.;
    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    pub struct Hit(pub [f32; 3], pub [f32; 3], pub f32, pub f32);
    // MODEL_PILLS
}
// READER
// JOINT
// FIGHTER_PILLS
// COLLISION_PLANNER
// NESTED_PILL

#[test]
fn collision_publication_belongs_to_the_original_practice_and_body() {
    let mut data = [0u8; 0x78];
    data[0x73] = 2;
    data[layout::SIZE..layout::SIZE+4].copy_from_slice(&4f32.to_ne_bytes());
    data[layout::POWER..layout::POWER+4].copy_from_slice(&7f32.to_ne_bytes());
    for (start, pos) in [(layout::OFFSET, 1f32), (layout::OFFSET2, 2f32)] {
        for i in 0..3 { data[start+4*i..start+4*i+4].copy_from_slice(&pos.to_ne_bytes()); }
    }
    let ptr = data.as_ptr() as usize;
    let live = || OWNER.get() == (1, 10);
    for nested in [false, true] {
        for next in [(1, 10), (2, 10), (1, 11)] {
            OWNER.set((1, 10)); NEXT.set(next); JOINTS.set(0); DAMAGE_READS.set(0);
            let hit = unsafe {
                if nested { trace_pill_for(ptr, ptr, &live) } else {
                    let (hits, n) = object_hits_for(ptr, &live);
                    (n > 0).then_some(hits[0])
                }
            };
            if next == (1, 10) {
                assert_eq!(hit, Some(eggs::Hit([1.; 3], [2.; 3], 4., 7.)));
                assert_eq!(JOINTS.get(), 2);
                assert_eq!(DAMAGE_READS.get(), u8::from(!nested));
            } else {
                assert!(hit.is_none());
                assert_eq!((JOINTS.get(), DAMAGE_READS.get()), (1, 0));
            }
        }
    }
}

mod recording_host {
    pub unsafe fn fighter_speed_while(_: usize, live: &dyn Fn() -> bool) -> Option<(f32, f32)> {
        assert!(live(), "queried speed from a retired pair");
        Some((0., 0.))
    }
}
mod edge {
    use super::natives;
    mod perfect {
        pub struct Capsule { pub ends: [[f32; 3]; 2], pub radius: f32 }
        impl Capsule { pub fn touches_segment(&self, _: [[f32; 3]; 2]) -> bool { true } }
    }
    #[derive(Clone, Copy)]
    struct Body { accessor: usize }
    impl Body { fn live(self) -> bool { super::OWNER.get() == (1, 10) } }
    #[derive(Clone, Copy)]
    struct PerfectBodies { player: Body, cpu: Body }
    // EDGE_PAIR
    // EDGE_CORE

    #[test]
    fn edge_discards_the_original_pair_after_a_player_endpoint_or_cpu_hip() {
        for (at, next, calls, expected) in [
            (33, (1, 10), 4, Some(true)),
            (33, (2, 10), 1, None),
            (77, (1, 11), 3, None),
        ] {
            super::OWNER.set((1, 10));
            super::NEXT.set(next);
            super::CHANGE_AT.set(at);
            super::JOINTS.set(0);
            let bodies = PerfectBodies { player: Body { accessor: 33 }, cpu: Body { accessor: 77 } };
            assert_eq!(unsafe { attack_reaches_core(bodies) }, expected);
            assert_eq!(super::JOINTS.get(), calls);
        }
    }
}

mod ordinary_fighter {
    use std::cell::Cell;
    thread_local! {
        static PRACTICE: Cell<u32> = const { Cell::new(7) };
        static GENERATION: Cell<u32> = const { Cell::new(1) };
        static CHANGE: Cell<bool> = const { Cell::new(false) };
    }
    mod scene {
        pub type Session = u32;
        pub fn receipt() -> Option<Session> { Some(super::PRACTICE.get()) }
    }
    mod natives {
        pub unsafe fn battle_object_id(key: usize) -> u32 { key as u32 }
    }
    mod state_natives {
        pub unsafe fn object_is_active(_: u32) -> bool {
            if super::CHANGE.replace(false) { super::GENERATION.set(2); }
            true
        }
    }
    #[derive(Clone, Copy, PartialEq, Eq)]
    struct FighterLife { id: u32, generation: u32 }
    struct Generations;
    static FIGHTER_GENERATIONS: Generations = Generations;
    impl Generations {
        fn stamp(&self, id: u32) -> Option<FighterLife> { Some(FighterLife { id, generation: GENERATION.get() }) }
        fn is_current(&self, life: FighterLife) -> bool { self.stamp(life.id) == Some(life) }
    }
    #[derive(Clone, Copy)]
    struct CollisionFighter { origin: scene::Session, accessor: usize, life: FighterLife }
    // ISSUING_FIGHTER

    #[test]
    fn normal_and_linked_fighter_keep_their_own_life_without_any_projectile_accessor() {
        unsafe {
            let leader = CollisionFighter::capture(7, 13).unwrap();
            let linked = CollisionFighter::capture(7, 0x10017).unwrap();
            assert!(leader.collision_live() && linked.collision_live());
            CHANGE.set(true);
            assert!(!linked.collision_live());
            let new_linked = CollisionFighter::capture(7, 0x10017).unwrap();
            assert!(new_linked.collision_live());
            PRACTICE.set(8);
            assert!(!new_linked.collision_live());
        }
    }
}
