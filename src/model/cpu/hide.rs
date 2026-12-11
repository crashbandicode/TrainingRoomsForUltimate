//! Hide CPU (rc.14, SPEC-eggsercise V2.6): while the rule says so, a CPU body is invisible, has no hurtbox and no
//! collision, and takes no action; when the rule stops saying so, it is shown again where it stood. Its player tag and
//! its HUD panel go and come back with it. No CPU setting is ever written. The runtime asks once per body frame
//! (`Cpu::frame`) and does what the step says (`runtime::features::hide_cpu`; the panel in `runtime::ui::hud`).


/// One body's step: `Some(true)` hides it (written on the first frame and again on every later one, so a reset or a swap
/// that rebuilt the body cannot leave it showing), `Some(false)` shows it again (the first frame after), `None` leaves it.
///
/// The rule: the Hide CPU row is On, or a practice game asked for the CPU to be hidden (`request`), in Training and in the
/// waiting room's practice alike (rc.14, 11-15: the room's practice is local to each console). `away` is whether the body was
/// hidden last frame.
pub fn step(away: &mut bool, row: bool, request: bool) -> Option<bool> {
    let wanted = row || request;
    (std::mem::replace(away, wanted) || wanted).then_some(wanted)
}

/// The body's player tag (the floating label and arrow): the game's two per-fighter cursor work flags,
/// `FIGHTER_INSTANCE_WORK_ID_FLAG_CURSOR` and `..._FLAG_NAME_CURSOR`, the pair the game's own cursor helper writes
/// (`main+0x67db00`; a Final Smash turns the other fighters' tags off with it and back on with `true`). `Some(shown)` to
/// write: off on every hidden frame, on the frame the body is shown, nothing otherwise.
pub fn tag(step: Option<bool>) -> Option<bool> {
    step.map(|hidden| !hidden)
}

/// The HUD panels to hide, one bit per entry: the entries with a body hidden on its last frame (`away`, in
/// `FighterKey::index` order, two bodies per entry). A rebuilt body starts shown and its first frame hides it again.
pub fn panels(away: impl IntoIterator<Item = bool>) -> u8 {
    away.into_iter().take(16).enumerate().filter(|(_, away)| *away).fold(0, |bits, (body, _)| bits | (1 << (body / 2)))
}

/// The part of the `info_melee` layout that is `entry`'s HUD panel (portrait, name, damage, stocks): `p1` for entry 0
/// (Player 1) up to `p8`.
pub fn panel_part(entry: usize) -> Option<[u8; 2]> {
    (entry < 8).then(|| [b'p', b'1' + entry as u8])
}

/// A waiting room has no `info_melee` panel for its practice CPU: the CPU's card (window, damage, portrait) is one of
/// `info_waiting`'s three partner cards, `tp_00`..`tp_02`. `name` is the pane the runtime found as the parent of the
/// CPU's partner portrait (the one the game's damage setters pick); only a partner card is ever hidden.
pub fn room_card(name: &[u8]) -> bool {
    let name = name.split(|&b| b == 0).next().unwrap_or_default();
    matches!(name, [b't', b'p', b'_', b'0', b'0'..=b'2'])
}

/// The waiting room's practice CPU (entry 4) has its card hidden while its body is.
pub fn room_panel(panels: u8) -> bool {
    panels & (1 << super::role::LOBBY_CPU_ENTRY) != 0
}

/// One `info_melee` tick for one entry's panel: `Some(visible)` to write. Hidden on every tick while `wanted` (a rebuilt
/// layout cannot show it), visible on the first tick after, and nothing for a panel this rule did not hide (`hidden`).
pub fn panel_write(wanted: bool, hidden: &mut bool) -> Option<bool> {
    (std::mem::replace(hidden, wanted) || wanted).then_some(!wanted)
}

