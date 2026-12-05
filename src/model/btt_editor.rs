//! BTT path input belongs to placement. Authored changes are handed to the course writer.
use super::*;
use super::motion::{DraftSample, PathDraft, PathEdit, SegmentCheck, MAX_MOVING_PATHS};
use super::super::chords::logical::{L, R, ZR};
#[cfg(any(test, target_os = "switch"))]
use super::super::chords::Sample;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PathEntry { Trace, Options, Preview }

struct Drawing {
    slot: u8,
    draft: PathDraft,
    pressed_at: [f32; 2],
    observed: [f32; 2],
    pending: Option<[f32; 2]>,
    latched: bool,
    released: bool,
    release_point: Option<[f32; 2]>,
    snap_checked: bool,
    unread: bool,
}

impl Drawing {
    fn sample(
        &mut self,
        anchor: [f32; 2],
        point: [f32; 2],
        segment: &mut impl FnMut([f32; 2], [f32; 2]) -> SegmentCheck,
    ) -> SegmentCheck {
        if self.draft.via().len() == super::motion::MAX_PATH_VERTICES - 1 {
            return SegmentCheck::Clear;
        }
        let last = self.draft.via().last().map_or(anchor, |xy| {
            xy.map(|x| (f64::from(x) / 10.0) as f32)
        });
        let clipped = segment(last, point);
        let Some(clipped_point) = clipped.clip(point) else { return clipped; };
        if clipped_point == last {
            return SegmentCheck::Clear;
        }
        let mut original = None;
        let status = self.draft.sample(clipped_point, |_, to| Some(to), |from, to| {
            // Reuse the first native result only if quantization produced the
            // exact span already tested. A simplification always checks its own.
            let check = if original.is_none() && clipped.is_clear() && [from, to] == [last, point] {
                clipped
            } else {
                segment(from, to)
            };
            original.get_or_insert(check);
            check.is_clear()
        });
        if status == DraftSample::Blocked {
            // A rounded point can land just beyond a certified wall contact.
            // Keep the last accepted point and allow the next input to retreat.
            original.unwrap_or(SegmentCheck::Unread)
        } else {
            SegmentCheck::Clear
        }
    }
}

#[derive(Clone, Copy)]
enum Undo { Remember(PathEdit), Clear, Keep }

pub(super) struct PathEditor {
    gamecube: bool,
    choose: Option<PathEntry>,
    option_press: Option<u8>,
    panel: Option<(u8, u8)>,
    preview: Option<u32>,
    first_preview_frame: bool,
    drawing: Option<Drawing>,
    undo: Option<PathEdit>,
    waiting: Option<(u32, Undo)>,
    // A static target can be configured before its first trace.
    presets: [u8; MAX],
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PathInput { Placement, Choose, Panel, Preview, Trace, Finishing }

/// A button taken by another owner stays unavailable until a physical up sample.
pub(super) struct ButtonHandback {
    held: u16,
    returning: u16,
}

impl ButtonHandback {
    pub(super) const EMPTY: Self = Self { held: 0, returning: 0 };

    pub(super) fn return_control(&mut self) { self.returning = u16::MAX; }

    pub(super) fn hand_back(&mut self, physical: u16) {
        self.held |= physical;
    }

    #[cfg(any(test, target_os = "switch"))]
    fn inherited(&self, physical: u16) -> u16 {
        self.held | (self.returning & physical)
    }

    #[cfg(any(test, target_os = "switch"))]
    fn observe(&mut self, physical: u16, taken: u16) -> u16 {
        let withheld = self.inherited(physical) | taken;
        self.held = withheld & physical;
        self.returning = taken;
        withheld
    }
}

enum PathPad { Placement, Editor, FinalStroke }

fn snap_button_mask(gamecube: bool) -> u16 { bit(if gamecube { ZR } else { L }) }

const SPEEDS: [u32; 3] = [512, 1024, 2048];
const DEFAULT_PRESET: u8 = 1 | 4;
// restriction: btt-path-terrain
const UNVERIFIED: &str = "Cannot verify past here";

impl PathEditor {
    pub(super) const EMPTY: Self = Self { gamecube: false, choose: None, option_press: None, panel: None,
        preview: None, first_preview_frame: false, drawing: None, undo: None, waiting: None, presets: [DEFAULT_PRESET; MAX] };
}

impl Btt {
    pub(super) fn clear_path_editor(&mut self) { self.editor = PathEditor::EMPTY; }

