//! The menu's content: the pages, groups and rows of MENU-DRAFT §2 (draft 9), as static tables. Each
//! row is bound to its setting id in the factory table (`model::factory`); a row whose value is not
//! a plain settings array (a grid, a list, an INI file) names the key or file it edits and is opened
//! as a sub-screen. Everything is `'static`: the model allocates nothing to know its layout.

use super::options as o;
pub use crate::model::practice_games::Game;

/// The pages, in ring order. `Developer` is in the ring only while `developer.ini` enables it (N1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Cpu,
    Saves,
    Recording,
    FightersStages,
    DisplayControls,
    Developer,
}

impl Page {
    /// The ring, with the hidden page last.
    pub const ALL: [Page; 6] =
        [Page::Cpu, Page::Saves, Page::Recording, Page::FightersStages, Page::DisplayControls, Page::Developer];

    /// The stable id written to `last_page`.
    pub const fn id(self) -> &'static str {
        match self {
            Page::Cpu => "cpu",
            Page::Saves => "saves",
            Page::Recording => "recording",
            Page::FightersStages => "fighters_stages",
            Page::DisplayControls => "display_controls",
            Page::Developer => "developer",
        }
    }

    pub const fn title(self) -> &'static str {
        match self {
            Page::Cpu => "CPU",
            Page::Saves => "Saves",
            Page::Recording => "Recording",
            Page::FightersStages => "Fighters & Stages",
            Page::DisplayControls => "Display & Controls",
            Page::Developer => "Developer",
        }
    }

    pub fn from_id(id: &str) -> Option<Page> {
        Page::ALL.into_iter().find(|page| page.id() == id)
    }

    pub const fn index(self) -> usize {
        self as usize
    }
}

/// A section header on a page. An `advanced` group is collapsed until the player opens it. A `sub` group is not a section
/// of the page: it is the sub-screen a practice game's row opens (rc.15 practice menu), and its rows stay rows of the page.
#[derive(Clone, Copy, Debug)]
pub struct Group {
    pub page: Page,
    pub title: &'static str,
    pub advanced: bool,
    pub sub: bool,
}

const fn g(page: Page, title: &'static str) -> Group {
    Group { page, title, advanced: false, sub: false }
}

const fn sub(page: Page, title: &'static str) -> Group {
    Group { sub: true, ..g(page, title) }
}

pub static GROUPS: [Group; 45] = [
    g(Page::Cpu, "Reactions"),
    g(Page::Cpu, "Defence"),
    g(Page::Cpu, "Ledge & Tech"),
    g(Page::Cpu, "Shield"),
    g(Page::Cpu, "Attacks & Movement"),
    g(Page::Cpu, "Player 1 control"),
    g(Page::Saves, "Save states"),
    g(Page::Saves, "Setup library"),
    // Recording redesign revision 8.2: the left column. The two library groups have no setting rows.
    g(Page::Recording, "Save states & Macros"),
    g(Page::Recording, "Combos & Sequences"),
    g(Page::Recording, "Replays"),
    g(Page::Recording, "Options"),
    g(Page::FightersStages, "Player 1 and CPU"),
    g(Page::FightersStages, "Extras"),
    g(Page::FightersStages, "Stages"),
    Group { advanced: true, ..g(Page::FightersStages, "Loading") },
    g(Page::DisplayControls, "On screen"),
    g(Page::DisplayControls, "Controls"),
    g(Page::Developer, "Developer"),
    // rc.6: appended so no group index moves; the menu shows a page's groups in index order, so it follows "Player 1 control".
    g(Page::Cpu, "Level"),
    // rc.14, appended the same way: it follows Loading on Fighters & Stages.
    g(Page::FightersStages, "Practice games"),
    // rc.15 practice menu: Tech practice became its game's sub-screen; the other two games' sub-screens are appended.
    sub(Page::FightersStages, "Tech practice"),
    sub(Page::FightersStages, "Eggs-ercise"),
    sub(Page::FightersStages, "Break the Targets"),
    // Mash out (rc.15 mashout integration) joined as the fourth game, its sub-screen appended the same way.
    sub(Page::FightersStages, "Mash out"),
    // Parry practice (rc.15 Parry) joined as the fifth game: its section became its sub-screen.
    sub(Page::FightersStages, "Parry practice"),
    sub(Page::FightersStages, "Guard the Edge"),
    sub(Page::FightersStages, "Juggler"),
    sub(Page::FightersStages, "Ledge Trap"),
    sub(Page::FightersStages, "Paths"),
    sub(Page::FightersStages, "Hitboxes"),
    sub(Page::FightersStages, "Run settings"),
    sub(Page::FightersStages, "Target flight"),
    sub(Page::FightersStages, "Run settings"),
    sub(Page::FightersStages, "Round rules"),
    sub(Page::FightersStages, "Start conditions"),
    sub(Page::FightersStages, "Launch settings"),
    sub(Page::FightersStages, "Attempt settings"),
    sub(Page::FightersStages, "Starting percent"),
    sub(Page::FightersStages, "Knockback"),
    sub(Page::FightersStages, "Hit damage"),
    sub(Page::FightersStages, "Angle"),
    sub(Page::FightersStages, "Start position"),
    sub(Page::FightersStages, "Time to contact"),
    sub(Page::FightersStages, "Delay before launch"),
];

// Group indices, for the rows below.
const REACT: u8 = 0;
const DEFENCE: u8 = 1;
const LEDGE: u8 = 2;
const SHIELD: u8 = 3;
const ATTACKS: u8 = 4;
const P1: u8 = 5;
const STATES: u8 = 6;
const SETUPS: u8 = 7;
/// Save states & Macros. No setting rows: the library screen fills it.
pub const SAVES_MACROS: u8 = 8;
/// Combos & Sequences. Hidden in the CPU view. No setting rows.
pub const COMBOS_SEQ: u8 = 9;
const REPLAYS: u8 = 10;
const OPTIONS: u8 = 11;
const PEOPLE: u8 = 12;
const EXTRAS: u8 = 13;
const STAGES: u8 = 14;
const LOADING: u8 = 15;
const SCREEN: u8 = 16;
const CONTROLS: u8 = 17;
const DEV: u8 = 18;
const LEVEL: u8 = 19;
/// Practice games: the list a game's sub-screen opens from.
pub const GAMES: u8 = 20;
const TECH: u8 = 21;
const EGGS: u8 = 22;
const BTT: u8 = 23;
const MASHOUT: u8 = 24;
const PARRY: u8 = 25;
pub(super) const EDGE: u8 = 26;
pub(super) const JUGGLE: u8 = 27;
pub(super) const TRAP: u8 = 28;
const BTT_PATHS: u8 = 29;
pub(super) const TARGET_HITBOXES: u8 = 30;
pub(super) const BTT_RUN: u8 = 31;
pub(crate) const EGG_FLIGHT: u8 = 32;
pub(crate) const EGG_RUN: u8 = 33;
pub(crate) const TRAP_RULES: u8 = 34;
pub(crate) const EDGE_START: u8 = 35;
pub(crate) const TECH_LAUNCH: u8 = 36;
pub(crate) const TECH_ATTEMPT: u8 = 37;
pub(crate) const LAUNCH_DAMAGE: u8 = 38;
pub(crate) const LAUNCH_KB: u8 = 39;
pub(crate) const LAUNCH_HIT: u8 = 40;
pub(crate) const LAUNCH_ANGLE: u8 = 41;
pub(crate) const LAUNCH_POSITION: u8 = 42;
pub(crate) const LAUNCH_CONTACT: u8 = 43;
pub(crate) const LAUNCH_DELAY: u8 = 44;

/// The sub-screen group of a practice game (rc.15 practice menu).
pub const fn game_group(game: Game) -> u8 {
    match game {
        Game::Eggs => EGGS,
        Game::Btt => BTT,
        Game::Tech => TECH,
        Game::Mashout => MASHOUT,
        Game::Parry => PARRY,
        Game::GuardEdge => EDGE,
        Game::Juggler => JUGGLE,
        Game::LedgeTrap => TRAP,
    }
}

