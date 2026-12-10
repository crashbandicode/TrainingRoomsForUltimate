//! Draw callbacks of the other packages' panels (notifications, input display, damage readouts): each is
//! called for every layout tick with the layout and its name, and gates on the name itself
//! (SPEC-core-05 §5: "name-gated draws"). Registered at boot; the tick reads the slots lock-free.

use std::sync::atomic::{AtomicUsize, Ordering};

use skyline::nn::ui2d::Layout;

use crate::model::practice_games::TargetHudOwner;
use crate::runtime::features::btt::CourseHud;

/// `layout` is the layout being ticked, `name` its name bytes (e.g. `info_training`).
/// The foreground BTT renderer can supply annotations for the sample it draws.
pub(crate) struct Drawn { pub border: Option<[f32;2]>, pub plates: Option<[*mut skyline::nn::ui2d::Pane;5]> }
pub(crate) type HudDraw = unsafe fn(layout: *mut Layout, name: &[u8], owner: TargetHudOwner, course: Option<&mut CourseHud>, drawn: &mut Drawn, origin: Option<scene::Session>);

const SLOTS: usize = 8;
static DRAWS: [AtomicUsize; SLOTS] = [const { AtomicUsize::new(0) }; SLOTS];

/// Register a callback; returns false when all slots are taken.
pub(crate) fn register(draw: HudDraw) -> bool {
    for slot in &DRAWS {
        if slot.compare_exchange(0, draw as usize, Ordering::AcqRel, Ordering::Acquire).is_ok() {
            return true;
        }
    }
    false
}

pub(super) unsafe fn run(layout: *mut Layout, name: &[u8], owner: TargetHudOwner, mut course: Option<&mut CourseHud>, origin: Option<scene::Session>) -> Drawn {
    let mut drawn = Drawn { border:None, plates:None };
    for slot in &DRAWS {
        let value = slot.load(Ordering::Acquire);
        if value != 0 && scene::receipt() == origin {
            // SAFETY: only `register` stores a non-zero value, and it stores a `HudDraw`.
            let draw: HudDraw = core::mem::transmute::<usize, HudDraw>(value);
            draw(layout, name, owner, course.as_deref_mut(), &mut drawn, origin);
        }
    }
    drawn
}
/// The game's HUD layouts the menu hides while it shows (SPEC-core-05 §2: "The game HUD is also hidden while the
/// plugin menu is open"): their root panes go invisible for the menu and visible again after it. The `hud` setting
/// (Misc, default On) joins this rule in step S5-4.
const HUD_LAYOUTS: [&[u8]; 5] = [b"info_playercursor", b"info_playercursor_item", b"info_melee", b"info_radar_a", b"info_radar_b"];
use crate::runtime::scene;
use super::pane;

#[path = "visibility.rs"]
mod visibility;
use visibility::PaneVisibility;

unsafe fn stock_visibility(loan: &PaneVisibility, origin: Option<scene::Session>, layout: *mut Layout, hide: bool,
    resolve: impl FnOnce() -> *mut skyline::nn::ui2d::Pane) -> Option<bool> {
    loan.set_stock_visibility(visibility::VisibilityRequest { origin, layout: layout as usize, hide }, || resolve() as usize, |p| pane::visible(p as *mut _),
        |s| scene::receipt() == Some(s), scene::can_return_in_mode, |p, value| (*(p as *mut skyline::nn::ui2d::Pane)).set_visible(value))
}

static ROOTS: [PaneVisibility; HUD_LAYOUTS.len()] = [const { PaneVisibility::new() }; HUD_LAYOUTS.len()];
static PANELS: [PaneVisibility; 8] = [const { PaneVisibility::new() }; 8];
static ROOM: PaneVisibility = PaneVisibility::new();
static STATUS: [PaneVisibility; 2] = [const { PaneVisibility::new() }; 2];

pub(super) unsafe fn menu_status(layout: *mut Layout, waiting: bool, origin: Option<scene::Session>,
    pane: *mut skyline::nn::ui2d::Pane, hide: bool) {
    stock_visibility(&STATUS[usize::from(waiting)], origin, layout, hide, || pane);
}

pub(super) unsafe fn registered(layout: *mut Layout, name: &[u8]) {
    if let Some(i) = HUD_LAYOUTS.iter().position(|n| *n == name) {
        ROOTS[i].reregistered(layout as usize, (*layout).root_pane as usize);
    }
    if name == b"info_melee" { for panel in &PANELS { panel.registered(); } }
    if name == b"info_waiting" { ROOM.registered(); STATUS[1].registered(); }
    if name == b"info_training" { STATUS[0].registered(); }
}

pub(super) unsafe fn cpu_panels(layout: *mut Layout, name: &[u8], origin: Option<scene::Session>) {
    use crate::model::cpu::hide;
    let bits = crate::runtime::features::hide_cpu::panels(origin);
    if name == b"info_waiting" {
        let want = origin.is_some_and(|s| s.scene() == crate::model::scene::Scene::Lobby) && hide::room_panel(bits);
        if ROOM.needed(want) && scene::waiting_room_now() {
            let _change = stock_visibility(&ROOM, origin, layout, want, ||
                crate::runtime::roster::character_roster::waiting_cpu_card().unwrap_or(core::ptr::null_mut()));
            #[cfg(feature = "diag")]
            if let Some(visible) = _change { crate::runtime::diag_log::diagnostic(format_args!(
                "[TrainingRooms] hide_cpu room card visible={visible} found=true")); }
        }
    } else if name == b"info_melee" && !(*layout).root_pane.is_null() {
        for (entry, loan) in PANELS.iter().enumerate() {
            let want = origin.is_some() && bits & (1 << entry) != 0;
            if !loan.needed(want) { continue; }
            if let Some(part) = hide::panel_part(entry) {
                let _change = stock_visibility(loan, origin, layout, want, || pane::find((*layout).root_pane, &part));
                #[cfg(feature = "diag")]
                if let Some(visible) = _change { crate::runtime::diag_log::diagnostic(format_args!(
                    "[TrainingRooms] hide_cpu panel entry={entry} visible={visible} found=true")); }
            }
        }
    }
}

pub(super) unsafe fn hud_rule(layout: *mut Layout, name: &[u8], origin: Option<scene::Session>) {
    let Some(index) = HUD_LAYOUTS.iter().position(|n| *n == name) else { return };
    let want = origin.is_some_and(|s| s.scene() == crate::model::scene::Scene::Training)
        && (super::state::MENU_SHOWN.load(Ordering::Acquire)
            || (!crate::runtime::published::hud() && crate::runtime::game::is_ready_go()));
    stock_visibility(&ROOTS[index], origin, layout, want, || (*layout).root_pane);
}