    pub(super) fn clear_removed_path_edits(&mut self) {
        self.editor.presets.fill(DEFAULT_PRESET);
        self.editor.undo = None;
    }

    pub(super) fn remove_path_editor_slot(&mut self, slot: usize) {
        let slot = slot as u8;
        let shifted = |other: u8| (other != slot).then_some(other - u8::from(other > slot));
        self.editor.presets.copy_within(usize::from(slot) + 1.., usize::from(slot));
        self.editor.presets[MAX - 1] = DEFAULT_PRESET;
        if let Some(edit) = self.editor.undo.as_mut() {
            if let Some(new_slot) = shifted(edit.slot) { edit.slot = new_slot; }
            else { self.editor.undo = None; }
        }
        self.editor.option_press = self.editor.option_press.and_then(shifted);
        if let Some(draw) = self.editor.drawing.as_ref() {
            self.settled_path_anchor(usize::from(draw.slot), shifted(draw.slot).map(usize::from));
        }
    }

    pub fn set_path_pad_style(&mut self, gamecube: bool) {
        if self.editor.gamecube != gamecube {
            self.release_snap_hold();
        }
        self.editor.gamecube = gamecube;
    }

    pub(super) fn write_path_notice(&self, out: &mut impl Write) -> Option<fmt::Result> {
        if self.editor.preview.is_some() && self.editor.panel.is_none() {
            return Some(out.write_str("Preview course · B back"));
        }
        if self.editor.choose.is_some() {
            return Some(out.write_str("Point at a target · A choose · B back"));
        }
        if let Some(d) = &self.editor.drawing {
            let finish = if d.latched { "press A" } else if self.editor.gamecube { "release Z" } else { "release R" };
            let left = 23 - d.draft.via().len();
            return Some(if left == 0 { write!(out, "Path full · {finish} to keep") }
                else if self.path_waits_for_frame() { write!(out, "T{} · Step to check the path", d.slot + 1) }
                else if d.unread { write!(out, "{UNVERIFIED} · {left} points left · {finish} to keep") }
                else { write!(out, "T{} · {left} points left · {finish} to keep", d.slot + 1) });
        }
        None
    }

    pub(super) fn write_place_controls(&self, out: &mut impl Write) -> fmt::Result {
        out.write_str(if self.hovered_removal_slot().is_some() { "A place  B remove  + start" }
            else { "A place  B undo  + start" })?;
        out.write_str(if self.editor.gamecube { "  ·  R + stick snap" } else { "  ·  L + stick snap" })?;
        if self.editor.panel.is_none() && self.nearest_path_slot().is_some() {
            out.write_str(if self.editor.gamecube { "  ·  Z trace  R trigger options" } else { "  ·  R trace  ZR options" })?;
        }
        Ok(())
    }

    #[cfg(any(test, target_os = "switch"))]
    pub(crate) fn eligible_placement_chord(&self, p: Pad, binding: u16) -> bool {
        binding != 0 && binding & self.placement_input.inherited(p.held) == 0
    }

    /// Sample the physical pad even when another input owner will handle it.
    #[cfg(any(test, target_os = "switch"))]
    pub(crate) fn placement_buttons(&mut self, p: Pad, taken: u16) -> Pad {
        if self.phase != Phase::Placing {
            return p;
        }
        let returning = self.placement_input.returning == u16::MAX;
        let withheld = self.placement_input.observe(p.held, taken);
        self.retire_placement_gestures(withheld, returning || p.pressed & taken != 0);
        if self.start_queued {
            // The fighter pass can enter Ready after any pending Place poll.
            self.placement_input.hand_back(p.held);
        }
        Self::admit_buttons(p, !withheld)
    }

    /// Take a snapshot with zero before routing, then include it in the
    /// result to keep an inherited button's real release out of the game.
    #[cfg(any(test, target_os = "switch"))]
    pub(crate) fn game_button_mask(&self, before: u16) -> u16 {
        before | self.placement_input.held
    }

    #[cfg(any(test, target_os = "switch"))]
    pub(crate) fn continue_game_button_handback(&mut self, held: u16) {
        if !matches!(self.phase, Phase::Placing | Phase::Ready) {
            self.placement_input.observe(held, 0);
        }
    }

