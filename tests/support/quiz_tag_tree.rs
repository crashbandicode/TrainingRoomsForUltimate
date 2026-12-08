use crate::{fighter_tag, nn::ui2d::{Layout, Pane, Parts}, registry};

fn node(name: &str) -> Pane {
    let mut p: Pane = unsafe { core::mem::zeroed() };
    p.flags = 1; p.alpha = 255; p.global_alpha = 255;
    p.name[..name.len()].copy_from_slice(name.as_bytes());
    p.global_matrix.as_flattened_mut().copy_from_slice(&[1.,0.,0.,0., 0.,1.,0.,0., 0.,0.,1.,0.]); p
}

fn children(parent: &mut Pane, children: &mut [&mut Pane]) {
    let head = &raw mut parent.children_list;
    let mut prev = head;
    for child in children { let link = &raw mut child.link; unsafe { (*prev).next=link; (*link).prev=prev; } prev=link; }
    unsafe { (*prev).next=head; (*head).prev=prev; }
}

// All native links point into this one heap allocation. A read borrows the whole
// current fixture, just as the regular Calculate pass owns its current holders.
struct CursorTree {
    root: Pane, canvas: Pane, sub: Pane, inner: Layout, part: Parts, on: Pane,
    arrow: Pane, player: Pane, number: Pane, back: Pane, name: Pane, outer: Layout,
    holder: [usize; 0x460/8], live: [*const u8; 1], manager: [*const *const u8; 2],
    instance: *const u8, slot: *const *const u8,
}

impl CursorTree {
    fn new() -> Box<Self> {
        use core::ptr::{null, null_mut};
        let mut f = Box::new(Self {
            root: node("RootPane"), canvas: node("720p"), sub: node("RootPane"),
            inner: Layout { root_pane: null_mut(), layout_name: c"info_melee_lct_cursor_player".as_ptr() },
            part: Parts { pane: node("set_cursor_p1"), layout: null_mut() }, on: node("cursor_onoff"),
            arrow: node("cursor"), player: node("player"), number: node("set_txt_num"), back: node("name_bg"), name: node("set_txt_name"),
            outer: Layout { root_pane: null_mut(), layout_name: c"info_playercursor".as_ptr() },
            holder: [0; 0x460/8], live: [null(); 1], manager: [null(); 2], instance: null(), slot: null(),
        });
        children(&mut f.root, &mut [&mut f.canvas]); children(&mut f.canvas, &mut [&mut f.part.pane]);
        children(&mut f.sub, &mut [&mut f.on]); children(&mut f.on, &mut [&mut f.arrow, &mut f.player]);
        children(&mut f.player, &mut [&mut f.number, &mut f.back, &mut f.name]);
        f.name.size_x=8.; f.name.size_y=12.; f.name.base_position=8; f.name.global_matrix.as_flattened_mut()[3]=50.;
        f.back.size_x=20.; f.back.size_y=8.; f.back.global_matrix.as_flattened_mut()[3]=50.; f.number.flags=0; f.arrow.flags=0;
        f.part.pane.vtable=(crate::runtime::game::text_base()+0x4f3_f928) as u64;
        f.inner.root_pane=&raw mut f.sub; f.part.layout=&raw mut f.inner; f.outer.root_pane=&raw mut f.root;
        f.holder[0x458/8]=(&raw mut f.outer) as usize; f.live[0]=f.holder.as_ptr().cast();
        f.manager=[f.live.as_ptr(), f.live.as_ptr_range().end]; f.instance=f.manager.as_ptr().cast(); f.slot=&raw const f.instance;
        fighter_tag::observe(&raw mut f.outer, b"info_playercursor"); f
    }

    fn read(&self) -> Option<[f32; 4]> {
        registry::set_manager_slot((&raw const self.slot) as usize);
        unsafe { fighter_tag::p1_bounds() }
    }
}

impl Drop for CursorTree { fn drop(&mut self) { registry::set_manager_slot(0); } }

#[test]
fn quiz_pin_native_tag_tree_replacement_visibility_and_transforms() {
    let mut f=CursorTree::new();
    assert_eq!(f.read(),Some([40.,-4.,60.,12.]));
    // Lower-left origin under rotation/negative scale; the native text can be shown without its background.
    f.back.alpha=0; f.name.base_position=9; f.name.global_matrix.as_flattened_mut()[..8].copy_from_slice(&[0.,-2.,0.,25.,-1.,0.,0.,80.]);
    assert_eq!(f.read(),Some([1.,72.,25.,80.]));
    f.on.flags=0; assert_eq!(f.read(),None); f.on.flags=1;
    f.name.flags=0; f.number.flags=1; f.number.size_x=4.; f.number.size_y=6.; assert_eq!(f.read(),Some([-2.,-3.,2.,3.]));
    f.number.global_matrix.as_flattened_mut()[3]=f32::NAN; assert_eq!(f.read(),None); f.number.global_matrix.as_flattened_mut()[3]=100.;
    f.part.pane.vtable ^= 8; assert_eq!(f.read(),None); f.part.pane.vtable ^= 8;
    f.part.layout=core::ptr::null_mut(); assert_eq!(f.read(),None); f.part.layout=&raw mut f.inner;
    // Take the holder out, then reuse the identical addresses for a non-cursor layout and finally a fresh cursor.
    f.manager[1]=f.manager[0]; assert_eq!(f.read(),None); f.manager[1]=f.live.as_ptr_range().end;
    f.outer.layout_name=c"info_melee".as_ptr(); assert_eq!(f.read(),None); f.outer.layout_name=c"info_playercursor".as_ptr();
    assert_eq!(f.read(),Some([98.,-3.,102.,3.]));
}
