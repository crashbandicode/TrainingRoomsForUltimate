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

#[test]
fn quiz_pin_native_tag_tree_replacement_visibility_and_transforms() {
    let mut root = node("RootPane"); let mut canvas = node("720p"); let mut sub = node("RootPane");
    let mut inner = Layout { root_pane: &raw mut sub, layout_name: c"info_melee_lct_cursor_player".as_ptr() };
    let mut part = Parts { pane: node("set_cursor_p1"), layout: &raw mut inner };
    part.pane.vtable = (crate::runtime::game::text_base()+0x4f3_f928) as u64;
    let mut on=node("cursor_onoff"); let mut arrow=node("cursor"); let mut player=node("player");
    let mut number=node("set_txt_num"); let mut back=node("name_bg"); let mut name=node("set_txt_name");
    children(&mut root,&mut [&mut canvas]); children(&mut canvas,&mut [&mut part.pane]);
    children(&mut sub,&mut [&mut on]); children(&mut on,&mut [&mut arrow,&mut player]); children(&mut player,&mut [&mut number,&mut back,&mut name]);
    name.size_x=8.; name.size_y=12.; name.base_position=8; name.global_matrix.as_flattened_mut()[3]=50.;
    back.size_x=20.; back.size_y=8.; back.global_matrix.as_flattened_mut()[3]=50.;
    number.flags=0; arrow.flags=0;
    let mut outer=Layout{root_pane:&raw mut root,layout_name:c"info_playercursor".as_ptr()};
    let mut holder=[0usize;0x460/8]; holder[0x458/8]=(&raw mut outer) as usize;
    let live=[holder.as_ptr() as *const u8]; let mut manager=[live.as_ptr(),unsafe{live.as_ptr().add(1)}];
    let instance=manager.as_ptr(); let slot=&raw const instance;
    struct Reset; impl Drop for Reset {fn drop(&mut self){ registry::set_manager_slot(0); }} let _reset=Reset;
    registry::set_manager_slot((&raw const slot) as usize); fighter_tag::observe(&raw mut outer,b"info_playercursor");
    let read=|| unsafe{fighter_tag::p1_bounds()};
    assert_eq!(read(),Some([40.,-4.,60.,12.]));
    // Lower-left origin under rotation/negative scale; the native text can be shown without its background.
    back.alpha=0; name.base_position=9; name.global_matrix.as_flattened_mut()[..8].copy_from_slice(&[0.,-2.,0.,25.,-1.,0.,0.,80.]);
    assert_eq!(read(),Some([1.,72.,25.,80.]));
    on.flags=0; assert_eq!(read(),None); on.flags=1;
    name.flags=0; number.flags=1; number.size_x=4.; number.size_y=6.; assert_eq!(read(),Some([-2.,-3.,2.,3.]));
    number.global_matrix.as_flattened_mut()[3]=f32::NAN; assert_eq!(read(),None); number.global_matrix.as_flattened_mut()[3]=100.;
    part.pane.vtable ^= 8; assert_eq!(read(),None); part.pane.vtable ^= 8;
    part.layout=core::ptr::null_mut(); assert_eq!(read(),None); part.layout=&raw mut inner;
    // Take the holder out, then reuse the identical addresses for a non-cursor layout and finally a fresh cursor.
    manager[1]=manager[0]; assert_eq!(read(),None); manager[1]=unsafe{manager[0].add(1)};
    outer.layout_name=c"info_melee".as_ptr(); assert_eq!(read(),None); outer.layout_name=c"info_playercursor".as_ptr();
    assert_eq!(read(),Some([98.,-3.,102.,3.]));
    // A rebuild can insert a sibling without changing the native lookup name or the live P1 sublayout.
    let mut p2 = node("set_cursor_p2");
    children(&mut canvas, &mut [&mut p2, &mut part.pane]);
    assert_eq!(read(), Some([98.,-3.,102.,3.]), "a visible P1 tag is identified by name, not its sibling index");
    children(&mut canvas, &mut [&mut p2]);
    assert_eq!(read(), None, "never substitute P2 for an absent P1");
}