    #[cfg(any(test, target_os = "switch"))]
    pub(crate) fn ready_buttons(&mut self, p: Pad, taken: u16) -> Pad {
        if self.phase != Phase::Ready { return p; }
        let withheld = self.placement_input.observe(p.held, taken);
        // Ready still needs physical held Plus/Minus and both actual sticks.
        Pad { pressed: p.pressed & !withheld, ..p }
    }

    /// Foreign controls stay quarantined from BTT through their release.
    /// Stock Pause is itself a native consumer: its controls must reach it.
    #[cfg(any(test, target_os = "switch"))]
    pub(crate) fn suspend_input(&mut self, pad: Pad, stock_pause_owner: bool) -> u16 {
        let before = self.game_button_mask(0);
        self.continue_game_button_handback(pad.held);
        if self.phase == Phase::Placing {
            self.placement_buttons(pad, u16::MAX);
        } else {
            self.ready_buttons(pad, u16::MAX);
            self.interrupt_input();
        }
        if self.phase == Phase::Ready && stock_pause_owner { 0 } else { self.game_button_mask(before) }
    }

    pub(super) fn resume_placement_input(&mut self) {
        if self.phase == Phase::Placing {
            self.placement_input.return_control();
            self.retire_placement_gestures(u16::MAX, false);
        }
    }

    #[cfg(any(test, target_os = "switch"))]
    pub(crate) fn placement_step_admitted(&self, p: Pad, taken: u16, native_step_pressed: bool) -> bool {
        matches!(self.phase, Phase::Placing | Phase::Ready) && native_step_pressed
            && (taken | self.placement_input.inherited(p.held)) & bit(ZL) == 0
    }

    #[cfg(any(test, target_os = "switch"))]
    pub(crate) fn placement_step_taken(&self, stepping: bool) -> u16 {
        if !stepping {
            return 0;
        }
        // Certification of a pending stroke can step while the trace still
        // owns a genuine R hold, even though all other buttons belong to Step.
        if self.editor.drawing.as_ref().is_some_and(|d| !d.latched && !d.released) {
            !bit(R)
        } else {
            u16::MAX
        }
    }

    fn admit_buttons(p: Pad, allowed: u16) -> Pad {
        Pad { held: p.held & allowed, pressed: p.pressed & allowed, ..p }
    }

    fn retire_placement_gestures(&mut self, withheld: u16, interrupted: bool) {
        if interrupted || withheld & bit(B) != 0 {
            self.clean = false;
        }
        if withheld & bit(ZR) != 0 {
            self.editor.option_press = None;
        }
        if withheld & bit(R) != 0 && self.editor.drawing.as_ref().is_some_and(|d| !d.latched && !d.released) {
            self.editor.drawing = None;
        }
        if withheld & snap_button_mask(self.editor.gamecube) != 0 {
            self.release_snap_hold();
        }
    }

    #[cfg(any(test, target_os = "switch"))]
    pub(crate) fn placement_shortcuts(&self, sample: Sample, stick: [f32; 2]) -> Sample {
        let p = Pad { held: sample.held, pressed: sample.pressed, stick, ..Pad::default() };
        Sample {
            inherited: self.placement_input.inherited(p.held),
            ..sample.with_gesture(self.placement_gesture(p, sample.gamecube))
        }
    }

    // The chord detector asks before it claims this sample. Use the same
    // handback filter and hold qualification as the subsequent editor poll.
    #[cfg(any(test, target_os = "switch"))]
    pub(crate) fn placement_gesture(&self, p: Pad, gamecube: bool) -> u16 {
        if self.phase != Phase::Placing || self.start_queued || self.pending_hot.is_some() {
            return 0;
        }
        let p = Self::admit_buttons(p, !self.placement_input.inherited(p.held));
        let held_trace = self.editor.drawing.as_ref().is_some_and(|d| !d.latched && !d.released);
        if held_trace && p.held & bit(R) != 0 {
            return bit(R) | DPAD;
        }
        let held_snap = p.held & snap_button_mask(gamecube);
        if held_snap != 0 && self.snap_hold != SnapHold::Up && self.editor.gamecube == gamecube {
            return held_snap | DPAD;
        }
        let starts_trace = self.path_input_owner() == PathInput::Placement && self.editor.waiting.is_none()
            && p.pressed & (bit(A) | bit(B) | bit(X) | bit(Y) | bit(PLUS)) == 0
            && self.trace_start_slot(p).is_some_and(|slot| self.can_start_trace(slot));
        if starts_trace && p.held & bit(R) != 0 {
            return bit(R) | DPAD;
        }
        let stick_moving = p.stick.into_iter().any(|axis| axis.abs() >= DEAD);
        let snap = self.snap_button(p, stick_moving, false, gamecube);
        if snap != 0 { snap | DPAD } else { 0 }
    }