/// The sub-screens that edit something the model does not own the content of (the fork's grids,
/// lists and panels arrive with package 6; the libraries and the replay window with package 4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Editor {
    /// One situation (dropdown of 13) and its set of actions.
    SituationOverrides,
    /// The six chord rows.
    ButtonChords,
    /// Menu shortcut 1 (`0`) or 2 (`1`): the chord editor writing `button_config.ini` (N7).
    ShortcutSlot(u8),
    PortraitPlayer,
    PortraitCpu,
    CharacterCycles,
    KirbyHats,
    GiveItem,
    /// Mii Brawler (`0`), Swordfighter (`1`), Gunner (`2`).
    MiiList(u8),
    StageGrid,
    /// Change Stage: the stage grid in Direct mode (`GridKind::StageChange`).
    ChangeStage,
    SetupSave,
    /// Save setup here (rc.14 SL4): both fighters where they stand, the bound save untouched.
    SetupSaveHere,
    SetupLibrary,
    NamedLibrary,
    SaveSlotToLibrary,
    EditPlacement,
    ReplayWindow,
    /// The combo helper (SPEC-input-07 §6): the draft name, saving the last combo, the saved combos, the target.
    ComboName,
    ComboSave,
    ComboLibrary,
    ComboTarget,
    /// Break the Targets: close the menu into the placing view (SPEC V2.5).
    PlaceTargets,
    TargetPath(super::super::btt::PathEntry),
    RecordTrace,
    ReviewTrace,
    EggNames,
    EggProgress,
    /// Break the Targets: this stage's saved layouts (a file each, the hot five first).
    Layouts,
    /// Stage tech: close into the surface-snapping placing view.
    TechPoint,
    /// Stage tech: close into the guided exercise draft.
    TechWizard,
    EdgeJuggleSetup(Game),
    /// Eggs-ercise: close into the stage spawn-zone editor.
    EggZone,
    /// Parry practice: the saved practices (a file each, the hot five first), and saving the current wiring as one.
    ParrySaved,
    ParrySave,
    /// Mash out: the portrait grid of fighters, a popup of each fighter's moves over its chip.
    MashoutPicker,
    PracticeCpu(super::super::edge_juggle::Drill),
    /// Saves > Buffs: the portrait grid, a pop-up of each fighter's buff cells over its chip.
    Buffs,
    /// The saved set-ups for one drill, or a new set-up's name.
    DrillSaved(super::super::edge_juggle::Drill),
    DrillSave(super::super::edge_juggle::Drill),
}

/// A read-only row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Info {
    /// `B + D-pad Up`, fixed.
    PermanentShortcut,
    /// Shown instead of the two fallback rows while the standalone CPU pilot is on the card.
    PilotControl,
}

/// How a row is edited.
#[derive(Clone, Copy, Debug)]
pub enum Control {
    /// `[On, Off]`; A flips it.
    Toggle,
    /// One option of a list: Left / Right cycle in place (wrapping), A opens the list (Q2).
    Dropdown(&'static [&'static str]),
    /// Yes / No / Random over a weighted `[True, False]` row; Random is both set.
    YesNoRandom,
    /// One value of an arithmetic run (`first`, `first + step`, ..): Left / Right step it (clamped), A
    /// opens the list.
    Number { first: u16, step: u16 },
    /// A set edited in a popup checklist.
    MultiSelect(&'static [&'static str]),
    /// A checklist and a range over the same values (N3); the other greys while one holds a value.
    MultiSelectRange { first: u16, step: u16, range_id: &'static str },
    /// Two handles, `lower <= upper`; Tech uses Set/Random, legacy damage uses Random.
    Slider,
    /// Chips: 3 x 3 relative to the opponent plus Left / Right; `single` = exactly one chip.
    DirectionGrid { single: bool },
    /// The seven swap-group switches in one checklist.
    SwapGroups,
    /// `replay_capture.ini`'s switch (Q7): an INI-backed toggle, not a settings row.
    ReplayCapture,
    Editor(Editor),
    Info(Info),
    /// A practice game on the Practice games list: A opens its sub-screen (rc.15 practice menu).
    Game(Game),
    SubRows(u8),
    /// The first row of a game's sub-screen: Start, or Stop while that game runs.
    Start(Game),
}

/// When a row exists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Vis {
    Always,
    /// Only while the standalone CPU pilot is absent (Q11).
    PilotAbsent,
    /// Only while the standalone CPU pilot is present (Q11).
    PilotPresent,
    Trace,
    TraceOrChoices,
}

/// One row of the layout.
#[derive(Clone, Copy, Debug)]
pub struct Row {
    /// Index into `GROUPS`.
    pub group: u8,
    pub title: &'static str,
    /// The setting id (or the key or file the editor edits); empty when the row has none.
    pub id: &'static str,
    pub control: Control,
    pub vis: Vis,
    /// Tagged *advanced* next to its label (N4); only a group collapses.
    pub advanced: bool,
    /// The two-line help panel: lines separated by `\n`.
    pub help: &'static str,
}

const fn r(group: u8, title: &'static str, id: &'static str, control: Control, help: &'static str) -> Row {
    Row { group, title, id, control, vis: Vis::Always, advanced: false, help }
}

const fn hitboxes(group: u8, id: &'static str) -> Row {
    r(group, "Hitboxes", id, Control::SubRows(TARGET_HITBOXES),
      "Record a trace, set which hits count and adjust scoring.\nMore rows appear when a trace or saved hitbox choices exist.")
}

const fn delay(group: u8, title: &'static str, id: &'static str, step: u16, range_id: &'static str, help: &'static str) -> Row {
    r(group, title, id, Control::MultiSelectRange { first: 0, step, range_id }, help)
}

const TOGGLE: Control = Control::Toggle;