/// The notice for Play on CPU while the CPU is hidden: by a practice game's request, or by the row.
pub const fn refusal(request: bool) -> &'static str {
    // restriction: hide-cpu-play
    match request {
        true => "The CPU is hidden during this game",
        false => "The CPU is hidden: turn Hide CPU Off first",
    }
}

/// A native flag changed by TrainingRooms, with its baseline and last written value.
#[derive(Clone, Copy)]
pub struct TagFlag { before: bool, applied: bool }

impl TagFlag {
    pub fn after_write(previous: Option<Self>, observed: bool, applied: bool) -> Option<Self> {
        let before = previous.filter(|p| p.applied == observed).map_or(observed, |p| p.before);
        (before != applied).then_some(Self { before, applied })
    }

    pub fn return_value(self, observed: bool) -> Option<bool> {
        (observed == self.applied).then_some(self.before)
    }
}

pub fn canonical(name: &str) -> bool {
    matches!(name, "hide_cpu.visibility" | "hide_cpu.effects" | "hide_cpu.shadow"
        | "hide_cpu.jostle" | "hide_cpu.hurtbox" | "hide_cpu.stop")
}

use crate::model::{guard::SeamKind, sites::{Feature, Site}};

pub const SHIELD_SLEEP: Site = Site { name: "hide_shield_sleep", offset: 0x2075350, feature: Feature::CpuCore, kind: SeamKind::Called,
    guard: [0x00,0x80,0x40,0xf9,0x08,0x00,0x40,0xf9,0x02,0xe9,0x40,0xf9,0x21,0x00,0x00,0x12,
            0x40,0x00,0x1f,0xd6,0x00,0x00,0x00,0x00,0x00,0x00,0x00,0x00,0x00,0x00,0x00,0x00,
            0x00,0x80,0x40,0xf9,0x08,0x00,0x40,0xf9,0x02,0xf5,0x40,0xf9,0x21,0x00,0x00,0x12,
            0x40,0x00,0x1f,0xd6,0x00,0x00,0x00,0x00,0x00,0x00,0x00,0x00,0x00,0x00,0x00,0x00],
    #[cfg(not(target_os = "switch"))] note: "ShieldModule::sleep for the current hidden CPU body" };

/// A busy frame table defers action; only a confirmed replacement forfeits the shield loan.
pub fn current_body(mask: &mut u8, same_epoch: bool, current: Option<bool>) -> bool {
    if !same_epoch || current == Some(false) { *mask &= !(0x80 | SHOW_DUE); }
    same_epoch && current == Some(true)
}

// The attacks row (index 5) is a clear, not a canonical field; its mask bit is free.
pub const SHOW_DUE: u8 = 1 << 5;
pub fn body_action(mask: u8, edge: Option<bool>) -> Option<bool> {
    edge.or_else(|| (mask & SHOW_DUE != 0).then_some(false))
}

/// Bit seven is a loan. An unreadable stock shield or invalid byte forfeits it.
pub fn shield_step(mask: &mut u8, hidden: bool, asleep: Option<u8>) -> Option<bool> {
    const OWN: u8 = 1 << 7;
    let owned = *mask & OWN != 0;
    *mask &= !OWN;
    match (hidden, asleep) {
        (true, Some(0)) => { *mask |= OWN; Some(true) }
        (true, Some(1)) if owned => { *mask |= OWN; None }
        // A stock sleep request made during our loan is indistinguishable; wake until its next request.
        (false, Some(1)) if owned => Some(false),
        _ => None,
    }
}

/// Return only fields actually hidden, using the normal show value and fresh identity at each call.
pub fn return_body(
    hidden: u8,
    fields: &[(&str, usize, [usize; 2], [usize; 2]); 7],
    mut same_body: impl FnMut() -> bool,
    mut show: impl FnMut(usize, [usize; 2]),
) {
    for (i, &(name, offset, _, visible)) in fields.iter().enumerate() {
        if hidden & (1 << i) != 0 && canonical(name) && same_body() { show(offset, visible); }
    }
}