    pub(super) fn suspend_snap_hold(&mut self, p: Pad) {
        let held = self.snap_hold != SnapHold::Up && p.held & snap_button_mask(self.editor.gamecube) != 0;
        self.release_snap_hold();
        if held {
            // A deliberate action can suspend geometry without releasing the shoulder.
            self.snap_hold = SnapHold::Standby;
        }
    }

    pub(super) fn snap_held(&mut self, p: Pad, motion: [f32; 2], armed: bool) -> bool {
        let snap = self.snap_button(p, motion != [0.0; 2], armed, self.editor.gamecube);
        if snap != 0 && self.editor.gamecube {
            self.editor.option_press = None;
        }
        snap != 0
    }

    fn snap_button(&self, p: Pad, moving: bool, armed: bool, gamecube: bool) -> u16 {
        if self.editor.panel.is_some() || self.editor.choose.is_some() || self.editor.drawing.is_some()
            || self.editor.waiting.is_some() || p.save || p.load || p.held & (bit(ZL) | bit(B)) != 0
            || p.pressed & (bit(X) | bit(Y) | bit(PLUS)) != 0 {
            return 0;
        }
        if !gamecube {
            return if self.editor.option_press.is_none() { p.held & bit(L) } else { 0 };
        }
        // A held D-pad is intent even between the normal movement repeat ticks.
        if armed || moving || p.held & DPAD != 0 || p.pressed & bit(A) != 0 {
            p.held & bit(ZR)
        } else {
            0
        }
    }

    pub fn stage_id(&self) -> i32 { self.stage }

    pub fn selected_path_slot(&self) -> Option<usize> {
        self.editor.panel.map(|(slot, _)| usize::from(slot))
            .or_else(|| self.editor.drawing.as_ref().map(|d| usize::from(d.slot)).filter(|&slot| slot < self.n))
            .or_else(|| self.nearest_path_slot())
    }

    fn nearest_path_slot(&self) -> Option<usize> { self.nearest_slot(self.n) }

    fn nearest_trace_slot(&self) -> Option<usize> { self.nearest_slot(self.n + usize::from(self.queued)) }

    pub(super) fn hovered_removal_slot(&self) -> Option<usize> {
        if self.path_input_owner() != PathInput::Placement { return None; }
        self.nearest_trace_slot()
    }

    fn nearest_slot(&self, count: usize) -> Option<usize> {
        if self.phase != Phase::Placing { return None; }
        let mut nearest = None;
        let mut best = f32::INFINITY;
        for (slot, &[x, y]) in self.at[..count].iter().enumerate() {
            let d = (x - self.cursor[0]).powi(2) + (y - self.cursor[1]).powi(2);
            if d <= RADIUS * RADIUS && d < best {
                best = d;
                nearest = Some(slot);
            }
        }
        nearest
    }

    pub fn path_draft(&self) -> Option<(usize, &PathDraft)> {
        self.editor.drawing.as_ref().map(|drawing| (usize::from(drawing.slot), &drawing.draft))
    }

    pub fn preview_tick(&self) -> Option<u32> { self.editor.preview }

    pub fn advance_path_preview(&mut self) -> bool {
        if let Some(tick) = self.editor.preview {
            if core::mem::take(&mut self.editor.first_preview_frame) { return false; }
            let next = tick.wrapping_add(1);
            self.poses[0] = self.paths.sample(self.layout(), self.allowed_paths, next);
            self.editor.preview = Some(next);
            return next == 1 && self.path_signature != 0;
        }
        false
    }

    pub fn path_panel(&self) -> Option<PathPanel> {
        let (slot, row) = self.editor.panel?;
        let i = usize::from(slot);
        let (speed, back_and_forth) = self.path_settings(i);
        Some(PathPanel { slot, row, speed, back_and_forth, can_undo: self.editor.undo.is_some_and(|e| e.slot == slot),
            has_path: self.moving_slot(i), preview: self.editor.preview.is_some() })
    }

    fn path_settings(&self, i: usize) -> (u32, bool) {
        let preset = self.editor.presets[i];
        self.path_edit(i).map_or((SPEEDS[usize::from(preset & 3)], preset & 4 != 0),
            |edit| (edit.speed, edit.back_and_forth))
    }

