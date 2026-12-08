use crate::{fighter_tag, nn::ui2d::{Layout, Pane, Parts}, registry};

fn node(name: &str) -> Pane {
    let mut p: Pane = unsafe { core::mem::zeroed() };
    p.flags = 1; p.alpha = 255; p.global_alpha = 255;
    p.name[..name.len()].copy_from_slice(name.as_bytes());
    p.global_matrix.as_flattened_mut().copy_from_slice(&[1.,0.,0.,0., 0.,1.,0.,0., 0.,0.,1.,0.]); p
}

// Link live nodes for one synchronous read, after the owner has finished editing them.
unsafe fn children(parent: *mut Pane, children: &[*mut Pane]) {
    let head = &raw mut (*parent).children_list;
    let mut prev = head;
    for &child in children {
        let link = &raw mut (*child).link;
        (*prev).next = link; (*link).prev = prev; prev = link;
    }
    (*prev).next = head; (*head).prev = prev;
}

struct Tree {
    outer: Layout, part: Parts, on: Pane, arrow: Pane, number: Pane, back: Pane, name: Pane,
    registered: bool, has_layout: bool, has_p1: bool, p2_first: bool,
}

impl Tree {
    fn read(&mut self) -> Option<[f32; 4]> {
        let mut root = node("RootPane"); let mut canvas = node("720p"); let mut sub = node("RootPane");
        let mut player = node("player"); let mut p2 = node("set_cursor_p2");
        let mut inner = Layout { root_pane: &raw mut sub, layout_name: c"info_melee_lct_cursor_player".as_ptr() };
        self.part.layout = if self.has_layout { &raw mut inner } else { core::ptr::null_mut() };
        self.outer.root_pane = &raw mut root;
        let mut holder = [0usize; 0x460/8]; holder[0x458/8] = (&raw mut self.outer) as usize;
        let live = [holder.as_ptr().cast::<u8>()];
        unsafe {
            children(&raw mut root, &[&raw mut canvas]);
            let first = &raw mut self.part.pane;
            let second = &raw mut p2;
            if !self.has_p1 { children(&raw mut canvas, &[second]); }
            else if self.p2_first { children(&raw mut canvas, &[second, first]); }
            else { children(&raw mut canvas, &[first, second]); }
            children(&raw mut sub, &[&raw mut self.on]);
            children(&raw mut self.on, &[&raw mut self.arrow, &raw mut player]);
            children(&raw mut player, &[&raw mut self.number, &raw mut self.back, &raw mut self.name]);
            let manager = [live.as_ptr(), live.as_ptr().add(usize::from(self.registered))];
            let instance = manager.as_ptr(); let slot = &raw const instance;
            struct Reset; impl Drop for Reset { fn drop(&mut self) { registry::set_manager_slot(0); } }
            let _reset = Reset;
            registry::set_manager_slot((&raw const slot) as usize);
            fighter_tag::p1_bounds()
        }
    }
}

#[test]
fn quiz_pin_native_tag_tree_replacement_visibility_and_transforms() {
    let mut t = Tree {
        outer: Layout { root_pane: core::ptr::null_mut(), layout_name: c"info_playercursor".as_ptr() },
        part: Parts { pane: node("set_cursor_p1"), layout: core::ptr::null_mut() },
        on: node("cursor_onoff"), arrow: node("cursor"), number: node("set_txt_num"), back: node("name_bg"), name: node("set_txt_name"),
        registered: true, has_layout: true, has_p1: true, p2_first: false,
    };
    t.part.pane.vtable = (crate::runtime::game::text_base()+0x4f3_f928) as u64;
    t.name.size_x=8.; t.name.size_y=12.; t.name.base_position=8; t.name.global_matrix.as_flattened_mut()[3]=50.;
    t.back.size_x=20.; t.back.size_y=8.; t.back.global_matrix.as_flattened_mut()[3]=50.;
    t.number.flags=0; t.arrow.flags=0;
    fighter_tag::observe(&raw mut t.outer,b"info_playercursor");
    assert_eq!(t.read(),Some([40.,-4.,60.,12.]));
    t.back.alpha=0; t.name.base_position=9; t.name.global_matrix.as_flattened_mut()[..8].copy_from_slice(&[0.,-2.,0.,25.,-1.,0.,0.,80.]);
    assert_eq!(t.read(),Some([1.,72.,25.,80.]));
    t.on.flags=0; assert_eq!(t.read(),None); t.on.flags=1;
    t.name.flags=0; t.number.flags=1; t.number.size_x=4.; t.number.size_y=6.; assert_eq!(t.read(),Some([-2.,-3.,2.,3.]));
    t.number.global_matrix.as_flattened_mut()[3]=f32::NAN; assert_eq!(t.read(),None); t.number.global_matrix.as_flattened_mut()[3]=100.;
    t.part.pane.vtable ^= 8; assert_eq!(t.read(),None); t.part.pane.vtable ^= 8;
    t.has_layout=false; assert_eq!(t.read(),None); t.has_layout=true;
    t.registered=false; assert_eq!(t.read(),None); t.registered=true;
    t.outer.layout_name=c"info_melee".as_ptr(); assert_eq!(t.read(),None); t.outer.layout_name=c"info_playercursor".as_ptr();
    assert_eq!(t.read(),Some([98.,-3.,102.,3.]));
    t.p2_first=true;
    assert_eq!(t.read(),Some([98.,-3.,102.,3.]), "a visible P1 tag is identified by name, not its sibling index");
    t.has_p1=false; assert_eq!(t.read(),None, "never substitute P2 for an absent P1");
}
