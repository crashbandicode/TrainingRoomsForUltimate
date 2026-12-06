//! Production worker service and both queue endpoints; the roster is an admission oracle, not a loader here.
use std::sync::{Mutex, atomic::Ordering};
pub mod model {
    #[path = "PROJECT_ROOT/src/model/drop_ring.rs"] pub mod drop_ring;
    #[path = "PROJECT_ROOT/src/model/lobby_flag.rs"] pub mod lobby_flag;
}
mod practice {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Scene { Training, Lobby }
    #[path = "PROJECT_ROOT/src/model/practice_session.rs"] pub mod session;
}
pub mod engine {
    pub mod mii { pub mod ordinary_player {
        // REQUESTER_MODEL
    } }
    pub mod compat { pub mod logging { pub fn diagnostic(_: std::fmt::Arguments) {} } }
    pub mod swap { pub mod cycle_members {
        pub const FIGHTER_STILL_LOADING: &str = "Fighter still loading - pick it again when it is ready";
    } }
    pub mod macro_ui { pub mod scrub_track {
        pub struct Slot;
        pub static SLOT: Slot = Slot;
        impl Slot { pub fn released(&self) -> bool { true } }
    } }
}
pub mod runtime {
    pub mod scene {
        pub use crate::practice::session::{Session, PRACTICE};
        pub fn receipt() -> Option<Session> { PRACTICE.current() }
    }
    pub mod macros { pub mod port { pub mod sync {
        pub fn assign(flag: &std::sync::atomic::AtomicBool, value: bool) { flag.store(value, std::sync::atomic::Ordering::Release); }
    } } }
    pub mod compat { pub mod common { pub mod menu {
        pub static MENU_RECEIVED_INPUT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    } } }
    pub mod features { pub mod edge_juggle { pub mod practice_cpu { pub fn service_practice_cpu_selection() {} } } }
    pub mod ui { pub mod worker {
        pub fn wake() {}
        pub fn menu_session() -> Option<crate::runtime::scene::Session> { crate::runtime::scene::receipt() }
    } }
    pub mod diag_log { pub fn diagnostic(_: std::fmt::Arguments) {} }
}
#[path = "PROJECT_ROOT/src/runtime/roster/roster_requests.rs"] mod roster_requests;
mod copy_packages {
    use std::sync::atomic::{AtomicBool, Ordering};
    pub static LOADING: AtomicBool = AtomicBool::new(false);
    pub unsafe fn loading(_: usize, _: usize) -> bool { LOADING.load(Ordering::Acquire) }
}
/// The roster as the ticket sees it: a role takes its own fighter (6 for Player 1, 7 for the CPU) while nothing waits.
mod character_roster {
    use crate::engine::mii::ordinary_player::Requester;
    use std::sync::{Mutex, atomic::{AtomicBool, Ordering}};
    pub static RECORDING: AtomicBool = AtomicBool::new(false);
    pub mod mii_saved_alpha {
        use std::sync::atomic::{AtomicU64,Ordering};
        pub static EPOCH: [AtomicU64;2] = [const { AtomicU64::new(0) };2];
        pub fn current_generation(slot:u32)->u64 { EPOCH[slot as usize].load(Ordering::Acquire) }
    }
    pub static PENDING: Mutex<[Option<u32>; 2]> = Mutex::new([None; 2]);
    pub static BEGUN: Mutex<[bool; 2]> = Mutex::new([false; 2]);
    pub fn main_base() -> usize { 0 }
    pub fn player_kind() -> Option<u32> { Some(6) }
    fn ask(role: usize, kind: u32, takes: u32) -> bool {
        let mut pending = PENDING.lock().unwrap();
        if kind != takes || pending[role].is_some() { return false; }
        pending[role] = Some(kind);
        true
    }
    pub fn request_player_kind(kind: u32) -> bool {
        !RECORDING.load(Ordering::Acquire) && ask(0, kind, 6)
    }
    pub fn request_recording_kind(player: bool, kind: u32, owner: Requester) -> bool {
        assert!(matches!(owner, Requester::RecordingSwitch | Requester::Clip));
        let role = usize::from(!player);
        ask(role, kind, [6, 7][role])
    }
    /// A waiting direct request for `kind` with no load begun is removed.
    pub fn withdraw_direct(player: bool, kind: u32) -> bool {
        let role = usize::from(!player);
        let mut pending = PENDING.lock().unwrap();
        if pending[role] != Some(kind) || BEGUN.lock().unwrap()[role] { return false; }
        pending[role] = None;
        true
    }
    pub fn notice_blocked() -> bool { PENDING.lock().unwrap().iter().any(Option::is_some) }
    pub fn reset() { *PENDING.lock().unwrap() = [None; 2]; *BEGUN.lock().unwrap() = [false; 2]; }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FighterOutcome { Loading, Committed, Refused, Withdrawn }
const FIGHTER_REFUSED: &str = "The roster refused the fighter switch";
use engine::swap::cycle_members::FIGHTER_STILL_LOADING;
#[derive(Default)]
struct Editor { wanted: Option<(usize, i32)>, loading: Option<(usize, i32)>, notice: String, committed: bool, withdrawing: bool, fighter_generation:u64 }
impl Editor {
    fn note_fighter_outcome(&mut self, outcome: FighterOutcome) -> bool {
        match outcome {
            FighterOutcome::Loading => false,
            FighterOutcome::Committed => !std::mem::replace(&mut self.committed, true),
            FighterOutcome::Refused | FighterOutcome::Withdrawn => self.loading.take().is_some(),
        }
    }
    fn wanted_fighter(&self) -> Option<(usize, i32)> { self.wanted }
    fn take_wanted_fighter(&mut self) -> Option<(bool, i32)> {
        self.loading = self.wanted.take();
        self.loading.map(|(role, kind)| (role == 0, kind))
    }
    fn fighter_loading(&self) -> Option<(usize, i32)> { self.loading }
    fn cancel_fighter(&mut self) -> bool {
        if self.wanted.take().is_some() { return false; }
        self.loading.is_some() && !std::mem::replace(&mut self.withdrawing, true)
    }
}
static EDITOR: Mutex<Option<Editor>> = Mutex::new(None);
fn notify(message: String) { EDITOR.lock().unwrap().as_mut().unwrap().notice = message; }
// WORKER
fn ask(role: usize, kind: i32) {
    *EDITOR.lock().unwrap() = Some(Editor { wanted: Some((role, kind)), fighter_generation:roster_requests::clip_generation(role==0), ..Editor::default() });
    service_wanted_fighter();
}
/// B in the editor while a switch is asked, as `replay_capture::on_input` does it.
fn press_b() {
    let asked = EDITOR.lock().unwrap().as_mut().unwrap().cancel_fighter();
    if asked { roster_requests::withdraw_clip(); }
}
fn loading() -> Option<(usize, i32)> { EDITOR.lock().unwrap().as_ref().unwrap().loading }
fn wanted() -> Option<(usize, i32)> { EDITOR.lock().unwrap().as_ref().unwrap().wanted }
fn notice() -> String { EDITOR.lock().unwrap().as_ref().unwrap().notice.clone() }
fn pending(role: usize) -> Option<u32> { character_roster::PENDING.lock().unwrap()[role] }
/// The cases of the toggle fix (tr-primary-2 2026-11-27 00:40:25Z, 01:02:26Z), for one role and the fighter it takes.
fn toggle_cases(role: usize, kind: i32, failed: &mut Vec<String>) {
    let mut check = |name: &str, ok: bool| if !ok { failed.push(format!("role {role}: {name}")); };
    let admitted = || { character_roster::reset(); ask(role, kind); roster_requests::service(); service_wanted_fighter(); };
    character_roster::reset();
    *EDITOR.lock().unwrap()=Some(Editor{wanted:Some((role,kind)),fighter_generation:roster_requests::clip_generation(role==0),..Editor::default()});
    character_roster::mii_saved_alpha::EPOCH[role].fetch_add(1,Ordering::AcqRel);
    service_wanted_fighter();
    roster_requests::service();
    service_wanted_fighter();
    check("old wanted fighter dispatched after role replacement is dropped", pending(role).is_none() && loading().is_none() && notice()==FIGHTER_STILL_LOADING);
    // The worker can post between the game frame's mailbox drain and scene teardown.
    character_roster::reset();
    ask(role, kind);
    roster_requests::note_drop(role == 0, None);
    roster_requests::service();
    service_wanted_fighter();
    check("scene loss before admission must not dispatch the old request", pending(role).is_none());
    check("old scene's asked ticket terminates", loading().is_none() && notice() == FIGHTER_STILL_LOADING);
    // A full production mailbox discards its oldest request, not necessarily a legacy request.
    character_roster::reset();
    ask(role, kind);
    for _ in 0..8 { roster_requests::request_player_kind(runtime::scene::receipt().unwrap(), 99); }
    roster_requests::service();
    service_wanted_fighter();
    check("evicted clip request ends with the loading notice", loading().is_none() && notice() == FIGHTER_STILL_LOADING);
    character_roster::reset();
    for _ in 0..8 { roster_requests::request_player_kind(runtime::scene::receipt().unwrap(), 99); }
    ask(role, kind);
    roster_requests::service();
    service_wanted_fighter();
    check("an older evicted message is not this ticket", pending(role) == Some(kind as u32) && loading().is_some());
    admitted();
    check("an unrelated handoff runs", roster_requests::commit_direct(role != 0, kind as u32)
        && roster_requests::commit_direct(role == 0, kind as u32 + 1));
    service_wanted_fighter();
    check("an unrelated handoff does not hide B", !EDITOR.lock().unwrap().as_ref().unwrap().committed);
    check("commit immediately wins before any B", roster_requests::commit_direct(role == 0, kind as u32));
    check("only the committed role and target may preserve the editor",
        roster_requests::owns_install(role==0,kind as u32) && !roster_requests::owns_install(role!=0,kind as u32)
        && !roster_requests::owns_install(role==0,kind as u32+1));
    service_wanted_fighter();
    check("the worker learns of commit without a B or another game-frame drain",
        EDITOR.lock().unwrap().as_ref().unwrap().committed);
    admitted();
    press_b();
    check("a B after the drain but before native handoff wins",
        !roster_requests::commit_direct(role == 0, kind as u32));
    service_wanted_fighter();
    check("pre-handoff B is acknowledged without pretending the load began", loading().is_none() && notice().is_empty());
    // The roster keeps the request for as long as it likes: the editor keeps loading and says nothing.
    admitted();
    for _ in 0..2_000 { roster_requests::service(); service_wanted_fighter(); }
    check("2,000 passes: still loading, no line", loading() == Some((role, kind)) && notice().is_empty());
    // Copy packages a bank just took (the CPU's bank takes one as it becomes ready, after that frame's read): a
    // wanted fighter is not asked for until they are resident. Asked meanwhile, the bank's swap falls back (F5).
    character_roster::reset();
    *EDITOR.lock().unwrap() = Some(Editor { wanted: Some((role, kind)), fighter_generation:roster_requests::clip_generation(role==0), ..Editor::default() });
    roster_requests::copies_acquired();
    service_wanted_fighter();
    check("an acquisition holds the wanted fighter back at once", wanted() == Some((role, kind)) && loading().is_none());
    copy_packages::LOADING.store(true, Ordering::Release);
    roster_requests::service();
    service_wanted_fighter();
    check("it stays held while the packages load", wanted() == Some((role, kind)) && loading().is_none());
    copy_packages::LOADING.store(false, Ordering::Release);
    roster_requests::service();
    service_wanted_fighter();
    check("it is asked once they are resident", wanted().is_none() && loading() == Some((role, kind)));
    // The roster gives the request up and says so.
    admitted();
    // Another fighter's request given up for this role is not this switch's.
    roster_requests::note_drop(role == 0, Some(kind as u32 + 1));
    service_wanted_fighter();
    check("another fighter's drop is not this switch's", loading() == Some((role, kind)) && notice().is_empty());
    character_roster::PENDING.lock().unwrap()[role] = None;
    roster_requests::note_drop(role == 0, Some(kind as u32));
    check("a terminal mark cannot settle first on an incidentally matching live fighter",
        !roster_requests::clip_can_settle());
    service_wanted_fighter();
    check("a dropped switch ends the load", loading().is_none());
    check("a dropped switch shows the loading notice", notice() == FIGHTER_STILL_LOADING);
    // B before the request reached the roster: it is never sent.
    character_roster::reset();
    ask(role, kind);
    press_b();
    roster_requests::service();
    service_wanted_fighter();
    check("B before the request is sent: the roster never hears of it", pending(role).is_none());
    check("B before the request is sent: no line", loading().is_none() && notice().is_empty());
    // B while the request waits in the roster with no load begun: it is removed.
    admitted();
    press_b();
    check("B keeps the editor loading until the roster answers", loading() == Some((role, kind)));
    roster_requests::service();
    service_wanted_fighter();
    check("B before the roster began: the request is withdrawn", pending(role).is_none());
    check("B before the roster began: no line, no load", loading().is_none() && notice().is_empty());
    // B after the roster began: the editor follows the roster.
    admitted();
    character_roster::BEGUN.lock().unwrap()[role] = true;
    press_b();
    roster_requests::service();
    service_wanted_fighter();
    check("B after the roster began: still loading", loading() == Some((role, kind)));
    check("B after the roster began: the editor knows it is committed", EDITOR.lock().unwrap().as_ref().unwrap().committed);
    check("B after the roster began: the request stays", pending(role) == Some(kind as u32));
    // A scene change or the entry's destruction after that: a marked drop ends it.
    character_roster::PENDING.lock().unwrap()[role] = None;
    roster_requests::note_drop(role == 0, None);
    service_wanted_fighter();
    check("a scene change or a destroyed entry ends a committed load", loading().is_none() && notice() == FIGHTER_STILL_LOADING);
    // A drop of the other role's request is not this ticket's.
    admitted();
    roster_requests::note_drop(role != 0, None);
    service_wanted_fighter();
    check("the other role's drop is not this switch's", loading() == Some((role, kind)) && notice().is_empty());
    character_roster::reset();
}
fn main() {
    let clock = &runtime::scene::PRACTICE;
    assert!(clock.sample(clock.observe(), Some(practice::Scene::Training), true, false).is_none());
    for (role, refused, accepted) in [(0, 7, 6), (1, 6, 7)] {
        character_roster::reset();
        ask(role, refused);
        roster_requests::request_player_kind_replied(clock.current().unwrap(), 6);
        roster_requests::service();
        service_wanted_fighter();
        {
            let guard = EDITOR.lock().unwrap();
            let e = guard.as_ref().unwrap();
            assert_eq!(e.loading, None, "refused role {role} still loading after reply");
            assert!(e.notice.to_lowercase().contains("refus"), "no refusal notice for role {role}: {}", e.notice);
        }
        assert_eq!(roster_requests::take_reply(), Some((6, true)), "combo answer was consumed");
        assert_eq!(roster_requests::take_reply(), None, "clip answer leaked into combo replies");
        character_roster::reset();
        ask(role, refused);
        press_b();
        roster_requests::service();
        service_wanted_fighter();
        assert!(EDITOR.lock().unwrap().as_ref().unwrap().notice.is_empty(), "B-cancel received a stale refusal");
        // An old refused request and a newer accepted one are serviced in the same game pass.
        ask(role, refused);
        ask(role, accepted);
        roster_requests::service();
        service_wanted_fighter();
        let guard = EDITOR.lock().unwrap();
        let e = guard.as_ref().unwrap();
        assert_eq!(e.loading, Some((role, accepted)), "accepted must wait for actual settlement");
        assert!(e.notice.is_empty(), "stale refusal poisoned new request");
    }
    let mut failed = Vec::new();
    for (role, kind) in [(0, 6), (1, 7)] { toggle_cases(role, kind, &mut failed); }
    assert!(failed.is_empty(), "toggle cases failed:\n{}", failed.join("\n"));

    let owner = clock.current().unwrap();
    character_roster::RECORDING.store(true, Ordering::Release);
    roster_requests::request_player_kind_replied(owner, 6);
    assert_eq!(roster_requests::take_reply(), None, "no reply before the game frame");
    roster_requests::service();
    assert_eq!(roster_requests::take_reply(), Some((6, false)), "Combo Switch obeys the recording refusal");
    assert_eq!(pending(0), None);

    character_roster::RECORDING.store(false, Ordering::Release);
    roster_requests::request_player_kind_replied(owner, 6);
    let retired = clock.player_destroyed().unwrap();
    clock.finish(retired);
    assert!(clock.sample(clock.observe(), Some(practice::Scene::Training), true, true).is_none());
    let current = clock.current().unwrap();
    assert_ne!(owner, current);
    roster_requests::service();
    assert_eq!(roster_requests::take_reply(), None, "old Combo Switch must not reach the new session");
    assert_eq!(pending(0), None);

    roster_requests::request_player_kind_replied(current, 6);
    roster_requests::service();
    assert_eq!(roster_requests::take_reply(), Some((6, true)), "current Combo Switch gets one success receipt");
    assert_eq!(pending(0), Some(6));
    assert_eq!(roster_requests::take_reply(), None);
}