    fn original_path(&self, slot: u8) -> PathEdit {
        let i = usize::from(slot);
        self.path_edit(i).unwrap_or_else(|| {
            let (speed, back_and_forth) = self.path_settings(i);
            PathEdit { slot, anchor: self.at[i], via: [[0; 2]; 23], len: 0, speed, back_and_forth }
        })
    }

    pub fn choose_path_entry(&mut self, action: PathEntry) {
        self.editor.choose = Some(action);
        self.editor.option_press = None;
        self.editor.panel = None;
        self.editor.preview = None;
        self.editor.drawing = None;
        self.msg.1 = 0;
        if action == PathEntry::Preview {
            self.editor.choose = None;
            self.start_preview();
        }
    }

    fn start_preview(&mut self) {
        self.editor.preview = Some(0);
        self.editor.first_preview_frame = true;
    }

    fn can_start_trace(&self, slot: usize) -> bool {
        self.moving_slot(slot) || (0..self.n).filter(|&i| self.moving_slot(i)).count() < MAX_MOVING_PATHS
    }

    fn begin_path(&mut self, action: PathEntry, slot: u8, latched: bool) {
        self.msg.1 = 0;
        match action {
            PathEntry::Options => self.editor.panel = Some((slot, 0)),
            PathEntry::Preview => self.start_preview(),
            PathEntry::Trace => {
                if !self.can_start_trace(usize::from(slot)) {
                    // restriction: btt-moving-path-count
                    self.say(false, format_args!("Six moving targets already placed"));
                    return;
                }
                self.editor.drawing = Some(Drawing { slot, draft: PathDraft::new(self.at[usize::from(slot)]),
                    observed: self.cursor, pressed_at: self.cursor, pending: None, latched, released: false,
                    release_point: None, snap_checked: false, unread: false });
            }
        }
    }

    pub fn settle_path_edit(&mut self, result: impl FnOnce(u32) -> Option<bool>) {
        let Some((ticket, undo)) = self.editor.waiting else { return; };
        let Some(accepted) = result(ticket) else { return; };
        self.editor.waiting = None;
        if accepted {
            match undo {
                Undo::Remember(old) => self.editor.undo = Some(old),
                Undo::Clear => self.editor.undo = None,
                Undo::Keep => {}
            }
        } else {
            self.say(false, format_args!("Course changed before the path edit finished"));
        }
    }

    fn submit_path(&mut self, edit: PathEdit, undo: Undo, submit: &mut impl FnMut(i32, PathEdit) -> Option<u32>) {
        if let Some(ticket) = submit(self.stage, edit) {
            self.editor.waiting = Some((ticket, undo));
        } else {
            self.say(false, format_args!("Course change pending. Try again."));
        }
    }

    fn panel_input(&mut self, p: Pad, submit: &mut impl FnMut(i32, PathEdit) -> Option<u32>) {
        let (slot, row) = self.editor.panel.expect("open target options");
        let pressed = |button| p.pressed & bit(button) != 0;
        if pressed(B) {
            self.editor.panel = None;
            return;
        }
        if pressed(DPAD_UP) || pressed(DPAD_DOWN) {
            self.editor.panel = Some((slot, (row + if pressed(DPAD_UP) { 4 } else { 1 }) % 5));
            return;
        }
        if self.editor.waiting.is_some() { return; }
        let left = pressed(DPAD_LEFT);
        let right = pressed(DPAD_RIGHT);
        let activate = pressed(A);
        if !(activate || row <= 1 && (left || right)) { return; }
        let i = usize::from(slot);
        let old = self.original_path(slot);
        let mut edit = old;
        match row {
            0 | 1 => {
                let mut speed = SPEEDS.iter().position(|speed| *speed == old.speed).expect("validated course speed");
                if row == 0 { speed = (speed + if left { 2 } else { 1 }) % 3; }
                if row == 1 { edit.back_and_forth = !edit.back_and_forth; }
                edit.speed = SPEEDS[speed];
                if old.len == 0 {
                    self.editor.presets[i] = speed as u8 | (u8::from(edit.back_and_forth) << 2);
                } else {
                    self.submit_path(edit, Undo::Keep, submit);
                }
            }
            2 => if let Some(previous) = self.editor.undo.filter(|previous| previous.slot == slot) {
                self.submit_path(previous, Undo::Clear, submit);
            },
            3 if old.len != 0 => {
                edit.len = 0;
                self.submit_path(edit, Undo::Remember(old), submit);
            }
            4 => self.start_preview(),
            _ => {}
        }
    }

