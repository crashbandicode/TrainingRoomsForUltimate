//! rc.14 Break the Targets (`artifacts/rc14-eggsercise/SPEC.md` §V2.5, acceptance rows 26-33; 41-43 as btt-5 redrew them, `artifacts/rc14-btt-layouts/DESIGN.md`; rows 31, 41 and 42
//! also have an Eden row).

lib_unit_tests! {
use super::*;
use crate::model::chords;
use crate::model::chords::logical::{A, B, DPAD_DOWN, DPAD_LEFT, DPAD_RIGHT, DPAD_UP, L, PLUS, R, X, Y, ZL};
use crate::model::eggs::{self, Hit};
use crate::model::menu::table::{Control, GROUPS, ROWS};
use crate::model::panes::EggPicture;

const TEST_BLAST: [[f32; 2]; 2] = [[-240.0, -140.0], [240.0, 190.0]];

/// How many of `picture` the mode shows now.
fn count(b: &Btt, picture: EggPicture) -> usize {
    b.look().iter().flatten().filter(|l| l.1.picture == picture).count()
}

fn bits(keys: &[u8]) -> u16 {
    keys.iter().fold(0, |set, k| set | 1 << k)
}

/// One P1 controller driving the model a poll at a time: `pressed` is the edge of `held`.
struct Sim {
    btt: Btt,
    was: u16,
}

impl Sim {
    /// Stage 10, the menu closed with the mode On and Place targets chosen.
    fn placing() -> Sim {
        let mut btt = Btt::IDLE;
        btt.sense(Some(TEST_BLAST), 0.0);
        btt.enter(10);
        btt.close_menu(true, true);
        Sim { btt, was: 0 }
    }

    fn frame(&mut self, keys: &[u8], stick: [f32; 2]) -> bool {
        let held = bits(keys);
        let pad = Pad { stick, held, pressed: held & !self.was, ..Pad::default() };
        self.was = held;
        self.btt.feed(pad)
    }

    /// Buttons down together for one poll, then up.
    fn tap(&mut self, keys: &[u8]) {
        self.frame(keys, [0.0; 2]);
        self.frame(&[], [0.0; 2]);
    }

    fn idle(&mut self, frames: u32) {
        for _ in 0..frames {
            self.frame(&[], [0.0; 2]);
        }
    }

    /// The stick held for `frames` polls, then let go.
    fn push(&mut self, stick: [f32; 2], frames: u32) {
        for _ in 0..frames {
            self.frame(&[], stick);
        }
        self.frame(&[], [0.0; 2]);
    }

    /// The Save State Save or Load chord (ZL + D-pad Down / Up by default) passing on one poll.
    fn chord(&mut self, save: bool) {
        let held = bits(&[ZL, if save { DPAD_DOWN } else { DPAD_UP }]);
        let pad = Pad { held, pressed: held & !self.was, save, load: !save, ..Pad::default() };
        self.was = held;
        self.btt.feed(pad);
        self.frame(&[], [0.0; 2]);
    }


    /// The cursor moved to (`x`, `y`) with the stick, then A.
    fn place_at(&mut self, x: f32, y: f32) {
        let [cx, cy] = self.btt.cursor().unwrap();
        self.push([(x - cx).signum(), 0.0], ((x - cx).abs() / 2.0).round() as u32);
        self.push([0.0, (y - cy).signum()], ((y - cy).abs() / 2.0).round() as u32);
        self.tap(&[A]);
    }

    fn text(&self) -> String {
        let mut text = String::new();
        self.btt.write_notice(&mut text).unwrap();
        text
    }
}


const CURSOR_MAIN: [[[f32; 2]; 2]; 4] = [
    [[12., 8.], [18., 8.]],
    [[18., 8.], [18., 32.]],
    [[18., 32.], [12., 32.]],
    [[12., 32.], [12., 8.]],
];
// The witnessed face points upward, with open air to its left.
const ISLAND_LEFT: [[f32; 2]; 2] = [[0.75, 8.], [0.75, 32.]];

fn main_cursor(_: i32, from: [f32; 2], to: [f32; 2]) -> Option<[f32; 2]> {
    Some(crate::model::edge_juggle::perfect::stop_cursor(&CURSOR_MAIN, from, to))
}

fn painted_cursor(btt: &Btt) -> Option<[f32; 2]> {
    btt.editor_pictures()?.into_iter().flatten()
        .find_map(|(at, look)| (look.picture == EggPicture::Cursor).then_some(at))
}

fn witness_open_cursor(btt: &mut Btt) -> [f32; 2] {
    let start = btt.cursor().unwrap();
    assert!(btt.cursor_move_pending(), "the first running frame needs an air witness");
    btt.resolve_cursor_move(|point| {
        assert_eq!(point, start);
        Some(point)
    }, |_, _| panic!("neutral input has no travel to certify"));
    assert_eq!(painted_cursor(btt), Some(start));
    start
}




#[test]
fn btt_ready_native_plus_handback_never_pauses_from_the_inherited_hold() {
    use crate::model::{chords::{self, bit as raw}, lobby_speed::StepKeep};

    let refresh = |previous: u32, current: u32| [current, previous, current & !previous, previous & !current];
    let pause = |[current, _, just_down, _]: [u32; 4]| current & just_down & raw::PLUS != 0;
    let mut sim = ready_with_three();
    let mode = &mut sim.btt;
    let menu_press = Pad { held: bit(PLUS), pressed: bit(PLUS), ..Pad::default() };
    mode.ready_buttons(menu_press, u16::MAX);
    mode.interrupt_input();
    assert_eq!(mode.phase(), Phase::Ready);

    // TrainingRooms already hid this down poll from the stock controller reader.
    let (modal_mark, masked) = chords::modal_plus(0, refresh(0, raw::PLUS));
    assert_eq!(modal_mark, raw::PLUS);
    assert!(!pause(masked));

    let route_stock = |mode: &mut Btt, words: [u32; 4], prior: u32| {
        let before = mode.game_button_mask(0);
        let (held, pressed) = StepKeep(prior).seen(words);
        let sample = chords::Sample::of(5, held, pressed);
        let pad = mode.ready_buttons(Pad { held: sample.held, pressed: sample.pressed, ..Pad::default() }, 0);
        mode.feed_cursor(pad, [0.0; 2], |_, _, to| to);
        let game_buttons = chords::physical_mask(5, mode.game_button_mask(before));
        if game_buttons & raw::PLUS_MASK != 0 {
            chords::modal_plus(prior, words)
        } else {
            (0, words)
        }
    };

    let held_return = refresh(masked[0], raw::PLUS);
    let (carry, stock) = route_stock(mode, held_return, modal_mark);
    assert_eq!(mode.phase(), Phase::Ready, "Ready still observes held physical Plus");
    assert!(!pause(stock), "stock saw inherited Plus: raw {held_return:?}, stock {stock:?}");
    assert_eq!(carry, raw::PLUS);

    let (carry, repeated) = route_stock(mode, [stock[0], stock[1], 0, 0], carry);
    assert!(!pause(repeated));
    let (released_mark, released) = route_stock(mode, [0, raw::PLUS, 0, raw::PLUS], carry);
    assert_eq!(released_mark, 0);
    assert_eq!((released[0] | released[2] | released[3]) & raw::PLUS, 0, "inherited release reached stock");
    let (_, fresh) = route_stock(mode, refresh(0, raw::PLUS), released_mark);
    assert!(pause(fresh), "a separate real Plus press must reach stock pause");
    assert_eq!(mode.phase(), Phase::Ready, "a real stock-pause press must not start the race");
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum D03Route {
    Ready,
    StockPause,
    TrMenu,
    StockPauseAndTrMenu,
}

fn d03_refresh(previous: u32, current: u32) -> [u32; 4] {
    [current, previous, current & !previous, previous & !current]
}

struct D03NativePoll {
    style: u32,
    plus_kept: u32,
    step_kept: crate::model::lobby_speed::StepKeep,
}

impl D03NativePoll {
    fn new(style: u32) -> Self {
        Self { style, plus_kept: 0, step_kept: Default::default() }
    }

    // Returns the temporary mapping read and the raw sets restored to the
    // controller. Stock Plus reads the latter, including any persistent clear.
    fn poll(&mut self, mode: &mut Btt, route: D03Route, words: [u32; 4]) -> ([u32; 4], [u32; 4]) {
        use crate::model::{chords::bit as raw, lobby_speed::{self, StepKeep}};

        let (current, down) = StepKeep(self.step_kept.0 | self.plus_kept).seen(words);
        let sample = chords::Sample::of(self.style, current, down);
        let pad = Pad { held: sample.held, pressed: sample.pressed, ..Pad::default() };
        let handback = match (mode.phase(), route) {
            (Phase::Off, _) => 0,
            (_, D03Route::Ready) => {
                let before = mode.game_button_mask(0);
                let admitted = mode.ready_buttons(pad, 0);
                mode.feed_cursor(admitted, [0.0; 2], |_, _, to| to);
                mode.game_button_mask(before)
            }
            _ => mode.suspend_input(pad, route == D03Route::StockPause),
        };

        let mapped_hidden = chords::physical_mask(self.style, handback);
        let (_, step_take) = lobby_speed::step_routing(self.style, 0, mapped_hidden, mapped_hidden, false);
        let (step_kept, words) = self.step_kept.keep(words, step_take);
        self.step_kept = step_kept;
        let modal = matches!(route, D03Route::TrMenu | D03Route::StockPauseAndTrMenu);
        let (kept, restored) = if modal || mapped_hidden & raw::PLUS_MASK != 0 {
            chords::modal_plus(self.plus_kept, words)
        } else {
            (0, words)
        };
        self.plus_kept = kept;
        (restored.map(|word| word & !mapped_hidden), restored)
    }
}

#[test]
fn btt_ready_stock_pause_accepts_second_plus_after_physical_release() {
    use crate::model::chords::{bit as raw, STYLE_GAMECUBE};

    let plus_down = |buttons: [u32; 4]| buttons[0] & buttons[2] & raw::PLUS != 0;
    // The Switch input was measured at 88 ms. This host witness models the
    // button sets for both five- and six-poll holds, with a real up poll.
    for style in [5, STYLE_GAMECUBE] {
        for polls in [5, 6] {
            let sequence = |mode: &mut Btt| {
                let mut native = D03NativePoll::new(style);
                native.poll(mode, D03Route::Ready, [0; 4]);
                let (_, first) = native.poll(mode, D03Route::Ready, d03_refresh(0, raw::PLUS));
                for _ in 1..polls {
                    native.poll(mode, D03Route::StockPause, d03_refresh(raw::PLUS, raw::PLUS));
                }
                let (_, release) = native.poll(mode, D03Route::StockPause, d03_refresh(raw::PLUS, 0));
                let (_, neutral) = native.poll(mode, D03Route::StockPause, [0; 4]);
                let mark_after_up = native.plus_kept;
                let (second_mapped, second) = native.poll(mode, D03Route::StockPause, d03_refresh(0, raw::PLUS));
                (first, release, neutral, mark_after_up, second_mapped, second)
            };

            let mut stopped = Btt::IDLE;
            let (first, _, _, _, second_mapped, second) = sequence(&mut stopped);
            assert!(plus_down(first) && plus_down(second_mapped) && plus_down(second), "stopped stock control");

            let mut sim = ready_with_three();
            let layout = sim.btt.layout().to_vec();
            let (first, release, neutral, mark_after_up, second_mapped, second) = sequence(&mut sim.btt);
            assert_eq!(sim.btt.phase(), Phase::Ready);
            assert_eq!(sim.btt.layout(), layout.as_slice());
            assert!(plus_down(first), "Ready must let stock open Pause, style={style} polls={polls}");
            assert_eq!((neutral, mark_after_up), ([0; 4], 0), "physical up must retire the mark");
            assert!(plus_down(second_mapped) && plus_down(second),
                "stock lost fresh second Plus, style={style} polls={polls} release={release:?} mapped={second_mapped:?} restored={second:?}");
            assert_eq!(release, d03_refresh(raw::PLUS, 0), "stock must see the Pause-owned release");
        }
    }
}

#[test]
fn btt_ready_stock_pause_button_ownership_matrix() {
    use crate::model::{chords::{bit as raw, STYLE_GAMECUBE}, lobby_speed};

    let common = [
        raw::PLUS, raw::A, raw::B, raw::X, raw::Y, raw::DPAD_UP, raw::DPAD_DOWN,
        raw::DPAD_LEFT, raw::DPAD_RIGHT, raw::L, raw::R, raw::ZR, raw::L_UP,
        raw::L_DOWN, raw::L_LEFT, raw::L_RIGHT, raw::R_UP, raw::R_DOWN,
        raw::R_LEFT, raw::R_RIGHT,
    ];
    for (style, extra) in [
        (5, &[raw::ZL, raw::MINUS, raw::STICK_L, raw::STICK_R][..]),
        (STYLE_GAMECUBE, &[raw::REAL_DIGITAL_L, raw::REAL_DIGITAL_R][..]),
    ] {
        for route in [D03Route::StockPause, D03Route::TrMenu, D03Route::StockPauseAndTrMenu] {
            for button in common.into_iter().chain(extra.iter().copied()) {
                let mut sim = ready_with_three();
                let mode = &mut sim.btt;
                let layout = mode.layout().to_vec();
                let mut native = D03NativePoll::new(style);
                native.poll(mode, D03Route::Ready, [0; 4]);
                native.poll(mode, route, [0; 4]);

                let logical = chords::Sample::of(style, button, button).held;
                let first = d03_refresh(0, button);
                let held = d03_refresh(button, button);
                let up = d03_refresh(button, 0);
                let samples = [
                    native.poll(mode, route, first),
                    native.poll(mode, route, held),
                    native.poll(mode, route, up),
                    native.poll(mode, route, first),
                ];
                for ((mapped, restored), physical) in samples.into_iter().zip([first, held, up, first]) {
                    let stock = route == D03Route::StockPause;
                    let expected_mapping = if !stock && logical != 0 { [0; 4] } else { physical };
                    let kept_by_raw_reader = raw::PLUS | lobby_speed::step_mask(style);
                    let expected_restored = if !stock && button & kept_by_raw_reader != 0 {
                        [0, physical[0], 0, 0]
                    } else {
                        physical
                    };
                    assert_eq!((mapped, restored), (expected_mapping, expected_restored),
                        "style={style} route={route:?} button={button:#x} physical={physical:?}");
                }

                // The owner just returned Ready while this second press was still
                // physically down. Even a rebuilt down word cannot start the race.
                let (mapped, restored) = native.poll(mode, D03Route::Ready, first);
                assert_eq!(mode.phase(), Phase::Ready, "inherited press style={style} route={route:?} button={button:#x}");
                assert_eq!(mode.layout(), layout.as_slice());
                if logical != 0 {
                    assert_eq!(mapped, [0; 4], "inherited button leaked back to mapping");
                }
                if button == raw::PLUS {
                    assert_eq!(restored, [0, raw::PLUS, 0, 0], "the closing Plus must not reopen stock Pause");
                }

                native.poll(mode, D03Route::Ready, up);
                let (mapped, restored) = native.poll(mode, D03Route::Ready, first);
                assert_eq!((mapped, restored), (first, first),
                    "a genuine new press must arrive, style={style} route={route:?} button={button:#x}");
                if button == raw::A {
                    assert_eq!(mode.phase(), Phase::Running, "only fresh Ready A starts the race");
                }
            }
        }
    }
}

#[test]
fn btt_ready_button_handback_requires_real_repress_and_observes_both_axes() {
    use crate::model::chords::{bit as raw, STYLE_GAMECUBE};
    let left = [0.75, -0.25];
    let right = [0.25, -0.75];
    for style in [5, STYLE_GAMECUBE] {
        let mut sim = ready_with_three();
        let mode = &mut sim.btt;
        let raw_sample = chords::Sample::of(style, raw::A, raw::A);
        let held = Pad { held: raw_sample.held, pressed: raw_sample.pressed, stick: left, ..Pad::default() };
        mode.ready_buttons(held, u16::MAX);
        mode.interrupt_input();
        let expose = |mode: &mut Btt, pad: Pad| {
            let before = mode.game_button_mask(0);
            let pad = mode.ready_buttons(pad, 0);
            (pad, chords::physical_mask(style, mode.game_button_mask(before)))
        };
        let (returned, return_mask) = expose(mode, held);
        assert_eq!(returned.stick.map(f32::to_bits), left.map(f32::to_bits));
        assert_eq!(returned.held, raw_sample.held);
        mode.feed_cursor(returned, right, |_, _, to| to);
        assert_eq!(mode.neutral_sticks, 0, "both physical axes must be visible on handback");
        let on_return = mode.phase();
        let (repeated, repeat_mask) = expose(mode, Pad { pressed: 0, ..held });
        mode.feed_cursor(repeated, right, |_, _, to| to);
        let on_repeat = mode.phase();
        let (released, release_mask) = expose(mode, Pad { stick: left, ..Pad::default() });
        mode.feed_cursor(released, right, |_, _, to| to);
        let on_release = mode.phase();
        let (fresh, fresh_mask) = expose(mode, held);
        assert_eq!(fresh.pressed, raw_sample.pressed, "the real new edge is still present");
        mode.feed_cursor(fresh, right, |_, _, to| to);
        assert_eq!(mode.phase(), Phase::Running);
        assert_eq!((on_return, on_repeat, on_release), (Phase::Ready, Phase::Ready, Phase::Ready),
            "an inherited A began the race before the physical release/repress, style {style}");
        let visible = (raw::A & !return_mask, raw::A & !repeat_mask, raw::A & !release_mask);
        assert_eq!(visible, (0, 0, 0), "native Ready saw inherited A current, down, or release: style {style}");
        assert_eq!(raw::A & !fresh_mask, raw::A, "the new Ready A must reach the game: style {style}");
    }
}

#[test]
fn btt_placement_button_ownership_matrix() {
    use crate::model::{btt::{motion::SegmentCheck, PathEntry}, chords::{bit as raw, STYLE_GAMECUBE}, lobby_speed};

    #[derive(Clone, Copy, Debug)]
    enum Route {
        Menu,
        FirstMenuReturn,
        Preview,
        TargetPanel,
        ChooserBefore,
        ChooserAfter,
        LatchedA,
        LatchedB,
        HeldRelease,
        HeldA,
        HeldB,
        Load,
        Chord,
        TargetStep,
        SaveStep,
    }

    fn poll(
        btt: &mut Btt, sample: chords::Sample, taken: Option<u16>,
        load: bool, one_frame: bool, stick: [f32; 2], projections: &mut u32,
    ) -> (Pad, u16) {
        let game_before = btt.game_button_mask(0);
        btt.set_path_pad_style(sample.gamecube);
        let pad = btt.placement_buttons(Pad { stick, held: sample.held, pressed: sample.pressed, load, save: false }, taken.unwrap_or(u16::MAX));
        if taken.is_none() { return (pad, btt.game_button_mask(game_before)); }
        let reject_path = &mut |_, _| panic!("these rows must keep the recorded path");
        let pad = btt.path_input(pad, reject_path);
        let pad = btt.ready_buttons(pad, 0);
        btt.feed_snap_cursor(pad, [0.0; 2], one_frame, |_, _, to| Some(to), |from, delta| {
            *projections += 1;
            let aim = [from[0] + delta[0], from[1] + delta[1]];
            Some((aim, Some([aim[0], SNAP_TEST_Y])))
        });
        btt.sample_path_cursor(false, |_, _| SegmentCheck::Clear, reject_path);
        (pad, btt.game_button_mask(game_before))
    }

    fn refusal(btt: &Btt) -> Option<(&str, u16)> {
        let (message, ticks) = (btt.msg.0.as_str(), btt.msg.1);
        (ticks > 0 && matches!(message, "Too close to another target" | UNVERIFIED_POSITION))
            .then_some((message, ticks))
    }

    let routes = [
        Route::Menu, Route::FirstMenuReturn, Route::Preview, Route::TargetPanel, Route::ChooserBefore, Route::ChooserAfter,
        Route::LatchedA, Route::LatchedB, Route::HeldRelease, Route::HeldA, Route::HeldB,
        Route::Load, Route::Chord, Route::TargetStep, Route::SaveStep,
    ];
    // A step inside an existing held Draw does not transfer its physical R to the placement crosshair.
    for (style, trace) in [(5, raw::R), (STYLE_GAMECUBE, raw::ZR)] {
        let mut s = Sim::placing();
        s.tap(&[A]);
        witness_open_cursor(&mut s.btt);
        let mode = &mut s.btt;
        let mut projections = 0;
        let neutral = chords::Sample::of(style, 0, 0);
        poll(mode, neutral, Some(0), false, true, [0.0; 2], &mut projections);
        let entry = chords::Sample::of(style, trace, trace);
        poll(mode, entry, Some(0), false, true, [0.0; 2], &mut projections);
        assert!(mode.path_draft().is_some());
        let step = lobby_speed::step_mask(style);
        let sample = chords::Sample::of(style, trace | step | raw::PLUS, step | raw::PLUS);
        let taken = mode.placement_step_taken(true);
        let (got, game_mask) = poll(mode, sample, Some(taken), false, true, [0.0; 2], &mut projections);
        assert_ne!(chords::physical_mask(style, game_mask) & raw::PLUS, 0, "step owns Plus while the editor keeps its trace");
        assert_eq!(got.held, bit(R), "the held trace keeps its owner through native Step, style {style}");
        assert_eq!(got.pressed, 0);
        assert!(mode.path_draft().is_some());
        assert_eq!(mode.phase(), Phase::Placing);
    }

    for one_frame in [false, true] {
        for (style, snap, trace, step, options) in [
            (5, raw::L, raw::R, raw::ZL, raw::ZR),
            (STYLE_GAMECUBE, raw::REAL_DIGITAL_R, raw::ZR, raw::REAL_DIGITAL_L, raw::REAL_DIGITAL_R),
        ] {
            for route in routes {
                if matches!(route, Route::TargetStep | Route::SaveStep) && !one_frame { continue; }
                let cases = [raw::A, raw::B, raw::X, raw::Y, raw::PLUS, snap, trace, step, options];
                for (index, &button) in cases.iter().enumerate() {
                    if cases[..index].contains(&button) { continue; }
                    // A physical shoulder cannot be the input held across its own release.
                    if matches!(route, Route::HeldRelease) && button == trace { continue; }
                    let case = format!("{route:?}, style={style}, One Frame={one_frame}, raw={button:#x}");
                    let mut s = Sim::placing();
                    s.tap(&[A]);
                    s.place_at(16.0, 15.0);
                    s.push([-1.0, 0.0], 8);
                    witness_open_cursor(&mut s.btt);
                    let mode = &mut s.btt;
                    let initial = mode.layout().to_vec();
                    assert_eq!(initial, [[0.0, 15.0], [16.0, 15.0]], "{case}");
                    if !matches!(route, Route::Load) {
                        let route = SavedPath { slot: 1, via: vec![[200, 150]], speed: 1024, back_and_forth: true };
                        let compiled = motion::CompiledPaths::compile(&initial, &[route]).unwrap();
                        let rules = RuleHandle(12);
                        mode.replace_course_rules(rules);
                        mode.adopt_paths(rules, &compiled, compiled.signature(u32::MAX));
                        assert_ne!(mode.path_signature, 0, "{case}");
                    }
                    let baseline_path = (mode.path_signature, mode.allowed_paths);
                    let baseline_colour = (mode.kind, mode.purple);
                    let hover_case = matches!(button, raw::A | raw::B);
                    let hover = initial[0];
                    let mut projected = 0;
                    let neutral = [0.0; 2];
                    let mut send = |mode: &mut Btt, held, pressed, taken, load, stick| {
                        let sample = chords::Sample::of(style, held, pressed);
                        let result = poll(mode, sample, taken, load, one_frame, stick, &mut projected);
                        // Keep the closing, held and up polls adjacent at both speeds.
                        if !one_frame && taken.is_some() && (!hover_case || stick != neutral) {
                            mode.check_placements(|_| PointCheck::Legal);
                            if mode.phase() == Phase::Placing { SnapPad::settle(mode); }
                        }
                        result
                    };
                    // The setup helper closes Place but bypasses the native owner poll.
                    send(mode, 0, 0, Some(0), false, neutral);
                    let mut inherited = button;
                    match route {
                        Route::Menu | Route::FirstMenuReturn => {
                            let mut detector = chords::Detector::new();
                            detector.poll(
                                &chords::ChordSet::factory(),
                                chords::Sample::of(style, raw::B | raw::DPAD_UP, raw::DPAD_UP), false,
                            );
                            assert!(detector.consume(chords::Request::OpenMenu), "{case}");
                            let menu_down = if matches!(route, Route::FirstMenuReturn) { raw::B } else { raw::B | button };
                            send(mode, menu_down, menu_down, None, false, neutral);
                            inherited |= raw::B;
                        }
                        Route::Preview => {
                            mode.choose_path_entry(PathEntry::Preview);
                            assert!(mode.preview_tick().is_some(), "{case}");
                            inherited |= raw::B;
                            send(mode, inherited, inherited, Some(0), false, neutral);
                            assert!(mode.preview_tick().is_none(), "{case}");
                        }
                        Route::TargetPanel | Route::ChooserAfter => {
                            mode.choose_path_entry(PathEntry::Options);
                            if matches!(route, Route::ChooserAfter) {
                                // Choose a target, carry the choosing press into its panel, then close it.
                                let choose = raw::A | (button & !raw::B);
                                let (_, selected_mask) = send(mode, choose, choose, Some(0), false, neutral);
                                assert_ne!(chords::physical_mask(style, selected_mask) & raw::A, 0,
                                    "chooser selection A reached native gameplay: {case}");
                                inherited |= raw::A;
                            } else {
                                send(mode, raw::A, raw::A, Some(0), false, neutral);
                                send(mode, 0, 0, Some(0), false, neutral);
                            }
                            assert_eq!(mode.path_panel().map(|p| p.slot), Some(0), "{case}");
                            inherited |= raw::B;
                            send(mode, inherited, raw::B, Some(0), false, neutral);
                            assert!(mode.path_panel().is_none(), "{case}");
                        }
                        Route::ChooserBefore => {
                            mode.choose_path_entry(PathEntry::Trace);
                            let mut notice = String::new();
                            mode.write_path_notice(&mut notice).unwrap().unwrap();
                            assert!(notice.contains("A choose"), "{case}");
                            inherited |= raw::B;
                            send(mode, inherited, inherited, Some(0), false, neutral);
                            assert!(mode.path_draft().is_none(), "{case}");
                        }
                        Route::LatchedA | Route::LatchedB | Route::HeldRelease | Route::HeldA | Route::HeldB => {
                            let latched = matches!(route, Route::LatchedA | Route::LatchedB);
                            let entry = if latched {
                                mode.choose_path_entry(PathEntry::Trace);
                                raw::A
                            } else {
                                trace
                            };
                            send(mode, entry, entry, Some(0), false, neutral);
                            assert!(mode.path_draft().is_some(), "{case}");
                            if latched { send(mode, 0, 0, Some(0), false, neutral); }
                            let ending = match route {
                                Route::LatchedA | Route::HeldA => raw::A,
                                Route::LatchedB | Route::HeldB => raw::B,
                                _ => 0,
                            };
                            if matches!(route, Route::HeldA | Route::HeldB) { inherited |= trace; }
                            inherited |= ending;
                            // Keep the tested button down without giving it a second close edge.
                            // In particular, a real R release must enter FinalStroke, not cancel via A or B.
                            let closing_edges = if hover_case { ending } else { button | ending };
                            send(mode, inherited, closing_edges, Some(0), false, neutral);
                            if hover_case && matches!(route, Route::LatchedA | Route::HeldRelease) {
                                assert!(mode.path_draft().is_some(), "the finish awaits path proof: {case}");
                            }
                            if mode.path_draft().is_some() {
                                if hover_case {
                                    // A finishing draft owns the next poll until its real proof pass.
                                    send(mode, inherited, 0, Some(0), false, neutral);
                                    assert_eq!(mode.layout(), initial.as_slice(), "pre-proof layout: {case}");
                                    assert!(!mode.placement_pending() && refusal(mode).is_none(),
                                        "placement escaped before the draft proof pass: {case}");
                                }
                                mode.sample_path_cursor(true, |_, _| SegmentCheck::Clear, &mut |_, _| {
                                    panic!("finishing an empty trace cannot change a path")
                                });
                            }
                            assert!(mode.path_draft().is_none(), "{case}");
                        }
                        Route::Load => {
                            mode.adopt(five_of(&[hot("owner-load.json", "Ownership load", &initial)]), SaveReceipt::Listed);
                            send(mode, 0, 0, Some(0), true, neutral);
                            assert!(mode.pending_hot().is_some(), "{case}");
                            send(mode, button, button, None, false, neutral);
                            mode.commit_hot_load();
                            assert!(matches!(mode.take_ask(), Some(Ask::Use(..))), "{case}");
                        }
                        Route::Chord => {
                            let mut detector = chords::Detector::new();
                            let mut bindings = chords::ChordSet::factory();
                            let anchor = if button == trace { raw::Y } else { trace };
                            let chord = anchor | raw::DPAD_UP;
                            bindings.game_speed = crate::model::menu::chord::Chord(chords::logical_set(style, chord));
                            detector.poll(&bindings, chords::Sample::of(style, chord, raw::DPAD_UP), false);
                            assert_eq!(detector.hold_event(), crate::model::game_speed::HoldEvent::Opened, "{case}");
                            send(mode, chord | button, button, Some(u16::MAX), false, neutral);
                            detector.poll(&bindings, chords::Sample::of(style, button, 0), false);
                            assert_eq!(detector.hold_event(), crate::model::game_speed::HoldEvent::Closed, "{case}");
                            send(mode, button, 0, Some(u16::MAX), false, neutral);
                        }
                        Route::TargetStep | Route::SaveStep => {
                            let step_raw = lobby_speed::step_mask(style);
                            assert_ne!(step_raw, 0, "{case}");
                            let physical = step_raw | button;
                            let (step_edge, step_held) = lobby_speed::step_input(style, physical, physical, 0);
                            assert!(step_edge && step_held, "native Step did not own the poll: {case}");
                            for _ in 0..8 { send(mode, 0, 0, Some(0), false, [-1.0, 0.0]); }
                            send(mode, raw::A, raw::A, Some(0), false, neutral);
                            send(mode, 0, 0, Some(0), false, neutral);
                            if hover_case {
                                for _ in 0..8 { send(mode, 0, 0, Some(0), false, [1.0, 0.0]); }
                                assert_eq!(mode.cursor(), Some(hover), "Step returns over slot zero: {case}");
                            }
                            let mut held_save = if matches!(route, Route::SaveStep) {
                                mode.save();
                                let ask = mode.take_ask().expect("Save snapshot was queued");
                                assert!(matches!(ask, Ask::Save(..)), "{case}");
                                Some(ask)
                            } else { None };
                            let expected = if held_save.is_some() { PlacementStep::Save } else { PlacementStep::Target };
                            let prompt = mode.placement_step(held_save.is_some());
                            assert!(prompt == expected, "placement-step prompt did not match: {case}");
                            assert_eq!(mode.layout(), initial.as_slice(), "{case}");
                            let taken = mode.placement_step_taken(step_held && prompt != PlacementStep::None);
                            let (got, _) = send(mode, physical, physical, Some(taken), false, neutral);
                            assert_eq!(got.held | got.pressed, 0, "native Step leaked buttons: {case}");
                            mode.check_placements(|_| PointCheck::Unread);
                            if let Some(ask) = held_save.as_mut() {
                                assert_eq!(ask.check_save(|_| PointCheck::Unread), 1, "{case}");
                            }
                            assert!(!mode.placement_pending(), "{case}");
                            assert!(mode.placement_step(false) == PlacementStep::None, "target-step prompt still shown: {case}");
                        }
                    }
                    assert_eq!(mode.phase(), Phase::Placing, "handoff phase: {case}");
                    assert_eq!(mode.layout(), initial.as_slice(), "handoff anchors: {case}");
                    assert_eq!((mode.kind, mode.purple), baseline_colour, "handoff colour: {case}");
                    assert_eq!((mode.path_signature, mode.allowed_paths), baseline_path, "handoff path: {case}");
                    if hover_case {
                        assert_eq!(mode.cursor(), Some(hover), "handoff cursor: {case}");
                        assert_eq!(mode.hovered_removal_slot(), Some(0), "handoff hover: {case}");
                        assert!(!mode.placement_pending(), "handoff leaked A into the queue: {case}");
                        if !matches!(route, Route::TargetStep | Route::SaveStep) {
                            assert_eq!(refusal(mode), None, "handoff admitted A far enough to refuse it: {case}");
                        }
                    }
                    let handback_revision = mode.placement_revision();
                    let used = chords::logical_set(style, inherited);
                    // First poll may carry an edge rebuilt from native CURRENT, followed by a held repeat and release.
                    for (down, edge, release) in [(inherited, inherited, 0), (inherited, 0, 0), (0, 0, inherited)] {
                        let before_refusal = refusal(mode).map_or(0, |(_, ticks)| ticks);
                        let (got, game_mask) = send(mode, down, edge, Some(0), false, neutral);
                        if matches!(button, raw::A | raw::PLUS) {
                            let allowed = !chords::physical_mask(style, game_mask);
                            let visible = (down & allowed, edge & allowed, release & allowed);
                            assert_eq!((visible.0 | visible.1 | visible.2) & button, 0,
                                "native gameplay saw inherited hold, press or release: {case}");
                        }
                        assert_eq!((got.held | got.pressed) & used, 0, "inherited input leaked: {case}");
                        assert_eq!(mode.phase(), Phase::Placing, "{case}");
                        assert_eq!(mode.layout(), initial.as_slice(), "{case}");
                        assert!(!mode.placement_pending(), "{case}");
                        assert_eq!((mode.kind, mode.purple), baseline_colour, "{case}");
                        assert_eq!((mode.path_signature, mode.allowed_paths), baseline_path, "{case}");
                        assert!(mode.path_draft().is_none() && mode.path_panel().is_none(), "{case}");
                        if hover_case {
                            assert_eq!(mode.cursor(), Some(hover), "retained input moved the cursor: {case}");
                            assert_eq!(mode.hovered_removal_slot(), Some(0), "retained hover: {case}");
                            assert_eq!(mode.placement_revision(), handback_revision, "retained input edited the layout: {case}");
                            assert!(refusal(mode).is_none_or(|(_, ticks)| ticks < before_refusal),
                                "retained input admitted A far enough to refuse it: {case}: {:?}", refusal(mode));
                        }
                    }

                    if button == raw::A {
                        if !one_frame { SnapPad::settle(mode); }
                        assert_eq!(mode.cursor(), Some(hover), "fresh A hover: {case}");
                        send(mode, raw::A, raw::A, Some(0), false, neutral);
                        assert_eq!(refusal(mode).map(|(message, _)| message), Some("Too close to another target"),
                            "fresh A at the same occupied point exposes an admitted press: {case}");
                        assert_eq!(mode.layout(), initial.as_slice(), "spacing refusal kept both targets: {case}");
                        assert!(!mode.placement_pending(), "spacing refusal never entered the queue: {case}");
                        send(mode, 0, 0, Some(0), false, neutral);
                        for _ in 0..8 { send(mode, 0, 0, Some(0), false, [-1.0, 0.0]); }
                    } else if matches!(route, Route::TargetStep | Route::SaveStep) && button != raw::B {
                        for _ in 0..8 { send(mode, 0, 0, Some(0), false, [1.0, 0.0]); }
                    }
                    let aim = if style == STYLE_GAMECUBE && button == snap { [0.5, 0.0] } else { neutral };
                    let fresh_cursor = mode.cursor().unwrap();
                    let (got, game_mask) = send(mode, button, button, Some(0), false, aim);
                    let physical_game = chords::physical_mask(style, game_mask);
                    if button == raw::A {
                        assert_eq!(physical_game & button, 0,
                            "the real new A still has an inherited game mask: {case}");
                    } else if button == raw::PLUS {
                        assert_ne!(physical_game & button, 0,
                            "the fresh Plus that readies the course belongs to Placing: {case}");
                    }
                    assert_ne!(got.pressed & chords::logical_set(style, button), 0, "real new press lost: {case}");
                    if button == raw::B || (button == options && button != snap) {
                        send(mode, 0, 0, Some(0), false, neutral);
                    }
                    match button {
                        raw::A => {
                            assert_eq!(mode.layout(), initial.as_slice(), "before the placement proof: {case}");
                            assert_eq!(mode.queued, 1, "fresh A queues one point: {case}");
                            assert_eq!(mode.at[initial.len()], fresh_cursor, "fresh A queued the exact cursor: {case}");
                            mode.check_placements(|at| {
                                assert_eq!(at, fresh_cursor, "the real point reached certification: {case}");
                                PointCheck::Legal
                            });
                            assert_eq!(mode.layout(), &[initial[0], initial[1], fresh_cursor], "{case}");
                        }
                        raw::B => {
                            assert_eq!(fresh_cursor, hover, "fresh B still points at the earlier target: {case}");
                            assert_eq!(mode.layout(), &[initial[1]], "fresh B removed only the hovered target: {case}");
                        }
                        raw::X => assert_ne!(mode.kind, baseline_colour.0, "{case}"),
                        raw::Y => assert_eq!(mode.msg.0.as_str(), "Y again to clear all", "{case}"),
                        raw::PLUS => assert_eq!(mode.phase(), Phase::Ready, "{case}"),
                        key if key == snap => assert!(projected > 0, "{case}"),
                        key if key == trace => assert!(mode.path_draft().is_some(), "{case}"),
                        key if key == options => assert!(mode.path_panel().is_some(), "{case}"),
                        _ => assert_eq!(mode.layout(), initial.as_slice(), "{case}"),
                    }
                }
            }
        }
    }
}


#[test]
fn btt_game_mask_placing_plus_does_not_pause_on_ready_handoff() {
    use crate::model::{chords::{self, bit as raw}, lobby_speed::StepKeep};

    let refresh = |previous: u32, current: u32| [current, previous, current & !previous, previous & !current];
    let pause = |[current, _, just_down, _]: [u32; 4]| current & just_down & raw::PLUS != 0;
    let native_poll = |mode: &mut Btt, words: [u32; 4], prior: u32, one_frame: bool| {
        let before = mode.game_button_mask(0);
        let placing = mode.phase() == Phase::Placing;
        let (held, pressed) = StepKeep(prior).seen(words);
        let sample = chords::Sample::of(5, held, pressed);
        let pad = Pad { held: sample.held, pressed: sample.pressed, ..Pad::default() };
        let pad = if placing { mode.placement_buttons(pad, 0) } else { mode.ready_buttons(pad, 0) };
        let pad = mode.path_input(pad, &mut |_, _| unreachable!());
        mode.feed_snap_cursor(pad, [0.0; 2], one_frame, |_, _, to| Some(to), |_, _| None);
        let game_buttons = chords::physical_mask(5, mode.game_button_mask(before));
        if placing || game_buttons & raw::PLUS_MASK != 0 {
            chords::modal_plus(prior, words)
        } else {
            (0, words)
        }
    };

    for delayed in [false, true] {
        let mut sim = Sim::placing();
        sim.tap(&[A]);
        let mode = &mut sim.btt;
        witness_open_cursor(mode);
        native_poll(mode, [0; 4], 0, delayed);
        if delayed {
            for _ in 0..8 {
                let movement = Pad { stick: [1.0, 0.0], ..Pad::default() };
                mode.feed_snap_cursor(movement, [0.0; 2], true, |_, _, to| Some(to), |_, _| None);
            }
            native_poll(mode, refresh(0, raw::A), 0, true);
            native_poll(mode, refresh(raw::A, 0), 0, true);
            assert!(mode.placement_pending());
            assert_eq!(mode.layout().len(), 1);
        }
        let (carry, masked) = native_poll(mode, refresh(0, raw::PLUS), 0, delayed);
        assert_eq!(carry, raw::PLUS);
        assert!(!pause(masked));
        if delayed {
            assert_eq!(mode.phase(), Phase::Placing);
            mode.check_placements(|_| PointCheck::Legal);
            assert_eq!(mode.layout().len(), 2);
        }
        assert_eq!(mode.phase(), Phase::Ready);

        let rebuilt = refresh(masked[0], raw::PLUS);
        let (carry, stock) = native_poll(mode, rebuilt, carry, false);
        assert!(!pause(stock), "the Placing-owned Plus reopened stock pause in Ready: {stock:?}, delayed={delayed}");
        assert_eq!(carry, raw::PLUS);
        let (released_mark, released) = native_poll(mode, [0, raw::PLUS, 0, raw::PLUS], carry, false);
        assert_eq!(released_mark, 0);
        assert_eq!((released[0] | released[2] | released[3]) & raw::PLUS, 0);
        let (_, stock) = native_poll(mode, refresh(0, raw::PLUS), released_mark, false);
        assert!(pause(stock), "a fresh Ready Plus must open stock pause");
        assert_eq!(mode.phase(), Phase::Ready);
    }
}


#[test]
fn btt_native_step_handback_requires_a_fresh_edge_in_both_readers() {
    use crate::model::{btt::motion::SegmentCheck, chords::{bit as raw, STYLE_GAMECUBE}, lobby_speed::{self, StepKeep}};

    let compat_route = lobby_speed::step_routing;
    let refresh = |previous: u32, held: u32| [held, previous, held & !previous, previous & !held];
    let route = |mode: &mut Btt, style, words: [u32; 4], keep: StepKeep| {
        let previous = mode.game_button_mask(0);
        let (held, pressed) = keep.seen(words);
        let sample = chords::Sample::of(style, held, pressed);
        let pad = Pad { held: sample.held, pressed: sample.pressed, ..Pad::default() };
        let step_take = lobby_speed::step_take(style, false, 0);
        let native_edge = lobby_speed::step_input(style, held, pressed, step_take).0;
        let admitted = mode.placement_step_admitted(pad, 0, native_edge);
        let taken = mode.placement_step_taken(admitted);
        let pad = mode.placement_buttons(pad, taken);
        let pad = mode.path_input(pad, &mut |_, _| unreachable!());
        mode.feed_snap_cursor(pad, [0.0; 2], true, |_, _, to| Some(to), |_, _| None);
        let handback = chords::physical_mask(style, mode.game_button_mask(previous));
        let mapper_hidden = handback | !raw::PLUS_MASK;
        let (lobby_hidden, training_take) = compat_route(style, step_take, mapper_hidden, handback, admitted);
        let lobby = lobby_speed::step_input(style, held, pressed, lobby_hidden);
        let (next, stock) = keep.keep(words, training_take);
        let training = lobby_speed::step_input(style, stock[0], stock[2], 0);
        (lobby, training, next, stock)
    };

    for (style, trace) in [(5, raw::R), (STYLE_GAMECUBE, raw::ZR)] {
        let step = lobby_speed::step_mask(style);
        assert_ne!(step, 0);
        for held_save in [false, true] {
            let mut sim = Sim::placing();
            sim.tap(&[A]);
            let mode = &mut sim.btt;
            witness_open_cursor(mode);
            mode.placement_buttons(Pad::default(), 0);
            for _ in 0..8 {
                let movement = Pad { stick: [1.0, 0.0], ..Pad::default() };
                mode.feed_snap_cursor(movement, [0.0; 2], true, |_, _, to| Some(to), |_, _| None);
            }
            let placement = Pad { held: bit(A), pressed: bit(A), ..Pad::default() };
            mode.feed_snap_cursor(placement, [0.0; 2], true, |_, _, to| Some(to), |_, _| None);
            if held_save {
                mode.save();
                assert!(matches!(mode.take_ask(), Some(Ask::Save(..))));
            }
            let expected = if held_save { PlacementStep::Save } else { PlacementStep::Target };
            assert!(mode.placement_step(held_save) == expected);

            // The configured chord or menu owns the first physical ZL / GameCube L down.
            let sample = chords::Sample::of(style, step, step);
            mode.placement_buttons(Pad { held: sample.held, pressed: sample.pressed, ..Pad::default() }, u16::MAX);
            let raw_return = refresh(0, step);
            let (lobby, training, keep, stock) = route(mode, style, raw_return, StepKeep::default());
            let label = format!("style={style}, held_save={held_save}");
            assert_eq!((lobby, training), ((false, false), (false, false)),
                "inherited raw step escaped at handback {label}: {stock:?}");
            assert_eq!(keep.0, step);
            let (lobby, training, keep, _) = route(mode, style, [stock[0], stock[1], 0, 0], keep);
            assert_eq!((lobby, training), ((false, false), (false, false)), "held repoll stepped: {label}");
            let (lobby, training, keep, released) = route(mode, style, [0, step, 0, step], keep);
            assert_eq!((lobby, training, keep.0, released[3] & step), ((false, false), (false, false), 0, 0),
                "inherited physical release reached the stock Training reader: {label}");
            let (lobby, training, keep, stock) = route(mode, style, refresh(0, step), keep);
            assert_eq!((lobby, training), ((true, true), (true, true)), "genuine fresh Step lost: {label}");
            let (lobby, training, _, _) = route(mode, style, refresh(stock[0], step), keep);
            assert_eq!((lobby, training), ((false, false), (false, false)), "same held Step fired again: {label}");
        }

        let mut sim = Sim::placing();
        sim.tap(&[A]);
        let mode = &mut sim.btt;
        witness_open_cursor(mode);
        mode.set_path_pad_style(style == STYLE_GAMECUBE);
        mode.placement_buttons(Pad::default(), 0);
        let trace_sample = chords::Sample::of(style, trace, trace);
        let pad = Pad { held: trace_sample.held, pressed: trace_sample.pressed, ..Pad::default() };
        let pad = mode.path_input(pad, &mut |_, _| unreachable!());
        mode.feed_snap_cursor(pad, [0.0; 2], true, |_, _, to| Some(to), |_, _| None);
        let movement = Pad { held: trace_sample.held, stick: [1.0, 0.0], ..Pad::default() };
        mode.feed_snap_cursor(movement, [0.0; 2], true, |_, _, to| Some(to), |_, _| None);
        mode.sample_path_cursor(false, |_, _| SegmentCheck::Clear, &mut |_, _| unreachable!());
        assert!(mode.path_waits_for_frame());
        let (lobby, training, _, _) = route(mode, style, refresh(trace, trace | step), StepKeep::default());
        assert_eq!((lobby, training), ((true, true), (true, true)), "the real Step of an active pen was lost, style {style}");
        mode.sample_path_cursor(true, |_, _| SegmentCheck::Clear, &mut |_, _| unreachable!());
        assert!(mode.path_draft().is_some(), "ZL step cannot release the genuine trace owner");
        assert!(!mode.path_waits_for_frame(), "the witnessed frame admitted the pending stroke");
    }
}

const SNAP_TEST_Y: f32 = 10.312_501;

#[test]
fn btt_live_placement_gesture_ownership_table() {
    use crate::model::{
        btt::motion::SegmentCheck,
        chords::{bit as raw, ChordSet, Detector, Request, STYLE_GAMECUBE},
        game_speed::{Dir, HoldEvent},
        menu::chord::Chord,
        menu_shortcuts::MenuShortcuts,
        strip_scroll::ScrollEvent,
    };

    // Route physical samples in the same order as the native poll. The model's
    // actual trace and placement accept the pad; the fixture supplies open air
    // and an axis-aligned snap surface to the fighter pass.
    let poll = |mode: &mut Btt, detector: &mut Detector, binds: &ChordSet,
                style, held, was: &mut u32, surface_axis: usize| {
        let sample = chords::Sample::of(style, held, held & !*was);
        *was = held;
        let pad = Pad { held: sample.held, pressed: sample.pressed, ..Pad::default() };
        let sample = mode.placement_shortcuts(sample, pad.stick);
        let requests = detector.poll_owned(binds, sample, false, false);
        let hold = detector.hold_event();
        let (save, load) = detector.take_placing();
        let display = detector.consume(Request::InputDisplay);
        let plus_shortcut = chords::plus_shortcut_accepted(binds, sample);
        let menu = requests & Request::OpenMenu.bit() != 0;
        let taken = if menu || hold != HoldEvent::Idle || detector.scroll_event() != ScrollEvent::Idle {
            u16::MAX
        } else { 0 };
        mode.set_path_pad_style(sample.gamecube);
        let save = taken != u16::MAX && save && mode.eligible_placement_chord(pad, binds.save_state.0);
        let load = taken != u16::MAX && load && mode.eligible_placement_chord(pad, binds.load_state.0);
        let layout_taken = if save { binds.save_state.0 } else { 0 } | if load { binds.load_state.0 } else { 0 };
        let pad = mode.placement_buttons(Pad { save, load, ..pad }, taken | layout_taken);
        if !menu {
            let pad = mode.path_input(pad, &mut |_, _| unreachable!());
            mode.feed_snap_cursor(pad, [0.; 2], false, |_, _, to| Some(to), |from, motion| {
                let aim = [from[0] + motion[0], from[1] + motion[1]];
                let mut projected = aim;
                projected[surface_axis] = 10.;
                Some((aim, Some(projected)))
            });
            mode.sample_path_cursor(false, |_, _| SegmentCheck::Clear, &mut |_, _| unreachable!());
            if !mode.resolve_snap_cursor(|_, _| true) && mode.cursor_move_pending() {
                mode.resolve_cursor_move(Some, |_, to| Some((to, None)));
            }
            mode.sample_path_cursor(true, |_, _| SegmentCheck::Clear, &mut |_, _| unreachable!());
        }
        (hold, requests, display, plus_shortcut)
    };

    let board = |target| {
        let mut sim = Sim::placing();
        let anchor = witness_open_cursor(&mut sim.btt);
        if target {
            sim.tap(&[A]);
            sim.btt.check_placements(|_| PointCheck::Legal);
            assert_eq!(sim.btt.layout(), [anchor]);
        }
        sim.btt.placement_buttons(Pad::default(), 0);
        (sim.btt, anchor)
    };
    let quiet = (HoldEvent::Idle, 0, false, false);
    let factory = ChordSet::factory();
    let mut handback = Vec::new();
    for (style, pen, snap, snap_logical, layout) in [
        (5, raw::R, raw::L, L, raw::ZL),
        (STYLE_GAMECUBE, raw::ZR, raw::R, chords::logical::ZR, raw::L),
    ] {
        for (direction, sign) in [(raw::DPAD_UP, 1), (raw::DPAD_DOWN, -1)] {
            let (mut mode, anchor) = board(true);
            let (mut detector, mut was) = (Detector::new(), 0);
            assert_eq!(poll(&mut mode, &mut detector, &factory, style, pen, &mut was, 0), quiet);
            assert!(mode.path_draft().is_some(), "pen acquired on style {style}");
            for tick in 0..24 {
                assert_eq!(poll(&mut mode, &mut detector, &factory, style, pen | direction, &mut was, 0),
                    quiet, "factory speed/display during trace, style={style} direction={direction} tick={tick}");
            }
            let (_, route) = mode.path_draft().unwrap();
            let endpoint = route.via().last().expect("the held direction must draw");
            let dy = endpoint[1] - (anchor[1] * 10.).round() as i32;
            assert!(dy * sign > 10, "the trace must travel through D-pad repeat, style={style} direction={direction} dy={dy}");
        }

        for (direction, logical_dir, axis, sign) in [
            (raw::DPAD_LEFT, DPAD_LEFT, 0, -1.), (raw::DPAD_RIGHT, DPAD_RIGHT, 0, 1.),
            (raw::DPAD_DOWN, DPAD_DOWN, 1, -1.), (raw::DPAD_UP, DPAD_UP, 1, 1.),
        ] {
            let chord = Chord(bits(&[snap_logical, logical_dir]));
            let binds = ChordSet {
                game_speed: chord, input_record: chord,
                shortcuts: MenuShortcuts::new(chord, Chord::NONE),
                ..factory
            };
            let (mut mode, anchor) = board(false);
            let (mut detector, mut was) = (Detector::new(), 0);
            assert_eq!(poll(&mut mode, &mut detector, &binds, style, snap, &mut was, 1 - axis), quiet);
            for tick in 0..24 {
                assert_eq!(poll(&mut mode, &mut detector, &binds, style, snap | direction, &mut was, 1 - axis),
                    quiet, "configured speed/record/menu during snap, style={style} direction={direction} tick={tick}");
            }
            let point = painted_cursor(&mode).expect("the snapped cursor must be visible");
            assert_eq!(point[1 - axis], 10., "native snap owns the perpendicular axis");
            assert!((point[axis] - anchor[axis]) * sign > 1., "snap must travel through repeat, style={style} direction={direction}");
            // An unrelated fresh face button is not part of any of these
            // bindings and must not hand their shoulder and direction back.
            poll(&mut mode, &mut detector, &binds, style, snap, &mut was, 1 - axis);
            assert_eq!(poll(&mut mode, &mut detector, &binds, style, snap | direction | raw::Y,
                &mut was, 1 - axis), quiet, "an extra physical Y is not in the configured chord, style={style} direction={direction}");
            let still_held = chords::Sample::of(style, snap | raw::Y, 0);
            let physical = Pad { held: still_held.held, ..Pad::default() };
            assert_ne!(mode.placement_gesture(physical, still_held.gamecube) & bit(snap_logical), 0,
                "the acquired hold still owns its shoulder after a veto, style={style}");
            assert_eq!(poll(&mut mode, &mut detector, &binds, style, snap | raw::Y, &mut was, 1 - axis), quiet);
            assert_eq!(poll(&mut mode, &mut detector, &binds, style, snap | raw::Y | direction,
                &mut was, 1 - axis), quiet, "the next direction remains owned until the genuine shoulder release");
            assert_eq!(poll(&mut mode, &mut detector, &binds, style, 0, &mut was, 1 - axis), quiet);
            let after_release = ChordSet { game_speed: Chord(bit(logical_dir)), ..factory };
            assert_eq!(poll(&mut mode, &mut detector, &after_release, style, direction, &mut was, 1 - axis).0,
                HoldEvent::Opened, "a fresh directional shortcut can claim the direction after the hold releases");
        }

        let (mut mode, _) = board(false);
        let (mut detector, mut was) = (Detector::new(), 0);
        assert_eq!(poll(&mut mode, &mut detector, &factory, style, pen, &mut was, 0), quiet);
        assert!(mode.path_draft().is_none());
        assert_eq!(poll(&mut mode, &mut detector, &factory, style, pen | raw::DPAD_UP, &mut was, 0).0,
            HoldEvent::Opened, "the factory speed shortcut still works away from a target, style={style}");

        let (mut mode, anchor) = board(true);
        let (mut detector, mut was) = (Detector::new(), 0);
        let binds = ChordSet { game_speed: Chord(bits(&[Y, DPAD_UP])), ..factory };
        assert_eq!(poll(&mut mode, &mut detector, &binds, style, raw::Y | raw::DPAD_UP, &mut was, 0).0,
            HoldEvent::Opened, "speed acquired first");
        assert_eq!(poll(&mut mode, &mut detector, &binds, style, raw::Y | pen | raw::DPAD_RIGHT, &mut was, 0).0,
            HoldEvent::Step(Dir::Right), "a later pen cannot take a direction from the open speed popup");
        assert_eq!(painted_cursor(&mode), Some(anchor));
        assert!(mode.path_draft().is_none());

        let (mut mode, anchor) = board(true);
        let (mut detector, mut was) = (Detector::new(), 0);
        poll(&mut mode, &mut detector, &factory, style, pen, &mut was, 0);
        assert!(mode.path_draft().is_some());
        let outcome = poll(&mut mode, &mut detector, &factory, style, pen | layout | raw::DPAD_DOWN, &mut was, 0);
        assert_eq!(outcome.0, HoldEvent::Idle);
        assert_ne!(outcome.1 & Request::SaveState.bit(), 0);
        assert!(matches!(mode.take_ask(), Some(Ask::Save(10, 1, points, ..)) if points[0] == anchor),
            "an explicit layout button still saves the exact target, style={style}");

        let (mut mode, _) = board(true);
        let (mut detector, mut was) = (Detector::new(), 0);
        assert_eq!(poll(&mut mode, &mut detector, &factory, style, pen, &mut was, 0), quiet);
        assert!(mode.path_draft().is_some(), "open the held trace over T1");
        assert_eq!(poll(&mut mode, &mut detector, &factory, style, pen | raw::B, &mut was, 0), quiet);
        assert!(mode.path_draft().is_none(), "B actually cancels the held trace");
        assert_eq!(mode.layout().len(), 1, "cancel keeps the target");
        assert_eq!(poll(&mut mode, &mut detector, &factory, style, pen, &mut was, 0), quiet);
        assert_ne!(mode.game_button_mask(0) & bit(R), 0, "the actual trace handback still owns R");
        let from_trace = poll(&mut mode, &mut detector, &factory, style, pen | raw::DPAD_UP, &mut was, 0);
        for _ in 0..2 { poll(&mut mode, &mut detector, &factory, style, 0, &mut was, 0); }
        for _ in 0..40 {
            poll(&mut mode, &mut detector, &factory, style, raw::DPAD_RIGHT, &mut was, 0);
        }
        let point = painted_cursor(&mode).unwrap();
        assert!((point[0] - mode.layout()[0][0]).abs() > RADIUS, "the new speed control is away from T1");
        assert_eq!(poll(&mut mode, &mut detector, &factory, style, 0, &mut was, 0), quiet);
        assert_eq!(poll(&mut mode, &mut detector, &factory, style, pen | raw::DPAD_UP, &mut was, 0).0,
            HoldEvent::Opened, "fresh shoulder and Up work after trace handback, style={style}");

        let menu_handback = || {
            let (mut mode, _) = board(false);
            let (mut detector, mut was) = (Detector::new(), raw::DPAD_UP);
            let menu_pad = Pad { held: bit(DPAD_UP), pressed: bit(DPAD_UP), ..Pad::default() };
            mode.placement_buttons(menu_pad, u16::MAX);
            mode.close_menu(true, true);
            witness_open_cursor(&mut mode);
            assert_eq!(poll(&mut mode, &mut detector, &factory, style, raw::DPAD_UP, &mut was, 0), quiet);
            assert_eq!(mode.game_button_mask(0) & (bit(DPAD_UP) | bit(R)), bit(DPAD_UP),
                "the actual menu handback inherits only the already-down direction");
            (mode, detector, was)
        };
        let (mut mode, mut detector, mut was) = menu_handback();
        let from_menu = poll(&mut mode, &mut detector, &factory, style, raw::DPAD_UP | pen, &mut was, 0);
        for _ in 0..2 { poll(&mut mode, &mut detector, &factory, style, 0, &mut was, 0); }
        assert_eq!(poll(&mut mode, &mut detector, &factory, style, raw::DPAD_UP | pen, &mut was, 0).0,
            HoldEvent::Opened, "fresh Up and shoulder work after menu handback, style={style}");
        let (mut mode, mut detector, mut was) = menu_handback();
        let from_default_menu = poll(&mut mode, &mut detector, &factory, style, raw::DPAD_UP | raw::B, &mut was, 0);
        detector.consume(Request::OpenMenu);
        for _ in 0..2 { poll(&mut mode, &mut detector, &factory, style, 0, &mut was, 0); }
        let fresh = poll(&mut mode, &mut detector, &factory, style, raw::DPAD_UP | raw::B, &mut was, 0);
        assert_ne!(fresh.1 & Request::OpenMenu.bit(), 0, "fresh B+Up retains the stock menu shortcut");
        handback.push((style, from_trace, from_menu, from_default_menu));
    }

    assert_eq!(handback, [(5, quiet, quiet, quiet), (STYLE_GAMECUBE, quiet, quiet, quiet)],
        "shortcut readers must respect inherited shoulder (trace) and direction (menu)");

    let (mut mode, _) = board(true);
    let (mut detector, mut was) = (Detector::new(), 0);
    let binds = ChordSet {
        shortcuts: MenuShortcuts::new(Chord(bits(&[R, DPAD_LEFT])), Chord(bits(&[R, DPAD_LEFT, PLUS]))),
        ..factory
    };
    assert_eq!(poll(&mut mode, &mut detector, &binds, 5, raw::R, &mut was, 0), quiet);
    let result = poll(&mut mode, &mut detector, &binds, 5, raw::R | raw::DPAD_LEFT | raw::PLUS, &mut was, 0);
    assert_ne!(result.1 & Request::OpenMenu.bit(), 0, "the explicit extra button keeps the configured shortcut eligible");
    assert!(result.3, "the native Plus shortcut entrance also recognizes the explicit binding");
}

#[test]
fn btt_live_gesture_menu_open_uses_the_detector_during_placement() {
    use crate::model::{adapter::{Adapter, Style}, chords::bit as raw, menu::{chord::Chord, input::Button}};

    let runtime = include_str!("../runtime/ui/input.rs");
    assert!(runtime.contains("let raw_open = allowed && !crate::runtime::features::btt::running();"));
    assert!(runtime.contains("adapter.poll(buttons, style, open || popup, raw_open, shortcuts)"));
    assert!(runtime.contains("chord_open && allowed && !open"));

    let configured = [Chord(bits(&[R, DPAD_UP])), Chord::NONE];
    let mut adapter = Adapter::new();
    assert!(adapter.poll(raw::R | raw::DPAD_UP, Style::Pro, false, true, configured).open,
        "the raw adapter can open that shortcut outside placement");

    let mut adapter = Adapter::new();
    assert!(!adapter.poll(raw::R | raw::DPAD_UP, Style::Pro, false, false, configured).open);
    adapter.poll(0, Style::Pro, true, false, configured);
    let step = adapter.poll(raw::DPAD_UP, Style::Pro, true, false, configured);
    assert!(step.presses().any(|button| button == Button::Up),
        "the already-open menu continues to own navigation while Placing");
}

#[test]
fn btt_snap_ready_preserves_physical_pro_and_gamecube_pad() {
    use chords::{bit as raw, STYLE_GAMECUBE};
    for (style, shoulder) in [(5, raw::L), (STYLE_GAMECUBE, raw::REAL_DIGITAL_R)] {
        let mut sim = ready_with_three();
        let physical = shoulder | raw::PLUS | raw::DPAD_UP;
        let sample = chords::Sample::of(style, physical, raw::DPAD_UP);
        assert_ne!(sample.held & bit(PLUS), 0);
        sim.btt.set_path_pad_style(sample.gamecube);
        let expected = Pad {
            stick: [0.75, -0.5],
            held: sample.held,
            pressed: sample.pressed,
            save: false,
            load: false,
        };

        assert_eq!(sim.btt.phase(), Phase::Ready);
        let got = sim.btt.placement_buttons(expected, u16::MAX);
        assert_eq!(
            (got.stick.map(f32::to_bits), got.held, got.pressed, got.save, got.load),
            (expected.stick.map(f32::to_bits), expected.held, expected.pressed, expected.save, expected.load),
            "a placement-only shoulder filter cannot fabricate Ready inputs for style {style}",
        );
    }
}

fn snap_ready_poll(
    mode: &mut Btt, style: u32, physical: u32, previous: u32,
    movement: [f32; 2], attack: [f32; 2], owned: bool,
) {
    let sample = chords::Sample::of(style, physical, physical & !previous);
    mode.set_path_pad_style(sample.gamecube);
    // Same producer order as the live poll. A lost outer owner calls interrupt_input
    // and returns before this pipeline; Ready's attack stick is sampled separately.
    let pad = Pad { stick: movement, held: sample.held, pressed: sample.pressed, ..Pad::default() };
    let pad = mode.placement_buttons(pad, if owned { u16::MAX } else { 0 });
    let pad = mode.path_input(pad, &mut |_, _| panic!("Ready does not submit a path"));
    assert!(!mode.feed_snap_cursor(
        pad, attack, false,
        |_, _, _| panic!("Ready does not check a pen step"),
        |_, _| panic!("Ready does not project a placement cursor"),
    ));
}

#[test]
fn btt_snap_ready_handback_does_not_synthesize_left_stick_neutral() {
    use chords::{bit as raw, STYLE_GAMECUBE};
    for (style, shoulder) in [(5, raw::L), (STYLE_GAMECUBE, raw::REAL_DIGITAL_R)] {
        for (movement, attack) in [([0.75, 0.], [0.; 2]), ([0.75, 0.], [0., -0.75])] {
            let mut sim = ready_with_three();
            sim.btt.interrupt_input();
            snap_ready_poll(&mut sim.btt, style, shoulder, shoulder, movement, attack, true);
            assert_eq!((sim.btt.phase(), sim.btt.frames), (Phase::Ready, 0));
            snap_ready_poll(&mut sim.btt, style, 0, shoulder, movement, attack, false);
            assert_eq!(
                (sim.btt.phase(), sim.btt.frames), (Phase::Ready, 0),
                "releasing the real shoulder does not make either held stick fresh on style {style}",
            );
            snap_ready_poll(&mut sim.btt, style, 0, 0, [0.; 2], [0.; 2], false);
            assert_eq!((sim.btt.phase(), sim.btt.frames), (Phase::Ready, 0));
            snap_ready_poll(&mut sim.btt, style, 0, 0, movement, [0.; 2], false);
            assert_eq!(sim.btt.phase(), Phase::Running, "a distinct left tilt after true neutral starts the race");
        }
    }
}

#[test]
fn btt_snap_ready_owned_shoulder_does_not_erase_held_plus() {
    use chords::{bit as raw, STYLE_GAMECUBE};
    for (style, shoulder) in [(5, raw::L), (STYLE_GAMECUBE, raw::REAL_DIGITAL_R)] {
        let mut sim = ready_with_three();
        sim.btt.interrupt_input();
        let chord = shoulder | raw::PLUS;
        let movement = [0.75, 0.];
        let attack = [0., -0.75];
        snap_ready_poll(&mut sim.btt, style, chord, chord, [0.; 2], [0.; 2], true);
        snap_ready_poll(&mut sim.btt, style, chord, chord, movement, attack, true);
        assert_eq!(
            (sim.btt.phase(), sim.btt.frames), (Phase::Ready, 0),
            "while physical Plus is held a fresh right-stick tilt cannot start Ready on style {style}",
        );
        snap_ready_poll(&mut sim.btt, style, raw::PLUS, chord, movement, attack, false);
        assert_eq!((sim.btt.phase(), sim.btt.frames), (Phase::Ready, 0));
        snap_ready_poll(&mut sim.btt, style, 0, raw::PLUS, movement, attack, false);
        assert_eq!((sim.btt.phase(), sim.btt.frames), (Phase::Ready, 0));
        snap_ready_poll(&mut sim.btt, style, 0, 0, [0.; 2], [0.; 2], false);
        assert_eq!((sim.btt.phase(), sim.btt.frames), (Phase::Ready, 0));
        snap_ready_poll(&mut sim.btt, style, 0, 0, [0.; 2], attack, false);
        assert_eq!(sim.btt.phase(), Phase::Running, "a distinct right tilt after true neutral starts the race");
    }
}

#[test]
fn an_owned_snap_chord_never_releases_an_undo_or_options_tap() {
    use crate::model::chords::logical::{L, R, ZR};
    let mut sim = Sim::placing();
    sim.tap(&[A]);
    sim.place_at(16., 15.);
    let original = sim.btt.layout().to_vec();
    let poll = |btt: &mut Btt, held, pressed, owned| {
        let p = btt.placement_buttons(Pad { held, pressed, ..Pad::default() }, if owned { u16::MAX } else { 0 });
        let p = btt.path_input(p, &mut |_, _| unreachable!());
        btt.feed_cursor(p, [0.0; 2], |_, _, to| to);
    };
    poll(&mut sim.btt, bit(B), bit(B), false);
    let reset = bit(L) | bit(R) | bit(A);
    poll(&mut sim.btt, bit(B) | reset, reset, true);
    assert_eq!(sim.btt.layout(), original.as_slice(), "held B is not a release");
    poll(&mut sim.btt, 0, 0, false);
    assert_eq!(sim.btt.layout(), original.as_slice(), "a chord cancelled the clean tap");
    sim.btt.set_path_pad_style(true);
    poll(&mut sim.btt, bit(ZR), bit(ZR), false);
    poll(&mut sim.btt, bit(ZR) | reset, reset, true);
    assert!(sim.btt.path_panel().is_none(), "R is still held");
    poll(&mut sim.btt, 0, 0, false);
    assert!(sim.btt.path_panel().is_none(), "the chord cancelled the options tap");
}

struct SnapPad {
    style: u32,
    was: u32,
    detector: chords::Detector,
    binds: chords::ChordSet,
    surfaces: crate::model::tech::surface::Surfaces,
    projected: usize,
    available: bool,
}

impl SnapPad {
    fn new(style: u32) -> Self {
        use crate::model::tech::{surface::{Line, Surfaces}, Vec2};
        let mut surfaces = Surfaces::EMPTY;
        assert!(surfaces.push(Line {
            id: 11,
            ends: [Vec2 { x: -32., y: SNAP_TEST_Y }, Vec2 { x: 32., y: SNAP_TEST_Y }],
            normal: Vec2 { x: 0., y: 1. },
            floor: true,
            wall: false,
            passable: true,
        }));
        Self { style, was: 0, detector: chords::Detector::new(), binds: chords::ChordSet::factory(),
            surfaces, projected: 0, available: true }
    }

    fn poll(&mut self, btt: &mut Btt, raw: u32, stick: [f32; 2], provisional: bool) {
        use crate::model::tech::{picker::Spot, Vec2};
        let sample = chords::Sample::of(self.style, raw, raw & !self.was);
        self.was = raw;
        btt.set_path_pad_style(sample.gamecube);
        self.detector.poll_owned(&self.binds, sample, false, false);
        let (save, load) = self.detector.take_placing();
        let pad = Pad { stick, held: sample.held, pressed: sample.pressed, save, load };
        let pad = btt.path_input(pad, &mut |_, _| panic!("snap must not submit a path"));
        let surfaces = &self.surfaces;
        let projected = &mut self.projected;
        assert!(btt.feed_snap_cursor(pad, [0.0; 2], provisional, |_, _, _| None, |from, motion| {
            *projected += 1;
            if !self.available { return None; }
            let free = [from[0] + motion[0], from[1] + motion[1]];
            let point = Spot::nearest(surfaces, Vec2 { x: free[0], y: free[1] }, None)?.point();
            Some((free, Some([point.x, point.y])))
        }));
    }

    fn settle(btt: &mut Btt) {
        if !btt.resolve_snap_cursor(|_, to| {
            assert_eq!(to[1].to_bits(), SNAP_TEST_Y.to_bits());
            true
        }) && btt.cursor_move_pending() {
            btt.resolve_cursor_move(Some, |_, to| Some((to, None)));
        }
    }
}

#[test]
fn btt_snap_pro_neutral_hold_release_a_and_free_motion_use_exact_world_points() {
    use chords::bit as raw;
    let mut sim = Sim::placing();
    let mut pad = SnapPad::new(5);
    assert_eq!(witness_open_cursor(&mut sim.btt), [0., 15.]);

    pad.poll(&mut sim.btt, raw::L, [0.; 2], false);
    SnapPad::settle(&mut sim.btt);
    assert_eq!(painted_cursor(&sim.btt), Some([0., SNAP_TEST_Y]), "neutral Pro L immediately selects the surface");
    pad.poll(&mut sim.btt, raw::L, [0.5, 0.], false);
    SnapPad::settle(&mut sim.btt);
    assert_eq!(painted_cursor(&sim.btt), Some([1., SNAP_TEST_Y]));
    pad.poll(&mut sim.btt, 0, [0.; 2], false);
    SnapPad::settle(&mut sim.btt);
    assert_eq!(painted_cursor(&sim.btt), Some([1., SNAP_TEST_Y]), "release keeps the surface point");
    pad.poll(&mut sim.btt, raw::A, [0.; 2], false);
    sim.btt.check_placements(|at| {
        assert_eq!(at.map(f32::to_bits), [1., SNAP_TEST_Y].map(f32::to_bits));
        PointCheck::Legal
    });
    assert_eq!(sim.btt.layout(), &[[1., SNAP_TEST_Y]]);

    pad.poll(&mut sim.btt, 0, [0., 0.5], false);
    SnapPad::settle(&mut sim.btt);
    assert_eq!(painted_cursor(&sim.btt), Some([1., SNAP_TEST_Y + 1.]), "free motion starts at the released point");
}

#[test]
fn snap_free_aim_can_cross_rejected_projection_to_reach_the_next_face() {
    use crate::model::tech::{surface::{Line, Surfaces}, Vec2};
    let mut surfaces = Surfaces::EMPTY;
    let v = |x, y| Vec2 { x, y };
    for (id, ends, normal) in [
        (1, [v(0., 11.), v(2., 15.)], v(-2., 1.)),
        (2, [v(-10., 10.), v(-10., 20.)], v(1., 0.)),
    ] {
        assert!(surfaces.push(Line { id, ends, normal, floor: id == 1, wall: id == 2, passable: false }));
    }
    let mut sim = Sim::placing();
    witness_open_cursor(&mut sim.btt);
    let range = [-20., 0., 25., 0.];
    for i in 0..7 {
        let p = Pad { held: bit(L), stick: [-0.5, 0.], ..Pad::default() };
        let mut free_input = None;
        sim.btt.feed_snap_cursor(p, [0.0; 2], false, |_, _, _| unreachable!(), |aim, motion| {
            free_input = Some(aim);
            Some(crate::model::btt_terrain::snap_surface(&surfaces, aim, motion, range))
        });
        assert_eq!(free_input, Some([-(i as f32), 15.]), "free aim must advance even while the nearest projection is outside the camera");
        sim.btt.resolve_snap_cursor(|_, _| true);
    }
    assert_eq!(painted_cursor(&sim.btt), Some([-10., 15.]));
}

#[test]
fn btt_snap_gamecube_right_trigger_tap_opens_target_options() {
    use chords::{bit as raw, STYLE_GAMECUBE};
    let mut sim = Sim::placing();
    sim.tap(&[A]);
    witness_open_cursor(&mut sim.btt);
    let mut pad = SnapPad::new(STYLE_GAMECUBE);
    pad.poll(&mut sim.btt, raw::REAL_DIGITAL_R, [0.; 2], false);
    assert_eq!(pad.projected, 0);
    assert!(sim.text().contains("R + stick snap"));
    pad.poll(&mut sim.btt, 0, [0.; 2], false);
    assert_eq!(sim.btt.path_panel().map(|panel| panel.slot), Some(0));
    assert_eq!(painted_cursor(&sim.btt), Some([0., 15.]));
}

#[test]
fn btt_snap_gamecube_right_trigger_analog_or_dpad_cancels_target_options() {
    use chords::{bit as raw, STYLE_GAMECUBE};
    for (extra, stick, x) in [(0, [0.5, 0.], 1.), (raw::DPAD_LEFT, [0.; 2], -1.)] {
        let mut sim = Sim::placing();
        sim.tap(&[A]);
        witness_open_cursor(&mut sim.btt);
        let mut pad = SnapPad::new(STYLE_GAMECUBE);
        pad.poll(&mut sim.btt, raw::R, [0.; 2], false);
        pad.poll(&mut sim.btt, raw::R | extra, stick, false);
        SnapPad::settle(&mut sim.btt);
        assert_eq!(painted_cursor(&sim.btt), Some([x, SNAP_TEST_Y]), "either control must engage snap");
        pad.poll(&mut sim.btt, raw::R, [0.; 2], false);
        SnapPad::settle(&mut sim.btt);
        assert_eq!(painted_cursor(&sim.btt), Some([x, SNAP_TEST_Y]), "neutral hold remains on the face");
        pad.poll(&mut sim.btt, 0, [0.; 2], false);
        assert!(sim.btt.path_panel().is_none(), "movement owns the previous shoulder tap");
        assert_eq!(painted_cursor(&sim.btt), Some([x, SNAP_TEST_Y]));
    }
}

#[test]
fn btt_snap_gamecube_trigger_arms_during_dpad_repeat_idle() {
    use chords::{bit as raw, STYLE_GAMECUBE};
    let mut sim = Sim::placing();
    sim.tap(&[A]);
    witness_open_cursor(&mut sim.btt);
    let mut pad = SnapPad::new(STYLE_GAMECUBE);
    pad.poll(&mut sim.btt, raw::DPAD_LEFT, [0.; 2], false);
    SnapPad::settle(&mut sim.btt);
    assert_eq!(painted_cursor(&sim.btt), Some([-1., 15.]));
    pad.poll(&mut sim.btt, raw::DPAD_LEFT | raw::R, [0.; 2], false);
    SnapPad::settle(&mut sim.btt);
    assert_eq!(painted_cursor(&sim.btt), Some([-1., SNAP_TEST_Y]));
    pad.poll(&mut sim.btt, 0, [0.; 2], false);
    assert!(sim.btt.path_panel().is_none());
}

#[test]
fn btt_snap_busy_or_cold_projection_never_substitutes_free_motion_or_a() {
    use chords::bit as raw;
    let mut sim = Sim::placing();
    witness_open_cursor(&mut sim.btt);
    let mut pad = SnapPad::new(5);
    pad.available = false;
    pad.poll(&mut sim.btt, raw::L | raw::A, [0.5, 0.], false);
    SnapPad::settle(&mut sim.btt);
    assert_eq!(painted_cursor(&sim.btt), Some([0., 15.]));
    assert!(!sim.btt.placement_pending());
    assert!(sim.text().contains(UNVERIFIED_POSITION));

    pad.available = true;
    pad.poll(&mut sim.btt, raw::L, [0.5, 0.], false);
    SnapPad::settle(&mut sim.btt);
    assert_eq!(painted_cursor(&sim.btt), Some([1., SNAP_TEST_Y]));

    pad.available = false;
    pad.poll(&mut sim.btt, raw::L | raw::A, [1., 1.], false);
    sim.btt.check_placements(|at| {
        assert_eq!(at.map(f32::to_bits), [1., SNAP_TEST_Y].map(f32::to_bits));
        PointCheck::Legal
    });
    SnapPad::settle(&mut sim.btt);
    assert_eq!(painted_cursor(&sim.btt), Some([1., SNAP_TEST_Y]));
    assert_eq!(sim.btt.layout(), &[[1., SNAP_TEST_Y]]);
}

#[test]
fn btt_snap_gamecube_a_can_engage_snap_without_a_direction() {
    use chords::{bit as raw, STYLE_GAMECUBE};
    let mut sim = Sim::placing();
    witness_open_cursor(&mut sim.btt);
    let mut pad = SnapPad::new(STYLE_GAMECUBE);
    pad.poll(&mut sim.btt, raw::R, [0.; 2], false);
    pad.poll(&mut sim.btt, raw::R | raw::A, [0.; 2], false);
    let scope = sim.btt.placement_scope();
    let mut checked_origins = Vec::new();
    sim.btt.check_placements_with(scope, |at, origin| {
        assert_eq!(at.map(f32::to_bits), [0., SNAP_TEST_Y].map(f32::to_bits));
        checked_origins.push(origin);
        if origin.is_some() { PointCheck::InsideSolid } else { PointCheck::Legal }
    });
    assert_eq!(checked_origins, [Some([0., 15.]), None], "A certifies its pending snap before the cursor moves");
    SnapPad::settle(&mut sim.btt);
    assert_eq!(sim.btt.layout(), &[[0., SNAP_TEST_Y]]);
}

#[test]
fn btt_snap_pro_configured_save_and_load_own_their_polls() {
    use chords::bit as raw;
    use crate::model::menu::chord::Chord;
    let mut sim = Sim::placing();
    sim.tap(&[A]);
    witness_open_cursor(&mut sim.btt);
    sim.btt.adopt(five_of(&[hot("snap-load.json", "Load witness", &[[20., 18.]])]), SaveReceipt::Listed);
    let mut pad = SnapPad::new(5);
    pad.binds.save_state = Chord(bits(&[L, DPAD_DOWN]));
    pad.binds.load_state = Chord(bits(&[L, DPAD_UP]));

    pad.poll(&mut sim.btt, raw::L | raw::DPAD_DOWN, [0.; 2], false);
    assert_eq!(pad.projected, 0, "Save's D-pad direction cannot become snap movement");
    assert!(matches!(sim.btt.take_ask(), Some(Ask::Save(10, 1, at, ..)) if at[0] == [0., 15.]));
    pad.poll(&mut sim.btt, 0, [0.; 2], false);
    pad.poll(&mut sim.btt, raw::L | raw::DPAD_UP, [0.; 2], false);
    assert_eq!(pad.projected, 0, "Load's D-pad direction cannot become snap movement");
    assert!(sim.btt.pending_hot().is_some());
    sim.btt.commit_hot_load();
    assert_eq!(sim.btt.layout(), &[[20., 18.]]);
}

#[test]
fn btt_snap_one_frame_holds_the_candidate_until_the_real_placement_check() {
    use chords::bit as raw;
    let mut sim = Sim::placing();
    witness_open_cursor(&mut sim.btt);
    let mut pad = SnapPad::new(5);
    pad.poll(&mut sim.btt, raw::L, [0.5, 0.], true);
    assert_eq!(painted_cursor(&sim.btt), Some([1., SNAP_TEST_Y]));
    pad.poll(&mut sim.btt, raw::L | raw::A, [0.; 2], true);
    assert!(sim.btt.placement_pending());
    assert!(sim.btt.layout().is_empty());
    sim.btt.check_placements(|at| {
        assert_eq!(at.map(f32::to_bits), [1., SNAP_TEST_Y].map(f32::to_bits));
        PointCheck::Legal
    });
    SnapPad::settle(&mut sim.btt);
    assert_eq!(sim.btt.layout(), &[[1., SNAP_TEST_Y]]);
}

#[test]
fn btt_snap_epoch_retires_pending_projection_and_placement_authority() {
    use chords::bit as raw;
    let mut sim = Sim::placing();
    witness_open_cursor(&mut sim.btt);
    let mut pad = SnapPad::new(5);
    let session = sim.btt.snap_session();
    pad.poll(&mut sim.btt, raw::L | raw::A, [0.5, 0.], true);
    assert!(sim.btt.placement_pending());

    sim.btt.cursor_epoch(19);
    assert_ne!(sim.btt.snap_session(), session);
    assert!(!sim.btt.resolve_snap_cursor(|_, _| panic!("old projection has no authority in the new epoch")));
    let scope = sim.btt.placement_scope();
    sim.btt.check_placements_with(scope, |at, from| {
        assert_eq!(at, [1., SNAP_TEST_Y], "the old A is still bound to its original point");
        assert_eq!(from, None, "old A must obtain an independent witness in the new epoch");
        PointCheck::Unread
    });
    assert!(sim.btt.layout().is_empty());
}

#[test]
fn a_before_the_first_running_cursor_proof_reports_refusal_and_is_not_replayed() {
    let mut s = Sim::placing();
    assert_eq!(painted_cursor(&s.btt), None);
    let press = Pad { pressed: bit(A), held: bit(A), ..Pad::default() };
    s.btt.feed_cursor_with(press, [0.0; 2], false, |_, _, _| None);
    assert_eq!(s.text(), "Cannot verify this position · target not placed");
    assert!(!s.btt.placement_pending());

    let point = witness_open_cursor(&mut s.btt);
    s.btt.feed_cursor_with(Pad { held: bit(A), ..Pad::default() }, [0.0; 2], false, |_, _, _| None);
    s.btt.check_placements(|_| panic!("the refused A must not survive certification"));
    assert!(s.btt.layout().is_empty());
    assert!(s.btt.take_ask().is_none());

    s.btt.feed_cursor_with(Pad::default(), [0.0; 2], false, |_, _, _| None);
    s.btt.feed_cursor_with(press, [0.0; 2], false, |_, _, _| None);
    s.btt.check_placements(|at| {
        assert_eq!(at, point);
        PointCheck::Legal
    });
    assert_eq!(s.btt.layout(), &[point]);
}

#[test]
fn warm_main_does_not_draw_a_cursor_inside_the_disconnected_solid() {
    let mut s = Sim::placing();
    assert_eq!(painted_cursor(&s.btt), None, "no running cursor drawn before the first pass");
    let start = witness_open_cursor(&mut s.btt);
    let wall = ISLAND_LEFT[0][0];
    let contact = [wall, start[1]];
    let candidate = [start[0] + 2., start[1]];
    assert_eq!(crate::model::btt_terrain::mapped(&CURSOR_MAIN, start, candidate), motion::SegmentCheck::Clear);
    assert!(candidate[0] > wall && candidate[1] > 8. && candidate[1] < 32.);

    s.btt.feed_cursor_with(Pad { stick: [1., 0.], ..Pad::default() }, [0.0; 2], false, main_cursor);
    assert_eq!(painted_cursor(&s.btt), Some(start), "HUD between poll and pass");
    s.btt.resolve_cursor_move(|_| panic!("the open origin was already proved"), |from, to| {
        assert_eq!([from, to], [start, candidate]);
        Some((contact, Some(ISLAND_LEFT)))
    });
    assert_eq!(painted_cursor(&s.btt), Some(contact), "HUD after the native hit");

    let mut previous = contact;
    for _ in 0..3 {
        let expected = [wall, previous[1] + 1.];
        s.btt.feed_cursor_with(Pad { stick: [1., 0.5], ..Pad::default() }, [0.0; 2], false, main_cursor);
        assert_eq!(painted_cursor(&s.btt), Some(previous), "HUD before each diagonal pass");
        s.btt.resolve_cursor_move(|_| panic!("the contact was already proved"), |from, to| {
            assert_eq!([from, to], [previous, expected], "the discovered wall redirects input before the cast");
            Some((to, None))
        });
        assert_eq!(painted_cursor(&s.btt), Some(expected), "HUD after each diagonal pass");
        previous = expected;
    }
}

#[test]
fn one_frame_crosshair_rolls_back_an_unknown_disconnected_hit_on_the_step() {
    let mut s = Sim::placing();
    let start = witness_open_cursor(&mut s.btt);
    let wall = ISLAND_LEFT[0][0];
    let contact = [wall, start[1]];
    let press_a = Pad { pressed: bit(A), held: bit(A), ..Pad::default() };

    let shove = Pad { stick: [1., 0.], ..Pad::default() };
    s.btt.feed_cursor_with(shove, [0.0; 2], true, main_cursor);
    assert_eq!(painted_cursor(&s.btt), Some([start[0] + 2., start[1]]));
    s.btt.feed_cursor_with(shove, [0.0; 2], true, main_cursor);
    let provisional = [start[0] + 4., start[1]];
    assert_eq!(painted_cursor(&s.btt), Some(provisional), "held input stays responsive without a pass");
    s.btt.feed_cursor_with(press_a, [0.0; 2], true, main_cursor);
    assert!(s.btt.placement_pending());
    assert!(s.btt.layout().is_empty(), "A cannot accept a provisional point while paused");

    s.btt.resolve_cursor_move(|_| panic!("the open origin was already proved"), |from, to| {
        assert_eq!([from, to], [start, provisional]);
        Some((contact, Some(ISLAND_LEFT)))
    });
    assert_eq!(painted_cursor(&s.btt), Some(contact));
    s.btt.check_placements(|at| {
        assert_eq!(at, provisional, "the A request retains the input-time point");
        PointCheck::InsideSolid
    });
    assert!(s.btt.layout().is_empty());
    assert!(s.text().contains("Inside stage"));

    s.btt.feed_cursor_with(Pad { stick: [1., 0.5], ..Pad::default() }, [0.0; 2], true, main_cursor);
    assert_eq!(painted_cursor(&s.btt), Some([wall, start[1] + 1.]),
        "the paused crosshair can slide but cannot cross a known line");
}

#[test]
fn one_frame_crosshair_respects_the_warm_main_without_a_fighter_pass() {
    let mut s = Sim::placing();
    s.btt.cursor[0] = 10.;
    let start = witness_open_cursor(&mut s.btt);
    for rise in [1., 2., 3.] {
        s.btt.feed_cursor_with(Pad { stick: [1., 0.5], ..Pad::default() }, [0.0; 2], true, main_cursor);
        assert_eq!(painted_cursor(&s.btt), Some([12., start[1] + rise]));
    }
}

#[test]
fn local_waiting_room_warms_the_outline_only_on_its_admitted_placement_pass() {
    use crate::model::scene::Facts;

    let room = Facts { lobby_active: true, waiting_room: true, ..Facts::default() };
    assert!(warm_placement_outline(room, true, true));
    assert!(!warm_placement_outline(room, false, true));
    assert!(!warm_placement_outline(room, true, false));
    assert!(!warm_placement_outline(Facts { waiting_room: false, ..room }, true, true));
    assert!(!warm_placement_outline(Facts { lobby_active: false, ..room }, true, true));
    assert!(!warm_placement_outline(Facts { busy: true, ..room }, true, true));
    let training = Facts { native_training: true, ..Facts::default() };
    assert!(warm_placement_outline(training, true, true));

    let mut s = Sim::placing();
    let open = witness_open_cursor(&mut s.btt);
    let air = [open[0] - 2., open[1]];
    s.btt.feed_cursor_with(Pad { stick: [-1., 0.], ..Pad::default() }, [0.0; 2], false, |_, _, _| None);
    assert_eq!(painted_cursor(&s.btt), Some(open));
    s.btt.resolve_cursor_move(|_| panic!("the initial open position should remain authoritative"), |from, to| {
        assert_eq!([from, to], [open, air]);
        Some((to, None))
    });
    assert_eq!(painted_cursor(&s.btt), Some(air));
    s.btt.feed_cursor_with(Pad { held: bit(A), pressed: bit(A), ..Pad::default() }, [0.0; 2], false, |_, _, _| None);
    assert!(s.btt.layout().is_empty());
    s.btt.check_placements(|at| {
        assert_eq!(at, air);
        PointCheck::Legal
    });
    assert_eq!(s.btt.layout(), &[air]);
}


const FOUR_BOX_BLAST: [[f32; 2]; 2] = [[-10., -10.], [10., 10.]];

fn four_box_placement(at: [f32; 2], from: Option<[f32; 2]>) -> PointCheck {
    use crate::model::btt_terrain::{four_boxes, placement};
    placement(FOUR_BOX_BLAST, at, from, motion::SegmentCheck::Pending, four_boxes)
}

fn four_box_editor() -> Btt {
    let mut btt = Sim::placing().btt;
    btt.sense(Some(FOUR_BOX_BLAST), 0.);
    btt.cursor_epoch(7);
    btt.cursor = [1., 1.];
    btt
}

fn four_box_move(btt: &mut Btt, stick: [f32; 2]) {
    use crate::model::btt_terrain::{cursor_trace_step, four_boxes};
    btt.feed_cursor_with(Pad { stick, ..Pad::default() }, [0.0; 2], false, |_, _, _| None);
    btt.resolve_cursor_move(|_| panic!("the diagonal begins at the certified point"), |from, to| {
        cursor_trace_step(FOUR_BOX_BLAST, from, to, &mut four_boxes)
    });
}

fn four_box_press_a_and_save(btt: &mut Btt, paused: bool, stick: [f32; 2]) {
    btt.feed_cursor_with(Pad { held: bit(A), pressed: bit(A), stick, ..Pad::default() },
        [0.0; 2], paused, |_, _, _| None);
    assert!(btt.placement_pending());
    assert!(btt.layout().is_empty(), "A only queues before the live placement check");
    btt.feed_cursor_with(Pad { save: true, ..Pad::default() }, [0.0; 2], paused, |_, _, _| None);
}

fn four_box_queue_center() -> Btt {
    let mut btt = four_box_editor();
    assert_eq!(witness_open_cursor(&mut btt), [1., 1.]);
    four_box_move(&mut btt, [-0.5, -0.5]);
    assert_eq!(painted_cursor(&btt), Some([0., 0.]));
    four_box_press_a_and_save(&mut btt, false, [0., 0.]);
    btt
}

#[test]
fn four_box_chain_certifies_the_reached_point_at_a() {
    assert_eq!(four_box_placement([0., 0.], None), PointCheck::InsideSolid, "all four axial probes are blocked");
    let mut btt = four_box_queue_center();
    let scope = btt.placement_scope();
    btt.check_placements_with(scope, |point, from| {
        assert_eq!(point, [0., 0.]);
        assert_eq!(from, Some(point), "the exact reached point owns the fighter-pass proof");
        four_box_placement(point, from)
    });
    assert_eq!(btt.layout(), &[[0., 0.]]);
}

#[test]
fn four_box_held_save_omits_the_unsettled_point_then_saves_after_step() {
    let mut btt = four_box_editor();
    assert_eq!(witness_open_cursor(&mut btt), [1., 1.]);
    four_box_press_a_and_save(&mut btt, true, [-0.5, -0.5]);
    assert_eq!(painted_cursor(&btt), Some([0., 0.]));

    let mut held = btt.take_ask().unwrap();
    assert!(held.save_needs_check());
    assert_eq!(held.check_save(|point| {
        assert_eq!(point, [0., 0.]);
        four_box_placement(point, None)
    }), 1, "held Save omits the unsettled point when the axial witness cannot reach it");
    assert!(matches!(held, Ask::Discard));

    let scope = btt.placement_scope();
    btt.check_placements_with(scope, |point, from| {
        assert_eq!((point, from), ([0., 0.], Some([1., 1.])));
        four_box_placement(point, from)
    });
    four_box_move(&mut btt, [0., 0.]);
    assert_eq!(painted_cursor(&btt), Some([0., 0.]));
    assert_eq!(btt.layout(), &[[0., 0.]]);

    btt.feed_cursor_with(Pad { save: true, ..Pad::default() }, [0.0; 2], false, |_, _, _| None);
    let mut retry = btt.take_ask().unwrap();
    assert!(!retry.save_needs_check());
    assert_eq!(retry.check_save(|_| panic!("the next Save owns a confirmed target")), 0);
    assert!(matches!(retry, Ask::Save(_, 1, points, ..) if points[0] == [0., 0.]));
}

#[test]
fn four_box_same_point_without_a_chain_is_refused() {
    let mut btt = four_box_editor();
    btt.cursor = [0., 0.];
    four_box_press_a_and_save(&mut btt, true, [0., 0.]);
    let scope = btt.placement_scope();
    let check = |at, from| {
        assert_eq!(at, [0., 0.]);
        assert_eq!(from, None);
        four_box_placement(at, from)
    };
    let mut save = btt.take_ask().unwrap();
    assert_eq!(save.check_save(|point| check(point, None)), 1);
    assert!(matches!(save, Ask::Discard));
    btt.check_placements_with(scope, check);
    assert!(btt.layout().is_empty());
}

#[test]
fn later_proof_cannot_authorize_an_earlier_unbound_a() {
    let mut s = Sim::placing();
    let press = Pad { held: bit(A), pressed: bit(A), ..Pad::default() };
    let first = s.btt.cursor().unwrap();
    s.btt.feed_cursor_with(press, [0.0; 2], true, |_, _, _| None);
    assert!(s.btt.placement_pending());

    let later = [first[0] + 40.0, first[1]];
    s.btt.resolve_cursor_move(|_| Some(later), |_, _| panic!("no stick travel"));
    s.btt.feed_cursor_with(Pad::default(), [0.0; 2], false, |_, _, _| None);
    assert_eq!(painted_cursor(&s.btt), Some(later));
    s.btt.feed_cursor_with(press, [0.0; 2], false, |_, _, _| None);

    let scope = s.btt.placement_scope();
    let check = |point, from| {
        if point == first {
            assert_eq!(from, None, "unproved A cannot inherit a later certificate");
            PointCheck::Unread
        } else {
            assert_eq!((point, from), (later, Some(later)));
            PointCheck::Legal
        }
    };
    s.btt.check_placements_with(scope, check);
    assert_eq!(s.btt.layout(), &[later]);
}

#[test]
fn four_box_a_requires_a_new_cast_even_one_float_step_from_the_cursor_proof() {
    use crate::model::btt_terrain::{four_boxes, placement};
    let mut btt = four_box_queue_center();
    let scope = btt.placement_scope();
    btt.check_placements_with(scope, four_box_placement);
    let proof = btt.layout()[0];
    assert_eq!(proof, [0., 0.]);
    // This starts within the precision of ordinary pad motion, but is not the exact point.
    let near = [f32::EPSILON, 0.];
    let mut casts = 0;
    let outcome = placement(FOUR_BOX_BLAST, near, Some(proof), motion::SegmentCheck::Pending, |from, to| {
        assert!([from, to] == [proof, near] || [from, to] == [near, proof]);
        casts += 1;
        four_boxes(from, to)
    });
    assert_eq!(outcome, PointCheck::Legal);
    assert!(casts > 0, "coordinate proximity is not a placement certificate");
}

#[test]
fn four_box_new_outline_epoch_requires_fresh_proof_for_queued_a() {
    let mut btt = four_box_queue_center();
    btt.cursor_epoch(8);
    let scope = btt.placement_scope();
    btt.check_placements_with(scope, |point, from| {
        assert_eq!(point, [0., 0.]);
        assert_eq!(from, None, "the old outline's proof cannot cross an epoch");
        four_box_placement(point, from)
    });
    assert!(btt.layout().is_empty());
}

#[test]
fn precision_lifecycle_distinguishes_fresh_start_and_retry() {
    let mut s = Sim::placing();
    assert_eq!(s.btt.attempt_change(), None);
    s.btt.at[0] = [10.0, 20.0];
    s.btt.n = 1;
    s.tap(&[PLUS]);
    assert_eq!(s.btt.attempt_change(), Some(AttemptChange::Fresh));
    s.btt.reset();
    assert_eq!(s.btt.attempt_change(), Some(AttemptChange::Fresh));
    s.btt.attempt_ready();
    s.btt.reset();
    assert_eq!(s.btt.attempt_change(), Some(AttemptChange::Retry));
    s.btt.attempt_ready();
    s.btt.close_menu(true, false);
    assert_eq!(s.btt.attempt_change(), Some(AttemptChange::Fresh));
    s.btt.close_menu(false, false);
    assert_eq!(s.btt.attempt_change(), None);
}

#[test]
fn requirement_hud_follows_the_adopted_course() {
    let mut sim = Sim::placing();
    sim.btt.n = 2;
    sim.tap(&[PLUS]);
    sim.btt.attempt_ready();
    sim.tap(&[A]);
    let mut course = CoursePrecision::default();
    course.toggle(CourseSelection {
        key: TraceKey { kind: 8, motion: 1, slot: 0, part: 0, line: 1, ordinal: 1 }, number: 7,
    });
    sim.btt.show_requirements(&course);
    assert!(sim.text().contains(" · #7"));
    course.options.any_hit = true;
    sim.btt.show_requirements(&course);
    assert!(sim.text().contains(" · Any hit"));
    assert!(!sim.text().contains("#7"));
    course.options.any_hit = false;
    sim.btt.show_requirements(&course);
    assert!(sim.text().contains(" · #7"));
}

#[test]
fn wrong_hit_feedback_only_tints_a_live_red_target() {
    let mut s = Sim::placing();
    s.btt.at[..3].copy_from_slice(&[[0.0, 10.0], [10.0, 10.0], [20.0, 10.0]]);
    s.btt.n = 3;
    s.btt.purple = 0b010;
    s.tap(&[PLUS]);
    s.btt.attempt_ready();
    s.tap(&[A]);
    s.btt.pass_indexed(true, |i, _| i == 0);
    s.btt.wrong_feedback(0b111, 0b111);
    let looks = s.btt.look();
    let count = looks.iter().flatten().filter(|(_, look)| look.wrong).count();
    assert_eq!(count, 1);
    assert!(looks.iter().flatten().any(|(at, look)| *at == [20.0, 10.0] && look.wrong));
    assert_eq!(s.text(), "Wrong hit");
    s.btt.reset();
    assert!(!s.btt.look().iter().flatten().any(|(_, look)| look.wrong));
}


/// An input-only queue retains exact coordinates and color until a real placement pass.
fn placement_certifies_each_held_target_in_order_without_snapping() {
    use crate::model::btt_terrain::PointCheck;
    let mut s = Sim::placing();
    s.btt.sense(Some(TEST_BLAST), 0.0);
    let points = [[-50.0, -8.0], [-30.0, 8.0], [-10.0, 24.0], [10.0, 15.0], [30.0, 8.0], [50.0, 8.0]];
    for (index, point) in points.into_iter().enumerate() {
        let pressed = bit(A) | if index == 3 { bit(X) } else { 0 };
        s.btt.cursor = point;
        s.btt.feed_cursor(Pad { pressed, held: pressed, ..Pad::default() }, [0.0; 2], |_, _, to| to);
        s.btt.feed_cursor(Pad::default(), [0.0; 2], |_, _, to| to);

    }
    assert!(s.btt.layout().is_empty());
    assert_eq!(count(&s.btt, EggPicture::Whole), 0);
    assert!(s.btt.placement_pending());

    // B wins over the newest pending point. Plus must wait for the live check.
    for bit in [bit(B), 0, bit(PLUS), 0] {
        s.btt.feed_cursor(Pad { pressed: bit, held: bit, ..Pad::default() }, [0.0; 2], |_, _, to| to);
    }
    assert_eq!(s.btt.phase(), Phase::Placing);
    let mut queried = Vec::new();
    s.btt.check_placements(|at| {
        queried.push(at);
        match queried.len() {
            1 => PointCheck::InsideSolid,
            2 | 3 | 5 => PointCheck::Legal,
            4 => PointCheck::Unread,
            _ => panic!("unexpected placement check"),
        }
    });
    assert_eq!(queried, points[..5]);
    assert_eq!(s.btt.layout(), [points[1], points[2], points[4]]);
    assert_eq!(s.btt.purple, 0b100);
    assert_eq!(s.btt.phase(), Phase::Ready);
    assert!(!s.btt.placement_pending());
    s.btt.check_placements(|_| panic!("settled target checked twice"));

    s.btt.apply(hot("saved", "Saved inside stage", &[[0.0, -8.0]]));
    s.btt.check_placements(|_| panic!("loaded courses must keep their positions"));
    assert_eq!(s.btt.layout(), &[[0.0, -8.0]]);
}

#[test]
fn an_illegal_placement_refuses_only_that_point_and_leaves_the_cursor_free() {
    use crate::model::btt_terrain::PointCheck;
    for (why, notice) in [
        (PointCheck::InsideSolid, "Inside stage"),
        (PointCheck::OutsideBlast, "Outside blast lines"),
        (PointCheck::Unread, "Cannot verify this position"),
    ] {
        let mut s = Sim::placing();
        s.place_at(-20.0, 15.0);
        let anchor = s.btt.layout()[0];
        s.btt.cursor = [20.0, 15.0];
        s.btt.feed_cursor(Pad { pressed: bit(A), held: bit(A), ..Pad::default() }, [0.0; 2], |_, _, to| to);
        s.btt.check_placements(|_| why);
        assert_eq!(s.btt.layout(), [anchor]);
        assert!(s.text().contains(notice), "{}", s.text());
        let pad = Pad { stick: [0.5, 0.0], ..Pad::default() };
        s.btt.feed_cursor(pad, [0.0; 2], |_, _, to| to);
        assert_eq!(s.btt.cursor(), Some([21.0, 15.0]));
    }
}

fn hit_at(at: [f32; 2]) -> Hit {
    Hit([at[0], at[1], 0.0], [at[0], at[1], 0.0], 3.0, 0.0)
}

/// Three targets, 20 apart, started: Ready.
fn ready_with_three() -> Sim {
    let mut s = Sim::placing();
    for x in [-20.0, 0.0, 20.0] {
        s.place_at(x, 15.0);
    }
    s.tap(&[PLUS]);
    s
}

/// One P1 pass: the clock ticks, `hits` against the targets, rule Any attack; the spots that broke.
fn pass(btt: &mut Btt, hits: &[Hit]) -> Vec<[f32; 2]> {
    let mut broke = vec![];
    btt.pass(true, |at| {
        let hit = hits.iter().any(|h| eggs::breaks(eggs::ANY, false, h, at));
        hit.then(|| broke.push(at));
        hit
    });
    broke
}

/// Three seconds of Done: the run is over and Ready is back.
fn countdown(btt: &mut Btt) {
    for _ in 0..180 {
        pass(btt, &[]);
    }
    assert_eq!(btt.phase(), Phase::Ready);
}

#[test]
fn one_swing_still_breaks_two_btt_targets() {
    let mut s = ready_with_three();
    s.tap(&[A]);
    let tilt = Hit([-20.,15.,0.], [0.,15.,0.], 1., 9.);
    assert_eq!(pass(&mut s.btt, &[tilt]), [[-20.,15.], [0.,15.]]);
    assert_eq!(s.btt.practice_fields().score, Some(2));
    assert_eq!(s.btt.phase(), Phase::Running);
}

/// A whole run of three targets in `frames` game frames: the first input, then the targets on the last three passes.
fn run_three(s: &mut Sim, frames: u32) {
    s.tap(&[A]);
    assert_eq!(s.btt.phase(), Phase::Running);
    for _ in 0..frames - 3 {
        pass(&mut s.btt, &[]);
    }
    for x in [-20.0, 0.0, 20.0] {
        assert_eq!(pass(&mut s.btt, &[hit_at([x, 15.0])]), [[x, 15.0]]);
    }
}

#[test]
fn selected_line_and_geometric_contact_are_both_required() {
    use crate::model::trace_hit::{TraceHit, TraceKey};
    let selected = TraceKey { kind: 1, motion: 3, slot: 0, part: 0, line: 8, ordinal: 0 };
    let mut hit = TraceHit { key: selected, object: 42, execution: 1, motion_frame: 0.0, pill: hit_at([0.0, 15.0]), rehit: 0, stopped: false };
    assert!(trace_contact(&[selected], &hit, eggs::ANY, false, [0.0, 15.0]).is_some());
    assert!(trace_contact(&[selected], &hit, eggs::ANY, false, [80.0, 15.0]).is_none());
    hit.key.line = 9;
    assert!(trace_contact(&[selected], &hit, eggs::ANY, false, [0.0, 15.0]).is_none());
}

fn btt_rows_and_help() {
    use crate::model::practice_games::Game;
    let at = |id: &str| ROWS.iter().position(|r| r.id == id).unwrap_or_else(|| panic!("row {id}"));
    // rc.15 practice menu (Q2 A): the Off / On row is the sub-screen's Start / Stop; the `btt` key stays in the file.
    let on = ROWS.iter().position(|r| matches!(r.control, Control::Start(Game::Btt))).expect("the Start row");
    let (place, layouts) = (at(ROW_PLACE), at(ROW_LAYOUTS));
    assert!(ROWS.iter().all(|r| r.id != ROW));
    // V2.7, rc.15: the Break the Targets sub-screen, after the Eggs-ercise rows, in V2.5's order.
    let g = usize::from(ROWS[on].group);
    assert_eq!((GROUPS[g].title, GROUPS[g].sub), ("Break the Targets", true));
    assert!(ROWS[place].group == ROWS[on].group && ROWS[layouts].group == ROWS[on].group);
    assert!(at(eggs::ROW_SPEED) < on && on < place && place < layouts);
    assert_eq!((ROWS[on].title, ROWS[place].title, ROWS[layouts].title), ("Start", "Place targets", "Saved layouts"));
    assert_eq!(
        ROWS[on].help_lines(),
        ("Closes the menu and starts Break the Targets on this stage.", "With no red targets placed here, the placing view opens first.")
    );
    assert_eq!(
        ROWS[place].help_lines(),
        ("Close the menu into the placing view, stage zoomed out.", "Stick moves, A places, X red / purple, B remove / undo, + starts")
    );
    assert_eq!(
        ROWS[layouts].help_lines(),
        ("This stage's saved layouts, the five used last first.", "Placing: ZL + Left/Right picks, ZL + Down saves, ZL + Up loads.")
    );
    for r in [&ROWS[on], &ROWS[place], &ROWS[layouts]] {
        let (a, b) = r.help_lines();
        assert!(a.chars().count() <= 67 && b.chars().count() <= 67, "{}", r.title);
    }
    let def = crate::model::factory::DEFS.iter().find(|d| d.id == ROW).expect("factory row");
    assert_eq!(def.default, &[1, 0][..], "Off by default");
}

#[test]
fn start_from_save_is_first_in_run_settings_and_defaults_off() {
    let layouts = ROWS.iter().position(|row| row.id == ROW_LAYOUTS).unwrap();
    let run_settings = &ROWS[layouts + 1];
    assert_eq!(run_settings.id, "btt_run_settings");
    let Control::SubRows(group) = run_settings.control else { panic!("expected Run settings submenu") };
    let row = ROWS.iter().find(|row| row.group == group).unwrap();
    assert_eq!(row.id, "btt_start_save");
    assert_eq!(row.title, "Start from save state");
    assert_eq!(row.help_lines(), ("On: runs begin by loading your save state. A layout saved",
        "while On keeps that save and binds it again when loaded."));
    assert!(matches!(row.control, Control::Dropdown(values) if core::ptr::eq(values, &crate::model::menu::options::BTT)));
    let def = crate::model::factory::DEFS.iter().find(|d| d.id == "btt_start_save").unwrap();
    assert_eq!(def.default, &[1, 0]);
}

/// Row 26: A places at the cursor; an 11th or an overlapping target is refused; B on release removes the last; B + D-pad Up
/// removes nothing; Y twice clears.
fn btt_placing_inputs() {
    let mut s = Sim::placing();
    assert_eq!((s.btt.phase(), s.btt.cursor()), (Phase::Placing, Some([0.0, 15.0])), "the stage centre, one fighter up");
    assert_eq!(s.text(), "0/30   A place  B undo  + start  ·  L + stick snap");
    assert!(s.frame(&[], [0.0; 2]), "Placing keeps P1's controller from the game");
    s.tap(&[A]);
    assert_eq!(s.btt.layout(), [[0.0, 15.0]]);
    // The same spot again overlaps.
    s.tap(&[A]);
    assert_eq!((s.btt.layout().len(), s.text()), (1, "Too close to another target".to_owned()));
    // 12 units on is clear, and the stick moves the cursor 2 a frame at full tilt.
    s.push([1.0, 0.0], 6);
    assert_eq!(s.btt.cursor(), Some([12.0, 15.0]));
    s.tap(&[A]);
    assert_eq!((s.btt.layout().len(), s.text()), (2, "2/30   A place  B remove  + start  ·  L + stick snap  ·  R trace  ZR options".to_owned()));
    for (x, y) in [(-80.0, 15.0), (-40.0, 15.0), (40.0, 15.0), (80.0, 15.0), (-80.0, 55.0), (-40.0, 55.0), (0.0, 55.0), (40.0, 55.0)] {
        s.place_at(x, y);
    }
    assert_eq!(s.btt.layout().len(), 10);
    s.push([1.0, 0.0], 6);
    s.tap(&[A]);
    assert_eq!(s.btt.layout().len(), 11, "the 11th is accepted");
    // B acts on release.
    s.frame(&[B], [0.0; 2]);
    assert_eq!(s.btt.layout().len(), 11, "not on press");
    s.frame(&[], [0.0; 2]);
    assert_eq!(s.btt.layout().len(), 10);
    // B + D-pad Up (the menu's chord) removes nothing; neither does B with another button pressed while it is held.
    s.frame(&[B, DPAD_UP], [0.0; 2]);
    s.frame(&[], [0.0; 2]);
    assert_eq!(s.btt.layout().len(), 10);
    s.frame(&[B], [0.0; 2]);
    s.frame(&[B, L], [0.0; 2]);
    s.frame(&[], [0.0; 2]);
    assert_eq!(s.btt.layout().len(), 10, "B then another button is not an undo");
    // Y twice within a second clears; a second Y after the question lapsed asks again.
    s.tap(&[Y]);
    assert_eq!((s.btt.layout().len(), s.text()), (10, "Y again to clear all".to_owned()));
    s.idle(70);
    s.tap(&[Y]);
    assert_eq!(s.btt.layout().len(), 10);
    s.tap(&[Y]);
    assert_eq!(s.btt.layout().len(), 0);
    // The D-pad: a unit a press; held, it repeats after 15 frames and then every 2.
    let x0 = s.btt.cursor().unwrap()[0];
    s.tap(&[DPAD_RIGHT]);
    assert_eq!(s.btt.cursor().unwrap()[0], x0 + 1.0);
    for _ in 0..20 {
        s.frame(&[DPAD_RIGHT], [0.0; 2]);
    }
    s.frame(&[], [0.0; 2]);
    assert_eq!(s.btt.cursor().unwrap()[0], x0 + 1.0 + 4.0, "frames 0, 15, 17 and 19");
    // A stick inside the dead zone does not move it.
    let at = s.btt.cursor();
    s.push([0.1, -0.1], 30);
    assert_eq!(s.btt.cursor(), at);
}

/// Row 26's overlap rule is STRICT at two radii: a target exactly `APART` (8.0) from another is accepted, one under 8 is
/// refused with "Too close to another target". The Eden rows (`eden/rc14-btt-layouts/btt_rows.py`) place targets with held
/// stick macros (2 units a frame), so this boundary is what a one-frame jitter of a macro crosses.
fn btt_overlap_rule_is_strict_at_apart() {
    assert_eq!(APART, 8.0, "two target radii");
    // A second target `dx` right and `dy` up of the first by D-pad presses (a unit each): (accepted, the notice).
    let second = |dx: u32, dy: u32| {
        let mut s = Sim::placing();
        s.tap(&[A]);
        for _ in 0..dx {
            s.tap(&[DPAD_RIGHT]);
        }
        for _ in 0..dy {
            s.tap(&[DPAD_UP]);
        }
        s.tap(&[A]);
        (s.btt.layout().len() == 2, s.text())
    };
    let refused = "Too close to another target".to_owned();
    let placed = "2/30   A place  B remove  + start  ·  L + stick snap  ·  R trace  ZR options".to_owned();
    assert_eq!(second(7, 0), (false, refused.clone()), "7.0 apart, along x");
    assert_eq!(second(8, 0), (true, placed.clone()), "exactly 8.0 apart, along x: accepted");
    assert_eq!(second(0, 7), (false, refused.clone()), "7.0 apart, along y");
    assert_eq!(second(0, 8), (true, placed.clone()), "exactly 8.0 apart, along y: accepted");
    // A distance, not a per-axis gap: 6 and 5 is 7.81, 5 and 5 is 7.07; 6 and 6 is 8.49.
    assert_eq!(second(6, 5), (false, refused.clone()), "7.81 apart");
    assert_eq!(second(5, 5), (false, refused), "7.07 apart");
    assert_eq!(second(6, 6), (true, placed.clone()), "8.49 apart");
    // The stick moves 2 a frame: 4 frames is the 8.0 the Eden rows aim at, 3 is 6.0 (one frame short).
    for (frames, ok) in [(3, false), (4, true), (5, true)] {
        let mut s = Sim::placing();
        s.tap(&[A]);
        s.push([1.0, 0.0], frames);
        s.tap(&[A]);
        assert_eq!(s.btt.layout().len() == 2, ok, "{frames} stick frames on: {}", s.text());
    }
    // The rule is also what lets a third target sit 8 on from the second: a chain of exactly-8 gaps is accepted.
    let mut s = Sim::placing();
    for _ in 0..3 {
        s.tap(&[A]);
        s.push([1.0, 0.0], 4);
    }
    assert_eq!(s.btt.layout(), [[0.0, 15.0], [8.0, 15.0], [16.0, 15.0]]);
}

#[test]
fn placement_can_put_a_target_in_visible_offstage_air_from_a_platform_start() {
    let mut sim = Sim::placing();
    sim.btt.sense(Some(TEST_BLAST), 24.129);
    sim.btt.close_menu(true, true);
    sim.push([-1.0, 0.0], 52);
    sim.push([0.0, -1.0], 48);
    let at = sim.btt.cursor().unwrap();
    assert!(at[0] < -80.0 && at[1] < -45.0, "open air left of Battlefield: {at:?}");
    sim.tap(&[A]);
    assert_eq!(sim.btt.layout(), [at]);
}

/// The center can reach each real blast boundary. Camera projection and
/// fighter height do not reduce the movement rectangle.
fn btt_cursor_clamps_only_to_blast_bounds() {
    let mut s = Sim::placing();
    let blast = [[-231.0, -140.0], [240.0, 190.0]];
    s.btt.sense(Some(blast), 0.0);
    for (stick, axis, stop) in [
        ([1.0, 0.0], 0, 240.0),
        ([-1.0, 0.0], 0, -231.0),
        ([0.0, 1.0], 1, 190.0),
        ([0.0, -1.0], 1, -140.0),
    ] {
        s.push(stick, 300);
        assert_eq!(s.btt.cursor().unwrap()[axis], stop);
    }
    s.push([1.0, 1.0], 300);
    assert_eq!(s.btt.cursor(), Some(blast[1]));
    s.push([-1.0, -1.0], 300);
    assert_eq!(s.btt.cursor(), Some(blast[0]));
}

fn btt_placement_cursor_uses_the_same_solid_boundary_while_held() {
    let mut s = Sim::placing();
    s.btt.cursor = [-85.0, -8.0];
    for _ in 0..8 {
        s.btt.feed_cursor(Pad { stick: [1.0, 0.0], ..Pad::default() }, [0.0; 2], |_, _, to| [to[0].min(-80.0), to[1]]);
    }
    assert_eq!(s.btt.cursor(), Some([-80.0, -8.0]));
    s.btt.feed_cursor(Pad { stick: [-1.0, 0.0], ..Pad::default() }, [0.0; 2], |_, from, _| from);
    assert_eq!(s.btt.cursor(), Some([-80.0, -8.0]), "hold when the outline is unavailable");
    assert!(s.btt.layout().is_empty());
}

#[test]
fn btt_active_pen_uses_the_same_solid_boundary() {
    let mut s = Sim::placing();
    s.tap(&[A]);
    let mut submit = |_, _| panic!("holding the pen does not save a path");
    let pad = Pad { held: bit(R), pressed: bit(R), ..Pad::default() };
    let pad = s.btt.path_input(pad, &mut submit);
    s.btt.feed_cursor(pad, [0.0; 2], |_, _, to| to);
    assert!(s.btt.path_draft().is_some());
    for _ in 0..2 {
        let pad = Pad { held: bit(R), stick: [1.0, 0.0], ..Pad::default() };
        let pad = s.btt.path_input(pad, &mut submit);
        s.btt.feed_cursor(pad, [0.0; 2], |_, from, to| {
            assert_eq!(to[0], from[0] + 2.0);
            [1.0, to[1]]
        });
        assert_eq!(s.btt.cursor(), Some([1.0, 15.0]));
    }
}

fn btt_cursor_stays_free_when_blast_bounds_are_unreadable() {
    let mut s = Sim::placing();
    s.btt.sense(None, 40.0);
    s.push([1.0, 0.0], 10);
    assert_eq!(s.btt.cursor(), Some([20.0, 15.0]));
    s.btt.sense(Some(TEST_BLAST), 80.0);
    s.idle(10);
    assert_eq!(s.btt.cursor(), Some([20.0, 15.0]));
    s.push([0.0, -1.0], 1);
    assert_eq!(s.btt.cursor(), Some([20.0, 13.0]));
}

#[test]
fn btt_ready_requires_a_fresh_stick_after_input_ownership_returns() {
    for (movement, attack) in [([1.0, 0.0], [0.0; 2]), ([0.0; 2], [1.0, 0.0])] {
        let mut s = ready_with_three();
        s.btt.feed(Pad::default());
        s.btt.interrupt_input();
        let tilted = Pad { stick: movement, ..Pad::default() };
        s.btt.feed_cursor(tilted, attack, |_, _, to| to);
        assert_eq!(s.btt.phase(), Phase::Ready, "a held stick on handback is not a fresh edge");
        assert_eq!(s.btt.frames, 0);
        s.btt.feed(Pad::default());
        s.btt.feed_cursor(tilted, attack, |_, _, to| to);
        assert_eq!(s.btt.phase(), Phase::Running, "a fresh tilt after gameplay neutral starts Ready");
    }
}

/// Row 28: X with no targets is refused; with one or more it goes to Ready at 0:00.00; the clock starts on the first input,
/// not before.
fn btt_ready_waits_for_input() {
    let mut s = Sim::placing();
    s.tap(&[PLUS]);
    assert_eq!((s.btt.phase(), s.text()), (Phase::Placing, "Place at least one red target".to_owned()));
    for x in [-20.0, 0.0, 20.0] {
        s.place_at(x, 15.0);
    }
    s.tap(&[PLUS]);
    assert_eq!((s.btt.phase(), s.text()), (Phase::Ready, "0/3 0:00.00".to_owned()));
    assert!(!s.frame(&[], [0.0; 2]), "Ready gives P1's controller back");
    for _ in 0..200 {
        pass(&mut s.btt, &[]);
        s.frame(&[], [0.0; 2]);
    }
    assert_eq!((s.btt.phase(), s.text()), (Phase::Ready, "0/3 0:00.00".to_owned()), "the clock waits");
    // A right-stick attack after Retry does not move P1.
    for direction in [[1.0, 0.0], [-1.0, 0.0], [0.0, 1.0], [0.0, -1.0]] {
        let mut retry = ready_with_three();
        retry.tap(&[A]);
        retry.btt.reset();
        retry.btt.feed_cursor(Pad { held: bit(PLUS), ..Pad::default() }, direction, |_, _, to| to);
        retry.btt.feed_cursor(Pad::default(), direction, |_, _, to| to);
        assert_eq!(retry.btt.phase(), Phase::Ready, "the right stick was already held through pause");
        retry.btt.feed(Pad::default());
        retry.btt.feed_cursor(Pad::default(), direction, |_, _, to| to);
        assert_eq!(retry.btt.phase(), Phase::Running, "a fresh right-stick attack starts the clock without left-stick travel");
        assert_eq!(pass(&mut retry.btt, &[hit_at([-20.0, 15.0])]), [[-20.0, 15.0]]);
    }
    let mut retry = ready_with_three();
    let movement = Pad { stick: [1.0, 0.0], ..Pad::default() };
    retry.btt.feed_cursor(Pad { held: bit(PLUS), ..movement }, [0.0; 2], |_, _, to| to);
    retry.btt.feed_cursor(movement, [0.0; 2], |_, _, to| to);
    assert_eq!(retry.btt.phase(), Phase::Ready, "held movement through pause");
    retry.btt.feed_cursor(movement, [1.0, 0.0], |_, _, to| to);
    assert_eq!(retry.btt.phase(), Phase::Running, "the other stick has its own fresh edge");
    // A stick inside the dead zone is not an input; a button is.
    s.frame(&[], [0.1, 0.1]);
    assert_eq!(s.btt.phase(), Phase::Ready);
    s.tap(&[PLUS]);
    pass(&mut s.btt, &[]);
    assert_eq!((s.btt.phase(), s.text()), (Phase::Ready, "0/3 0:00.00".to_owned()), "opening Training pause");
    s.frame(&[PLUS, A], [1.0, 0.0]);
    assert_eq!(s.btt.phase(), Phase::Ready, "native pause owns the button and stick on its opening poll");
    s.frame(&[], [1.0, 0.0]);
    assert_eq!(s.btt.phase(), Phase::Ready, "holding that stick through pause is no new input");
    s.frame(&[], [0.0; 2]);
    s.frame(&[PLUS, A], [0.0; 2]);
    assert_eq!(s.btt.phase(), Phase::Ready, "native pause owns a simultaneous fighter button");
    s.frame(&[], [0.0; 2]);
    s.tap(&[crate::model::chords::logical::MINUS]);
    assert_eq!(s.btt.phase(), Phase::Ready, "opening the TrainingRooms menu");
    s.tap(&[A]);
    assert_eq!(s.btt.phase(), Phase::Running);
    for _ in 0..60 {
        pass(&mut s.btt, &[]);
    }
    assert_eq!(s.text(), "0/3 0:01.00", "a second of game frames, in hundredths");
    // A stick out of its dead zone is an input, but one still tilted from the cursor when X was pressed is not.
    let mut s = Sim::placing();
    s.place_at(0.0, 15.0);
    s.frame(&[PLUS], [1.0, 0.0]);
    s.frame(&[], [1.0, 0.0]);
    assert_eq!(s.btt.phase(), Phase::Ready, "the tilt was there before");
    s.frame(&[], [0.0; 2]);
    s.frame(&[], [1.0, 0.0]);
    assert_eq!(s.btt.phase(), Phase::Running);
}

/// Row 29: breaking the last target stops the clock at that frame; the best is per layout; Ready again
/// with every target back.
fn btt_run_and_best() {
    let mut s = ready_with_three();
    s.tap(&[A]);
    for _ in 0..30 {
        pass(&mut s.btt, &[]);
    }
    assert_eq!(pass(&mut s.btt, &[hit_at([-20.0, 15.0])]), [[-20.0, 15.0]]);
    assert_eq!(s.text(), "1/3 0:00.51", "31 frames in");
    // A hit that misses breaks nothing; a hit on two targets breaks both and tells the runtime twice (the hitlag).
    assert!(pass(&mut s.btt, &[hit_at([5.0, 40.0])]).is_empty());
    let both = [Hit([0.0, 15.0, 0.0], [20.0, 15.0, 0.0], 3.0, 0.0)];
    assert_eq!(pass(&mut s.btt, &both), [[0.0, 15.0], [20.0, 15.0]]);
    // The clock stopped on the break frame: 33 frames, 0:00.55, and nothing counts on.
    assert_eq!((s.btt.phase(), s.text()), (Phase::Done, "Done! 3 in 0:00.55 (best 0:00.55)".to_owned()));
    for _ in 0..100 {
        pass(&mut s.btt, &[]);
        assert_eq!((s.btt.phase(), s.text()), (Phase::Done, "Done! 3 in 0:00.55 (best 0:00.55)".to_owned()));
    }
    // After 3 s: Ready again, every target back, clock 0.
    for _ in 0..80 {
        pass(&mut s.btt, &[]);
    }
    assert_eq!((s.btt.phase(), s.text(), count(&s.btt, EggPicture::Whole)), (Phase::Ready, "0/3 0:00.00".to_owned(), 3));
    // A faster run on the same layout replaces the best; a slower one does not.
    run_three(&mut s, 30);
    assert_eq!(s.text(), "Done! 3 in 0:00.50 (best 0:00.50)");
    countdown(&mut s.btt);
    run_three(&mut s, 90);
    assert_eq!(s.text(), "Done! 3 in 0:01.50 (best 0:00.50)");
    countdown(&mut s.btt);
    // A pause (no tick) holds the clock.
    s.tap(&[A]);
    for _ in 0..50 {
        s.btt.pass(false, |_| false);
    }
    assert_eq!(s.text(), "0/3 0:00.00");
    // Changing the layout starts a new best: a fourth target shows only its own time.
    s.btt.close_menu(true, true);
    s.place_at(40.0, 15.0);
    s.tap(&[PLUS]);
    s.tap(&[A]);
    for _ in 0..40 {
        pass(&mut s.btt, &[]);
    }
    let all: Vec<Hit> = [-20.0, 0.0, 20.0, 40.0].map(|x| hit_at([x, 15.0])).to_vec();
    pass(&mut s.btt, &all);
    assert_eq!(s.text(), "Done! 4 in 0:00.68 (best 0:00.68)", "41 frames; the three-target best is not this layout's");
}

/// Row 30: L+R+A (the game's reset) and a menu close return to Ready with every target; the best is kept.
fn btt_restart() {
    let mut s = ready_with_three();
    s.tap(&[A]);
    for _ in 0..20 {
        pass(&mut s.btt, &[]);
    }
    pass(&mut s.btt, &[hit_at([0.0, 15.0])]);
    assert_eq!(s.text(), "1/3 0:00.35");
    s.btt.reset();
    assert_eq!((s.btt.phase(), s.text(), count(&s.btt, EggPicture::Whole)), (Phase::Ready, "0/3 0:00.00".to_owned(), 3));
    // A finished run's best survives both.
    run_three(&mut s, 30);
    s.btt.reset();
    s.btt.close_menu(true, false);
    assert_eq!(s.btt.phase(), Phase::Ready, "the menu closed with the mode On and a layout");
    run_three(&mut s, 60);
    assert_eq!(s.text(), "Done! 3 in 0:01.00 (best 0:00.50)");
    // Place targets closes the menu into Placing and keeps the layout; closing it again opens Ready; Off stops.
    s.btt.close_menu(true, true);
    assert_eq!((s.btt.phase(), s.btt.layout().len()), (Phase::Placing, 3));
    s.btt.reset();
    assert_eq!(s.btt.phase(), Phase::Placing, "the game's reset does not leave Placing");
    s.btt.close_menu(true, false);
    assert_eq!(s.btt.phase(), Phase::Ready, "the menu closed from Placing with a layout");
    s.btt.close_menu(false, false);
    assert_eq!(s.btt.phase(), Phase::Off);
    let mut empty = Sim::placing();
    empty.btt.close_menu(false, false);
    empty.btt.close_menu(true, false);
    assert_eq!(empty.btt.phase(), Phase::Placing, "no targets placed");
}

/// Row 32: the layout is kept per stage for the session; another stage starts empty.
fn btt_layout_per_stage() {
    let mut s = Sim::placing();
    s.place_at(-20.0, 15.0);
    s.place_at(20.0, 15.0);
    assert!(s.btt.enter(20), "a stage change asks for that stage's file");
    assert!(!s.btt.enter(20), "the same stage again asks for nothing");
    assert_eq!((s.btt.phase(), s.btt.layout().len()), (Phase::Placing, 0), "another stage starts empty, in Placing");
    s.place_at(6.0, 31.0);
    assert!(s.btt.enter(10));
    assert_eq!((s.btt.phase(), s.btt.layout()), (Phase::Ready, &[[-20.0, 15.0], [20.0, 15.0]][..]), "back on stage 10");
    s.btt.enter(20);
    assert_eq!(s.btt.layout().len(), 1);
    // Eight stages are remembered; the oldest go after that.
    for stage in 100..110 {
        s.btt.enter(stage);
        s.place_at(0.0, 15.0);
    }
    s.btt.enter(20);
    assert_eq!(s.btt.layout().len(), 0, "stage 20 fell out of the eight");
    s.btt.enter(109);
    assert_eq!(s.btt.layout().len(), 1);
    // Off keeps the layout too.
    s.btt.close_menu(false, false);
    s.btt.close_menu(true, false);
    assert_eq!((s.btt.phase(), s.btt.layout().len()), (Phase::Ready, 1));
}

/// A saved layout as the writer publishes it: file `id`, `name`, its targets.
fn hot(id: &str, name: &str, at: &[[f32; 2]]) -> Hot {
    let layout = Layout { schema_version: 1, name: name.into(), stage: 10, used: 1, targets: at.to_vec(),
        purple: vec![], start_save: None, precision: CoursePrecision::default(), paths: None };
    five(&[(id.into(), layout)], 1)[0].expect("one")
}

/// The hot five the writer publishes: `list`, newest first.
fn five_of(list: &[Hot]) -> Five {
    let mut out = [None; HOT];
    for (d, h) in out.iter_mut().zip(list) {
        *d = Some(*h);
    }
    out
}

/// Three saved layouts on stage 10, newest first, as the writer publishes them.
fn three() -> Five {
    five_of(&[
        hot("layout-3", "Layout 3 · Battlefield", &[[0.0, 15.0]]),
        hot("ledge-trap", "Ledge trap", &[[-30.0, 21.0], [10.0, 21.0]]),
        hot("layout-1", "Layout 1 · Battlefield", &[[5.0, 5.0], [6.0, 40.0], [7.0, 60.0]]),
    ])
}

/// Row 41 (btt-5): the Save chord asks the writer for a new file every time, with the targets to a tenth: never a question,
/// never a replace. Its answer chooses the new file, first of the five. No targets is refused.
fn layout_save_makes_a_new_file_never_overwrites() {
    let mut s = Sim::placing();
    s.chord(true);
    assert_eq!((s.text(), s.btt.take_ask().is_none()), ("Place at least one target".to_owned(), true), "nothing to save");
    for x in [-20.0, 0.0, 20.0] {
        s.place_at(x, 15.0);
    }
    for _ in 0..2 {
        s.chord(true);
        match s.btt.take_ask() {
            Some(Ask::Save(10, 3, at, 0, RuleHandle::ANY, _, 0)) => assert_eq!(at[..3], [[-20.0, 15.0], [0.0, 15.0], [20.0, 15.0]]),
            other => panic!("a new file each time: {other:?}"),
        }
    }
    s.btt.adopt(three(), SaveReceipt::Saved);
    assert_eq!(s.text(), "Saved: Layout 3 · Battlefield");
    s.idle(130);
    assert_eq!(s.text(), "3/30   1/3 Layout 3 · Battlefield: 1", "the new file is chosen, first of the five");
}

fn held_save_snapshots_survive_undo_and_load_in_input_order() {
    let mut s = Sim::placing();
    let first = [0.03, 18.01];
    let second = [22.01, 18.01];
    let held = |s: &mut Sim, held, pressed, save, load| {
        s.btt.feed_cursor(Pad { held, pressed, save, load, ..Pad::default() }, [0.0; 2], |_, _, to| to);
    };
    for point in [first, second] {
        s.btt.cursor = point;
        held(&mut s, bit(A), bit(A), false, false);
        held(&mut s, 0, 0, false, false);
    }
    held(&mut s, 0, 0, true, false);
    let mut before_undo = s.btt.take_ask().unwrap();
    held(&mut s, bit(B), bit(B), false, false);
    held(&mut s, 0, 0, true, false);
    let mut after_undo = s.btt.take_ask().unwrap();
    assert!(before_undo.save_needs_check() && after_undo.save_needs_check());

    let loaded = hot("held-course", "Held course", &[[60.0, -8.0]]);
    s.btt.adopt(five_of(&[loaded]), SaveReceipt::Listed);
    held(&mut s, 0, 0, false, true);
    assert!(s.btt.pending_hot().is_some());
    assert!(s.btt.take_ask().is_none());
    assert!(s.btt.layout().is_empty(), "A and Save cannot publish unverified points");
    let classify = |point| if point == second { PointCheck::InsideSolid } else { PointCheck::Legal };
    assert_eq!(before_undo.check_save(classify), 1);
    assert_eq!(after_undo.check_save(classify), 0);
    for (saved, omitted) in [(before_undo, 1), (after_undo, 0)] {
        assert!(!saved.save_needs_check());
        match saved {
            Ask::Save(10, 1, at, 0, RuleHandle::ANY, _, actual) => {
                assert_eq!((at[0], actual), (first, omitted));
            }
            other => panic!("held save: {other:?}"),
        }
    }
    s.btt.check_placements(classify);
    s.btt.commit_hot_load();
    assert!(matches!(s.btt.take_ask(), Some(Ask::Use(10, id, _)) if id.as_str() == "held-course"));
    s.btt.check_placements(|_| panic!("loaded courses keep their original positions"));
    assert_eq!(s.btt.layout(), &[[60.0, -8.0]]);
}

#[test]
fn a_saved_layout_with_refusals_names_the_omission_in_the_btt_strip() {
    let mut s = Sim::placing();
    s.btt.adopt(three(), SaveReceipt::Omitted);
    assert_eq!(s.text(), "Saved · refused targets left out · Layout 3 · Battlefield");
    s.idle(130);
    assert_eq!(s.text(), "0/30   1/3 Layout 3 · Battlefield: 1");
}

#[test]
fn paused_course_requests_name_the_action_and_ready_honors_step_handback() {
    for (entry, text) in [
        (Some(PathEntry::Trace), "Step to open Trace"),
        (Some(PathEntry::Options), "Step to open Target options"),
        (Some(PathEntry::Preview), "Step to preview course"),
        (None, "Step to start course"),
    ] {
        assert_eq!(PlacementStep::notice(PlacementStep::start(entry) as u8), Some(text));
    }
    let mut mode = Btt::IDLE;
    mode.phase = Phase::Ready;
    let step = Pad { held: bit(ZL), pressed: bit(ZL), ..Pad::default() };
    mode.ready_buttons(step, u16::MAX);
    assert!(!mode.placement_step_admitted(step, 0, true), "a held menu button is still owned");
    mode.ready_buttons(Pad::default(), 0);
    assert!(mode.placement_step_admitted(step, 0, true));
    let pad = mode.ready_buttons(step, mode.placement_step_taken(true));
    assert_eq!(pad.pressed, 0, "the finishing step cannot start the race");
}

#[test]
fn one_frame_prompts_for_plain_placement_then_its_held_save() {
    let mut s = Sim::placing();
    let text = |btt: &Btt, held_save| PlacementStep::notice(btt.placement_step(held_save) as u8);
    assert_eq!(text(&s.btt, false), None);
    s.btt.cursor = [3.0, 18.0];
    s.btt.feed_cursor(Pad { held: bit(A), pressed: bit(A), ..Pad::default() }, [0.0; 2], |_, _, to| to);
    assert!(s.btt.path_draft().is_none());
    assert_eq!(text(&s.btt, false), Some("Step to place target"));
    assert_eq!(s.btt.layout().len(), 0);
    s.btt.feed_cursor(Pad { save: true, ..Pad::default() }, [0.0; 2], |_, _, to| to);
    let mut ask = s.btt.take_ask().unwrap();
    assert!(ask.save_needs_check());
    assert_eq!(text(&s.btt, true), Some("Step to check targets and save layout"));
    assert_eq!(s.btt.layout().len(), 0);

    assert_eq!(ask.check_save(|_| PointCheck::Legal), 0);
    s.btt.check_placements(|_| PointCheck::Legal);
    assert_eq!(text(&s.btt, false), None);
    assert_eq!(s.btt.layout(), &[[3.0, 18.0]]);
    assert!(s.text().starts_with("1/30"));
}

#[test]
fn cold_cursor_step_uses_the_visible_one_frame_a_and_save_point() {
    let mut s = Sim::placing();
    let at = witness_open_cursor(&mut s.btt);
    let a_point = [at[0] + 1., at[1]];
    let requested = [a_point[0], a_point[1] + 1.];
    let pad = Pad { stick: [0.5, 0.0], pressed: bit(A), held: bit(A), ..Pad::default() };
    s.btt.feed_cursor_with(pad, [0.0; 2], true, |_, _, _| None);
    assert_eq!(painted_cursor(&s.btt), Some(a_point));
    s.btt.feed_cursor_with(Pad { stick: [0.0, 0.5], save: true, ..Pad::default() }, [0.0; 2], true, |_, _, _| None);
    assert!(s.btt.cursor_move_pending());
    assert_eq!(painted_cursor(&s.btt), Some(requested));
    assert!(s.btt.layout().is_empty());
    let mut save = s.btt.take_ask().unwrap();
    assert!(save.save_needs_check());

    s.btt.resolve_cursor_move(|_| panic!("the previous witness is still current"), |from, to| {
        assert_eq!((from, to), (at, requested));
        Some((to, None))
    });
    assert_eq!(painted_cursor(&s.btt), Some(requested));
    assert!(!s.btt.cursor_move_pending());
    s.btt.resolve_cursor_move(|_| panic!("no replay"), |_, _| panic!("no backlog"));
    save.check_save(|point| { assert_eq!(point, a_point); PointCheck::Legal });
    s.btt.check_placements(|point| { assert_eq!(point, a_point); PointCheck::Legal });
    assert_eq!(s.btt.layout(), &[a_point]);
    match save {
        Ask::Save(_, 1, saved, ..) => assert_eq!(saved[0], a_point),
        other => panic!("held Save lost its chord-time point: {other:?}"),
    }
}

#[test]
fn cold_cursor_origin_is_reproved_after_reset_stage_change_and_reentry() {
    let mut s = Sim::placing();
    let request = Pad { stick: [0.5, 0.0], ..Pad::default() };
    let queue = |btt: &mut Btt| { btt.feed_cursor_with(request, [0.0; 2], false, |_, _, _| None); };

    witness_open_cursor(&mut s.btt);
    queue(&mut s.btt);
    s.btt.resolve_cursor_move(|_| panic!("previous witnessed origin is still current"), |_, to| Some((to, None)));
    for retire in [Btt::reset as fn(&mut Btt), |btt| { btt.enter(11); }, |btt| {
        btt.close_menu(false, false);
        btt.close_menu(true, true);
    }] {
        queue(&mut s.btt);
        retire(&mut s.btt);
        witness_open_cursor(&mut s.btt);
    }

    let at = s.btt.cursor();
    s.btt.reset();
    queue(&mut s.btt);
    s.btt.resolve_cursor_move(|_| None, |_, _| panic!("an unproved start cannot move"));
    assert_eq!(painted_cursor(&s.btt), None);
    assert_eq!(s.btt.cursor(), at);
}

#[test]
fn a_later_load_cannot_retarget_a_start_accepted_while_placement_is_held() {
    let mut s = Sim::placing();
    let start_layout = [[-10.0, 15.0], [11.0, 15.0]];
    s.place_at(start_layout[0][0], start_layout[0][1]);
    let later = hot("other-course", "Other course", &[[50.0, 18.0]]);
    s.btt.adopt(five_of(&[later]), SaveReceipt::Listed);

    s.btt.cursor = start_layout[1];
    let poll = |s: &mut Sim, p| s.btt.feed_cursor(p, [0.0; 2], |_, _, to| to);
    poll(&mut s, Pad { held: bit(A), pressed: bit(A), ..Pad::default() });
    poll(&mut s, Pad::default());
    poll(&mut s, Pad { held: bit(PLUS), pressed: bit(PLUS), ..Pad::default() });
    assert_eq!(s.btt.phase(), Phase::Placing);
    assert!(s.btt.start_queued);
    poll(&mut s, Pad::default());
    poll(&mut s, Pad { held: bit(ZL) | bit(DPAD_UP), load: true, ..Pad::default() });
    assert!(s.btt.pending_hot().is_none(), "the later Load cannot pass an accepted Start");

    s.btt.check_placements(|_| PointCheck::Legal);
    s.btt.commit_hot_load();
    assert_eq!(s.btt.phase(), Phase::Ready);
    assert_eq!(s.btt.layout(), &start_layout);
    assert_eq!(s.btt.red_mask().count_ones(), 2);
    assert_eq!(s.btt.course_rules(), RuleHandle::ANY);
    assert!(s.btt.take_ask().is_none(), "no later binding may precede this Start");
}

#[test]
fn simultaneous_load_and_start_use_the_loaded_red_count_after_a_held_a() {
    for loaded_red in [false, true] {
        let mut s = Sim::placing();
        let mut other = hot("other-course", "Other course", &[[50.0, 18.0]]);
        other.purple = u64::from(!loaded_red);
        s.btt.adopt(five_of(&[other]), SaveReceipt::Listed);
        s.btt.cursor = [-11.0, 18.0];
        let poll = |s: &mut Sim, p| s.btt.feed_cursor(p, [0.0; 2], |_, _, to| to);
        poll(&mut s, Pad { held: bit(A), pressed: bit(A), ..Pad::default() });
        poll(&mut s, Pad::default());
        poll(&mut s, Pad { held: bit(PLUS), pressed: bit(PLUS), load: true, ..Pad::default() });
        assert!(s.btt.pending_hot().is_some());
        s.btt.check_placements(|_| if loaded_red { PointCheck::InsideSolid } else { PointCheck::Legal });
        assert_eq!(s.btt.phase(), Phase::Placing, "never start from the outgoing course");
        s.btt.commit_hot_load();
        assert_eq!(s.btt.layout(), &[[50.0, 18.0]]);
        assert_eq!(s.btt.red_mask().count_ones(), u32::from(loaded_red));
        assert_eq!(s.btt.phase(), if loaded_red { Phase::Ready } else { Phase::Placing });
        assert_eq!(s.btt.take_reload(), loaded_red);
        assert!(matches!(s.btt.take_ask(), Some(Ask::Use(10, id, _)) if id.as_str() == "other-course"));
    }
}

#[test]
fn a_newer_complete_save_does_not_get_an_older_partial_saves_warning() {
    let mut s = Sim::placing();
    // The writer completed the partial save first, then made Layout 3 newest.
    let receipt = SaveReceipt::Listed.after_save(true).after_save(false);
    s.btt.adopt(three(), receipt);
    assert_eq!(s.text(), "Layouts saved · refused targets left out");
    s.idle(130);
    assert_eq!(s.text(), "0/30   1/3 Layout 3 · Battlefield: 1");
}

#[test]
fn a_single_save_can_only_name_its_own_layout() {
    let mut s = Sim::placing();
    // A later Use or a removed file can leave a different layout first.
    let receipt = SaveReceipt::Listed.after_save(true).without_name();
    s.btt.adopt(three(), receipt);
    assert_eq!(s.text(), "Saved · refused targets left out");
}

#[test]
fn an_entirely_unread_held_save_has_nothing_to_write() {
    let mut s = Sim::placing();
    s.btt.feed_cursor(Pad { held: bit(A), pressed: bit(A), ..Pad::default() }, [0.0; 2], |_, _, to| to);
    s.btt.feed_cursor(Pad { save: true, ..Pad::default() }, [0.0; 2], |_, _, to| to);
    let mut ask = s.btt.take_ask().unwrap();
    assert_eq!(ask.check_save(|_| PointCheck::Unread), 1);
    assert!(matches!(ask, Ask::Discard));
    s.btt.refused_save();
    assert_eq!(s.text(), "No layout saved · all targets were refused");
    // The independent successful Save has no omissions of its own. Discarding
    // a wholly refused request must not add a result to the writer batch.
    s.btt.adopt(three(), SaveReceipt::Listed.after_save(false));
    assert_eq!(s.text(), "Saved: Layout 3 · Battlefield");
    s.btt.close_menu(false, false);
    assert!(!s.btt.placement_pending());
    s.btt.check_placements(|_| panic!("cancelled placements cannot be checked"));
    assert!(s.btt.layout().is_empty());
}

/// Row 42 (btt-5): the Load chord puts the chosen layout's targets back, still Placing, and uses its file (the writer moves
/// it to the top: the choice follows it). Load on the Saved layouts screen puts a layout in place the same way.
fn layout_load_puts_the_targets_back() {
    let mut s = Sim::placing();
    s.place_at(0.0, 15.0);
    s.btt.adopt(three(), SaveReceipt::Listed);
    s.tap(&[ZL, DPAD_RIGHT]);
    s.tap(&[ZL, DPAD_RIGHT]);
    assert_eq!(s.text(), "1/30   2/3 Ledge trap: 2");
    s.chord(false);
    assert_eq!((s.btt.layout(), s.text()), (&[[-30.0, 21.0], [10.0, 21.0]][..], "Loaded: Ledge trap".to_owned()));
    assert!(matches!(s.btt.take_ask(), Some(Ask::Use(10, id, _)) if id.as_str() == "ledge-trap"));
    assert_eq!(s.btt.phase(), Phase::Placing, "still in Placing, to edit or start");
    // The writer's answer: the used file is now the newest; the choice stays on it.
    let f = *s.btt.five();
    s.btt.adopt(five_of(&[f[1].unwrap(), f[0].unwrap(), f[2].unwrap()]), SaveReceipt::Listed);
    s.idle(130);
    assert_eq!(s.text(), "2/30   1/3 Ledge trap: 2");
    s.tap(&[PLUS]);
    assert_eq!(s.btt.phase(), Phase::Ready);
    // The Saved layouts screen's Load (the menu worker posts the layout).
    let mut m = Sim::placing();
    m.btt.apply(hot("wide-line", "Wide line", &[[1.0, 2.0], [3.0, 4.0]]));
    assert_eq!((m.btt.layout(), m.text()), (&[[1.0, 2.0], [3.0, 4.0]][..], "Loaded: Wide line".to_owned()));
}

/// Row 43 (btt-5): ZL + Left / Right step through this stage's hot five (the first step shows the newest) and the notice names
/// the chosen one; ZL + Y twice deletes it and the five close up; with none saved each chord says so; outside Placing the
/// chords are the normal save states.
fn layout_chords_step_the_hot_five() {
    let mut s = Sim::placing();
    s.place_at(0.0, 15.0);
    s.tap(&[ZL, DPAD_RIGHT]);
    assert_eq!(s.text(), "No saved layouts on this stage yet");
    s.idle(130);
    s.chord(false);
    assert_eq!((s.text(), s.btt.layout().len()), ("No saved layouts on this stage yet".to_owned(), 1));
    s.tap(&[ZL, Y]);
    assert_eq!((s.text(), s.btt.take_ask().is_none()), ("No saved layouts on this stage yet".to_owned(), true));
    s.btt.adopt(three(), SaveReceipt::Listed);
    s.idle(130);
    assert_eq!(s.text(), "1/30   A place  B remove  + start  ·  L + stick snap  ·  R trace  ZR options", "nothing chosen yet");
    let mut seen = vec![];
    for k in [DPAD_RIGHT, DPAD_RIGHT, DPAD_RIGHT, DPAD_RIGHT, DPAD_LEFT, DPAD_LEFT] {
        s.tap(&[ZL, k]);
        seen.push(s.text().split("   ").nth(1).unwrap_or_default().to_owned());
    }
    assert_eq!(seen, ["1/3 Layout 3 · Battlefield: 1", "2/3 Ledge trap: 2", "3/3 Layout 1 · Battlefield: 3", "1/3 Layout 3 · Battlefield: 1", "3/3 Layout 1 · Battlefield: 3", "2/3 Ledge trap: 2"]);
    // ZL + Y asks, the second deletes the chosen one; the five close up at once.
    s.tap(&[ZL, Y]);
    assert_eq!((s.text(), s.btt.take_ask().is_none()), ("ZL + Y again to delete Ledge trap".to_owned(), true));
    s.tap(&[ZL, Y]);
    assert_eq!(s.text(), "Deleted: Ledge trap");
    assert!(matches!(s.btt.take_ask(), Some(Ask::Delete(id)) if id.as_str() == "ledge-trap"));
    let names: Vec<_> = s.btt.five().iter().flatten().map(|h| h.name.as_str().to_owned()).collect();
    assert_eq!(names, ["Layout 3 · Battlefield", "Layout 1 · Battlefield"]);
    // ZL + D-pad is not the cursor, and the layout placed stays.
    assert_eq!((s.btt.layout().len(), s.btt.cursor()), (1, Some([0.0, 15.0])));
    // A new stage has its own five (the writer lists it), nothing chosen.
    s.btt.enter(20);
    assert!(s.btt.five().iter().all(Option::is_none));
    // Outside Placing the save-state chords are not ours: nothing is asked, and the controller stays the game's.
    let mut r = ready_with_three();
    r.btt.adopt(three(), SaveReceipt::Listed);
    let pad = Pad { held: bits(&[ZL, DPAD_DOWN]), pressed: bits(&[ZL, DPAD_DOWN]), save: true, ..Pad::default() };
    assert!(!r.btt.feed(pad), "not hidden from the game");
    assert!(r.btt.take_ask().is_none());
    assert_eq!(r.btt.phase(), Phase::Running, "a press while Ready is the first input");
    let mut off = Btt::IDLE;
    assert!(!off.feed(pad));
    assert_eq!(off.phase(), Phase::Off);
}

/// The pictures (V2.1 ii, V2.5; the pane pools of `panes::EGG_POOLS`): the target for each unbroken one, the cursor only while
/// Placing, and a break animation (Eggs-ercise's, at most two) that fades over `BURST_TICKS` ticks and holds when the clock does.
fn btt_pictures() {
    let mut s = Sim::placing();
    assert_eq!((count(&s.btt, EggPicture::Cursor), count(&s.btt, EggPicture::Whole)), (1, 0), "the cursor alone");
    for x in [-20.0, 0.0, 20.0] {
        s.place_at(x, 15.0);
    }
    assert_eq!((count(&s.btt, EggPicture::Cursor), count(&s.btt, EggPicture::Whole)), (1, 3));
    s.tap(&[PLUS]);
    s.tap(&[A]);
    assert_eq!((count(&s.btt, EggPicture::Cursor), count(&s.btt, EggPicture::Whole)), (0, 3), "no cursor once started");
    pass(&mut s.btt, &[hit_at([0.0, 15.0])]);
    let seen = s.btt.look().into_iter().flatten().collect::<Vec<_>>();
    assert_eq!(seen.iter().filter(|l| l.1.picture == EggPicture::Whole).count(), 2, "the broken target is gone");
    assert_eq!(seen.iter().find(|l| l.1.picture == EggPicture::Cracked).map(|l| (l.0, l.1.alpha)), Some(([0.0, 15.0], 255)), "its break starts full");
    s.btt.pass(false, |_| false);
    assert_eq!(count(&s.btt, EggPicture::Cracked), 1, "a pause holds it");
    for _ in 0..eggs::BURST_TICKS {
        pass(&mut s.btt, &[]);
    }
    assert_eq!(count(&s.btt, EggPicture::Cracked), 0, "gone after BURST_TICKS ticks");
    // Two breaks at once show two; the run's end leaves the last one to finish.
    pass(&mut s.btt, &[hit_at([-20.0, 15.0]), hit_at([20.0, 15.0])]);
    assert_eq!((s.btt.phase(), count(&s.btt, EggPicture::Cracked), count(&s.btt, EggPicture::Whole)), (Phase::Done, 2, 0));
}

/// The runtime posts the notice when `notice` says it changed, after the pass: the pass must not have used the change up (Eden
/// btt-2: the pass returned it and the runtime dropped it, so no notice and no `[Btt]` line ever showed).
fn btt_notice_reports_each_change() {
    let mut s = Sim::placing();
    s.btt.pass(true, |_| false);
    assert!(s.btt.notice().is_some(), "the Placing text, after a pass");
    assert!(s.btt.notice().is_none(), "reported once");
    s.place_at(0.0, 15.0);
    s.btt.pass(true, |_| false);
    assert!(s.btt.notice().is_some(), "a target placed");
    s.tap(&[PLUS]);
    s.btt.pass(true, |_| false);
    assert!(s.btt.notice().is_some(), "Ready");
    s.tap(&[A]);
    pass(&mut s.btt, &[]);
    assert!(s.btt.notice().is_some(), "the clock moved");
    pass(&mut s.btt, &[hit_at([0.0, 15.0])]);
    assert_eq!((s.btt.phase(), s.btt.notice().is_some()), (Phase::Done, true), "the run ended on that pass");
}

/// The runtime asks `notice` on every pass, Off included, and clears the notice when the text is empty: turning the mode Off
/// reports the empty text once, and turning it back On to the same Ready text reports that text again (the Off cleared it).
fn btt_notice_reposts_after_off() {
    let mut s = ready_with_three();
    s.btt.pass(true, |_| false);
    let text = s.text();
    assert_eq!((s.btt.notice().is_some(), text.as_str()), (true, "0/3 0:00.00"), "Ready, posted");
    s.btt.close_menu(false, false);
    assert_eq!((s.btt.phase(), s.btt.notice().is_some(), s.text()), (Phase::Off, true, String::new()), "Off: the empty text, once");
    assert!(s.btt.notice().is_none(), "Off, nothing new");
    s.btt.close_menu(true, false);
    assert_eq!((s.btt.phase(), s.btt.notice().is_some(), s.text()), (Phase::Ready, true, text), "On again: posted again");
}

/// The clock ticks once a frame however many of P1's fighters pass, and follows a swap.
fn btt_clock_keeper() {
    let mut b = Btt::IDLE;
    assert_eq!([b.keeper(1), b.keeper(2), b.keeper(1), b.keeper(2)], [true, false, true, false], "P1 then Nana: one tick a frame");
    assert_eq!([b.keeper(3), b.keeper(3), b.keeper(3)], [false, true, true], "a swapped-in fighter takes it after two missed passes");
}

fn result_clock_matches_btt_done_boundary_matrix() {
    use crate::model::practice_games::result_tick;
    // Expected values are the old BTT boundary behavior, including zero and a paused last frame.
    for (left, tick, after, complete) in [
        (0, false, 0, true), (0, true, 0, true), (1, false, 1, false), (1, true, 0, true),
        (2, false, 2, false), (2, true, 1, false), (180, false, 180, false), (180, true, 179, false),
        (u16::MAX, false, u16::MAX, false), (u16::MAX, true, u16::MAX - 1, false),
    ] {
        let mut shared = left;
        assert_eq!((result_tick(&mut shared, tick), shared), (complete, after));
        let mut s = ready_with_three();
        run_three(&mut s, 3);
        s.btt.left = left;
        assert_eq!(s.btt.pass(tick, |_| panic!("Done must not test targets")), 0);
        assert_eq!(s.btt.phase(), if complete { Phase::Ready } else { Phase::Done });
        assert_eq!(s.btt.left, after);
    }
}

fn btt_shared_countdown_holds_pauses_and_finishes_once() {
    let mut s = ready_with_three();
    run_three(&mut s, 3);
    assert_eq!(END_FRAMES, 180);
    assert!(s.btt.notice().is_some());
    for elapsed in 0..179 {
        s.btt.pass(false, |_| panic!("paused Done must not test targets"));
        assert_eq!((s.btt.phase(), s.btt.left), (Phase::Done, 180 - elapsed));
        assert!(s.btt.notice().is_none());
        s.btt.pass(true, |_| false);
    }
    assert_eq!((s.btt.phase(), s.btt.left), (Phase::Done, 1));
    for _ in 0..7 { s.btt.pass(false, |_| false); }
    assert_eq!(s.btt.phase(), Phase::Done);
    s.btt.pass(true, |_| false);
    assert_eq!((s.btt.phase(), s.btt.left), (Phase::Ready, 0));
    assert!(s.btt.notice().is_some(), "Ready is posted once");
    for tick in [false, true, true, false] {
        s.btt.pass(tick, |_| panic!("Ready must not test targets"));
        assert_eq!(s.btt.phase(), Phase::Ready);
        assert!(s.btt.notice().is_none());
    }
}

fn btt_unfinished_attempt_does_not_create_best() {
    use crate::model::practice_games::best_time;
    let mut s = ready_with_three();
    let layout = key(s.btt.layout(), 0);
    assert_eq!(best_time(&s.btt.best, layout), None);
    s.tap(&[A]);
    pass(&mut s.btt, &[hit_at([0.0, 15.0])]);
    s.btt.reset();
    assert_eq!(best_time(&s.btt.best, layout), None, "an incomplete run is not a scored attempt");
    run_three(&mut s, 30);
    assert_eq!(best_time(&s.btt.best, layout), Some(30));
    countdown(&mut s.btt);
    s.tap(&[A]);
    for _ in 0..5 { pass(&mut s.btt, &[]); }
    s.btt.close_menu(false, false);
    assert_eq!(best_time(&s.btt.best, layout), Some(30), "a faster cancelled attempt cannot replace a completed best");
}

fn btt_best_pool_retains_sixteen_fifo_layouts() {
    use crate::model::practice_games::best_time;
    fn finish(b: &mut Btt, x: f32, frames: u32) {
        let mut at = [[0.0; 2]; MAX];
        at[0] = [x, 15.0];
        b.apply(Hot { id: FixedPath::new(), name: FixedPath::new(), n: 1, stamp: 0, at, purple: 0, rules: RuleHandle::ANY });
        b.close_menu(true, false);
        b.feed(Pad { pressed: bit(A), ..Pad::default() });
        for _ in 0..frames { b.pass(true, |_| false); }
        assert_eq!(b.pass(false, |_| true), 1);
        assert_eq!(b.phase(), Phase::Done);
    }
    let mut b = Btt::IDLE;
    assert_eq!(BESTS, 16);
    for x in 0..16 { finish(&mut b, x as f32, x + 10); }
    let first = key(&[[0.0, 15.0]], 0);
    let second = key(&[[1.0, 15.0]], 0);
    assert_eq!(best_time(&b.best, first), Some(10));
    finish(&mut b, 0.0, 1);
    assert_eq!(best_time(&b.best, first), Some(1));
    finish(&mut b, 16.0, 26);
    assert_eq!(b.best.iter().flatten().count(), 16);
    assert_eq!(best_time(&b.best, first), None, "improving the oldest layout does not make it newest");
    assert_eq!(best_time(&b.best, second), Some(11));
}

fn btt_compact_hud_geometry() {
    use crate::model::panes::{self as p, iv, Kind, strip_layout::C};
    for (strip, bar) in [(false, false), (true, false), (true, true)] {
        let [x, y, w, h] = p::btt_hud_box("30/30 0:07.12", strip, bar);
        assert_eq!([x, y, w, h], [-936.0, 504.0, 276.0, 48.0]);
        assert!(x + w <= -iv::STRIP_W / 2.0 - 12.0, "left gutter clears the default strip by 8px at 1280w");
        let [_, py, _, ph] = p::btt_hud_box("3/30   A place  B undo  + start", strip, bar);
        if strip {
            let [_, y, _, h] = C.strip.bounds(true, bar);
            assert!(py + ph / 2.0 <= C.strip.origin_y + y - h / 2.0 - 8.0);
        }
    }
    assert_eq!(p::spec(p::IDX_BTT + 2).parent, p::name_of(p::IDX_BTT));
    assert!(matches!(p::spec(p::IDX_BTT + 3).kind, Kind::Text { chars: 96, .. }));
}

fn btt_compact_hud_text() {
    let mut s = Sim::placing();
    assert_eq!(s.text(), "0/30   A place  B undo  + start  ·  L + stick snap");
    s.tap(&[A]);
    s.tap(&[PLUS]);
    assert_eq!(s.text(), "0/1 0:00.00");
    s.tap(&[A]);
    pass(&mut s.btt, &[]);
    assert_eq!(s.text(), "0/1 0:00.01");
}

fn btt_projectiles_use_owned_native_hits() {
    use std::cell::Cell;
    let calls = Cell::new(0);
    let own = |kind, ordinal| {
        calls.set(calls.get() + 1);
        if kind == 2 && ordinal < 2 { 0x1_0000 + ordinal as usize * 8 } else { 0 }
    };
    let read = |article| {
        let mut hits = [Hit::default(); crate::model::hitbox::SLOTS as usize];
        // Native capsule endpoints and radius, with no padding. P1's second article supplies the hit.
        hits[0] = Hit([20.0, 15.0, 0.0], [24.0, 15.0, 0.0], 1.0, 1.0);
        Some((hits, usize::from(article == 0x1_0008)))
    };
    assert!(!projectile_breaks(Search::Off, eggs::ANY, false, [22.0, 15.0], std::iter::from_fn(|| panic!("Off polls no pool")), own, |_| panic!("Off reads no article")).is_some());
    assert_eq!(calls.get(), 0);
    assert!(projectile_breaks(Search::Deepest, eggs::ANY, false, [22.0, 15.0], [], own, read).is_some());
    assert!(!projectile_breaks(Search::Deepest, eggs::ANY, false, [22.0, 15.0 + eggs::RADIUS + 1.001], [], own, read).is_some(), "outside the native radius is a miss");
    assert!(!projectile_breaks(Search::Deepest, eggs::ANY, false, [22.0, 15.0], [], |_, _| 0, |_| panic!("another owner's article never enters the reader")).is_some());
    assert!(!projectile_breaks(Search::Deepest, eggs::ANY, false, [22.0, 15.0], [], |_, n| if n == 0 { 3 } else { 0 }, |_| panic!("misaligned article")).is_some());
    // rc.15 (docs/DECISIONS.md): an article's hit obeys `Breaks on` like the fighter's own: 12%+ by the article hit's damage,
    // Aerials only while Player 1 is in an aerial.
    let strong = |damage: f32| move |article: usize| {
        let mut hits = [Hit::default(); crate::model::hitbox::SLOTS as usize];
        hits[0] = Hit([20.0, 15.0, 0.0], [24.0, 15.0, 0.0], 1.0, damage);
        Some((hits, usize::from(article == 0x1_0008)))
    };
    assert!(!projectile_breaks(Search::Deepest, eggs::STRONG, false, [22.0, 15.0], [], own, strong(11.9)).is_some(), "a weak article hit under 12%+");
    assert!(projectile_breaks(Search::Deepest, eggs::STRONG, false, [22.0, 15.0], [], own, strong(12.0)).is_some(), "a 12% article hit under 12%+");
    assert!(!projectile_breaks(Search::Deepest, eggs::AERIALS, false, [22.0, 15.0], [], own, read).is_some(), "Aerials, P1 grounded");
    assert!(projectile_breaks(Search::Deepest, eggs::AERIALS, true, [22.0, 15.0], [], own, read).is_some(), "Aerials, P1 in an aerial");
}

fn projectile_breaks_stops_at_first_when_boolean() {
    let shallow = Hit([21.0, 15.0, 0.0], [21.0, 15.0, 0.0], 0.2, 1.0);
    let deep = Hit([20.0, 15.0, 0.0], [24.0, 15.0, 0.0], 0.8, 1.0);
    let first = eggs::depth(&shallow, [22.0, 15.0]).unwrap();
    let greatest = eggs::depth(&deep, [22.0, 15.0]).unwrap();
    assert!(greatest > first);
    let read = |article| {
        let mut hits = [Hit::default(); crate::model::hitbox::SLOTS as usize];
        hits[0] = if article == 0x10000 { shallow } else { deep };
        Some((hits, 1))
    };
    let pool = [0x10000, 0x10008];
    let no_articles = |_, _| 0;
    assert_eq!(projectile_breaks(Search::First, eggs::ANY, false, [22.0, 15.0], pool, no_articles, read), Some(first));
    assert_eq!(projectile_breaks(Search::Deepest, eggs::ANY, false, [22.0, 15.0], pool, no_articles, read), Some(greatest));
}

#[test]
fn projectile_contact_keeps_native_identity_and_order() {
    let pooled = usize::try_from(0x71_0001_0000u64).unwrap_or(0x1_0000);
    let instance = pooled + 8;
    let spot = [22.0, 15.0];
    let hit = Hit([20.0, 15.0, 0.0], [24.0, 15.0, 0.0], 1.0, 1.0);
    let depth = eggs::depth(&hit, spot).unwrap();
    for search in [Search::First, Search::Deepest] {
        let mut visited = Vec::new();
        let get = |k, n| {
            assert_eq!(search, Search::Deepest, "First must stop before instance discovery");
            if (k, n) == (0, 0) { instance } else { 0 }
        };
        let winner = projectile_contact(search, eggs::ANY, false, spot, [pooled], get, |article| {
            visited.push(article);
            Some(([hit; crate::model::hitbox::SLOTS as usize], 1))
        });
        assert_eq!(winner, Some((pooled, depth)), "an equal-depth instance must not replace the pool winner");
        assert_eq!(visited.as_slice(), &[pooled, instance][..if search == Search::First { 1 } else { 2 }]);
    }
}

fn projectile_grade_needs_owner() {
    let owner = |kind, ordinal| {
        if kind == 2 && ordinal < 2 { 0x1_0000 + ordinal as usize * 8 } else { 0 }
    };
    let read = |article| {
        let mut hits = [Hit::default(); crate::model::hitbox::SLOTS as usize];
        if article == 0x1_0008 {
            hits[0] = Hit([20.0, 15.0, 0.0], [24.0, 15.0, 0.0], 1.0, 1.0);
            Some((hits, 1))
        } else {
            Some((hits, 0))
        }
    };
    assert_eq!(projectile_breaks(Search::Deepest, eggs::ANY, false, [22.0, 18.0], [], owner, read), Some(0.5));
    assert_eq!(
        projectile_breaks(Search::Deepest, eggs::ANY, false, [22.0, 18.0], [], |_, _| 0, |_| panic!("another owner's article is not read")),
        None
    );
}

fn btt_projectile_with_helper_break_is_graded() {
    let owner = |kind, ordinal| if kind == 2 && ordinal < 2 { 0x10000 + ordinal as usize * 8 } else { 0 };
    let read = |article| {
        let mut hits = [Hit::default(); crate::model::hitbox::SLOTS as usize];
        hits[0] = Hit([20.0, 15.0, 0.0], [24.0, 15.0, 0.0], 1.0, 1.0);
        Some((hits, usize::from(article == 0x10008)))
    };
    let result = eggs::other_break(true, true, |deepest| {
        projectile_breaks(if deepest { Search::Deepest } else { Search::First }, eggs::ANY, false, [22.0, 18.0], [], owner, read)
    });
    assert_eq!(result, Some(Some(0.5)));
}

fn btt_helper_only_break_has_no_grade() {
    assert_eq!(eggs::other_break(true, true, |_| None), Some(None));
}

fn btt_projectile_miss_has_no_break() {
    let result = eggs::other_break(true, false, |deepest| {
        projectile_breaks(
            if deepest { Search::Deepest } else { Search::First },
            eggs::ANY,
            false,
            [22.0, 15.0 + eggs::RADIUS + 1.001],
            [],
            |kind, ordinal| if kind == 2 && ordinal == 0 { 0x10000 } else { 0 },
            |_| {
                let mut hits = [Hit::default(); crate::model::hitbox::SLOTS as usize];
                hits[0] = Hit([20.0, 15.0, 0.0], [24.0, 15.0, 0.0], 1.0, 1.0);
                Some((hits, 1))
            },
        )
    });
    assert_eq!(result, None);
}

fn btt_fired_bullet_survives_an_empty_current_ring() {
    use crate::engine::seams::article_pool::read as projectile_pool;
    // Trace2 Fox: pool slot1 is active kind1/id10010000, absent from the current ring.
    // Native constructor33b98b0 and post-ATTACK holder snapshot prove this inline layout.
    let base = 0x8000_0000;
    let mut owner = [0usize; 0xa0 / 8];
    let mut module = [0usize; 0x248 / 8];
    let mut holder = [0usize; 0x238 / 8];
    let mut article = [base + 0x5186a58];
    owner[0x98 / 8] = module.as_ptr() as usize;
    module[0] = base + 0x4f6a230;
    module[0x240 / 8] = holder.as_ptr() as usize;
    holder[0] = base + 0x4f626e8;
    holder[1] = 64;
    holder[2] = 2;
    holder[3] = holder.as_ptr() as usize + 0x20;
    holder[5] = article.as_ptr() as usize; // slot0 empty, slot1 the fired bullet.
    let owner_at = owner.as_ptr() as usize;
    let pool = || unsafe { projectile_pool(owner_at, base) };
    let read = |_: usize| {
        let mut hits = [Hit::default(); crate::model::hitbox::SLOTS as usize];
        hits[0] = Hit([20.0, 15.0, 0.0], [24.0, 15.0, 0.0], 1.0, 3.0);
        Some((hits, 1))
    };
    assert!(!projectile_breaks(Search::Deepest, eggs::ANY, false, [22.0, 15.0], [], |_, _| 0, read).is_some(), "the old ring-only census misses");
    assert!(projectile_breaks(Search::Deepest, eggs::ANY, false, [22.0, 15.0], pool().into_iter().flatten(), |_, _| 0, read).is_some());
    assert!(!projectile_breaks(Search::Deepest, eggs::ANY, false, [22.0, 15.0], pool().into_iter().flatten(), |_, _| 0, |_| None).is_some(), "inactive pooled objects supply no attack");
    assert!(!projectile_breaks(Search::Deepest, eggs::ANY, false, [22.0, 15.0], pool().into_iter().flatten(), |_, _| 0, |at| {
        let (mut hits, n) = read(at).unwrap();
        hits[0].3 = 0.0;
        Some((hits, n))
    }).is_some(), "a zero-damage windbox does not break targets");
    for field in [0, 1, 2, 3] {
        let saved = holder[field];
        holder[field] = match field { 2 => 65, _ => 0 };
        assert!(unsafe { projectile_pool(owner.as_ptr() as usize, base) }.iter().all(Option::is_none), "reject malformed holder field {field}");
        holder[field] = saved;
    }
    article[0] ^= 1;
    assert_ne!(article[0], base + 0x5186a58);
    assert!(pool().iter().all(Option::is_none), "unknown article type is never handed to the native ID getter");
    article[0] ^= 1;
    assert_eq!(article[0], base + 0x5186a58);
    assert!(pool().iter().any(Option::is_some));
    module[0] ^= 1;
    assert_ne!(module[0], base + 0x4f6a230);
    assert!(pool().iter().all(Option::is_none), "wrong ArticleModule type is never followed");
}

/// Frozen ffd2f74a cursor arithmetic, independent of the extracted helper (including its addition order).
fn btt_placing_motion_matches_original_bytes() {
    fn original(p: &Pad, was: u16, age: &mut u8) -> ([f32; 2], [f32; 2]) {
        let down = |k: u8| p.held & bit(k) != 0;
        let pad = p.held & DPAD;
        *age = age.saturating_add(1) * u8::from(pad != 0 && pad == was & DPAD);
        let repeat = *age == 0 || *age >= 15 && *age % 2 == 1;
        let step = f32::from(pad != 0 && !down(ZL) && !down(B) && repeat);
        let unit = [[DPAD_RIGHT, DPAD_LEFT], [DPAD_UP, DPAD_DOWN]].map(|[hi, lo]| step * (f32::from(down(hi)) - f32::from(down(lo))));
        let tilt = [0, 1].map(|i| p.stick[i] * 2.0 * f32::from(p.stick[i].abs() >= 0.3));
        (tilt, unit)
    }
    let bytes = |v: [f32; 2]| v.map(f32::to_bits);
    for mask in 0..16 {
        let pad = [DPAD_RIGHT, DPAD_LEFT, DPAD_UP, DPAD_DOWN].into_iter().enumerate()
            .filter(|(i, _)| mask & (1 << i) != 0).fold(0, |held, (_, key)| held | bit(key));
        for modifiers in [0, bit(B), bit(ZL), bit(B) | bit(ZL)] {
            for was in [0, pad, DPAD] {
                for age in 0..=u8::MAX {
                    for stick in [[0.0, 0.0], [1.0, -1.0], [-0.3, 0.3], [-0.29999, 0.29999], [-0.0, 0.3], [0.2, -0.4]] {
                        let p = Pad { held: pad | modifiers, stick, ..Pad::default() };
                        let (mut expected_age, mut parts_age, mut motion_age) = (age, age, age);
                        let (tilt, unit) = original(&p, was, &mut expected_age);
                        let (actual_tilt, actual_unit) = placing_parts(&p, was, &mut parts_age);
                        let motion = placing_motion(&p, was, &mut motion_age);
                        assert_eq!((parts_age, motion_age), (expected_age, expected_age));
                        assert_eq!((bytes(actual_tilt), bytes(actual_unit)), (bytes(tilt), bytes(unit)));
                        assert_eq!(bytes(motion), bytes([0, 1].map(|i| tilt[i] + unit[i])));
                        for cursor in [-0.0, 0.0, 10.1, 100.0] {
                            assert_eq!(bytes([0, 1].map(|i| cursor + actual_tilt[i] + actual_unit[i])),
                                bytes([0, 1].map(|i| cursor + tilt[i] + unit[i])));
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn purple_kind_and_red_requirement() {
    let mut s = Sim::placing();
    s.tap(&[X]);
    assert_eq!((s.btt.phase(), s.text()), (Phase::Placing, "Next: purple, don't break".into()));
    assert!(s.btt.look().iter().flatten().any(|(_, look)| look.picture == EggPicture::Cursor && look.purple));
    s.tap(&[A]);
    assert!(s.btt.look()[0].unwrap().1.purple);
    s.tap(&[PLUS]);
    assert_eq!((s.btt.phase(), s.text()), (Phase::Placing, "Place at least one red target".into()));
    s.tap(&[X]);
    assert_eq!(s.text(), "Next: red");
    s.place_at(20.0, 15.0);
    assert!(!s.btt.look()[1].unwrap().1.purple);
    s.tap(&[PLUS]);
    assert_eq!(s.btt.phase(), Phase::Ready);
    assert!(s.btt.take_reload());
    assert!(!s.btt.take_reload());
}

#[test]
fn purple_break_restarts_and_reds_win() {
    let mut s = Sim::placing();
    s.place_at(-20.0, 15.0);
    s.tap(&[X]);
    s.place_at(0.0, 15.0);
    s.tap(&[X]);
    s.place_at(20.0, 15.0);
    s.tap(&[PLUS]);
    assert!(s.btt.take_reload());
    s.tap(&[A]);
    assert_eq!(s.btt.pass_indexed(true, |i, _| i == 0), 1);
    assert_eq!(s.btt.pass_indexed(true, |i, _| i == 1), 1);
    assert_eq!((s.btt.phase(), s.btt.broken, s.btt.frames), (Phase::Ready, 0, 0));
    assert_eq!(s.text(), "Purple target broken: start over");
    assert_eq!(count(&s.btt, EggPicture::Cracked), 1);
    assert!(s.btt.take_reload());
    assert!(!s.btt.take_reload());
    s.tap(&[A]);
    assert_eq!(s.btt.pass_indexed(true, |i, _| i != 1), 2);
    assert_eq!(s.btt.phase(), Phase::Done);
    assert!(s.text().starts_with("Done! 2 in "));
    assert!(s.btt.look().iter().flatten().any(|(_, look)| look.picture == EggPicture::Whole && look.purple));
    countdown(&mut s.btt);
    assert!(s.btt.take_reload());
    assert!(!s.btt.take_reload());
}

#[test]
fn reload_on_start_but_not_native_reset_or_stage_entry() {
    let mut s = ready_with_three();
    assert!(s.btt.take_reload());
    assert!(!s.btt.take_reload());
    s.btt.close_menu(true, false);
    assert!(s.btt.take_reload());
    assert!(!s.btt.take_reload());
    s.btt.reset();
    assert!(!s.btt.take_reload());
    s.btt.enter(11);
    s.btt.enter(10);
    assert!(!s.btt.take_reload());
}

#[test]
fn thirty_targets_and_undo_clear_kinds() {
    let mut s = Sim::placing();
    s.tap(&[X]);
    s.tap(&[A]);
    s.tap(&[B]);
    s.tap(&[X]);
    s.tap(&[A]);
    assert!(!s.btt.look()[0].unwrap().1.purple);
    s.tap(&[X]);
    s.place_at(20.0, 15.0);
    assert!(s.btt.look()[1].unwrap().1.purple);
    s.tap(&[Y]);
    s.tap(&[Y]);
    s.tap(&[X]);
    for i in 0..31 {
        s.btt.cursor = [-80.0 + (i % 9) as f32 * 20.0, 10.0 + (i / 9) as f32 * 12.0];
        s.tap(&[A]);
        assert_eq!(s.btt.layout().len(), (i + 1).min(30));
    }
    assert_eq!(s.text(), "30 targets: B removes a target");
    assert!(s.btt.look().iter().flatten().all(|(_, look)| !look.purple));
}

#[test]
fn session_best_separates_target_kinds() {
    let at = [[0.0, 15.0], [20.0, 15.0]];
    let old_key = 2u64.wrapping_add(30u64.wrapping_mul(0xC2B2_AE3D_27D4_EB4F))
        .wrapping_add(40u64.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 30u64.wrapping_mul(0xC2B2_AE3D_27D4_EB4F));
    assert_eq!(key(&at, 0), old_key);
    assert_ne!(key(&at, 0), key(&at, 2));
    let mut s = Sim::placing();
    s.place_at(0.0, 15.0);
    s.place_at(20.0, 15.0);
    s.tap(&[PLUS]);
    s.tap(&[A]);
    for _ in 0..5 { s.btt.pass(true, |_| false); }
    s.btt.pass(true, |_| true);
    let red_best = s.btt.top;
    s.btt.purple = 2;
    s.btt.close_menu(true, false);
    s.tap(&[A]);
    for _ in 0..9 { s.btt.pass(true, |_| false); }
    s.btt.pass_indexed(true, |i, _| i == 0);
    assert!(s.btt.top > red_best);
    assert_eq!(crate::model::practice_games::best_time(&s.btt.best, old_key), Some(red_best));
}

#[test]
fn plus_is_consumed_in_placing_through_release() {
    use crate::model::chords::{self, bit, logical_set, Sample};
    let source = include_str!("../runtime/features/chords.rs");
    assert!(source.contains("if modal || accepted || btt_placing"));
    assert!(source.contains("|| handback & chords::bit::PLUS_MASK != 0"));
    let sample = Sample::of(5, bit::PLUS, bit::PLUS);
    assert_ne!(sample.pressed & (1 << PLUS), 0);
    assert_eq!(chords::Detector::new().take_placing(), (false, false));
    assert_ne!(logical_set(5, bit::PLUS) & (1 << PLUS), 0);
    let (kept, left) = chords::modal_plus(0, [bit::PLUS, 0, bit::PLUS, 0]);
    assert_eq!((left[0] | left[2] | left[3]) & bit::PLUS, 0);
    let (_, still_left) = chords::modal_plus(kept, left);
    assert_eq!((still_left[0] | still_left[2] | still_left[3]) & bit::PLUS, 0);
}

#[test]
fn reload_wiring_orders_layout_asks_before_race_loads() {
    let source = include_str!("../runtime/features/btt.rs");
    for (start, end) in [("pub unsafe fn poll(", "fn dispatch("), ("unsafe fn pass(", "fn load_course_for_play(")] {
        let body = source.split_once(start).unwrap().1.split_once(end).unwrap().0;
        assert!(body.contains("dispatch(&mut mode, "));
    }
    let dispatch = source.split_once("fn dispatch(").unwrap().1.split_once("fn editor_pictures(").unwrap().0;
    assert!(dispatch.find("mode.take_ask()").unwrap() < dispatch.find("ASKS.post((course_epoch(), Ask::Race(ticket)))").unwrap());
    assert!(dispatch.contains("mode.pending_hot().is_none() && course_snapshot_ready() && mode.take_reload() && on()") && dispatch.contains("if reload && START_SAVE.load"));
    let gate = CourseStart::new();
    let old = gate.queue();
    gate.cancel();
    let new = gate.queue();
    assert!(!gate.advance(old));
    for step in 0..3 { assert!(gate.advance(new + step)); }
    gate.finish(old + 3);
    assert_eq!(gate.state(), new + 3);
    gate.finish(new + 3);
    assert_eq!(gate.state() & CourseStart::MASK, 0);
}

#[test]
fn btt_snap_borrows_the_completed_tech_walk_and_picker() {
    let btt = include_str!("../runtime/features/btt.rs");
    let poll = btt.split_once("pub unsafe fn poll(").unwrap().1
        .split_once("fn stop_trace_pen(").unwrap().0;
    let pass = btt.split_once("unsafe fn pass(").unwrap().1
        .split_once("fn load_course_for_play(").unwrap().0;
    let scan = pass.find("tech::snap_scan(").expect("the admitted fighter pass must step the snap walk");
    assert!(pass[..scan].contains("owns_terrain_pass(at, stage)"));
    assert!(pass[..scan].contains("Phase::Placing"));
    assert!(!poll.contains("tech::snap_scan("));
    assert!(poll.contains("tech::snap_hover("));

    let tech = include_str!("../runtime/features/tech.rs");
    let floors = tech.split_once("unsafe fn floors(").unwrap().1
        .split_once("unsafe fn snap_scan(").unwrap().0;
    let scan = tech.split_once("unsafe fn snap_scan(").unwrap().1
        .split_once("fn snap_hover(").unwrap().0;
    assert!(floors.contains("advance_surface_walk(") && scan.contains("advance_surface_walk("));
    let hover = tech.split_once("fn snap_hover(").unwrap().1
        .split_once("pub unsafe fn init(").unwrap().0;
    assert!(hover.contains("VIEW.try_lock()"));
    assert!(hover.contains("RESET_OUTLINE"));
    assert!(hover.contains("view.discovery.walked(&view.surfaces)"));
    assert!(hover.contains("btt_terrain::snap_surface("));
    let terrain = include_str!("btt_terrain.rs");
    let proof = terrain.split_once("fn snap_surface(").unwrap().1
        .split_once("fn signed_edge(").unwrap().0;
    assert!(proof.contains("picker::project_hover(") && proof.contains("shallow_side("));
    assert!(!hover.contains("natives::") && !hover.contains("NativeSource"));

    let picker = include_str!("tech/picker.rs");
    let feed = picker.split_once("pub fn feed(").unwrap().1
        .split_once("pub fn placing_motion(").unwrap().0;
    assert!(feed.contains("project_hover("));
}

#[test]
fn held_save_wiring_checks_original_snapshots_before_load_and_fences_stale_writes() {
    let source = include_str!("../runtime/features/btt.rs");
    let step = source.split_once("fn publish_step(").unwrap().1
        .split_once("static POST_SIM_ATTEMPT").unwrap().0;
    assert!(step.contains("let held_save = ASKS.has_held()"));
    assert!(step.contains("mode.placement_pending() || held_save"));
    assert!(step.contains("terrain_pending || mode.cursor_move_pending()"));
    assert!(step.contains("super::game_speed::current() == crate::model::game_speed::Speed::OneFrame"));
    assert!(step.contains("PATH_STEP.store(if permit { STEP_NEEDED | prompt }"));
    let hud = source.split_once("pub fn hud()").unwrap().1.split_once("pub fn stage()").unwrap().0;
    assert!(hud.contains("step_notice(&mode)"));
    let poll = source.split_once("pub unsafe fn poll(").unwrap().1.split_once("fn stop_trace_pen(").unwrap().0;
    assert!(poll.rfind("dispatch(&mut mode, true, save_at)").unwrap()
        < poll.rfind("publish_path_input(&mode, true)").unwrap());
    let check = source.split_once("unsafe fn check_placements_live(").unwrap().1
        .split_once("unsafe fn pass(").unwrap().0;
    let save = check.find("ask.check_save(|point| check(point, None))").unwrap();
    let live = check.find("mode.check_placements_with(").unwrap();
    assert!(check.find("*epoch != save_at").unwrap() < save && save < live);

    let pass = source.split_once("unsafe fn pass(").unwrap().1
        .split_once("fn load_course_for_play(").unwrap().0;
    let warm = pass.find("btt::warm_placement_outline(facts, editing, owns_terrain_pass(at, stage))").unwrap();
    let prepare = pass.find("super::egg_zone::prepare_body(at, stage)").unwrap();
    assert!(warm < prepare && pass[warm..prepare].contains('{'));
    assert!(pass[..warm].trim_end().ends_with("if blast.is_some() &&"));
    let native = pass.find("check_placements_live(&mut mode").unwrap();
    let movement = pass.find("move_cursor_live(&mut mode, at, stage, save_at)").unwrap();
    assert!(pass[..movement].contains("&& owns_terrain_pass(at, stage)"));
    assert!(native < movement);
    assert!(!poll.contains("move_cursor_live("));
    let owner = source.split_once("fn owns_terrain_pass(").unwrap().1
        .split_once("fn certify_loaded_terrain(").unwrap().0;
    assert!(owner.contains("natives::module_accessor(0)"));
    let load = pass.find("commit_hot_load(&mut mode").unwrap();
    let trace = pass.find("mode.sample_path_cursor(true").unwrap();
    assert!(pass.find("BTT.try_lock()").unwrap() < native && native < load && load < trace);

    let writer = source.split_once("pub(super) fn service(").unwrap().1;
    assert!(writer.find("if !ask.save_needs_check() && epoch == save_epoch()").unwrap()
        < writer.find("btt::save_new_with_paths").unwrap());
    assert!(writer.contains("Ask::Save(..) | Ask::Discard => Ok(())"));
}

#[test]
fn course_save_wiring_records_and_rebinds_after_use() {
    let source = include_str!("../runtime/features/btt.rs");
    let service = source.split_once("pub(super) fn service(").unwrap().1;
    let save = service.split_once("Ask::Save(").unwrap().1.split_once("Ask::Use(").unwrap().0;
    assert!(save.find("START_SAVE.load(Ordering::Acquire)").unwrap() < save.find("rr_host::bound_id(root)").unwrap());
    assert!(save.contains(".then(||"));
    let use_arm = service.split_once("Ask::Use(").unwrap().1.split_once("Ask::Delete(").unwrap().0;
    assert!(use_arm.contains("load_course_for_play(root, id.as_str(), stage, stamp, epoch)"));
    let worker_load = source.split_once("fn load_course_for_play(").unwrap().1.split_once("fn note_load_order(").unwrap().0;
    let load = worker_load.find("btt::finish_layout_use(root, id, course_stage, stamp)?").unwrap();
    let bind = worker_load.find("rr_host::bind_named(root, save)").unwrap();
    let epoch = worker_load.find("stage() == course_stage && course_epoch() == epoch").unwrap();
    assert!(load < epoch && epoch < bind && bind < worker_load.find("Ok(layout)").unwrap());
    assert!(worker_load.contains("layout.start_save.as_deref()"));
    assert!(!worker_load.contains(".load("));

    let menu_load = source.split_once("CourseCommand::Menu(CourseAction::Load(id)) =>").unwrap().1.split_once("CourseCommand::Path(").unwrap().0;
    let snapshot = menu_load.find("btt::load_candidate(root, file, request.stage)").unwrap();
    let rules = menu_load.find("intern_layout(&layout)").unwrap();
    let geometry = menu_load.find("hot_layout(file, &layout, rules)").unwrap();
    assert!(snapshot < rules && rules < geometry);
    assert!(!menu_load.contains("load_course_for_play("));

    let adopt = source.split_once("fn apply_course_changes(").unwrap().1.split_once("unsafe fn score_attempt(").unwrap().0;
    let check = adopt.find("check_loaded_terrain(mode, &hot, request.epoch, &certify)").unwrap();
    let reject = adopt.find("if check == CourseCheck::Reject").unwrap();
    let accepted = adopt.find("mode.apply_used_layout(hot)").unwrap();
    assert!(check < reject && reject < accepted);

    let layouts = include_str!("../runtime/ui/layouts.rs");
    let own = layouts.split_once("impl SavedList for BttLayouts").unwrap().1.split_once("impl Ui").unwrap().0;
    let (other_actions, use_action) = own.split_once("fn saved_use(").unwrap();
    assert!(use_action.contains("use_course("));
    assert!(!other_actions.contains("use_course("));
}

fn layout_at_file_limit() -> Layout {
    let mut layout = Layout {
        schema_version: 3, name: "N".to_owned(), stage: 10, used: 9, targets: vec![[0.0, 15.0]],
        purple: Vec::new(), start_save: None, paths: None,
        precision: CoursePrecision {
            selections: Vec::new(),
            options: CourseOptions { flash: true, counters: true, random: false, any_hit: false },
        },
    };
    let size = |layout: &Layout| serde_json::to_vec(layout).unwrap().len();
    let max = Layout::LEGACY_FILE_BYTES as usize;
    for number in 0.. {
        layout.precision.selections.push(CourseSelection {
            key: TraceKey { kind: 8, motion: 0x1234, slot: 1, part: 0, line: 0x12ab_0000_0000 + u64::from(number), ordinal: 0 },
            number,
        });
        if size(&layout) > max {
            layout.precision.selections.pop();
            break;
        }
    }
    let remainder = max - size(&layout);
    layout.name.push_str(&"🎯".repeat(remainder / 4));
    layout.name.push_str(&"x".repeat(remainder % 4));
    assert_eq!(size(&layout), max);
    layout.validate().unwrap();
    layout
}

#[test]
fn loading_a_full_course_preserves_the_file_when_its_use_stamp_grows() {
    let root = crate::test_scratch::Scratch::new("btt-full-load");
    let layout = layout_at_file_limit();
    let id = library(root.path()).save_new(&layout).unwrap();
    let file = root.join(DIR).join(format!("{id}.json"));
    let original = std::fs::read(&file).unwrap();

    assert_eq!(
        use_file(root.path(), &id, None).unwrap(),
        LayoutUse::OrderUnchanged,
        "a valid course remains usable at the size limit",
    );
    assert_eq!(std::fs::read(&file).unwrap(), original, "the larger use stamp must not rewrite the file");
    assert_eq!(library(root.path()).load(&id).unwrap(), layout);

    let invalid = root.join(DIR).join("oversized.json");
    let mut oversized = original;
    oversized.push(b' ');
    std::fs::write(&invalid, oversized).unwrap();
    assert!(matches!(use_file(root.path(), "oversized", None), Err(StoreError::FileTooLarge { .. })));
}

#[test]
fn playing_a_layout_qualifies_one_snapshot_before_changing_its_order() {
    let root = crate::test_scratch::Scratch::new("btt-load-snapshot");
    let store = library(root.path());
    let mut selected = layout_at_file_limit();
    selected.precision.selections.pop().unwrap();
    selected.name = "Precise course".to_owned();
    selected.start_save = Some("one-start".to_owned());
    let id = store.save_new(&selected).unwrap();
    let file = root.join(DIR).join(format!("{id}.json"));
    let original = std::fs::read(&file).unwrap();
    let mut other = selected.clone();
    other.name = "Unrelated layout".to_owned();
    other.stage = 20;
    other.used = 18;
    store.save_new(&other).unwrap();

    let before = crate::model::store::file_reads();
    assert!(matches!(load_for_use(root.path(), &id, Some(20)), Err(StoreError::NotFound(rejected)) if rejected == id));
    assert_eq!(crate::model::store::file_reads() - before, 1);
    assert_eq!(std::fs::read(&file).unwrap(), original);

    let before = crate::model::store::file_reads();
    let (snapshot, recency) = load_for_use(root.path(), &id, Some(10)).unwrap();
    assert_eq!(crate::model::store::file_reads() - before, 2, "one selected file read plus one other layout for recency");
    assert_eq!(recency, LayoutUse::Updated);
    selected.used = 19;
    assert_eq!(snapshot, selected);
    assert_eq!(store.load(&id).unwrap(), snapshot);
}

#[test]
fn full_course_size_checks_include_targets_and_the_name() {
    let root = crate::test_scratch::Scratch::new("btt-full-save");
    let layout = layout_at_file_limit();
    let store = library(root.path());
    let id = store.save_new(&layout).unwrap();
    let file = root.join(DIR).join(format!("{id}.json"));
    let original = std::fs::read(&file).unwrap();
    let targets = [[123.4, 56.7]; MAX];
    assert!(matches!(
        save_new_with_precision(root.path(), 10, "Battlefield", &targets, 0, None, &layout.precision),
        Err(StoreError::FileTooLarge { max: 4096, .. }),
    ));
    assert!(matches!(
        use_file(root.path(), &id, Some(&"🎯".repeat(NAME_CHARS))),
        Err(StoreError::FileTooLarge { max: 4096, .. }),
    ));
    assert_eq!(std::fs::read(file).unwrap(), original);
    assert_eq!(all(root.path()).0.len(), 1, "neither rejected write creates another course");
}

#[test]
fn precision_course_handles_follow_load_save_retry_and_stage_return() {
    let mut sim = Sim::placing();
    let mut first = hot("precision", "Precision", &[[0.0, 15.0]]);
    let mut bank = CourseRuleBank::new();
    let precision = CoursePrecision {
        selections: vec![CourseSelection {
            key: crate::model::trace_hit::TraceKey { kind: 8, motion: 0x1234, slot: 1, part: 0, line: 0x5678, ordinal: 0 },
            number: 1,
        }],
        options: CourseOptions { flash: true, counters: false, random: false, any_hit: false },
    };
    first.rules = bank.intern(&precision);
    sim.btt.adopt(five_of(&[first]), SaveReceipt::Listed);
    assert_eq!(sim.btt.course_rules(), RuleHandle::ANY, "adopting hot files is no load");
    sim.chord(false);
    assert_eq!(sim.btt.course_rules(), first.rules);
    sim.chord(true);
    assert!(matches!(sim.btt.take_ask(), Some(Ask::Save(10, 1, _, 0, rules, _, 0)) if rules == first.rules));
    sim.tap(&[PLUS]);
    sim.btt.reset();
    assert_eq!(sim.btt.course_rules(), first.rules);
    sim.btt.enter(20);
    assert_eq!(sim.btt.course_rules(), RuleHandle::ANY);
    sim.btt.enter(10);
    assert_eq!(sim.btt.course_rules(), first.rules);

    sim.btt.apply(hot("legacy", "Any", &[[1.0, 15.0]]));
    assert_eq!(sim.btt.course_rules(), RuleHandle::ANY);
}

#[test]
fn reclaiming_course_rules_keeps_all_durable_roots_and_drops_old_edits() {
    let mut bank = CourseRuleBank::new();
    let mut sim = Sim::placing();
    let mut intern = |number| bank.intern(&CoursePrecision {
        selections: vec![CourseSelection {
            key: TraceKey { kind: 8, motion: 0x1234, slot: 1, part: 0, line: u64::from(number), ordinal: 0 },
            number,
        }],
        options: CourseOptions::default(),
    });
    let kept = intern(1);
    let pending_save = intern(2);
    let active = intern(3);
    let adopted = intern(4);
    let published = intern(5);
    let reply = intern(6);
    let obsolete = (7..200).map(intern).collect::<Vec<_>>();

    sim.btt.replace_course_rules(kept);
    sim.btt.enter(20);
    sim.btt.replace_course_rules(pending_save);
    sim.place_at(0.0, 15.0);
    sim.chord(true);
    sim.btt.replace_course_rules(active);
    let mut saved = hot("saved", "Saved", &[[1.0, 15.0]]);
    saved.rules = adopted;
    sim.btt.adopt(five_of(&[saved]), SaveReceipt::Listed);

    let game = sim.btt.course_rule_roots();
    assert!(game.contains(&kept));
    assert!(game.contains(&pending_save));
    assert!(game.contains(&active));
    assert!(game.contains(&adopted));
    let retained = [kept, pending_save, active, adopted, published, reply];
    let worker_only = [published, reply];
    bank.retain_live(|handle| game.contains(&handle) || worker_only.contains(&handle));
    for (number, handle) in (1..=6).zip(retained) {
        assert_eq!(bank.get(handle).unwrap().selections[0].number, number);
    }
    assert!(obsolete.iter().all(|handle| bank.get(*handle).is_none()));
    assert_eq!(bank.len(), retained.len());
    let new = bank.intern(&CoursePrecision {
        selections: vec![],
        options: CourseOptions { random: true, ..CourseOptions::default() },
    });
    assert!(!obsolete.contains(&new));
    assert_eq!(bank.get(RuleHandle::ANY), Some(&ANY_PRECISION));
}

#[test]
fn course_rule_sweep_never_acquires_the_game_owned_lock_on_the_writer() {
    let runtime = include_str!("../runtime/features/btt.rs");
    let game = runtime.split_once("fn publish_course_roots(").unwrap().1.split_once("fn request_course_roots(").unwrap().0;
    let pending = game.find("ASKS.has_pending()").unwrap();
    let claim = game.find("COURSE_ROOT_REQUEST.compare_exchange(").unwrap();
    let snapshot = game.find("mode.course_rule_roots()").unwrap();
    let post = game.find("COURSE_ROOT_READY.post(").unwrap();
    assert!(pending < claim && claim < snapshot && snapshot < post);
    let dispatch = runtime.split_once("fn dispatch(").unwrap().1.split_once("fn editor_pictures(").unwrap().0;
    assert!(dispatch.find("ASKS.post(").unwrap() < dispatch.find("publish_course_roots(mode)").unwrap());

    let writer = runtime.split_once("fn request_course_roots(").unwrap().1.split_once("enum Contact").unwrap().0;
    assert!(!writer.contains("BTT.lock(") && !writer.contains("BTT.try_lock("));
    let request = writer.split_once("fn reclaim_course_rules(").unwrap().0;
    assert!(request.find("COURSE_REPLIES.lock()").unwrap() < request.find("COURSE_ROOT_REQUEST.store(").unwrap());
    let reclaim = writer.split_once("fn reclaim_course_rules(").unwrap().1.split_once("pub(super) fn service(").unwrap().0;
    assert!(reclaim.find("COURSE_ROOT_REQUEST.store(0,").unwrap() < reclaim.find("COURSE_ROOT_READY.drain(").unwrap());
    assert!(reclaim.contains("generation == sweep.generation"));
    for roots in ["previous_hot", "current_hot"] {
        assert!(reclaim.contains(&format!("sweep.{roots}.contains(&Some(handle))")));
    }
    let publish = writer.split_once("fn publish_hot_five(").unwrap().1;
    let retire = publish.find("sweep.previous_hot = sweep.current_hot;").unwrap();
    let keep = publish.find("sweep.current_hot = five.each_ref()").unwrap();
    assert!(retire < keep && keep < publish.find("RESULT.publish(").unwrap());
    let service = writer.split_once("pub(super) fn service(").unwrap().1;
    assert!(service.find("ASKS.drain(").unwrap() < service.find("reclaim_course_rules(sweep)").unwrap());
    assert!(service.find("reclaim_course_rules(sweep)").unwrap() < service.find("service_course_requests(root)").unwrap());
}

#[test]
fn precision_course_best_uses_rules_options_and_attempt_assignments() {
    let mut sim = Sim::placing();
    sim.place_at(0.0, 15.0);
    sim.tap(&[PLUS]);
    let rules = CoursePrecision {
        selections: vec![CourseSelection {
            key: crate::model::trace_hit::TraceKey { kind: 8, motion: 0x1234, slot: 1, part: 0, line: 0x5678, ordinal: 0 },
            number: 1,
        }],
        options: CourseOptions { flash: true, counters: true, random: true, any_hit: false },
    };
    let mut changed = rules.clone();
    changed.options.flash = false;
    assert_ne!(rules.signature(), changed.signature());
    changed = rules.clone();
    changed.selections[0].key.line += 1;
    assert_ne!(rules.signature(), changed.signature());

    sim.btt.set_attempt_signatures(rules.signature(), 0x1111);
    sim.tap(&[A]);
    for _ in 0..7 { sim.btt.pass(true, |_| false); }
    assert_eq!(sim.btt.pass(true, |_| true), 1);
    assert_eq!(sim.btt.practice_fields().best, Some(8));
    sim.btt.reset();
    assert_eq!(sim.btt.practice_fields().best, Some(8), "Retry retains its assignment identity");
    sim.btt.set_attempt_signatures(rules.signature(), 0x2222);
    assert_eq!(sim.btt.practice_fields().best, None, "a fresh assignment has a distinct record");
    sim.btt.set_attempt_signatures(changed.signature(), 0x1111);
    assert_eq!(sim.btt.practice_fields().best, None);
    sim.btt.set_attempt_signatures(rules.signature(), 0x1111);
    assert_eq!(sim.btt.practice_fields().best, Some(8));
}

#[test]
fn precision_course_queue_holds_through_each_accepted_edit() {
    let fence = CourseFence::new();
    assert!(!fence.pending());
    for _ in 0..CourseFence::CAPACITY { assert!(fence.begin()); }
    assert!(!fence.begin(), "a full queue leaves its accepted transitions in place");
    for _ in 1..CourseFence::CAPACITY {
        fence.complete();
        assert!(fence.pending(), "each outstanding edit holds scoring closed");
    }
    fence.complete();
    assert!(!fence.pending());
    assert!(fence.begin(), "the next edit can use the released capacity");
    fence.complete();

    let runtime = include_str!("../runtime/features/btt.rs");
    let publisher = runtime.split_once("fn publish_course_rules(").unwrap().1.split_once("pub fn selected_number(").unwrap().0;
    assert!(publisher.contains("COURSE_REFRESH.store(true, Ordering::Release);"));
    assert!(publisher.contains("COURSE_FENCE.complete();\n    wake_course_menu();"));
    assert!(publisher.contains("OPEN.load(Ordering::Acquire) && course_snapshot_ready()"));
}

/// The cases of this module in one table.
#[test]
fn case_table() {
    crate::test_table::run(&[
        ("btt_rows_and_help", btt_rows_and_help as fn()),
        ("btt_placing_inputs", btt_placing_inputs as fn()),
        ("btt_overlap_rule_is_strict_at_apart", btt_overlap_rule_is_strict_at_apart as fn()),
        ("btt_cursor_clamps_only_to_blast_bounds", btt_cursor_clamps_only_to_blast_bounds as fn()),
        ("btt_placement_cursor_uses_the_same_solid_boundary_while_held", btt_placement_cursor_uses_the_same_solid_boundary_while_held as fn()),
        ("btt_cursor_stays_free_when_blast_bounds_are_unreadable", btt_cursor_stays_free_when_blast_bounds_are_unreadable as fn()),
        ("btt_ready_waits_for_input", btt_ready_waits_for_input as fn()),
        ("btt_run_and_best", btt_run_and_best as fn()),
        ("btt_restart", btt_restart as fn()),
        ("btt_layout_per_stage", btt_layout_per_stage as fn()),
        ("layout_save_makes_a_new_file_never_overwrites", layout_save_makes_a_new_file_never_overwrites as fn()),
        ("held_save_snapshots_survive_undo_and_load_in_input_order", held_save_snapshots_survive_undo_and_load_in_input_order as fn()),
        ("layout_load_puts_the_targets_back", layout_load_puts_the_targets_back as fn()),
        ("layout_chords_step_the_hot_five", layout_chords_step_the_hot_five as fn()),
        ("btt_pictures", btt_pictures as fn()),
        ("btt_notice_reports_each_change", btt_notice_reports_each_change as fn()),
        ("btt_notice_reposts_after_off", btt_notice_reposts_after_off as fn()),
        ("btt_clock_keeper", btt_clock_keeper as fn()),
        ("result_clock_matches_btt_done_boundary_matrix", result_clock_matches_btt_done_boundary_matrix as fn()),
        ("btt_shared_countdown_holds_pauses_and_finishes_once", btt_shared_countdown_holds_pauses_and_finishes_once as fn()),
        ("btt_unfinished_attempt_does_not_create_best", btt_unfinished_attempt_does_not_create_best as fn()),
        ("btt_best_pool_retains_sixteen_fifo_layouts", btt_best_pool_retains_sixteen_fifo_layouts as fn()),
        ("btt_compact_hud_geometry", btt_compact_hud_geometry as fn()),
        ("btt_compact_hud_text", btt_compact_hud_text as fn()),
        ("placement_certifies_each_held_target_in_order_without_snapping", placement_certifies_each_held_target_in_order_without_snapping as fn()),
        ("btt_placing_motion_matches_original_bytes", btt_placing_motion_matches_original_bytes as fn()),
        ("btt_projectiles_use_owned_native_hits", btt_projectiles_use_owned_native_hits as fn()),
        ("projectile_grade_needs_owner", projectile_grade_needs_owner as fn()),
        ("projectile_breaks_stops_at_first_when_boolean", projectile_breaks_stops_at_first_when_boolean as fn()),
        ("btt_projectile_with_helper_break_is_graded", btt_projectile_with_helper_break_is_graded as fn()),
        ("btt_helper_only_break_has_no_grade", btt_helper_only_break_has_no_grade as fn()),
        ("btt_projectile_miss_has_no_break", btt_projectile_miss_has_no_break as fn()),
        ("btt_fired_bullet_survives_an_empty_current_ring", btt_fired_bullet_survives_an_empty_current_ring as fn()),
    ]);
}

#[test]
fn btt_path_spike_requires_an_explicit_empty_start() {
    let mut mode = Btt::IDLE;
    let anchor = [-0.0f32, 15.125];
    assert!(!mode.start_path_spike(anchor));
    mode.enter(10);
    mode.close_menu(true, true);
    assert!(mode.layout().is_empty());
    assert!(!mode.start_path_spike([f32::NAN, 0.0]));

    mode.feed(Pad { pressed: bits(&[A]), ..Pad::default() });
    assert!(!mode.start_path_spike(anchor));
    mode.feed(Pad { pressed: bits(&[PLUS]), ..Pad::default() });
    let static_at = mode.layout()[0];
    mode.feed(Pad { pressed: bits(&[A]), ..Pad::default() });
    for tick in [false, true, true] {
        assert_eq!(mode.pass_indexed_with_key(tick, |slot, at, key| {
            assert_eq!((slot, at), (0, static_at));
            assert_eq!(key, (u64::from(at[0].to_bits()) << 32) | u64::from(at[1].to_bits()));
            assert!(!Btt::is_moving_target_key(key));
            None
        }), 0);
    }
    let committed = mode.lockon_targets(false)[0].unwrap();
    let next = mode.lockon_targets(true)[0].unwrap();
    assert_eq!((next.key, next.at), (committed.key, static_at));

    mode.enter(11);
    assert!(mode.start_path_spike(anchor));
    assert_eq!(mode.phase(), Phase::Ready);
    assert_eq!(mode.attempt_change(), Some(AttemptChange::Fresh));
    assert_eq!(mode.course_rules(), RuleHandle::ANY);
    assert_eq!(mode.red_mask(), 1);
    assert_eq!(mode.layout()[0].map(f32::to_bits), anchor.map(f32::to_bits));
    assert_eq!(mode.target_position(0).map(f32::to_bits), anchor.map(f32::to_bits));
    assert!(mode.lockon_targets(false).iter().all(Option::is_none));

    mode.enter(10);
    assert_eq!(mode.layout(), &[static_at]);
    mode.enter(11);
    assert!(mode.layout().is_empty());
    assert!(mode.start_path_spike(anchor));
    mode.close_menu(false, false);
    assert_eq!(mode.phase(), Phase::Off);
    assert!(mode.layout().is_empty());
}

#[test]
fn btt_path_spike_keeper_holds_the_committed_sample_and_retry_rekeys() {
    let mut mode = Sim::placing().btt;
    let anchor = [-16.0, 15.125];
    assert!(mode.start_path_spike(anchor));
    mode.attempt_ready();
    mode.pass(true, |_| panic!("Ready cannot score"));
    mode.feed(Pad { pressed: bits(&[A]), ..Pad::default() });

    let first = mode.lockon_targets(true)[0].unwrap();
    assert_eq!(first.at, anchor);
    assert_eq!(mode.path_sample(), Some((0, first.key)));
    for tick in 0..=66 {
        let next = mode.lockon_targets(true)[0].unwrap();
        let x = if tick <= 64 { tick } else { 128 - tick };
        let expected = [anchor[0] + x as f32 * 0.5, anchor[1]];
        assert_eq!((next.key, next.at), (first.key, expected));
        let keeper = mode.keeper(11);
        assert!(keeper);
        assert_eq!(mode.pass_indexed_with_key(keeper, |slot, at, key| {
            assert_eq!((slot, at, key), (0, expected, first.key));
            None
        }), 0);
        for _ in 0..2 {
            mode.feed(Pad::default());
            let keeper = mode.keeper(22);
            assert!(!keeper);
            mode.pass(keeper, |at| {
                assert_eq!(at, expected);
                false
            });
            let picture = mode.sample_simulation_pictures()[0].unwrap();
            assert_eq!((picture.0, picture.1.picture), (expected, EggPicture::Whole));
            assert_eq!(mode.lockon_targets(false)[0].unwrap().at, expected);
            assert_eq!(mode.practice_fields().attempt_frames, Some(tick + 1));
            assert_eq!(mode.path_sample(), Some((tick + 1, first.key)));
        }
    }
    assert_eq!(mode.layout(), &[anchor]);
    mode.reset();
    assert_eq!(mode.phase(), Phase::Ready);
    assert_eq!(mode.editor_pictures().unwrap()[0].unwrap().0, anchor);
    assert_eq!(mode.practice_fields().attempt_frames, Some(0));
    mode.feed(Pad { pressed: bits(&[A]), ..Pad::default() });
    let retry = mode.lockon_targets(false)[0].unwrap();
    assert_eq!(retry.at, anchor);
    assert_ne!(retry.key, first.key);
}

#[test]
fn btt_path_spike_scores_the_sample_and_bursts_at_the_same_centre() {
    let mut mode = Sim::placing().btt;
    let anchor = [-16.0, 15.0];
    assert!(mode.start_path_spike(anchor));
    mode.feed(Pad { pressed: bits(&[A]), ..Pad::default() });
    for _ in 0..17 {
        mode.pass(true, |_| false);
    }

    let old = [anchor[0], anchor[1], 0.0];
    let miss = Hit(old, old, 1.0, 1.0);
    assert_eq!(mode.pass(false, |at| eggs::breaks(eggs::ANY, false, &miss, at)), 0);

    let drawn = mode.sample_simulation_pictures()[0].unwrap().0;
    assert_eq!(drawn, [-8.0, 15.0]);
    let p = [drawn[0], drawn[1], 0.0];
    let hit = Hit(p, p, 1.0, 1.0);
    assert_eq!(mode.pass(false, |at| {
        assert_eq!(at, drawn);
        eggs::breaks(eggs::ANY, false, &hit, at)
    }), 1);
    let burst = mode.sample_simulation_pictures()[0].unwrap();
    assert_eq!((burst.0, burst.1.picture), (drawn, EggPicture::Cracked));
    assert_eq!(mode.phase(), Phase::Done);
    assert_eq!(mode.practice_fields().score, Some(1));
    assert!(mode.lockon_targets(true).iter().all(Option::is_none));
}

#[test]
fn btt_path_helper_break_bursts_at_the_assigned_interval_without_rewinding_the_keeper() {
    let mut mode = Sim::placing().btt;
    let anchor = [-28.0, 6.0];
    assert!(mode.start_path_spike(anchor));
    mode.feed(Pad { pressed: bits(&[A]), ..Pad::default() });

    for _ in 0..136 {
        assert_eq!(mode.pass_indexed_with_key(true, |_, _, _| None), 0);
    }
    let assigned = mode.lockon_targets(false)[0].unwrap();
    assert_eq!(assigned.at, [-24.5, 6.0]);
    assert!(Btt::is_moving_target_key(assigned.key));
    assert_eq!(mode.pass_indexed_with_key(true, |slot, sampled, key| {
        assert_eq!((slot, sampled, key), (0, [-24.0, 6.0], assigned.key));
        Some(assigned.at)
    }), 1);

    assert_eq!(mode.target_position(0), [-24.0, 6.0]);
    assert_eq!(mode.path_sample(), Some((137, assigned.key)));
    assert_eq!(mode.layout(), &[anchor]);
    assert_eq!(mode.practice_fields().score, Some(1));
    let (at, look) = mode.sample_simulation_pictures()[0].unwrap();
    assert_eq!((at, look.picture), (assigned.at, EggPicture::Cracked));
}

#[test]
fn btt_path_spike_does_not_sweep_the_disc_between_samples() {
    use super::motion::MotionPath;

    let mut mode = Sim::placing().btt;
    assert!(mode.start_path_spike([0.0, 15.0]));
    mode.path = Some(MotionPath::new([[0, 0], [20 * 1024, 0]], 20 * 1024));
    mode.feed(Pad { pressed: bits(&[A]), ..Pad::default() });

    let middle = [10.0, 15.0, 0.0];
    let endpoint = [20.0, 15.0, 0.0];
    let miss = Hit(middle, middle, 1.0, 1.0);
    let hit = Hit(endpoint, endpoint, 1.0, 1.0);
    for expected in [[0.0, 15.0], [20.0, 15.0], [0.0, 15.0]] {
        assert_eq!(mode.pass(true, |at| {
            assert_eq!(at, expected);
            assert_eq!(eggs::breaks(eggs::ANY, false, &hit, at), at[0] == 20.0);
            eggs::breaks(eggs::ANY, false, &miss, at)
        }), 0);
    }
}
}
