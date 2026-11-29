//! Copy stage facts on Player 1's owned fighter frame.
use crate::engine::macro_ui::scenario::{CopyState, StageCopy, Sweep, Swept, Why};
use crate::engine::macro_ui::scrub_track::Block;
use crate::runtime::game::natives;

/// The caller is Player 1's fighter frame in owned practice.
pub(super) unsafe fn frame(block: &Block, accessor: usize) {
    if !block.set_stage_owned(true) { crate::runtime::ui::worker::wake(); }
    if !block.stage_active() { return; }
    let Some(mut copy) = block.stage.try_lock() else { return };
    if !matches!(copy.state, CopyState::Wanted | CopyState::Sweeping) { return; }
    let Some(mut probe) = super::stage_geometry::RayProbe::new(accessor) else {
        copy.state = CopyState::Failed(Why::StageUnread);
        crate::runtime::ui::worker::wake();
        return;
    };
    if copy.state == CopyState::Wanted {
        let facts = (|| {
            let blast = super::tech_surfaces::blast_bounds()?;
            let camera = natives::camera_limit_range()?;
            let id = natives::stage_id();
            let form = natives::stage_form(id)?;
            (blast.into_iter().all(f32::is_finite) && camera[2].is_finite()
                && blast[0] < blast[1] && blast[3] < blast[2])
                .then_some((blast, camera[2], (id, form)))
        })();
        let Some((blast, camera_top, key)) = facts else {
            copy.state = CopyState::Failed(Why::StageUnread);
            crate::runtime::ui::worker::wake();
            return;
        };
        copy.blast = blast;
        copy.camera_top = camera_top;
        copy.key = Some(key);
        copy.sweep = Some(Sweep::new(blast));
        copy.state = CopyState::Sweeping;
    }
    let StageCopy { sweep, lines, len, .. } = &mut *copy;
    let state = match sweep.as_mut().expect("sweeping has a sweep").step(&mut probe, 24, lines, len) {
        Swept::More => return,
        Swept::Done => CopyState::Done,
        Swept::Full => CopyState::Failed(Why::StageTooBig),
        Swept::Unread => CopyState::Failed(Why::StageUnread),
    };
    copy.sweep = None;
    copy.state = state;
    crate::runtime::ui::worker::wake();
}