/// The rows in page order, then group order, then the order they appear in (MENU-DRAFT §2).
pub static ROWS: [Row; 225] = [
    // CPU > Reactions
    r(REACT, "Mash", "mash_state", Control::MultiSelect(&o::ACTIONS),
      "Actions the CPU performs as soon as it can.\nWith several ticked it picks one at random."),
    r(REACT, "Followup", "follow_up", Control::MultiSelect(&o::ACTIONS),
      "Actions the CPU performs after a Mash action.\nWith several ticked it picks one at random."),
    r(REACT, "Mash Triggers", "mash_triggers", Control::MultiSelect(&o::MASH_TRIGGERS),
      "The situations that make the CPU mash.\nTick every situation that should trigger it."),
    r(REACT, "Situation overrides", "", Control::Editor(Editor::SituationOverrides),
      "Pick a situation, then the actions the CPU takes in it.\nIt applies without its Mash Trigger, except Shieldstun."),
    // CPU > Defence
    r(DEFENCE, "Airdodge Direction", "air_dodge_dir", Control::DirectionGrid { single: false },
      "Where the CPU air dodges. In and Out are relative to you.\nNothing selected: the CPU does not choose."),
    r(DEFENCE, "DI Direction", "di_state", Control::DirectionGrid { single: false },
      "Where the CPU directionally influences. In and Out follow you.\nNothing selected: the CPU DIs as the game decides."),
    r(DEFENCE, "SDI Direction", "sdi_state", Control::DirectionGrid { single: false },
      "Where the CPU smash-directionally influences.\nNothing selected: the CPU does not SDI."),
    r(DEFENCE, "SDI Strength", "sdi_strength", Control::Dropdown(&o::STRENGTH),
      "How often the CPU SDIs during hitlag.\nNone turns SDI off."),
    r(DEFENCE, "Clatter Strength", "clatter_strength", Control::Dropdown(&o::STRENGTH),
      "How hard the CPU mashes out of grabs, bury and similar.\nNone: it does not."),
    r(DEFENCE, "Dodge Staling", "stale_dodges", TOGGLE,
      "On: the CPU's dodges go stale like a player's.\nOff: every dodge is fresh."),
    // CPU > Ledge & Tech
    r(LEDGE, "Ledge Options", "ledge_state", Control::MultiSelect(&o::LEDGE_OPTIONS),
      "What the CPU does on the ledge.\nWith several ticked it picks one at random."),
    delay(LEDGE, "Ledge Delay", "ledge_delay", 10, "ledge_delay_range",
          "Frames the CPU waits before its ledge option.\nTick values, or set a minimum and a maximum."),
    r(LEDGE, "Tech Options", "tech_state", Control::MultiSelect(&o::TECH),
      "How the CPU techs a hard landing.\nWith several ticked it picks one at random."),
    r(LEDGE, "Mistech Options", "miss_tech_state", Control::MultiSelect(&o::MISTECH),
      "What the CPU does after it fails to tech.\nWith several ticked it picks one at random."),
    r(LEDGE, "Hide Tech Animations", "tech_hide", TOGGLE,
      "Hides the CPU during a tech, a tech roll and a missed tech,\nso its choice stays hidden. Getups stay visible."),
    // CPU > Shield
    r(SHIELD, "Shield", "shield_state", Control::Dropdown(&o::SHIELD),
      "How the CPU shields. Infinite never breaks, Hold keeps it up,\nConstant keeps shielding without end."),
    r(SHIELD, "Shield Tilt", "shield_tilt", Control::DirectionGrid { single: true },
      "Where the CPU tilts its shield. In and Out are relative to you.\nOne chip, or none for no tilt."),
    delay(SHIELD, "OoS Offset", "oos_offset", 1, "oos_offset_range",
          "Hits the shield takes before the CPU acts out of shield.\nTick values, or set a minimum and a maximum."),
    delay(SHIELD, "Reaction Time", "reaction_time", 1, "reaction_time_range",
          "Frames the CPU waits before acting out of shield.\nTick values, or set a minimum and a maximum."),
    // CPU > Attacks & Movement
    r(ATTACKS, "Attack Angle", "attack_angle", Control::MultiSelect(&o::ATTACK_ANGLE),
      "The angle of the CPU's angled attacks.\nWith several ticked it picks one at random."),
    r(ATTACKS, "Throw", "throw_state", Control::MultiSelect(&o::THROW),
      "What the CPU does after it grabs you.\nWith several ticked it picks one at random."),
    delay(ATTACKS, "Throw Delay", "throw_delay", 5, "throw_delay_range",
          "Frames the CPU holds you before throwing.\nTick values, or set a minimum and a maximum."),
    delay(ATTACKS, "Pummel Delay", "pummel_delay", 5, "pummel_delay_range",
          "Frames after a grab before the CPU pummels. Tick values or a range.\nIt pummels until its throw, or with Throw None until the grab ends."),
    r(ATTACKS, "Falling Aerials", "falling_aerials", Control::YesNoRandom,
      "Whether the CPU's aerials come while it is falling.\nRandom picks either way each time."),
    r(ATTACKS, "Aerial Drift", "aerial_drift", Control::MultiSelect(&o::AERIAL_DRIFT),
      "Where the CPU drifts during its mashed aerials. In and Out\nare relative to you. With several ticked it picks one at random."),
    delay(ATTACKS, "Aerial Delay", "aerial_delay", 1, "aerial_delay_range",
          "Frames the CPU waits before an aerial.\nTick values, or set a minimum and a maximum."),
    r(ATTACKS, "Full Hop", "full_hop", Control::YesNoRandom,
      "Whether the CPU's jumps are full hops or short hops,\naerials included. Random picks either way each time."),
    r(ATTACKS, "Fast Fall", "fast_fall", Control::YesNoRandom,
      "Whether the CPU fast falls during a jump.\nRandom picks either way each time."),
    delay(ATTACKS, "Fast Fall Delay", "fast_fall_delay", 1, "fast_fall_delay_range",
          "Frames after the jump's peak before fast falling.\nTick values, or set a minimum and a maximum."),
    r(ATTACKS, "Crouch", "crouch", TOGGLE, "On: the CPU crouches in place.\nOff: it stands."),
    // CPU > Player 1 control (the fallback exists only without the pilot)
    Row { vis: Vis::PilotPresent, ..r(P1, "P1 control", "", Control::Info(Info::PilotControl),
      "The CPU pilot plugin controls Player 1.\nIts settings are on its own menu page.") },
    Row { vis: Vis::PilotAbsent, ..r(P1, "P1 CPU Control", "p1_cpu_control", TOGGLE,
      "On: the CPU's AI plays Player 1 once the menu closes.\nOff: you play Player 1.") },
    Row { vis: Vis::PilotAbsent, ..r(P1, "P1 CPU Level", "p1_cpu_level", Control::Dropdown(&o::LEVELS),
      "The level of the AI that plays Player 1.\nHigher is stronger.") },
    // Saves > Save states
    r(STATES, "Save States", "save_state_enable", TOGGLE,
      "On: the save and load chords work.\nOff: they show that Save States is Off."),
    r(STATES, "Mirroring", "save_state_mirroring", Control::Dropdown(&o::MIRRORING),
      "Flips the loaded state left to right.\nAlternate flips every load; Random flips by chance."),
    r(STATES, "Auto-load on death", "save_state_autoload", TOGGLE,
      "On: a save state loads when anyone dies.\nOff: you load it yourself."),
    r(STATES, "Player damage on load", "save_damage_player", Control::Dropdown(&o::SAVE_DAMAGE),
      "Player 1's damage after a load: the default, the saved\nvalue, or a random value in the range below."),
    r(STATES, "Player damage range", "save_damage_limits_player", Control::Slider,
      "The range a random value for Player 1 is drawn from.\nUsed only when damage on load is Random Value."),
    r(STATES, "CPU damage on load", "save_damage_cpu", Control::Dropdown(&o::SAVE_DAMAGE),
      "The CPU's damage after a load: the default, the saved\nvalue, or a random value in the range below."),
    r(STATES, "CPU damage range", "save_damage_limits_cpu", Control::Slider,
      "The range a random value for the CPU is drawn from.\nUsed only when damage on load is Random Value."),
    r(STATES, "Buffs", "player_buffs", Control::Editor(Editor::Buffs),
      "Buffs for each fighter, Player and CPU, after a load.\nNatural leaves a buff as the game has it."),
    // Saves > Setup library (operator 2026-11-05: it ships again; rc.14 SL4: Save setup here, the old row renamed)
    r(SETUPS, "Save setup here...", "", Control::Editor(Editor::SetupSaveHere),
      "Keeps where both fighters are now as a named setup.\nYour bound save is not touched."),
    r(SETUPS, "Save setup from bound save...", "setup_library_save", Control::Editor(Editor::SetupSave),
      "Keeps what Load would load now as a named setup:\nnormally your bound save. Restore it from the library."),
    r(SETUPS, "Setup library", "", Control::Editor(Editor::SetupLibrary),
      "The saved setups. A opens one: restore it, make Load\nuse it, rename or delete it."),
    // Recording > Replays. The library groups above have no rows (revision 8.2).
    r(REPLAYS, "Ask before switching fighter", "fighter_prompt", TOGGLE,
      "On: a replay, macro, chain or combo drill on another fighter\nasks first. Off: the fighter you have stays, without asking."),
    r(REPLAYS, "Change placement", "", Control::Editor(Editor::EditPlacement),
      "Places both fighters of the active macro's start save\non the live game, for the side of the Recording pop-up."),
    r(REPLAYS, "Replay window", "", Control::Editor(Editor::ReplayWindow),
      "Saved match captures: pick a fighter and an input window\nto turn into a recording."),
    r(REPLAYS, "Replay capture", "", Control::ReplayCapture,
      "On: capture match inputs when saving a replay.\nThis choice is saved automatically."),
    // Recording > Options. The loop row shows the six counts; the factory value stays length 2.
    r(OPTIONS, "Trim trailing neutral", "recording_crop", Control::Dropdown(&o::TRIM),
      "Start, End or Both: remove idle frames from those sides.\nOff: keep every frame up to the stop."),
    r(OPTIONS, "Place fighters before Record", "recording_place", TOGGLE,
      "On: Record first opens a wizard to place both fighters\nand pick their state. Off: Record starts at once."),
    r(OPTIONS, "Hitstun timing", "hitstun_playback", Control::Dropdown(&o::HITSTUN_PLAYBACK),
      "When playback starts after the CPU is hit."),
    r(OPTIONS, "Mash interrupts playback", "playback_mash", TOGGLE,
      "On: a mash action stops a playing recording.\nOff: the recording plays to its end."),
    r(OPTIONS, "Loop", "playback_loop", Control::Dropdown(&o::LOOP_COUNTS),
      "How many times the active macro plays.\nX cycles this while the cursor is in MACROS."),
    Row { advanced: true, ..r(OPTIONS, "Settings override playback", "settings_override_playback", TOGGLE,
      "Off: a playing recording wins over the DI, SDI, air-dodge,\ntech and throw settings. On: the settings override it.") },
    Row { advanced: true, ..r(OPTIONS, "Shared start save", "shared_start_save", Control::Dropdown(&o::SHARED_START),
      "Change placement on a start save that macros share: ask,\nalways change it for all, or always copy it for one.") },
    r(OPTIONS, "Combo helper", "combo_helper", TOGGLE,
      "On: each attempt at the target is graded under the\nframe strip, link by link."),
    r(OPTIONS, "Match sweet/sour spot", "spots_combo", TOGGLE,
      "On: a link counts only if it lands the same spot as the\nsaved link. Off: the spot is not compared."),
    r(OPTIONS, "Match angle and deflection", "combo_stick", TOGGLE,
      "On: an aimed special counts only if the stick's angle and\ndeflection match the saved ones. Off: only where it went."),
    r(OPTIONS, "Move names", "move_names", TOGGLE,
      "On: moves show their names. Specials and Final Smashes use\nthe game's own names. Off: the short names."),
    r(OPTIONS, "On-time tolerance", "combo_tolerance", Control::Dropdown(&o::COMBO_TOLERANCE),
      "How many frames from the recorded press\nstill count as on time."),
    r(OPTIONS, "After an attempt", "combo_after", Control::Dropdown(&o::COMBO_AFTER),
      "Keep playing, or load the save state to retry\nfrom the same spot."),
    // Fighters & Stages > Player 1 and CPU
    r(PEOPLE, "Player Swapping", "trio_practice", TOGGLE,
      "On: the Player 1 cycle chord changes your fighter.\nOff: only a Player Character pick or a combo's Switch does."),
    r(PEOPLE, "Player Character", "player_character", Control::Editor(Editor::PortraitPlayer),
      "Pick Player 1's fighter from the portrait grid.\nIt loads whether Player Swapping is On or Off."),
    r(PEOPLE, "CPU Character", "cpu_character", Control::Editor(Editor::PortraitCpu),
      "Pick the CPU's fighter from the portrait grid."),
    r(PEOPLE, "Character Cycles", "player_roster", Control::Editor(Editor::CharacterCycles),
      "The order the cycle chords step through, for Player 1\n(red) and the CPU (blue). ZR switches role."),
    r(PEOPLE, "Solo lead (original Ice Climbers)", "solo_popo_original", TOGGLE,
      "On: only the lead climber plays for Player 1's original Ice Climbers."),
    // Fighters & Stages > Extras
    r(EXTRAS, "Kirby Hats", "player_kirby_hats", Control::Editor(Editor::KirbyHats),
      "The hat order Kirby copies, for each role."),
    r(EXTRAS, "Give item", "character_item_grant", Control::Editor(Editor::GiveItem),
      "A picks an item for Player 1. It arrives when the menu\ncloses; a later pick replaces the earlier one."),
    r(EXTRAS, "Mii Brawler", "mii_brawler_config", Control::Editor(Editor::MiiList(0)),
      "The Mii used for the Brawler: a saved Mii, a replay Mii\nor a new one."),
    r(EXTRAS, "Mii Swordfighter", "mii_sword_config", Control::Editor(Editor::MiiList(1)),
      "The Mii used for the Swordfighter: a saved Mii, a replay Mii\nor a new one."),
    r(EXTRAS, "Mii Gunner", "mii_gunner_config", Control::Editor(Editor::MiiList(2)),
      "The Mii used for the Gunner: a saved Mii, a replay Mii\nor a new one."),
    // Fighters & Stages > Stages
    r(STAGES, "Change Stage", "", Control::Editor(Editor::ChangeStage),
      "A on a stage goes there now and closes the menu.\nY picks the stage's form first."),
    r(STAGES, "Lobby Practice", "lobby_practice", TOGGLE,
      "On: practice runs in the waiting room too.\nOff: only in Training."),
    r(STAGES, "Lobby Stages", "lobby_stages", Control::Editor(Editor::StageGrid),
      "The stages, in the order practice steps through them.\nY cycles a form. X switches to Direct: one fixed stage."),
    r(STAGES, "Training Stage Rotation", "training_stage_rotation", TOGGLE,
      "On: Training moves through the Lobby Stages order.\nThe factory list is only the Waiting Room. Off: it stays."),
    r(STAGES, "Stage Hazards", "stage_hazards", TOGGLE,
      "On: stage hazards are active in Training. Off: they are not.\nIt applies as a stage loads: Training entry or Change Stage.\nWith Lobby Practice On, this sets the waiting room's too."),
    // Phase 2 N11 (docs/ROADMAP.md): the waiting room's item spawner.
    r(STAGES, "Lobby Items", "lobby_items", TOGGLE,
      "On: items appear in the waiting room as usual.\nOff: no items appear there."),
    r(STAGES, "Respawn on platform", "respawn_invincibility", TOGGLE,
      "On: respawn on the revival platform, invincible as usual.\nOff: instant respawn. Greyed while a death loads a save state."),
    // Fighters & Stages > Loading (advanced)
    r(LOADING, "Cycle Preload", "cycle_preload_slots", Control::Dropdown(&o::CYCLE_SLOTS),
      "How many fighters per role are kept ready for swaps.\nOff loads each fighter when you swap."),
    r(LOADING, "Preload", "cycle_preload_sources", Control::Dropdown(&o::SOURCES),
      "What is kept ready: fighters, Kirby hats, or both."),
    r(LOADING, "Ready Fighters", "cycle_preload_ready_fighters", Control::Number { first: 2, step: 1 },
      "The total number of fighters kept ready across roles,\nincluding the two on screen."),
    r(LOADING, "Ready Hats", "cycle_preload_ready_hats", Control::Number { first: 0, step: 1 },
      "How many Kirby hats are kept ready, apart from the fighters.\nA hat of a ready fighter shares its body."),
    r(LOADING, "Ready Fighter Bodies", "cycle_preload_bank_members", Control::Dropdown(&o::BODIES),
      "How many fighters each role keeps in its own slot, counting\nthe one on screen. More means quicker swaps. Off: no groups."),
    r(LOADING, "Group Swap", "cycle_preload_group_swap", TOGGLE,
      "On: each role can keep extra groups beyond its own slot.\nOff: no extra groups. The two bank entries below stay as set."),
    r(LOADING, "Swap groups", "", Control::SwapGroups,
      "Which swaps are done as a group. A greyed entry says why.\nPT / Aegis groups need free Ready Fighters: PT 3, Aegis 2."),
    // Display & Controls > On screen
    r(SCREEN, "HUD", "hud", TOGGLE, "On: the game's HUD shows as usual.\nOff: Training hides damage, pointers and off-screen bubbles."),
    r(SCREEN, "Hitbox Visualization", "hitbox_vis", Control::MultiSelect(&o::HITBOX_ITEMS),
      "Tick what to draw. Article hurtboxes: hittable objects.\nWindboxes: pushes without hitstun. Angles: where hits send."),
    r(SCREEN, "Spacing grader", "spacing_grader", TOGGLE,
      "On: each hit P1 or P2 lands is graded by depth: Excellent at the\nhurtbox edge, Good slightly inside, OK at the centre."),
    r(SCREEN, "Frame Advantage", "frame_advantage", TOGGLE,
      "On: the frame advantage after each exchange is shown."),
    r(SCREEN, "Input Display", "input_display_strip", Control::Dropdown(&o::INPUT_DISPLAY),
      "Frame strip: the last second of P1 and CPU frames,\nhow each follow-up linked and the frame advantage."),
    r(SCREEN, "Spot labels", "spots_strip", TOGGLE,
      "On: each hit on the frame strip says Sweet, Sour or Late.\nOff: no labels."),
    r(SCREEN, "Link history", "link_history", Control::Dropdown(&["On", "Off"]),
      "Show the last four follow-ups beneath the frame strip."),
    r(SCREEN, "Input Delay", "input_delay", Control::Number { first: 0, step: 1 },
      "Frames Player 1's inputs are held back, 0 to 30.\nChords are not delayed."),
    // Display & Controls > Controls
    r(CONTROLS, "Button chords", "", Control::Editor(Editor::ButtonChords),
      "The chords for save, load, record, playback and the\ncycles. Hold one button and press the others."),
    r(CONTROLS, "L+R+A Reset", "lra_reset", TOGGLE,
      "On: holding L, R and A resets the training room.\nOff: the chord does nothing."),
    r(CONTROLS, "Taunts", "taunts", TOGGLE,
      "On: Player 1's D-pad taunts work as usual.\nOff: none in practice; Kirby keeps Up to drop a hat."),
    r(CONTROLS, "Menu shortcut 1", "", Control::Editor(Editor::ShortcutSlot(0)),
      "A chord that opens this menu. Hold one button and press\nthe others. The change applies at once."),
    r(CONTROLS, "Menu shortcut 2", "", Control::Editor(Editor::ShortcutSlot(1)),
      "A second chord that opens this menu, or disabled.\nThe change applies at once."),
    r(CONTROLS, "Permanent shortcut", "", Control::Info(Info::PermanentShortcut),
      "B and D-pad Up always open this menu.\nThis one cannot be changed."),
    // Developer (hidden unless developer.ini enables it)
    r(DEV, "Preload Samples", "cycle_preload_measurements", TOGGLE,
      "Writes sparse timing and memory samples of preloads\nto the diagnostics file."),
    r(DEV, "Reload developer config", "dev_reload_config", TOGGLE,
      "On: hold L+R+A on Player 1 in Training to reload dev.json.\nThe reads are queued and done off the game's thread."),
    r(DEV, "Debug hooks", "dev_debug_hooks", TOGGLE,
      "Turns on the debug watch on the Kirby backshield\nwork float."),
    // CPU > Level (rc.6; its group was appended to `GROUPS`, so its row follows the others here)
    r(LEVEL, "CPU Level", "cpu_level", Control::Dropdown(&o::CPU_LEVELS),
      "The level of the CPUs in Training and the lobby.\nOff: the game's own level."),
    // rc.14 Hide CPU (SPEC-eggsercise V2.6): after CPU Level, the last row of the last group of GROUPS.
    r(LEVEL, "Hide CPU", "hide_cpu", TOGGLE,
      "On: the CPU is invisible, takes no hits and doesn't move.\nIts tag and panel hide too. Off: it's back where it was."),
    // Fighters & Stages > Practice games (rc.14, appended like Level). rc.15 practice menu (docs/DECISIONS.md, 2026-11-18):
    // one row per game; each opens its sub-screen, a group of its own (`Group::sub`) whose first row is Start.
    r(GAMES, "Eggs-ercise", "", Control::Game(Game::Eggs),
      "Break the targets that appear, against the clock or freely.\nA opens its settings and Start."),
    r(GAMES, "Break the Targets", "", Control::Game(Game::Btt),
      "Place targets, then break them all against the clock.\nA opens its settings and Start."),
    r(GAMES, "Tech practice", "", Control::Game(Game::Tech),
      "Practice techs at a chosen or random stage surface.\nA opens its settings and Start."),
    r(GAMES, "Mash out", "", Control::Game(Game::Mashout),
      "Practice escaping a capture.\nA opens its settings and Start."),
    r(GAMES, "Parry practice", "", Control::Game(Game::Parry),
      "Parry the CPU's recorded move, in sets of ten or freely.\nA opens its settings and Start."),
    r(GAMES, "Guard the Edge", "", Control::Game(Game::GuardEdge),
      "Keep the CPU offstage and secure the stock.\nA opens its settings and Start."),
    r(GAMES, "Juggler", "", Control::Game(Game::Juggler),
      "Keep the CPU airborne for as long as possible.\nA opens its settings and Start."),
    r(GAMES, "Ledge Trap", "", Control::Game(Game::LedgeTrap),
      "Keep the CPU from getting back on the stage from the ledge.\nA opens its settings and Start."),
    // Practice games > Eggs-ercise
    r(EGGS, "Start", "", Control::Start(Game::Eggs),
      "Closes the menu and starts Eggs-ercise with the settings below.\nWhile it runs, this row reads Stop."),
    r(EGGS, "Session", "eggsercise", Control::Dropdown(&o::EGGSERCISE),
      "1 minute: break as many as you can. 10 or 20 targets: fastest.\nFree practice: no timer."),
    r(EGGS, "Breaks on", "eggsercise_break", Control::Dropdown(&o::EGGS_BREAK),
      "Which attacks can break an egg. Hitboxes sets projectile use.\n12%+: only attacks that deal 12% or more."),
    hitboxes(EGGS, "eggsercise_hitboxes"),
    r(EGGS, "Hit rule", "egg_requirement", Control::Dropdown(&["Any selected", "Quiz", "Any hit"]),
      "Quiz asks for one selected hit per egg. Breaks on still applies.\nHitboxes controls whether projectiles can count."),
    r(EGGS, "Pin name above P1", "eggsercise_quiz_pin", Control::Dropdown(&o::BTT),
      "On: the name follows P1 and the egg keeps its number.\nIf P1 is outside the view, read the name on the egg."),
    r(EGGS, "Quiz draw", "eggsercise_quiz_draw", Control::Dropdown(&["Any, repeats allowed", "No repeats", "Keep until hit"]),
      "Draw for each egg, deal each hit once, or keep it until a break.\nWith No repeats, an expired choice goes back in the bag."),
    r(EGGS, "Target flight", "egg_flight", Control::SubRows(EGG_FLIGHT),
      "Choose the target, its speed, spawn area and path.\nSet how long an unbroken egg stays up."),
    r(EGGS, "Run settings", "egg_run", Control::SubRows(EGG_RUN),
      "Show a hit streak or keep the CPU visible.\nCPU during a game also applies to Break the Targets."),
    r(EGGS, "Progress", "egg_progress_chart", Control::Editor(Editor::EggProgress),
      "See your last 20 tracked sessions and per-cell scores.\nChoose a fighter, hitbox, hit rule and view."),
    r(EGG_FLIGHT, "Target", "eggsercise_target", Control::Dropdown(&o::EGGS_TARGET),
      "Disc: a target appears. CPU: the CPU is the target.\nThe CPU flies like the disc and is reset after each hit."),
    r(EGG_FLIGHT, "Target speed", "eggsercise_speed", Control::Dropdown(&o::EGGS_SPEED),
      "How fast targets fly. Normal is Melee's Eggs-ercise speed.\nSlow: half speed. Fast: one and a half times as fast."),
    r(EGG_FLIGHT, "Spawn area", "eggsercise_area", Control::MultiSelect(&o::EGGS_AREA),
      "Each checked area has the same chance on each spawn.\nIn view is used when none are checked. Applies at the next Start."),
    r(EGG_FLIGHT, "Adapt to", "eggsercise_adapt_to", Control::Dropdown(&["Speed", "Accuracy"]),
      "Practice cells where you take longer or hit less accurately.\nAccuracy needs Accuracy tracking in Hitboxes."),
    r(EGG_FLIGHT, "Adaptive strength", "eggsercise_strength", Control::Dropdown(&["Low", "Medium", "High"]),
      "Medium uses the limits in adaptive.json.\nLow and High cap the automatic share at 2x or 5x even."),
    r(EGG_FLIGHT, "Off-stage zone…", "eggsercise_zone", Control::Editor(Editor::EggZone),
      "Set top, bottom, inner and outer edges for this stage.\nPress A to edit. Applies to Eggs-ercise at the next Start."),
    r(EGG_FLIGHT, "Moving paths", "eggsercise_paths", Control::MultiSelect(&o::EGGS_PATHS),
      "Each checked flight path has the same chance on a spawn.\nIf none are checked, Pop up is used. Applies at the next Start."),
    r(EGG_FLIGHT, "Target expiry", "eggsercise_expiry", Control::Dropdown(&o::EGGS_EXPIRY),
      "Replace an unhit target after this many seconds of play.\nExpiry resets the current hit streak. Applies at the next Start."),
    r(EGG_RUN, "Hit streak", "eggsercise_hit_streak", Control::Dropdown(&o::BTT),
      "Show your current hit streak and session best.\nA whiff resets the streak. Applies at the next Start."),
    r(EGG_RUN, "CPU during a game", "practice_cpu", Control::Dropdown(&o::PRACTICE_CPU),
      "Hide: the CPU is hidden while a practice game runs.\nAfterwards it's as Hide CPU says. Show: it stays."),
    // Practice games > Break the Targets. Its Off / On row is Start / Stop now; the `btt` key stays in the file.
    r(BTT, "Start", "", Control::Start(Game::Btt),
      "Closes the menu and starts Break the Targets on this stage.\nWith no red targets placed here, the placing view opens first."),
    r(BTT, "Place targets", "btt_place", Control::Editor(Editor::PlaceTargets),
      "Close the menu into the placing view, stage zoomed out.\nStick moves, A places, X red / purple, B remove / undo, + starts"),
    r(BTT, "Paths", "btt_paths", Control::SubRows(BTT_PATHS),
      "Draw a target path, change its settings or preview the course.\nR and ZR also work over a target in the placing view."),
    hitboxes(BTT, "btt_hitboxes"),
    r(BTT, "Saved layouts", "btt_layouts", Control::Editor(Editor::Layouts),
      "This stage's saved layouts, the five used last first.\nPlacing: ZL + Left/Right picks, ZL + Down saves, ZL + Up loads."),
    r(BTT, "Run settings", "btt_run_settings", Control::SubRows(BTT_RUN),
      "Set how the run starts and whether to show the streak.\nChoose whether the CPU stays visible during practice games."),
    r(BTT_PATHS, "Trace target path", "btt_trace_path", Control::Editor(Editor::TargetPath(super::super::btt::PathEntry::Trace)),
      "Point at a placed target and press A to begin tracing.\nMove the crosshair, then press A again to keep the path."),
    r(BTT_PATHS, "Target options", "btt_path_options", Control::Editor(Editor::TargetPath(super::super::btt::PathEntry::Options)),
      "Point at a placed target and press A to open its options.\nSet speed or direction, undo, remove the path or preview."),
    r(BTT_PATHS, "Preview course", "btt_preview_course", Control::Editor(Editor::TargetPath(super::super::btt::PathEntry::Preview)),
      "Open the placing view and preview all moving targets.\nB ends the preview and returns to placement."),
    r(TARGET_HITBOXES, "Record Trace", "btt_record_trace", Control::Editor(Editor::RecordTrace),
      "Press your Record chord, then perform the move as Player 1.\nPress Record again to review the hitboxes."),
    Row { vis: Vis::Trace, ..r(TARGET_HITBOXES, "Review Trace", "btt_review_trace", Control::Editor(Editor::ReviewTrace),
      "Step through the trace to choose hitboxes.\nL/R browses selections. A removes one. Y twice clears all.") },
    r(TARGET_HITBOXES, "Selected names", "eggsercise_names", Control::Editor(Editor::EggNames),
      "Name your selected hits or restore their move names.\nRenaming leaves the numbered hit and its score group alone."),
    Row { vis: Vis::TraceOrChoices, ..r(TARGET_HITBOXES, "Target requirements", "btt_requirement", Control::Dropdown(&["Any selected", "Random per target", "Any hit"]),
      "Any hit lets ordinary hits break targets and keeps your choices.\nAny selected or Random per target uses them again.") },
    r(TARGET_HITBOXES, "Projectiles break targets", "btt_projectiles", Control::Dropdown(&o::BTT),
      "On includes your projectiles among the hits that can count.\nOff uses only your fighter's own attacks."),
    Row { vis: Vis::TraceOrChoices, ..r(TARGET_HITBOXES, "Wrong hit flash", "btt_wrong_flash", Control::Dropdown(&o::BTT),
      "Flash the target red on a wrong hit.\nThe target stays up until the required hit connects.") },
    Row { vis: Vis::TraceOrChoices, ..r(TARGET_HITBOXES, "Accuracy tracking", "btt_accuracy", Control::Dropdown(&o::BTT),
      "Show valid hits, wrong hits and precision for this run.\nRetry clears the counters.") },
    r(BTT_RUN, "Start from save state", "btt_start_save", Control::Dropdown(&o::BTT),
      "On: runs begin by loading your save state. A layout saved\nwhile On keeps that save and binds it again when loaded."),
    r(BTT_RUN, "Hit streak", "btt_hit_streak", Control::Dropdown(&o::BTT),
      "Show your current hit streak and session best.\nA whiff resets the streak. Applies at the next Start."),
    // The same setting as in Eggs-ercise (Q3): one key, two rows.
    r(BTT_RUN, "CPU during a game", "practice_cpu", Control::Dropdown(&o::PRACTICE_CPU),
      "Hide: the CPU is hidden while a practice game runs.\nAfterwards it's as Hide CPU says. Show: it stays."),
    // Practice games > Tech practice: today's Tech practice section, after Start and the two rows that were in Practice games.
    r(TECH, "Start", "", Control::Start(Game::Tech),
      "Closes the menu and starts Tech practice with the settings below.\nTech wizard and Tech point close into their own views first."),
    r(TECH, "Session", "tech_practice", Control::Dropdown(&o::TECH_SESSION),
      "How long a session lasts: 20 or 10 attempts, 1 or 3 minutes,\nor free practice with no end. Auto aim is approximate."),
    r(TECH, "Set up…", "tech_wizard", Control::Editor(Editor::TechWizard),
      "Choose a spot, angle, start distance and hit.\nBack edits each step; preview before starting."),
    r(TECH, "Surface", "tech_surface", Control::Dropdown(&o::TECH_SURFACE),
      "Pick a random floor, wall or underside, or use your point.\nAny chooses among the available surface kinds."),
    r(TECH, "Tech point", "tech_point", Control::Editor(Editor::TechPoint),
      "Close the menu into the surface placing view.\nStick moves, A sets the point, X starts."),
    r(TECH, "Launch settings", "tech_launch_settings", Control::SubRows(TECH_LAUNCH),
      "Set damage, knockback, angle, position and launch timing.\nA opens a parameter to choose its mode and value."),
    r(TECH, "Attempt settings", "tech_attempt_settings", Control::SubRows(TECH_ATTEMPT),
      "Choose DI, facing and camera for each attempt.\nSet whether the wizard skips its preview."),
    r(TECH_LAUNCH, "Starting percent", "tech_damage_summary", Control::SubRows(LAUNCH_DAMAGE),
      "Your percent before the hit.\nSet uses the low handle; Random draws each attempt."),
    r(TECH_LAUNCH, "Knockback", "tech_speed_summary", Control::SubRows(LAUNCH_KB),
      "Choose knockback; the game computes the launch speed.\nSet stays fixed; Random rerolls each attempt."),
    r(TECH_LAUNCH, "Hit damage", "tech_hit_damage_summary", Control::SubRows(LAUNCH_HIT),
      "The percent the hit adds;\nit also sets how long the freeze lasts."),
    r(TECH_LAUNCH, "Angle", "tech_angle_summary", Control::SubRows(LAUNCH_ANGLE),
      "World launch angle: right is 0°, up is 90°.\nAuto aim is approximate."),
    r(TECH_LAUNCH, "Start position", "tech_start_summary", Control::SubRows(LAUNCH_POSITION),
      "Auto computes a candidate start; Set uses the offset.\nAuto aim is approximate."),
    r(TECH_LAUNCH, "Time to contact", "tech_time_summary", Control::SubRows(LAUNCH_CONTACT),
      "Candidate travel time to the chosen surface point.\nRandom rerolls each attempt; default range 20–40 frames."),
    r(TECH_LAUNCH, "Delay before launch", "tech_delay_summary", Control::SubRows(LAUNCH_DELAY),
      "Frames to wait at the start before launching.\nSet stays fixed; Random rerolls each attempt."),
    r(LAUNCH_DAMAGE, "Mode", "tech_damage", Control::Dropdown(&o::TECH_MODE),
      "Your percent before the hit.\nSet uses the low handle; Random draws each attempt."),
    r(LAUNCH_DAMAGE, "Range", "tech_damage_range", Control::Slider,
      "Starting percent, from 0 to 150 in steps of 5.\nSet uses the low handle; Random uses both."),
    r(LAUNCH_KB, "Mode", "tech_speed", Control::Dropdown(&o::TECH_MODE),
      "Choose knockback; the game computes the launch speed.\nSet stays fixed; Random rerolls each attempt."),
    r(LAUNCH_KB, "Range", "tech_speed_range", Control::Slider,
      "Knockback 80 to 250; the speed label is in units per frame.\nThe native launch core converts knockback to speed."),
    r(LAUNCH_HIT, "Mode", "tech_hit_damage", Control::Dropdown(&o::TECH_MODE),
      "The percent the hit adds;\nit also sets how long the freeze lasts."),
    r(LAUNCH_HIT, "Range", "tech_hit_damage_range", Control::Slider,
      "Added percent from 1 to 30, default 12.\nSet uses the low handle; Random uses both."),
    r(LAUNCH_ANGLE, "Mode", "tech_angle", Control::Dropdown(&o::TECH_AUTO_MODE),
      "World launch angle: right is 0°, up is 90°.\nAuto aim is approximate."),
    r(LAUNCH_ANGLE, "Range", "tech_angle_range", Control::Slider,
      "World angle from 0 to 355 degrees in steps of 5.\nSet uses the low handle; Random uses both."),
    r(LAUNCH_POSITION, "Mode", "tech_start", Control::Dropdown(&o::TECH_AUTO_MODE),
      "Auto computes a candidate start; Set uses the offset.\nAuto aim is approximate."),
    r(LAUNCH_POSITION, "Range", "tech_start_range", Control::Slider,
      "Start offset from the point, from -120 to 120 units.\nSet uses the low handle; Random uses both."),
    r(LAUNCH_CONTACT, "Mode", "tech_time", Control::Dropdown(&o::TECH_MODE),
      "Candidate travel time to the chosen surface point.\nRandom rerolls each attempt; default range 20–40 frames."),
    r(LAUNCH_CONTACT, "Range", "tech_time_range", Control::Slider,
      "Candidate travel time from 10 to 60 frames.\nThe Auto trajectory remains approximate."),
    r(LAUNCH_DELAY, "Mode", "tech_delay", Control::Dropdown(&o::TECH_MODE),
      "Frames to wait at the start before launching.\nSet stays fixed; Random rerolls each attempt."),
    r(LAUNCH_DELAY, "Range", "tech_delay_range", Control::Slider,
      "Wait 10 to 90 frames, default 30.\nPlayer 1 is held at the start during the delay."),
    r(TECH_ATTEMPT, "DI", "tech_di", Control::Dropdown(&o::TECH_DI),
      "Off is neutral; Player reads your stick.\nSet uses the direction grid; Random chooses a chip."),
    r(TECH_ATTEMPT, "DI direction", "tech_di_direction", Control::DirectionGrid { single: true },
      "The direction used by DI Set.\nIn and Out are relative to the chosen tech point."),
    r(TECH_ATTEMPT, "Facing", "tech_facing", Control::Dropdown(&o::TECH_FACING),
      "Face the tech point, left, right or a random side.\nRandom chooses again for each attempt."),
    r(TECH_ATTEMPT, "Camera", "tech_camera", Control::Dropdown(&o::TECH_CAMERA),
      "Follow the attempt or frame the whole stage.\nWhole stage uses the target placing camera."),
    r(TECH_ATTEMPT, "Skip wizard preview", "tech_wizard_skip", TOGGLE,
      "Off (default): A after Hit opens Preview.\nOn: A after Hit starts immediately."),
    // Practice games > Mash out: its Off / On row is Start / Stop now; the `mashout` key stays in the file.
    r(MASHOUT, "Start", "", Control::Start(Game::Mashout),
      "Closes the menu and starts Mash out with the settings below.\nWhile it runs, this row reads Stop."),
    r(MASHOUT, "Fighter and move", "", Control::Editor(Editor::MashoutPicker),
      "A opens the fighters; A on one lists its moves to escape.\nThe Random chip picks a random state or a random move of one."),
    // Practice games > Parry practice: its Off is retired (a stored Off reads as 10 attempts); Start and Stop run it.
    r(PARRY, "Start", "", Control::Start(Game::Parry),
      "Closes the menu and starts Parry practice with the settings below.\nWhile it runs, this row reads Stop."),
    r(PARRY, "Parry practice", "parry_practice", Control::Dropdown(&o::PARRY_SESSION),
      "Parry the CPU's recorded move: play it with ZR+Up as usual.\nEvery hit is one attempt; 10 attempts ends a set with a summary."),
    // restriction: parry-practice-start-save-missing
    r(PARRY, "Saved parry practices", "parry_saved", Control::Editor(Editor::ParrySaved),
      "Your saved parry practices: a CPU macro and its Loop each.\nA practice whose macro or start save was deleted can't start."),
    r(PARRY, "Save this parry practice", "parry_save", Control::Editor(Editor::ParrySave),
      "Saves the CPU's active macro and Loop as a practice.\nIts start save is the macro's own."),
    r(EDGE, "Start", "", Control::Start(Game::GuardEdge),
      "Starts with the last setup for this stage or opens the wizard.\nWhile it runs, this row reads Stop."),
    r(EDGE, "CPU fighter and mode", "edge_difficulty",
      Control::Editor(Editor::PracticeCpu(crate::model::edge_juggle::Drill::GuardEdge)),
      "Pick the CPU fighter and its recovery behavior. X changes the CPU level in the fighter popup."),
    r(EDGE, "Reaction", "edge_reaction", Control::Dropdown(&["Frame-perfect", "Human 12 f", "Custom"]),
      "Delay before the CPU reacts to your actions.\nA selects a preset. Left or Right adjusts Custom."),
    r(EDGE, "Zoom landing window", "edge_zoom_window", Control::Number { first: 1, step: 1 },
      "Frames after touchdown that still count as a Zoom win. Hero starts each Zoom with enough MP."),
    r(EDGE, "Set up…", "", Control::Editor(Editor::EdgeJuggleSetup(Game::GuardEdge)),
      "Place the CPU's start, then your own, then preview both.\nOn the CPU's start, X takes the default and Y tries the other side."),
    r(EDGE, "Saved set-ups", "", Control::Editor(Editor::DrillSaved(crate::model::edge_juggle::Drill::GuardEdge)),
      "This stage's saved set-ups, the five used last first.\nA set-up loads only on the floor it was made on."),
    r(EDGE, "Save this set-up…", "", Control::Editor(Editor::DrillSave(crate::model::edge_juggle::Drill::GuardEdge)),
      "Names and saves the last set-up made on this stage.\nIt keeps both starts, the percent and the start options."),
    r(EDGE, "Session", "edge_attempts", Control::Dropdown(&["10 attempts", "20 attempts", "Free practice"]),
      "Stop scoring after 10 or 20 attempts, or practise freely.\nUnresolved attempts do not count."),
    r(EDGE, "Start conditions", "edge_start", Control::SubRows(EDGE_START),
      "Set starting damage, midair jumps and placement.\nLoading a set-up updates these values."),
    r(EDGE_START, "CPU percent", "edge_cpu_percent", Control::Number { first: 0, step: 1 },
      "CPU damage at the start of each attempt.\nThe CPU starts in free fall."),
    r(EDGE_START, "CPU midair jumps", "edge_jumps", Control::Dropdown(&["Kept", "Used"]),
      "Kept (default): the CPU starts with its midair jumps.\nUsed: it starts with every midair jump already spent."),
    r(EDGE_START, "Under the stage", "edge_under", TOGGLE,
      "Off (default): the CPU start must be beside the stage.\nOn: A also takes a point under the stage."),
    r(JUGGLE, "Start", "", Control::Start(Game::Juggler),
      "Starts with the last setup for this stage or opens the wizard.\nWhile it runs, this row reads Stop."),
    r(JUGGLE, "CPU fighter and mode", "juggle_difficulty",
      Control::Editor(Editor::PracticeCpu(crate::model::edge_juggle::Drill::Juggler)),
      "Pick the CPU fighter and its escape behavior. X changes the CPU level in the fighter popup."),
    r(JUGGLE, "Reaction", "juggle_reaction", Control::Dropdown(&["Frame-perfect", "Human 12 f", "Custom"]),
      "Delay before the CPU reacts to your actions.\nA selects a preset. Left or Right adjusts Custom."),
    r(JUGGLE, "Set up…", "", Control::Editor(Editor::EdgeJuggleSetup(Game::Juggler)),
      "Choose the CPU's height, position and percent, then your point.\nPreview both positions before starting."),
    r(JUGGLE, "Saved set-ups", "", Control::Editor(Editor::DrillSaved(crate::model::edge_juggle::Drill::Juggler)),
      "This stage's saved set-ups, the five used last first.\nA set-up loads only on the floor it was made on."),
    r(JUGGLE, "Save this set-up…", "", Control::Editor(Editor::DrillSave(crate::model::edge_juggle::Drill::Juggler)),
      "Names and saves the last set-up made on this stage.\nIt keeps both starts, the percent and the start options."),
    r(JUGGLE, "Attempts", "juggle_attempts", Control::Dropdown(&["10", "20", "Free"]),
      "Finish a set of 10 or 20 attempts, or practise freely.\nThe clock starts at release."),
    r(JUGGLE, "Zoom landing window", "juggle_zoom_window", Control::Number { first: 1, step: 1 },
      "Frames after touchdown that still count as a Zoom win. Hero starts each Zoom with enough MP."),
    r(TRAP, "Start", "", Control::Start(Game::LedgeTrap),
      "Starts with the last setup for this stage or opens the wizard.\nWhile it runs, this row reads Stop."),
    r(TRAP, "CPU level", "trap_cpu_level", Control::Dropdown(&["1", "2", "3", "4", "5", "6", "7", "8", "9"]),
      "Choose the stock CPU level, from 1 to 9.\nLeft or Right changes it; A opens the level list."),
    r(TRAP, "Set up…", "", Control::Editor(Editor::EdgeJuggleSetup(Game::LedgeTrap)),
      "Pick the CPU's ledge, then your own start, then preview both.\nOn the ledge page, Y takes the other ledge."),
    r(TRAP, "Saved set-ups", "", Control::Editor(Editor::DrillSaved(crate::model::edge_juggle::Drill::LedgeTrap)),
      "This stage's saved set-ups, the five used last first.\nA set-up loads only on the floor it was made on."),
    r(TRAP, "Save this set-up…", "", Control::Editor(Editor::DrillSave(crate::model::edge_juggle::Drill::LedgeTrap)),
      "Names and saves the last set-up made on this stage.\nIt keeps both starts, the percent and the start options."),
    r(TRAP, "Ledge options", "trap_options", Control::MultiSelect(o::LEDGE_OPTIONS.split_at(4).0),
      "What the CPU does from the ledge.\nWith several ticked it picks one at random."),
    r(TRAP, "Session", "trap_attempts", Control::Dropdown(&["10 attempts", "20 attempts", "Free practice"]),
      "Stop scoring after 10 or 20 attempts, or practise freely.\nUnresolved attempts do not count."),
    r(TRAP, "CPU fighter", "trap_cpu_fighter",
      Control::Editor(Editor::PracticeCpu(crate::model::edge_juggle::Drill::LedgeTrap)),
      "X previews fighter forms. A picks the fighter.\nChoose Current CPU to use the fighter already on stage."),
    r(TRAP, "Round rules", "trap_rules", Control::SubRows(TRAP_RULES),
      "Choose the starting percent, ledge delay and time limits.\nLedge Delay is shared with CPU > Ledge & Tech."),
    r(TRAP_RULES, "CPU percent", "trap_cpu_percent", Control::Number { first: 0, step: 1 },
      "CPU damage at the start of each attempt."),
    delay(TRAP_RULES, "Ledge Delay", "ledge_delay", 10, "ledge_delay_range",
          "Frames the CPU waits before its ledge option.\nThe same setting as CPU > Ledge & Tech > Ledge Delay."),
    // restriction: trap-stage-time
    r(TRAP_RULES, "Time allowed on stage", "trap_fail", Control::Dropdown(&["2.0 s", "2.5 s", "3.0 s"]),
      "How long the CPU may stand on the stage.\nA grab resets the count; time in the air doesn't count."),
    r(TRAP_RULES, "Round time", "trap_time", Control::Dropdown(&o::TRAP_TIME),
      "A round the CPU hasn't won by then counts as kept off.\nUntil KO: only a KO ends the round."),
    r(OPTIONS, "Show playback indicator", "playback_indicator", TOGGLE,
      "On: show which role is playing a recording.\nOff: hide the playback indicator."),
    r(OPTIONS, "Playback delay", "playback_delay", Control::Dropdown(&o::PLAYBACK_DELAY),
      "Frames to wait after the fighters are placed, before\na played recording's first input. 60 frames is one second."),
];

/// Number of `ROWS` of a page that are visible with the pilot absent (and with it present, minus
/// one: the info row replaces the two fallback rows).
#[cfg(test)]
pub fn row_count(page: Page, pilot_present: bool) -> usize {
    ROWS.iter().filter(|row| GROUPS[usize::from(row.group)].page == page && row.visible(pilot_present)).count()
}

impl Row {
    pub fn page(&self) -> Page {
        GROUPS[usize::from(self.group)].page
    }

    /// Whether the row exists for this install.
    pub fn visible(&self, pilot_present: bool) -> bool {
        match self.vis {
            Vis::Always | Vis::Trace | Vis::TraceOrChoices => true,
            Vis::PilotAbsent => !pilot_present,
            Vis::PilotPresent => pilot_present,
        }
    }

    /// The help panel's two lines.
    pub fn help_lines(&self) -> (&'static str, &'static str) {
        self.help.split_once('\n').unwrap_or((self.help, ""))
    }
}