    fn path_input_owner(&self) -> PathInput {
        if self.editor.preview.is_some() { PathInput::Preview }
        else if self.editor.panel.is_some() { PathInput::Panel }
        else if self.editor.choose.is_some() { PathInput::Choose }
        else if let Some(draw) = &self.editor.drawing {
            if draw.released { PathInput::Finishing } else { PathInput::Trace }
        } else { PathInput::Placement }
    }

    /// Return the ordinary placement inputs that are still owned by the crosshair.
    pub fn path_input(&mut self, p: Pad, submit: &mut impl FnMut(i32, PathEdit) -> Option<u32>) -> Pad {
        if self.phase != Phase::Placing || self.start_queued { return p; }
        let owner = self.path_input_owner();
        let routed = self.path_input_owned(p, submit);
        let returning = owner != PathInput::Placement && owner != self.path_input_owner();
        if returning {
            // This poll is the handback, including the actual close/finish press.
            self.placement_input.hand_back(p.held);
            self.retire_placement_gestures(u16::MAX, false);
        } else if owner != PathInput::Placement || matches!(routed, PathPad::Editor) {
            // A modal path editor can move its pointer, but it cannot release
            // placement gestures. A held trace still owns its physical R.
            self.retire_placement_gestures(!bit(R), false);
        }
        match routed {
            PathPad::Editor => Self::admit_buttons(Pad { stick: [0.; 2], save: false, load: false, ..p }, 0),
            // Finish at the movement this poll contributed, including D-pad.
            PathPad::FinalStroke => Self::admit_buttons(p, DPAD),
            PathPad::Placement if returning => {
                // Carry only an explicit layout command through the handback.
                let allowed = if p.held & bit(ZL) != 0 && p.pressed & (DPAD | bit(Y)) != 0 {
                    bit(ZL) | DPAD | bit(Y)
                } else { 0 };
                Self::admit_buttons(p, allowed)
            }
            PathPad::Placement => p,
        }
    }

    fn path_input_owned(&mut self, p: Pad, submit: &mut impl FnMut(i32, PathEdit) -> Option<u32>) -> PathPad {
        let pressed = |button| p.pressed & bit(button) != 0;
        let layout_chord = p.held & bit(ZL) != 0 && p.pressed & (DPAD | bit(Y)) != 0;
        let layout_action = p.save || p.load || layout_chord;
        if self.editor.preview.is_some() {
            if pressed(B) { self.editor.preview = None; }
            return PathPad::Editor;
        }
        if self.editor.panel.is_some() && !layout_action {
            self.panel_input(p, submit);
            return PathPad::Editor;
        }
        if layout_action {
            self.editor.option_press = None;
            self.editor.choose = None;
            self.editor.drawing = None;
            self.editor.panel = None;
            return PathPad::Placement;
        }
        if let Some(action) = self.editor.choose {
            if pressed(B) {
                self.editor.choose = None;
                return PathPad::Editor;
            }
            if pressed(A) {
                let slot = match action {
                    PathEntry::Trace => self.nearest_trace_slot(),
                    PathEntry::Options | PathEntry::Preview => self.nearest_path_slot(),
                };
                if let Some(slot) = slot {
                    self.editor.choose = None;
                    self.begin_path(action, slot as u8, true);
                }
                return PathPad::Editor;
            }
        }
        let finish_latched = self.editor.drawing.as_ref().is_some_and(|draw| draw.latched && pressed(A));
        let ordinary = [B, X, Y, PLUS].iter().any(|&key| pressed(key)) || pressed(A) && !finish_latched;
        if ordinary {
            self.editor.option_press = None;
            self.editor.choose = None;
            self.editor.drawing = None;
            return PathPad::Placement;
        }
        if let Some(draw) = &mut self.editor.drawing {
            if draw.released { return PathPad::Editor; }
            if finish_latched || !draw.latched && p.held & bit(R) == 0 {
                draw.released = true;
                // The release poll still owns its crosshair movement, including
                // when an earlier held sample is waiting for a real frame.
                return PathPad::FinalStroke;
            }
            return if draw.pending.is_some() { PathPad::Editor } else { PathPad::Placement };
        }
        if self.editor.choose.is_some() || self.editor.waiting.is_some() { return PathPad::Placement; }
        if pressed(ZR) && p.held & bit(ZL) == 0 { self.editor.option_press = self.nearest_path_slot().map(|i| i as u8); }
        if self.editor.option_press.is_some() && p.pressed & !bit(ZR) != 0 { self.editor.option_press = None; }
        if p.held & bit(ZR) == 0 {
            if let Some(slot) = self.editor.option_press.take() {
                self.begin_path(PathEntry::Options, slot, false);
                return PathPad::Editor;
            }
        }
        if let Some(slot) = self.trace_start_slot(p) { self.begin_path(PathEntry::Trace, slot as u8, false); }
        PathPad::Placement
    }

    fn trace_start_slot(&self, p: Pad) -> Option<usize> {
        if p.pressed & bit(R) != 0 && p.held & bit(ZL) == 0 {
            self.nearest_trace_slot()
        } else {
            None
        }
    }

    pub(super) fn settled_path_anchor(&mut self, queued: usize, kept: Option<usize>) {
        if self.editor.drawing.as_ref().is_some_and(|d| usize::from(d.slot) == queued) {
            if let Some(slot) = kept {
                self.editor.drawing.as_mut().expect("queued trace anchor").slot = slot as u8;
            } else {
                self.editor.drawing = None;
                self.resume_placement_input();
            }
        }
    }

    /// Queue the first unverified crosshair point. Only the real fighter pass
    /// can add a draft vertex or replace two legs with a simpler segment.
    pub fn sample_path_cursor(
        &mut self,
        live: bool,
        mut segment: impl FnMut([f32; 2], [f32; 2]) -> SegmentCheck,
        submit: &mut impl FnMut(i32, PathEdit) -> Option<u32>,
    ) {
        let Some(draw) = &mut self.editor.drawing else { return; };
        let cursor = if draw.released {
            *draw.release_point.get_or_insert(self.cursor)
        } else {
            self.cursor
        };
        if draw.pending.is_none() && draw.observed != cursor {
            draw.pending = Some(cursor);
        }
        if !live || usize::from(draw.slot) >= self.n {
            return;
        }

        if let Some(point) = draw.pending {
            let anchor = self.at[usize::from(draw.slot)];
            if !draw.snap_checked {
                if anchor != draw.pressed_at {
                    match segment(anchor, draw.pressed_at) {
                        SegmentCheck::Clear => {}
                        SegmentCheck::Pending => return,
                        SegmentCheck::Clipped(_) | SegmentCheck::Unread => {
                            self.reject_path_draft();
                            return;
                        }
                    }
                }
                draw.snap_checked = true;
            }
            draw.unread = match draw.sample(anchor, point, &mut segment) {
                SegmentCheck::Pending => return,
                SegmentCheck::Unread if draw.draft.via().is_empty() => {
                    self.reject_path_draft();
                    return;
                }
                SegmentCheck::Unread => true,
                SegmentCheck::Clear | SegmentCheck::Clipped(_) => false,
            };
            // An unread pointer position is consumed, not a draft vertex. A
            // later movement is checked from the last certified vertex again.
            draw.pending = None;
            draw.observed = point;
        }

        // A release during a pending sample can leave one additional point to
        // certify. The next real pass gets that point exactly once.
        if !draw.released || draw.observed != cursor {
            return;
        }
        let draw = self.editor.drawing.take().expect("released trace");
        self.resume_placement_input();
        let via = draw.draft.via();
        if via.is_empty() {
            return;
        }
        let old = self.original_path(draw.slot);
        let mut next = old;
        next.len = via.len() as u8;
        next.via[..via.len()].copy_from_slice(via);
        if draw.unread {
            self.say(false, format_args!("{UNVERIFIED}"));
        }
        self.submit_path(next, Undo::Remember(old), submit);
    }

    fn reject_path_draft(&mut self) {
        // restriction: btt-path-terrain
        self.editor.drawing = None;
        self.resume_placement_input();
        self.say(false, format_args!("Cannot verify this segment · previous path kept"));
    }

    pub fn path_waits_for_frame(&self) -> bool {
        self.editor.drawing.as_ref().is_some_and(|d| d.pending.is_some() || d.released)
    }
}


#[cfg(test)]
#[path = "btt_editor_drawing_tests.rs"]
mod drawing_tests;

#[cfg(test)]
#[path = "btt_editor_panel_tests.rs"]
mod panel_tests;
