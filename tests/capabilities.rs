//! Review R2-1: native capabilities. The declared closures of `model::capabilities` are checked against the
//! runtime source's call graph (`tests/common/callgraph.rs`), every rejected row is shown to disable every
//! entry point that can reach it, and nothing an installed entry point reaches is a rejected native.
//!
//! The runtime cannot run on the host, so "spy the native-call layer" is done on the call graph the same way:
//! for each poisoned row, the natives an installed entry point may call are computed from the code and every
//! one must be allowed by the `Granted` set the boot would hand the native-call layer.

use crate::model;

use crate::callgraph;
use crate::tech_callbacks;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use callgraph::{Func, Graph, Tok};
use model::capabilities::{self, Granted};
use model::sites::Feature;

/// The source condition that prevents a boundary from reaching an ungranted native.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Gate {
    Flag(&'static str),
    DamageLockPair,
}

/// A function the call graph stops at. `owner`: the unit whose closure contains what the boundary reaches
/// (the unit that sets the flag).
struct Boundary {
    function: &'static str,
    owner: Option<Feature>,
    gate: Gate,
}

const BOUNDARIES: &[Boundary] = &[
    // Optional Stage tech owns all adapter native calls. These are real first-condition
    // checks of the flag boot sets only after its complete closure passed.
    Boundary { function: "tech::frame", owner: Some(Feature::TechPractice), gate: Gate::Flag("tech_ready") },
    // The placement picker reads Tech practice's traced floors, and walks that outline, only through this.
    Boundary { function: "tech::floors", owner: Some(Feature::TechPractice), gate: Gate::Flag("tech_ready") },
    // BTT advances the same read-only walk from its own primary fighter pass.
    Boundary { function: "tech::snap_scan", owner: Some(Feature::TechPractice), gate: Gate::Flag("tech_ready") },
    Boundary { function: "tech_adapter::frame", owner: Some(Feature::TechPractice), gate: Gate::Flag("tech_ready") },
    // Only the installed Tech wizard can borrow P1 sleep; its teardown owns the wake.
    Boundary { function: "tech_adapter::end_practice", owner: Some(Feature::TechPractice), gate: Gate::Flag("tech_ready") },
    Boundary { function: "tech_adapter::di_before", owner: Some(Feature::TechPractice), gate: Gate::Flag("tech_ready") },
    Boundary { function: "tech_adapter::pending_decision", owner: Some(Feature::TechPractice), gate: Gate::Flag("tech_ready") },
    Boundary { function: "tech_adapter::confirm_decision", owner: Some(Feature::TechPractice), gate: Gate::Flag("tech_ready") },
    Boundary { function: "tech_adapter::decision", owner: Some(Feature::TechPractice), gate: Gate::Flag("tech_ready") },
    // The advisory alone requires these extra readers, checked by its own stock flag.
    Boundary { function: "tech_decision::passive_floor_speed", owner: None, gate: Gate::Flag("MAIN_SPEED_STOCK") },
    Boundary { function: "tech_adapter::place", owner: Some(Feature::TechPractice), gate: Gate::Flag("tech_ready") },
    Boundary { function: "tech_adapter::launch", owner: Some(Feature::TechPractice), gate: Gate::Flag("tech_ready") },
    Boundary { function: "tech_adapter::restore", owner: Some(Feature::TechPractice), gate: Gate::Flag("tech_ready") },
    Boundary { function: "tech_adapter::attempt", owner: Some(Feature::TechPractice), gate: Gate::Flag("tech_ready") },
    // Mash out row 121 (mashout-ganon-tech) reads Tech practice's decision snapshot and guard edge only through these.
    Boundary { function: "tech_adapter::mash_snapshot", owner: Some(Feature::TechPractice), gate: Gate::Flag("tech_ready") },
    Boundary { function: "tech_adapter::mash_entered", owner: Some(Feature::TechPractice), gate: Gate::Flag("tech_ready") },
    Boundary { function: "tech_adapter::mash_guard", owner: Some(Feature::TechPractice), gate: Gate::Flag("tech_ready") },
    // The two native Training games reuse installed callbacks. Refusing one of their
    // readers or placement calls leaves those other hooks available.
    Boundary { function: "edge_juggle::frame", owner: Some(Feature::EdgeJuggle), gate: Gate::Flag("INSTALLED") },
    Boundary { function: "edge_juggle::controls_cpu", owner: Some(Feature::EdgeJuggle), gate: Gate::Flag("INSTALLED") },
    Boundary { function: "edge_juggle::ai_correction", owner: Some(Feature::EdgeJuggle), gate: Gate::Flag("INSTALLED") },
    Boundary { function: "edge_juggle::player_height_request", owner: Some(Feature::EdgeJuggle), gate: Gate::Flag("INSTALLED") },
    // Native sleep handback belongs to the feature that installed and borrowed it.
    Boundary { function: "edge_juggle::end_placement_sleep", owner: Some(Feature::EdgeJuggle), gate: Gate::Flag("INSTALLED") },
    Boundary { function: "record_place::end_placement_sleep", owner: Some(Feature::RecordPlace), gate: Gate::Flag("INSTALLED") },
    // Record placement's frame, input clock and load targets use its own guarded native closure.
    // Only this independently installed editor borrowed the posed fighter fields.
    Boundary { function: "scrub_hold::end_practice", owner: Some(Feature::RecordPlace), gate: Gate::Flag("installed") },
    Boundary { function: "record_place::frame", owner: Some(Feature::RecordPlace), gate: Gate::Flag("INSTALLED") },
    Boundary { function: "record_place::poll", owner: Some(Feature::RecordPlace), gate: Gate::Flag("INSTALLED") },
    Boundary { function: "record_place::load_target", owner: Some(Feature::RecordPlace), gate: Gate::Flag("INSTALLED") },
    Boundary { function: "record_place::stage", owner: Some(Feature::RecordPlace), gate: Gate::Flag("INSTALLED") },
    Boundary { function: "record_place::granted", owner: Some(Feature::RecordPlace), gate: Gate::Flag("INSTALLED") },
    // Zoom alone requires Hero's menu rows and the damage/capture readers.
    Boundary { function: "zoom::zoom_pad", owner: None, gate: Gate::Flag("installed") },
    Boundary { function: "zoom::observe_zoom", owner: None, gate: Gate::Flag("installed") },
    Boundary { function: "edge_juggle::held_by", owner: None, gate: Gate::Flag("capture_parent_granted") },
    // Steering PK Thunder needs the existing article grants. If any are missing,
    // the read yields to stock; other drill corrections do not depend on them.
    Boundary { function: "niche_pad::bolt_input", owner: None, gate: Gate::Flag("bolt_reads_granted") },
    Boundary { function: "niche_pad::link_bomb_phase", owner: None, gate: Gate::Flag("link_bomb_reads_granted") },
    Boundary { function: "niche_pad::owned_link_bomb", owner: None, gate: Gate::Flag("link_bomb_reads_granted") },
    Boundary { function: "state_restore::olimar_pikmin_count", owner: None, gate: Gate::Flag("olimar_reads_granted") },
    Boundary { function: "startup_dodge::covers_contact", owner: None, gate: Gate::Flag("forecast_reads_granted") },
    Boundary { function: "cpu_level::poll_drill", owner: Some(Feature::EdgeJuggle), gate: Gate::Flag("DRILL_BEHAVIOR") },
    // The save-state step of the per-fighter frame wrapper: a no-op until boot activates package 3.
    // Returning the two original fighter flags is a StateCore operation. Its own first condition checks the same boot grant.
    Boundary { function: "wing::end", owner: Some(Feature::StateCore), gate: Gate::Flag("ACTIVE") },
    Boundary { function: "states::frame", owner: Some(Feature::StateCore), gate: Gate::Flag("ACTIVE") },
    // The two scoped lock controls resolve together before any native can be called.
    Boundary { function: "state_natives::second_damage_lock", owner: None, gate: Gate::DamageLockPair },
    // The optional hide/cursor loans own these calls when their matching grants were available.
    // The non-cursor fields still return when the optional cursor calls were unavailable.
    Boundary { function: "hide_cpu_tags::return_body_fields", owner: None, gate: Gate::Flag("identity_grants") },
    Boundary { function: "hide_cpu_tags::set_flag", owner: None, gate: Gate::Flag("cursor_grants") },
    // The frame wrapper's per-feature facts and appliers: each checks its feature's install flag first.
    Boundary { function: "cpu::frame_advantage", owner: Some(Feature::CpuMash), gate: Gate::Flag("MASH_ON") },
    Boundary { function: "cpu::mash_facts", owner: Some(Feature::CpuMash), gate: Gate::Flag("MASH_ON") },
    Boundary { function: "cpu::mash_player_position", owner: Some(Feature::CpuMash), gate: Gate::Flag("MASH_ON") },
    Boundary { function: "cpu::apply_mash", owner: Some(Feature::CpuMash), gate: Gate::Flag("MASH_ON") },
    Boundary { function: "cpu_reaction::contribution", owner: Some(Feature::CpuMash), gate: Gate::Flag("MASH_ON") },
    Boundary { function: "cpu_reaction::interrupt", owner: Some(Feature::CpuMash), gate: Gate::Flag("MASH_ON") },
    Boundary { function: "cpu::ledge_facts", owner: Some(Feature::CpuLedge), gate: Gate::Flag("LEDGE_ON") },
    Boundary { function: "cpu::tech_facts", owner: Some(Feature::CpuTech), gate: Gate::Flag("TECH_ON") },
    Boundary { function: "cpu::apply_tech", owner: Some(Feature::CpuTech), gate: Gate::Flag("TECH_ON") },
    Boundary { function: "cpu::apply_defence", owner: Some(Feature::CpuDefence), gate: Gate::Flag("DEFENCE_ON") },
    // The run-time texture helper (u4): every entry of it checks `usable()` (its rows passed and were granted) first.
    Boundary { function: "texture::load", owner: Some(Feature::UiTexture), gate: Gate::Flag("usable") },
    Boundary { function: "texture::load_resident", owner: Some(Feature::UiTexture), gate: Gate::Flag("usable") },
    Boundary { function: "texture::poll", owner: Some(Feature::UiTexture), gate: Gate::Flag("usable") },
    Boundary { function: "texture::bind", owner: Some(Feature::UiTexture), gate: Gate::Flag("usable") },
    Boundary { function: "texture::unbind", owner: Some(Feature::UiTexture), gate: Gate::Flag("usable") },
    Boundary { function: "texture::release", owner: Some(Feature::UiTexture), gate: Gate::Flag("usable") },
    Boundary { function: "texture::tick", owner: Some(Feature::UiTexture), gate: Gate::Flag("usable") },
    // Package 6's CPU-as-P1 call-ins from the CPU core's frame wrapper and the input hooks: nothing runs until its install says so.
    Boundary { function: "p1::incoming", owner: Some(Feature::P1Cpu), gate: Gate::Flag("installed") },
    Boundary { function: "p1::frame", owner: Some(Feature::P1Cpu), gate: Gate::Flag("installed") },
    Boundary { function: "p1::input", owner: Some(Feature::P1Cpu), gate: Gate::Flag("installed") },
    // Package 4, S4-4: the named-macro layer's per-frame and input call-ins from the CPU core's frame wrapper and the input stage: nothing runs until
    // its install (`macros::install`, only when the unit's whole closure passed) has set READY.
    Boundary { function: "macros::frame_before", owner: Some(Feature::NamedMacros), gate: Gate::Flag("ready") },
    Boundary { function: "macros::frame_after", owner: Some(Feature::NamedMacros), gate: Gate::Flag("ready") },
    Boundary { function: "macros::practice_frame_after", owner: Some(Feature::NamedMacros), gate: Gate::Flag("ready") },
    Boundary { function: "named_macros::hold_panel_fighter", owner: Some(Feature::NamedMacros), gate: Gate::Flag("ready") },
    Boundary { function: "named_macros::end_panel_stops", owner: Some(Feature::NamedMacros), gate: Gate::Flag("ready") },
    Boundary { function: "macros::on_p1_input", owner: Some(Feature::NamedMacros), gate: Gate::Flag("ready") },
    // ui-screens: the layer's after-draw call-in from the Training layout tick (the clip editor's held scrub).
    Boundary { function: "macros::after_layout_draw", owner: Some(Feature::NamedMacros), gate: Gate::Flag("ready") },
    // SPEC-core-06: the hitbox visualizer's per-fighter pass, called from the CPU core's frame wrapper: nothing until boot installs it.
    Boundary { function: "hitbox::frame", owner: Some(Feature::Hitbox), gate: Gate::Flag("INSTALLED") },
    // The own orbs' layout-tick draw (decision HB-OWN-ORBS).
    Boundary { function: "hitbox::draw_orbs", owner: Some(Feature::Hitbox), gate: Gate::Flag("INSTALLED") },
    // Its Less Lag late redraw, called by Online Deluxe through `late_hud::late` (lane lesslag-coop).
    Boundary { function: "hitbox::late_orbs", owner: Some(Feature::Hitbox), gate: Gate::Flag("INSTALLED") },
    // The compact strip's fade reads the overlay's fighter anchors on the layout tick: none until boot installs the overlay.
    Boundary { function: "hitbox::fighter_screen_anchors", owner: Some(Feature::Hitbox), gate: Gate::Flag("INSTALLED") },
    // The input display's reads in the input-delay hook: dormant until boot enables the display.
    Boundary { function: "input_display::on_p1_poll", owner: Some(Feature::InputDisplay), gate: Gate::Flag("ENABLED") },
    // SPEC-input-06: the frame strip's frame, from the CPU core's player-entry frame: dormant until boot enables the display.
    Boundary { function: "input_display::sample_frame", owner: Some(Feature::InputDisplay), gate: Gate::Flag("ENABLED") },
    Boundary { function: "input_display::sampling", owner: Some(Feature::InputDisplay), gate: Gate::Flag("ENABLED") },
    // Its hitstun-left read: the CPU tech unit's work_get_float row (boot sets the flag from that unit's closure).
    Boundary { function: "input_display::reaction_left", owner: Some(Feature::CpuTech), gate: Gate::Flag("REACTION_ON") },
    // The motion read is the CPU mash unit's motion_kind row.
    Boundary { function: "input_display::p1_motion", owner: Some(Feature::CpuMash), gate: Gate::Flag("ANGLE_ON") },
    // The travel position reads are the Recording unit's rows.
    Boundary { function: "input_display::p1_position", owner: Some(Feature::Recording), gate: Gate::Flag("AIM_ON") },
    // A saved combo's "recorded on": the CPU core unit's utility_get_kind row (boot sets the flag from that unit's closure).
    Boundary { function: "input_display::p1_fighter", owner: Some(Feature::CpuCore), gate: Gate::Flag("KIND_ON") },
    Boundary { function: "input_display::lane_player", owner: Some(Feature::CpuCore), gate: Gate::Flag("KIND_ON") },
    // The native hurt-shape read is optional; boot sets its flag only when every grader row passed.
    Boundary { function: "input_display::grade_native_hit", owner: Some(Feature::InputDisplay), gate: Gate::Flag("GRADER_LIVE") },
    Boundary { function: "hitbox::egg_native_hit", owner: Some(Feature::Hitbox), gate: Gate::Flag("INSTALLED") },
    Boundary { function: "hitbox::helper_transaction", owner: Some(Feature::Hitbox), gate: Gate::Flag("INSTALLED") },
    Boundary { function: "hitbox::optional_actor_accessor", owner: None, gate: Gate::Flag("granted") },
    Boundary { function: "input_display::attacker_owner", owner: Some(Feature::Hitbox), gate: Gate::Flag("OWNER_ON") },
    // Animation reads are optional for capture and its callers.
    Boundary { function: "replay_capture::sampled_pose", owner: None, gate: Gate::Flag("pose_reads_granted") },
    // The recorder's entry points the other features call: dormant until boot enables the recorder.
    Boundary { function: "recorder::request_playback", owner: Some(Feature::Recording), gate: Gate::Flag("ENABLED") },
    Boundary { function: "recorder::on_p1_poll", owner: Some(Feature::Recording), gate: Gate::Flag("ENABLED") },
    Boundary { function: "recorder::tint_player", owner: Some(Feature::Recording), gate: Gate::Flag("ENABLED") },
    // rc.14 Break the Targets' camera: the fixed-camera switch, called from the P1 pass. It needs the
    // camera unit's `change_active_camera` row, so it stands behind its flag (boot sets it from that unit's closure) and a rejected
    // row turns off only this camera, never the hitbox visualizer or Eggs-ercise that the pass belongs to.
    Boundary { function: "lockon::update_practice_items", owner: Some(Feature::Lockon), gate: Gate::Flag("USABLE") },
    Boundary { function: "lockon::poll_hit", owner: Some(Feature::Lockon), gate: Gate::Flag("USABLE") },
    // Mash's native-touching call-ins share the final boot admission, independent of CPU Defence.
    Boundary { function: "mashout::frame", owner: Some(Feature::Mashout), gate: Gate::Flag("READY") },
    Boundary { function: "mashout::seed_token", owner: Some(Feature::Mashout), gate: Gate::Flag("READY") },
    Boundary { function: "mashout::seed_after", owner: Some(Feature::Mashout), gate: Gate::Flag("READY") },
    Boundary { function: "mashout::owns_cpu", owner: Some(Feature::Mashout), gate: Gate::Flag("READY") },
    // Row 121's status-change seam from cpu_common (mashout-ganon-tech).
    Boundary { function: "mashout::tech_contact", owner: Some(Feature::Mashout), gate: Gate::Flag("READY") },
    Boundary { function: "mashout::tech_confirm", owner: Some(Feature::Mashout), gate: Gate::Flag("READY") },
    Boundary { function: "btt_camera::frame", owner: Some(Feature::CpuCamera), gate: Gate::Flag("USABLE") },
    Boundary { function: "btt_camera::restore_native", owner: Some(Feature::CpuCamera), gate: Gate::Flag("USABLE") },
    Boundary { function: "btt::frame", owner: Some(Feature::Hitbox), gate: Gate::Flag("USABLE") },
    Boundary { function: "hitbox::trace_point", owner: Some(Feature::Hitbox), gate: Gate::Flag("INSTALLED") },
    Boundary { function: "hitbox::target_projector", owner: Some(Feature::Hitbox), gate: Gate::Flag("INSTALLED") },
    Boundary { function: "hitbox::trace_preview_shift", owner: Some(Feature::Hitbox), gate: Gate::Flag("INSTALLED") },
    Boundary { function: "target_trace::root_z", owner: None, gate: Gate::Flag("depth_granted") },
    // The review camera/visualizer can consume only a placement scrub's held-body sample.
    Boundary { function: "target_trace::camera_frame_current", owner: Some(Feature::RecordPlace), gate: Gate::Flag("installed") },
    Boundary { function: "hitbox::trace_combat_owner", owner: Some(Feature::Hitbox), gate: Gate::Flag("INSTALLED") },
    Boundary { function: "btt_projectiles::owns_trace_issuer", owner: Some(Feature::BttProjectiles), gate: Gate::Flag("READY") },
    Boundary { function: "btt_projectiles::retains_trace_source", owner: Some(Feature::BttProjectiles), gate: Gate::Flag("READY") },
    Boundary { function: "btt_projectiles::visit_articles", owner: Some(Feature::BttProjectiles), gate: Gate::Flag("READY") },
    Boundary { function: "btt_projectiles::hit", owner: Some(Feature::BttProjectiles), gate: Gate::Flag("READY") },
    Boundary { function: "btt_projectiles::observe_articles", owner: Some(Feature::BttProjectiles), gate: Gate::Flag("READY") },
];

/// Every entry point that is not a `#[skyline::hook]` function, with its install unit.
const EXTRA_ENTRIES: &[(&str, Feature)] = &[
    ("cpu::on_frame", Feature::CpuCore),
    ("reset_hub::on_init", Feature::ResetHub),
    ("cpu_common::di_hook", Feature::CpuCommon),
    ("cpu_common::change_status_hook", Feature::CpuCommon),
    ("cpu_common::sub_guard_cont_hook", Feature::CpuCommon),
];

/// The install unit of every `#[skyline::hook]` function, by module (a module whose hooks belong to several
/// units is listed by function).
fn unit_of_hook(f: &Func) -> Option<Feature> {
    let by_function = match f.key().as_str() {
        "lockon::egg_damage_add" => Some(Feature::Hitbox),
        "cpu::cpu_sdi_hook" | "cpu::cpu_stick_x_hook" | "cpu::cpu_stick_y_hook" | "cpu::cpu_clatter_start_hook" => Some(Feature::CpuDefence),
        "cpu::cpu_transition_term_hook" => Some(Feature::CpuLedge),
        "cpu::cpu_motion_change_hook" | "cpu::cpu_quake_pos_hook" => Some(Feature::CpuTech),
        "cpu::cpu_check_button_on_hook" | "cpu::cpu_check_button_off_hook" | "cpu::cpu_stick_x_no_clamp_hook" | "cpu::cpu_stick_y_no_clamp_hook" | "cpu::cpu_shield_param_hook" => {
            Some(Feature::CpuShield)
        }
        "cpu::cpu_command_flag_hook" => Some(Feature::CpuMash),
        "cpu::cpu_common_params_hook" => Some(Feature::CpuShieldDamage),
        "cpu::cpu_camera_mode_hook" | "cpu::cpu_camera_setup_hook" => Some(Feature::CpuCamera),
        _ => None,
    };
    if by_function.is_some() {
        return by_function;
    }
    match f.module.as_str() {
        "input_delay" => Some(Feature::InputDelay),
        "nro_load" => Some(Feature::NroLoad),
        "input_display" => Some(Feature::InputDisplay),
        "hitbox" => Some(Feature::Hitbox),
        "lra_reset" => Some(Feature::LraReset),
        "stage_hazards" => Some(Feature::StageHazards),
        "recorder" => Some(Feature::Recording),
        "notices" => Some(Feature::Notices),
        "developer" => Some(Feature::DeveloperDebug),
        "states" | "state_restore" => Some(Feature::StateCore),
        "anchors" | "archive" => Some(Feature::Ui),
        "cpu_pilot" => Some(Feature::P1Cpu),
        // Package 4, S4-4: the live replay capture adapter's hooks (the named-macro layer's unit).
        "live_replay" => Some(Feature::NamedMacros),
        _ => None,
    }
}

struct Analysis {
    graph: Graph,
    consts: BTreeMap<String, usize>,
    pkg3_consts: BTreeMap<String, usize>,
}

impl Analysis {
    fn new() -> Analysis {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        // Package 6's lobby, Mii and roster code and its seam installer have their own guard system (the seam rows of
        // `model::seams`, `seam_install::gate`) and are not part of this model; what they call through `game::natives` and
        // `state_natives` is still behind the grant check.
        let mut graph = Graph::scan(&root.join("src/runtime"), &["lobby", "mii", "roster", "seams"]);
        graph.dynamic.extend(tech_callbacks::EDGES.iter().map(|&(from,to)| (from.to_owned(),to.to_owned())));
        // Function-pointer tables the text cannot show: the layout tick runs the registered draw callbacks.
        graph.dynamic.push(("hud::run".to_owned(), "hud_draw::draw".to_owned()));
        graph.dynamic.push(("hud::run".to_owned(), "hitbox::draw_orbs".to_owned()));
        // The shared production planner calls the runtime's AttackReader too (a fighter's pass and its articles').
        for to in ["hitbox::active", "hitbox::data", "hitbox::read_u64", "hitbox::read_f32", "hitbox::motion"] {
            graph.dynamic.push(("hitbox::frame".to_owned(), to.to_owned()));
        }
        // The model planner calls the receipt-aware reader; each of its trait methods delegates
        // to the corresponding GameAttacks method after admission.
        for (checked, native) in [
            ("collision_attacks::active", "hitbox::active"), ("collision_attacks::data", "hitbox::data"),
            ("collision_attacks::read_u64", "hitbox::read_u64"), ("collision_attacks::read_f32", "hitbox::read_f32"),
        ] {
            graph.dynamic.push(("hitbox::object_hits_with".to_owned(), checked.to_owned()));
            graph.dynamic.push((checked.to_owned(), native.to_owned()));
        }
        // rc.14 spots: the frame strip reads each fighter's attack slots through the same reader (hitbox::powers).
        for to in ["hitbox::active", "hitbox::data", "hitbox::read_f32"] {
            graph.dynamic.push(("input_display::sample".to_owned(), to.to_owned()));
        }
        for to in ["lockon::create_target_item", "lockon::place_target_item", "lockon::retire_target_item", "lockon::owns_live_item"] {
            graph.dynamic.push(("lockon::update_practice_items".to_owned(), to.to_owned()));
        }
        // The model's generic DownBody invokes these runtime methods during the request.
        for to in ["record_place::force_down", "record_place::face", "record_place::set_face"] {
            graph.dynamic.push(("record_place::act".to_owned(), to.to_owned()));
        }
        for (from, to) in &graph.dynamic {
            assert_eq!(graph.find(from).len(), 1, "dynamic edge source {from}");
            assert_eq!(graph.find(to).len(), 1, "dynamic edge target {to}");
        }
        let consts = callgraph::model_offsets(&root.join("src/model"));
        let pkg3_consts = callgraph::model_offset_table(&root.join("src/model/sites_pkg3.rs"));
        Analysis { graph, consts, pkg3_consts }
    }

    /// `(function index, unit)` of every entry point.
    fn entries(&self) -> Vec<(usize, Feature)> {
        let mut out = Vec::new();
        for (i, f) in self.graph.funcs.iter().enumerate() {
            if f.attrs.contains("skyline::hook") {
                if f.key() == "cut_file::picture_copied" {
                    let (offsets, boundaries) = self.reach(i);
                    let called: Vec<_> = offsets.into_iter().filter_map(capabilities::call_name).collect();
                    assert!(called.is_empty() && boundaries.is_empty(),
                        "seam-guarded cut-file hook reaches capability calls {called:?} or boundaries {boundaries:?}");
                    continue;
                }
                let unit = unit_of_hook(f).unwrap_or_else(|| panic!("hook {} has no declared unit", f.key()));
                out.push((i, unit));
            }
        }
        for (key, unit) in EXTRA_ENTRIES {
            let found = self.graph.find(key);
            assert_eq!(found.len(), 1, "entry point {key} must be one function");
            out.push((found[0], *unit));
        }
        out
    }

    fn boundary_keys(&self) -> BTreeSet<String> {
        BOUNDARIES.iter().map(|b| b.function.to_owned()).collect()
    }

    /// The offsets a function names itself (calls it can make or words it reads).
    fn own_offsets(&self, f: &Func) -> BTreeSet<usize> {
        Graph::offset_consts(f).iter().filter_map(|n| self.consts.get(n).copied()).collect()
    }

    /// The three standalone optional queries name a literal in the model's package 3 table.
    /// A same-named local or computed argument has no such proof.
    fn pure_grant_offset(&self, f: &Func) -> Option<usize> {
        let [Tok::Ident(game), Tok::PathSep, Tok::Ident(granted), Tok::Punct('('),
            Tok::Ident(krate), Tok::PathSep, Tok::Ident(model), Tok::PathSep,
            Tok::Ident(table), Tok::PathSep, Tok::Ident(name), Tok::Punct(')')]
            = &f.body[..] else { return None; };
        if game == "game" && granted == "granted" && krate == "crate" && model == "model"
            && table == "sites_pkg3" && name.ends_with("_OFFSET")
        {
            return self.pkg3_consts.get(name).copied();
        }
        None
    }

    /// A proven grant query contributes no native requirement of its own.
    /// Its callees remain part of the analysis.
    fn required_offsets(&self, f: &Func) -> BTreeSet<usize> {
        if self.pure_grant_offset(f).is_some() {
            BTreeSet::new()
        } else {
            self.own_offsets(f)
        }
    }

    /// The game offsets reachable from `start`, not descending into a boundary (boundaries met are returned).
    fn reach(&self, start: usize) -> (BTreeSet<usize>, BTreeSet<String>) {
        let stop = self.boundary_keys();
        let mut seen = BTreeSet::new();
        let mut work = vec![start];
        let mut offsets = BTreeSet::new();
        let mut hit = BTreeSet::new();
        while let Some(i) = work.pop() {
            if !seen.insert(i) {
                continue;
            }
            offsets.extend(self.required_offsets(&self.graph.funcs[i]));
            for callee in self.graph.callees(i) {
                let key = self.graph.funcs[callee].key();
                if stop.contains(&key) {
                    hit.insert(key);
                } else {
                    work.push(callee);
                }
            }
        }
        (offsets, hit)
    }

    /// The offsets of an entry's own hook row.
    fn hook_offset(&self, f: &Func) -> Option<usize> {
        f.hook_offset_const().and_then(|n| self.consts.get(&n).copied())
    }

    /// Whether every row a call of `offset` relies on belongs to `unit` (its own, Training's, or the core's for
    /// the CPU features), so it is not a cross-feature need.
    fn owned_by(&self, offset: usize, unit: Feature) -> bool {
        let core =
            matches!(unit, Feature::CpuDefence | Feature::CpuLedge | Feature::CpuTech | Feature::CpuShield | Feature::CpuMash | Feature::CpuCommon | Feature::CpuShieldDamage | Feature::CpuCamera);
        // A call holds when every row naming the function passed: it is the unit's own only when they all are.
        capabilities::call_rows(offset)
            .all(|rep| capabilities::equivalent_rows(rep).any(|row| capabilities::unit_of_row(row) == unit || row.feature == Feature::Training || (core && row.feature == Feature::CpuCore)))
    }

    /// The computed cross-feature closure of every unit: the call names of what its entry points reach (and what
    /// its boundaries reach) that it does not own.
    fn cross_needs(&self) -> BTreeMap<&'static str, BTreeSet<&'static str>> {
        let mut out: BTreeMap<&'static str, BTreeSet<&'static str>> = BTreeMap::new();
        let mut add = |unit: Feature, offsets: &BTreeSet<usize>| {
            for &offset in offsets {
                if capabilities::call_name(offset).is_some() && !self.owned_by(offset, unit) {
                    out.entry(unit.name()).or_default().insert(capabilities::call_name(offset).unwrap());
                }
            }
        };
        let mut boundaries_hit: BTreeSet<String> = BTreeSet::new();
        for (i, unit) in self.entries() {
            let (offsets, hit) = self.reach(i);
            add(unit, &offsets);
            boundaries_hit.extend(hit);
        }
        for b in BOUNDARIES {
            let Some(owner) = b.owner else { continue };
            for start in self.graph.find(b.function) {
                // A boundary's own body and what it reaches without crossing another boundary: the others are processed
                // on their own, with their own owner.
                let (offsets, _) = self.reach(start);
                add(owner, &offsets);
            }
        }
        out
    }
}

fn declared() -> BTreeMap<&'static str, BTreeSet<&'static str>> {
    capabilities::CROSS_NEEDS.iter().map(|(unit, names)| (unit.name(), names.iter().copied().collect())).collect()
}

/// Prints `CROSS_NEEDS` as Rust source with
/// `cargo test --test all -- capabilities::print_cross_needs --exact --ignored --nocapture`.
#[test]
#[ignore]
fn print_cross_needs() {
    let a = Analysis::new();
    let computed = a.cross_needs();
    println!("pub static CROSS_NEEDS: [(Feature, &[&str]); {}] = [", computed.len());
    for (unit, names) in &computed {
        println!("    (Feature::{}, &[{}]),", variant(unit), names.iter().map(|n| format!("\"{n}\"")).collect::<Vec<_>>().join(", "));
    }
    println!("];");

    // Show one shortest source witness from a real entry or installed boundary
    // for each missing declared dependency. Keep the printable table above.
    let declared = declared();
    let empty = BTreeSet::new();
    let entries = a.entries();
    for (unit, rows) in &computed {
        for row in rows.difference(declared.get(unit).unwrap_or(&empty)) {
            let offset = capabilities::find(row).expect("computed row").offset;
            let from_entries = entries.iter()
                .filter(|(_, feature)| feature.name() == *unit)
                .map(|(i, _)| *i);
            let from_boundaries = BOUNDARIES.iter()
                .filter(|b| b.owner.is_some_and(|feature| feature.name() == *unit))
                .flat_map(|b| a.graph.find(b.function));
            let chain = from_entries.chain(from_boundaries)
                .map(|i| witness(&a, i, offset))
                .filter(|chain| !chain.is_empty())
                .min_by_key(|chain| (chain.len(), chain.join(" -> ")))
                .expect("cross-needs witness");
            println!("cross-needs witness {unit}/{row}: {}", chain.join(" -> "));
        }
    }
}

#[test]
fn generic_collision_planner_calls_the_checked_reader_then_the_concrete_game_operation() {
    let a = Analysis::new();
    let [planner] = a.graph.find("hitbox::object_hits_with")[..] else { panic!("collision planner"); };
    for entry in ["hitbox::object_hits_for", "hitbox::p1_read"] {
        let [i] = a.graph.find(entry)[..] else { panic!("collision reader {entry}"); };
        assert!(a.graph.callees(i).contains(&planner), "{entry} bypasses checked planner");
    }
    let body = &a.graph.funcs[planner].body;
    for contract in ["collision_attacks::CollisionReader { attacks: GameAttacks(at), live }",
        "hitbox::want_hitboxes(&mut reader,"] {
        let expected = callgraph::lex(contract);
        assert!(body.windows(expected.len()).any(|tokens| tokens == expected));
    }
    for method in ["active", "data", "read_u64", "read_f32"] {
        let [checked] = a.graph.find(&format!("collision_attacks::{method}"))[..] else { panic!("{method} wrapper"); };
        let [native] = a.graph.find(&format!("hitbox::{method}"))[..] else { panic!("{method} concrete reader"); };
        assert!(a.graph.callees(planner).contains(&checked));
        let expected = callgraph::lex(&format!("GameAttacks::{method}(&mut self.attacks,"));
        assert!(a.graph.funcs[checked].body.windows(expected.len()).any(|tokens| tokens == expected));
        assert!(a.graph.callees(checked).contains(&native));
    }
}

#[test]
fn camera_word_loan_does_not_resolve_to_fighter_field_loans() {
    let analysis = Analysis::new();
    let entries = ["btt_camera::restore_native", "btt_camera::restore_centre"];
    for entry in entries {
        let [start] = analysis.graph.find(entry)[..] else { panic!("camera entry {entry}"); };
        let callees = analysis.graph.callees(start);
        assert!(callees.iter().any(|&i| analysis.graph.funcs[i].key() == "native_loan::restore"));
        assert!(callees.iter().all(|&i| !matches!(
            analysis.graph.funcs[i].file.as_str(), "features/hide_cpu_tags.rs" | "features/states/wing.rs"
        )));
    }
    let [end] = analysis.graph.find("hide_cpu_tags::end")[..] else { panic!("fighter field return"); };
    assert!(analysis.graph.callees(end).iter().any(|&i|
        analysis.graph.funcs[i].key() == "hide_cpu_tags::return_held_fields"));
    let [wing] = analysis.graph.find("wing::end")[..] else { panic!("Sephiroth wing return"); };
    assert!(analysis.graph.callees(wing).iter().any(|&i|
        analysis.graph.funcs[i].key() == "wing::return_raised_wing_flags"));
}

/// `cpu_core` -> `CpuCore`.
fn variant(name: &str) -> String {
    name.split('_').map(|w| w[..1].to_uppercase() + &w[1..]).collect()
}
#[test]
#[ignore]
fn dump_reach() {
    let a = Analysis::new();
    for (i, unit) in a.entries() {
        let f = &a.graph.funcs[i];
        let (offsets, hit) = a.reach(i);
        let rows: Vec<String> =
            offsets.iter().filter(|&&o| capabilities::call_name(o).is_some()).map(|&o| format!("{}{}", capabilities::call_name(o).unwrap(), if a.owned_by(o, unit) { "" } else { "*" })).collect();
        println!("{} [{}] hook={:?} boundaries={:?}\n    {}", f.key(), unit.name(), a.hook_offset(f).and_then(capabilities::call_name), hit, rows.join(" "));
    }
}

fn witness(a: &Analysis, start: usize, offset: usize) -> Vec<String> {
    let stop = a.boundary_keys();
    let mut parent: BTreeMap<usize, usize> = BTreeMap::new();
    let mut queue = std::collections::VecDeque::from([start]);
    let mut seen = BTreeSet::from([start]);
    while let Some(i) = queue.pop_front() {
        if a.required_offsets(&a.graph.funcs[i]).contains(&offset) {
            let mut chain = vec![a.graph.funcs[i].key()];
            let mut at = i;
            while let Some(&p) = parent.get(&at) {
                chain.push(a.graph.funcs[p].key());
                at = p;
            }
            chain.reverse();
            return chain;
        }
        for callee in a.graph.callees(i) {
            if !stop.contains(&a.graph.funcs[callee].key()) && seen.insert(callee) {
                parent.insert(callee, i);
                queue.push_back(callee);
            }
        }
    }
    Vec::new()
}

#[test]
#[ignore]
fn explain() {
    let (Ok(entry), Ok(row)) = (std::env::var("ENTRY"), std::env::var("ROW")) else {
        return;
    };
    let a = Analysis::new();
    let offset = capabilities::find(&row).expect("row").offset;
    for start in a.graph.find(&entry) {
        println!("{}", witness(&a, start, offset).join(" -> "));
    }
}

// ---- the checks -----------------------------------------------------------------------------------------

#[test]
fn every_entry_point_has_a_declared_unit_and_exists() {
    let a = Analysis::new();
    let entries = a.entries();
    assert!(entries.len() >= 65, "{}", entries.len());
    assert!(entries.iter().any(|(i, _)| a.graph.funcs[*i].name == "peach_prob_8"), "the macro-generated probability hooks are entry points too");
    // Every boundary names one function that exists.
    for b in BOUNDARIES {
        assert_eq!(a.graph.find(b.function).len(), 1, "boundary {}", b.function);
    }
}

#[test]
fn the_seam_guarded_cut_file_hook_rejects_a_seeded_capability_dependency() {
    let mut a = Analysis::new();
    let hook = a.graph.find("cut_file::picture_copied")[0];
    a.graph.funcs[hook].body = callgraph::lex("MOTION_KIND_OFFSET");
    assert!(std::panic::catch_unwind(|| a.entries()).is_err());
}

#[test]
fn cross_needs_match_the_call_graph() {
    let computed = Analysis::new().cross_needs();
    let declared = declared();
    if declared != computed { print_cross_needs(); }
    assert_eq!(declared, computed, "regenerate with `print_cross_needs` and review the difference");
}

/// Every game offset the runtime names through a constant is a row (so a native cannot be called without a
/// guard), except the data slots listed here, which are read, never called.
#[test]
fn every_native_the_runtime_names_is_a_guarded_row() {
    let a = Analysis::new();
    // Data slots and field offsets: read, never called.
    let data_slots: BTreeSet<&str> = [
        "FIGHTER_MANAGER_SLOT_OFFSET",
        "ITEM_MANAGER_SLOT_OFFSET",
        "UI_MANAGER_SLOT_OFFSET",
        "FLAG_OFFSET",
        "FIGHTER_ENTRY_ID_FIELD",
        "WORK_CURSOR_OFFSET",
        "LOG_HEAD_OFFSET",
        "TOOL_DURABILITY_OFFSET",
        "TOOL_MATERIAL_OFFSET",
        "TOOL_BROKEN_OFFSET",
        "UI_TEX_SERVICE_SLOT_WORDS_OFFSET",
        // Eggs-ercise's stage range (V2.2): read behind the `camera_limit_range` relied row, which is that accessor's own words.
        "CAMERA_MANAGER_SLOT_OFFSET",
    ]
    .into();
    let mut unguarded = BTreeSet::new();
    for f in &a.graph.funcs {
        if f.attrs.contains("skyline::hook") {
            continue;
        }
        for name in Graph::offset_consts(f) {
            if data_slots.contains(name.as_str()) {
                continue;
            }
            match a.consts.get(&name) {
                Some(offset) if capabilities::call_name(*offset).is_some() => {}
                _ => {
                    unguarded.insert(format!("{} names {name}", f.key()));
                }
            }
        }
    }
    assert!(unguarded.is_empty(), "offset constants with no row: {unguarded:#?}");
}

/// Poison each row alone (as `Foreign`). Every entry point whose code can call the row's function is in a unit
/// that is then blocked; a unit whose entry points reach a boundary owned by a blocked unit never runs that
/// boundary (its flag stays off); and no entry point of an installed unit can reach a native the grant set
/// refuses. The last two are the spy: the natives each installed entry point may call, computed from the
/// code, against what the native-call layer would allow.
#[test]
fn a_poisoned_row_disables_every_entry_point_that_can_reach_it_and_no_installed_one_calls_it() {
    let a = Analysis::new();
    let entries = a.entries();
    let entry_reach: Vec<_> = entries.iter().map(|&(i, _)| a.reach(i).0).collect();
    let hook_offsets: Vec<_> = entries.iter().map(|&(i, _)| a.hook_offset(&a.graph.funcs[i])).collect();
    let mut boundary_reach = Vec::new();
    for b in BOUNDARIES {
        let Some(owner) = b.owner else { continue };
        for start in a.graph.find(b.function) {
            boundary_reach.push((b, owner, a.reach(start).0));
        }
    }
    let mut call_rows = BTreeMap::new();
    for &offset in entry_reach.iter().chain(boundary_reach.iter().map(|(_, _, offsets)| offsets)).flatten() {
        call_rows.entry(offset).or_insert_with(|| capabilities::call_rows(offset).map(|r| r.name).collect::<Vec<_>>());
    }
    let mut units = Vec::new();
    for &(_, unit) in &entries {
        if !units.contains(&unit) { units.push(unit); }
    }
    let mut checked = 0;
    for poisoned in capabilities::all_sites() {
        // Rows with the same bytes and kind of guard on one function pass and fail together (two packages' tables
        // naming one function), so a poisoned row poisons them all.
        let poisoned_names: Vec<&str> = capabilities::equivalent_rows(poisoned).map(|r| r.name).collect();
        let usable = |site: &model::sites::Site| !poisoned_names.contains(&site.name);
        let granted = Granted::from_usable(&usable);
        let blocked: Vec<_> = units.iter().map(|&unit| (unit, capabilities::blocked_by(unit, &usable).is_some())).collect();
        let unit_blocked = |unit: Feature| blocked.iter().find(|(other, _)| *other == unit).unwrap().1;
        for (index, &(i, unit)) in entries.iter().enumerate() {
            let f = &a.graph.funcs[i];
            let offsets = &entry_reach[index];
            let reaches = |offsets: &BTreeSet<usize>| offsets.iter().any(|o| call_rows[o].iter().any(|name| poisoned_names.contains(name)));
            if reaches(offsets) {
                assert!(unit_blocked(unit), "{} ({}) can call {} but its unit stays installed", f.key(), unit.name(), poisoned.name);
            }
            // The entry's own hook row is the unit's own row.
            if hook_offsets[index].is_some_and(|o| capabilities::all_sites().any(|r| r.offset == o && poisoned_names.contains(&r.name) && capabilities::unit_of_row(r) == unit)) {
                if f.key() == "lockon::egg_damage_add" {
                    let guards = model::sites_hitbox::SITES.map(|s| if usable(&s) { model::guard::GuardOutcome::Stock }
                        else { model::guard::GuardOutcome::Foreign { first_diff: 0 } });
                    assert!(!model::sites_hitbox::helper_observer(true, &guards, |offset| granted.allows(offset)));
                } else { assert!(unit_blocked(unit), "{}: its own row {} is rejected", f.key(), poisoned.name); }
            }
            if !unit_blocked(unit) {
                // Installed: every native its hard reach can call is granted.
                for &o in offsets {
                    if !call_rows[&o].is_empty() {
                        assert!(granted.allows(o), "{} is installed but can call the refused native at {o:#x} (poisoned {})", f.key(), poisoned.name);
                    }
                }
            }
            checked += 1;
        }
    }
    // A boundary runs only when its owner is installed: whatever it can call (without crossing another boundary) blocks the owner.
    for poisoned in capabilities::all_sites() {
        let poisoned_names: Vec<&str> = capabilities::equivalent_rows(poisoned).map(|r| r.name).collect();
        let usable = |site: &model::sites::Site| !poisoned_names.contains(&site.name);
        for (b, owner, offsets) in &boundary_reach {
            let owner = *owner;
            if offsets.iter().any(|o| call_rows[o].iter().any(|name| poisoned_names.contains(name))) {
                assert!(capabilities::blocked_by(owner, &usable).is_some(), "boundary {} reaches {} but its owner {} stays installed", b.function, poisoned.name, owner.name());
            }
        }
    }
    assert!(checked > 5000, "{checked}");
}
#[test]
fn a_grant_query_alone_does_not_require_the_native_but_a_seeded_call_does() {
    let mut a = Analysis::new();
    let query = a.graph.find("edge_juggle::capture_parent_granted")[0];
    let entry = a.graph.find("input_delay::caller_a_note")[0];
    let parent = capabilities::find("state_link_parent_object_id").unwrap().offset;
    assert!(a.own_offsets(&a.graph.funcs[query]).contains(&parent));
    assert!(!a.reach(entry).0.contains(&parent));

    assert_eq!(a.pure_grant_offset(&a.graph.funcs[query]), Some(parent));
    let query_body = a.graph.funcs[query].body.clone();
    for expression in [
        "game::granted(crate::model::sites_pkg3::STATE_LINK_PARENT_OBJECT_ID_OFFSET + 4)",
        "game::granted(STATE_LINK_PARENT_OBJECT_ID_OFFSET)",
        "game::granted(crate::model::sites_pkg2::STATE_LINK_PARENT_OBJECT_ID_OFFSET)",
        "game::granted(crate::model::sites_pkg3::STATUS_KIND_OFFSET)",
    ] {
        a.graph.funcs[query].body = callgraph::lex(expression);
        assert_eq!(a.pure_grant_offset(&a.graph.funcs[query]), None, "{expression}");
    }
    a.graph.funcs[query].body = callgraph::lex(
        "game::granted(crate::model::sites_pkg3::STATE_LINK_PARENT_OBJECT_ID_OFFSET + 4)",
    );
    assert!(a.reach(entry).0.contains(&parent), "a computed argument is not a bare grant query");

    let native = a.graph.find("state_natives::link_parent_object_id")[0];
    assert!(!a.graph.callees(query).contains(&native));

    // Exercise real Rust source resolution before adding any synthetic edge.
    let native_call = callgraph::lex("unsafe { crate::runtime::state_natives::link_parent_object_id(0, 0) };");
    a.graph.funcs[query].body = native_call.clone();
    a.graph.funcs[query].body.extend(query_body.clone());
    assert!(a.pure_grant_offset(&a.graph.funcs[query]).is_none());
    assert!(a.graph.callees(query).contains(&native));
    assert!(a.reach(entry).0.contains(&parent));

    // Removing the grant expression leaves the native as the source of the row.
    a.graph.funcs[query].body = native_call;
    a.graph.funcs[query].body.extend(callgraph::lex("false"));
    assert_eq!(witness(&a, entry, parent).last().unwrap(), "state_natives::link_parent_object_id");

    // This time the exact source remains pure and only the traversal is seeded.
    a.graph.funcs[query].body = query_body;
    assert!(!a.reach(entry).0.contains(&parent));
    a.graph.dynamic.push(("edge_juggle::capture_parent_granted".into(), a.graph.funcs[native].key()));
    assert_eq!(a.pure_grant_offset(&a.graph.funcs[query]), Some(parent));
    assert!(a.reach(entry).0.contains(&parent));
    assert_eq!(witness(&a, entry, parent).last().unwrap(), "state_natives::link_parent_object_id");
}


/// Count feature/row closure differences if each optional query is charged as a native.
#[test]
fn pure_query_capability_pairs() {
    let mut a = Analysis::new();
    let expected = [
        ("edge_juggle::capture_parent_granted", "state_link_parent_object_id"),
        ("hide_cpu_tags::object_activity_granted", "state_object_is_active"),
        ("hide_cpu_tags::object_accessor_granted", "state_object_module_accessor"),
    ];
    let baseline = a.cross_needs();
    let mut total = 0;
    for (helper, row) in expected {
        let [query] = a.graph.find(helper)[..] else { panic!("{helper}"); };
        let offset = capabilities::find(row).unwrap().offset;
        assert_eq!(a.pure_grant_offset(&a.graph.funcs[query]), Some(offset));
        let body = a.graph.funcs[query].body.clone();
        a.graph.funcs[query].body.splice(..0, callgraph::lex("let available = "));
        a.graph.funcs[query].body.extend(callgraph::lex("; available"));
        let charged = a.cross_needs();
        let additions: Vec<_> = charged.iter()
            .flat_map(|(&unit, rows)| rows.iter().copied().map(move |row| (unit, row)))
            .filter(|(unit, row)| !baseline.get(unit).is_some_and(|rows| rows.contains(row)))
            .collect();
        assert!(additions.iter().all(|(_, added)| *added == row), "{helper}: {additions:?}");
        eprintln!("pure-query {helper}: {} feature/row pairs {additions:?}", additions.len());
        total += additions.len();
        a.graph.funcs[query].body = body;
    }
    eprintln!("pure-query total: {total} feature/row pairs (original Link comparison: 2)");
}

#[test]
fn edge_fighter_pair_validation_stays_with_its_collision_callers() {
    let a = Analysis::new();
    let [check] = a.graph.find("edge_juggle::both_fighters_live")[..] else { panic!("Edge pair validator"); };
    for entry in ["player_attack", "attack_reaches_core", "route_guide", "ledge_hot", "recovery_pad"] {
        let [caller] = a.graph.find(&format!("edge_juggle::{entry}"))[..] else { panic!("{entry}"); };
        assert!(a.graph.callees(caller).contains(&check), "{entry} must validate both actual fighters");
    }
    let [bridge] = a.graph.find("bridge_state::try_read")[..] else { panic!("bridge read"); };
    assert!(!a.graph.callees(bridge).contains(&check));
    for name in ["state_object_is_active", "state_object_module_accessor"] {
        let row = capabilities::find(name).unwrap();
        assert!(a.reach(check).0.contains(&row.offset));
        assert!(witness(&a, bridge, row.offset).is_empty(), "bridge reached {name}");
    }
}

#[test]
fn issued_tech_surface_validation_stays_with_its_native_caller() {
    let a = Analysis::new();
    let training = model::sites::IS_TRAINING_MODE_OFFSET;
    let [walk] = a.graph.find("tech::advance_surface_walk")[..] else { panic!("Tech walk"); };
    let [validate] = a.graph.find("tech_surfaces::surface_walk_live")[..] else { panic!("Tech validator"); };
    assert!(a.graph.callees(walk).contains(&validate));
    assert!(a.reach(validate).0.contains(&training));
    for key in ["state_restore::olimar_pikmin_count", "tech_decision::passive_floor_speed"] {
        let [probe] = a.graph.find(key)[..] else { panic!("{key}"); };
        assert!(!a.reach(probe).0.contains(&training), "{:?}", witness(&a, probe, training));
    }
}

/// The two named counterexamples of the review, as the model answers them.
#[test]
fn the_reviews_counterexamples_are_disabled() {
    let usable_without = |name: &'static str| move |s: &model::sites::Site| s.name != name;
    // Rejecting `motion_kind` (a CpuCommon row) also disables the mapped reaction and angle reads.
    let u = usable_without("motion_kind");
    assert!(capabilities::blocked_by(Feature::CpuCommon, &u).is_some());
    assert_eq!(capabilities::blocked_by(Feature::CpuMash, &u), Some("motion_kind"));
    let u = usable_without("state_lr");
    assert_eq!(capabilities::blocked_by(Feature::CpuMash, &u), Some("state_lr"));
    // Rejecting the ledge row disables every unit whose entry points call `is_enable_transition_term`.
    let u = usable_without("transition_term_hook");
    assert!(capabilities::blocked_by(Feature::CpuLedge, &u).is_some());
    assert_eq!(capabilities::blocked_by(Feature::CpuMash, &u), Some("transition_term_hook"));
    assert_eq!(capabilities::blocked_by(Feature::Recording, &u), Some("transition_term_hook"));
    assert_eq!(capabilities::blocked_by(Feature::CpuCommon, &u), Some("transition_term_hook"));
    let u = usable_without("state_set_pos");
    assert!(capabilities::blocked_by(Feature::RecordPlace, &u).is_some());
}

/// Every game call goes through the layer's grant: the functions that form a native address (`at`) check it,
/// and nothing else in the runtime transmutes `text_base() + offset` into a function.
#[test]
fn the_native_call_layer_checks_the_grant() {
    let a = Analysis::new();
    let mentions = |f: &Func, name: &str| f.body.iter().any(|t| matches!(t, Tok::Ident(s) if s == name));
    let ats: Vec<&Func> = a.graph.funcs.iter().filter(|f| f.key() == "natives::at" || f.key() == "state_natives::at").collect();
    assert_eq!(ats.len(), 2, "game::natives::at and state_natives::at");
    for f in ats {
        assert!(mentions(f, "granted"), "{} must check the grant", f.key());
    }
    // The run-time texture helper (u4) forms its addresses with its own `at` and calls through them in these functions: each checks
    // `usable()`, which asks the boot's grant for every row it calls.
    for f in a.graph.funcs.iter().filter(|f| f.module == "texture" && mentions(f, "transmute")) {
        assert!(mentions(f, "usable"), "{} calls a native without checking usable()", f.key());
    }
    for f in &a.graph.funcs {
        if mentions(f, "text_base") && mentions(f, "transmute") {
            assert!(f.name == "at" || mentions(f, "granted") || f.name == "lua_const", "{} forms a native address without the grant", f.key());
        }
    }
}

#[test]
#[ignore]
fn dup_rows() {
    let rows: Vec<_> = capabilities::all_sites().collect();
    for (i, a) in rows.iter().enumerate() {
        for b in &rows[i + 1..] {
            if a.offset == b.offset {
                println!("{:#x} {} ({:?}, {}) / {} ({:?}, {}) same_guard={}", a.offset, a.name, a.kind, a.feature.name(), b.name, b.kind, b.feature.name(), a.guard == b.guard);
            }
        }
    }
}

/// A boundary is only a boundary if the code stops at it: a flag-gated one reads its flag before anything else
/// (the flag is the first statement's condition), a layer-gated one is listed as such.
#[test]
fn every_boundary_checks_its_gate_first() {
    let a = Analysis::new();
    for b in BOUNDARIES {
        let f = &a.graph.funcs[a.graph.find(b.function)[0]];
        match b.gate {
            Gate::Flag(token) => {
                // The flag is read in the first `if` of the body (`if !FLAG.load(..) { return .. }`), before any
                // other call.
                let first_if = f.body.iter().position(|t| matches!(t, Tok::Ident(s) if s == "if")).expect("a gate");
                let first_call = f.body.iter().position(|t| matches!(t, Tok::Punct('('))).unwrap_or(usize::MAX);
                let flag_at = f.body.iter().position(|t| matches!(t, Tok::Ident(s) if s == token)).unwrap_or_else(|| panic!("{} never reads {token}", b.function));
                assert!(first_if < flag_at && flag_at < first_call, "{}: {token} must be read by the first condition, before any call", b.function);
            }
            Gate::DamageLockPair => {
                assert_eq!(f.body, callgraph::lex(r#"
                    let read = at::<extern "C" fn(usize) -> u8>(s::STATE_READ_DAMAGE_LOCK_2ND_OFFSET)?;
                    let set = at::<extern "C" fn(usize, bool)>(s::STATE_SET_DAMAGE_LOCK_2ND_OFFSET)?;
                    let module = *((accessor + 0xa8) as *const usize);
                    Some((move || read(module) != 0, move |locked| set(accessor, locked)))
                "#));
                let resolve = &a.graph.funcs[a.graph.find("state_natives::at")[0]];
                let reject = callgraph::lex("if !granted(offset) { return None; }");
                let resolve_at = resolve.body.windows(reject.len()).position(|tokens| tokens == reject).expect("resolver must reject an ungranted address");
                let pointer = resolve.body.iter().position(|tok| matches!(tok, Tok::Ident(name) if name == "transmute_copy")).expect("resolver returns a callable pointer");
                assert!(resolve_at < pointer, "grant tested before conversion to a callable pointer");
            }
        }
    }
}

/// Row names are unique across all four tables (boot looks a row up by name), and two rows on one function with
/// the same kind of guard carry the same bytes (the equivalence the closures rely on).
#[test]
fn row_names_are_unique_and_rows_on_one_function_agree() {
    let rows: Vec<_> = capabilities::all_sites().collect();
    let names: BTreeSet<&str> = rows.iter().map(|r| r.name).collect();
    assert_eq!(names.len(), rows.len(), "a row name is used in two tables");
    for (i, a) in rows.iter().enumerate() {
        for b in &rows[i + 1..] {
            let writes = |s: &model::sites::Site| matches!(s.kind, model::guard::SeamKind::Hook { .. });
            if a.offset == b.offset && writes(a) == writes(b) {
                assert_eq!(a.guard, b.guard, "{} and {} name one function with different bytes", a.name, b.name);
            }
        }
    }
}

/// The install line names the rejected row of a feature that stayed out because of another feature's row.
#[test]
fn the_install_line_names_the_row_that_blocked_a_feature() {
    use model::install_line::FeatureReport;
    let usable = |s: &model::sites::Site| s.name != "motion_kind";
    let site = capabilities::blocked_by(Feature::CpuMash, &usable);
    assert_eq!(site, Some("motion_kind"));
    let report = FeatureReport { feature: Feature::CpuMash.name(), installed: false, reason: None, site };
    let line = model::install_line::InstallLine {
        tick: 1,
        version: "0.1.0",
        display: b"13.0.5",
        build_id: None,
        verdict: model::version::Verdict::Supported,
        sites: &[],
        features: &[report],
        seams: None,
        developer: None,
        settings: None,
        migration: None,
        main_image: None,
        heap_allocations: Some(0),
    }
    .to_string();
    assert!(line.contains(" cpu_mash=not_installed reason=site:motion_kind "), "{line}");
}

#[test]
fn trap_review_capture_needs_the_parent_read_not_heros_commands() {
    let a = Analysis::new();
    let boundary = BOUNDARIES.iter().find(|b| b.function.ends_with("::held_by")).unwrap();
    let module = boundary.function.split_once("::").unwrap().0;
    let Gate::Flag(name) = boundary.gate else { panic!("expected a flag boundary") };
    let guard_key = format!("{module}::{name}");
    let guard = &a.graph.funcs[a.graph.find(&guard_key)[0]];
    let parent = capabilities::find("state_link_parent_object_id").unwrap();
    assert_eq!(a.own_offsets(guard), BTreeSet::from([parent.offset]), "a rejected Hero command must not disable grab scoring");
    let check = callgraph::lex("game::granted(");
    assert!(guard.body.windows(check.len()).any(|tokens| tokens == check));
    let start = a.graph.find("edge_juggle::allowed")[0];
    assert!(a.graph.callees(start).contains(&a.graph.find(&guard_key)[0]), "do not start a trap that cannot score grabs");
}

#[test]
fn pk_thunder_article_only_reads_are_optional_for_general_drill_ownership() {
    let a = Analysis::new();
    let grant = &a.graph.funcs[a.graph.find("niche_pad::bolt_reads_granted")[0]];
    let offsets = a.own_offsets(grant);
    let article_rows = [
        "state_article_get_article",
        "state_article_is_exist",
        "state_article_object_id",
        "state_object_is_active",
        "state_object_module_accessor",
    ];
    let expected: BTreeSet<_> = article_rows
        .into_iter()
        .map(|name| capabilities::find(name).unwrap().offset)
        .collect();
    assert_eq!(offsets, expected);
    let grant_check = callgraph::lex(".all(game::granted)");
    assert!(grant.body.windows(grant_check.len()).any(|ts| ts == grant_check));
    for name in article_rows {
        let row = capabilities::find(name).unwrap();
        let rejected: Vec<_> = capabilities::equivalent_rows(row).map(|same| same.name).collect();
        let usable = |site: &model::sites::Site| !rejected.contains(&site.name);
        assert_eq!(capabilities::unit_usable(Feature::EdgeJuggle, &usable), !matches!(name, "state_object_is_active" | "state_object_module_accessor"), "{name}");
        let granted = Granted::from_usable(&usable);
        assert!(!granted.allows(row.offset), "{name} must stay ungranted");
        assert!(!offsets.iter().copied().all(|offset| granted.allows(offset)));
    }
}

#[test]
fn a_missing_olimar_troop_read_declines_the_route_and_preserves_both_drills() {
    let a = Analysis::new();
    let row = capabilities::find("state_work_get_int64").expect("guarded WorkModule reader");
    let read = a.graph.find("state_restore::olimar_pikmin_count")[0];
    let check = &a.graph.funcs[a.graph.find("state_restore::olimar_reads_granted")[0]];
    let (reached, _) = a.reach(read);
    let expected = BTreeSet::from([row.offset]);
    assert_eq!(a.own_offsets(check), expected);
    assert_eq!(reached, expected);
    let call = callgraph::lex("game::granted(");
    assert!(check.body.windows(call.len()).any(|ts| ts == call));

    let rejected: Vec<_> = capabilities::equivalent_rows(row).map(|same| same.name).collect();
    let usable = |site: &model::sites::Site| !rejected.contains(&site.name);
    assert!(capabilities::unit_usable(Feature::EdgeJuggle, &usable));
    assert!(!Granted::from_usable(&usable).allows(row.offset));
}

#[test]
fn a_missing_motion_frame_read_declines_startup_forecast_and_preserves_both_drills() {
    let a = Analysis::new();
    let row = capabilities::find("motion_frame").expect("guarded motion-frame reader");
    let forecast = "startup_dodge::covers_contact";
    let start = a.graph.find(forecast)[0];
    assert!(a.reach(start).0.contains(&row.offset), "forecast must reach the motion-frame site");
    let boundary = BOUNDARIES.iter().find(|b| b.function == forecast)
        .expect("the startup forecast must check its own native grants");
    assert_eq!(boundary.owner, None, "startup-only reads must stay optional for both drills");
    let Gate::Flag(name) = boundary.gate else { panic!("expected a flag boundary") };
    let key = format!("startup_dodge::{name}");
    let guard = &a.graph.funcs[a.graph.find(&key)[0]];
    assert!(a.own_offsets(guard).contains(&row.offset));
    let check = callgraph::lex("game::granted(MOTION_FRAME_OFFSET)");
    assert!(guard.body.windows(check.len()).any(|ts| ts == check));

    let rejected: Vec<_> = capabilities::equivalent_rows(row).map(|same| same.name).collect();
    let usable = |site: &model::sites::Site| !rejected.contains(&site.name);
    assert!(capabilities::unit_usable(Feature::EdgeJuggle, &usable));
    assert!(!Granted::from_usable(&usable).allows(row.offset));
}

#[test]
fn absent_trace_depth_preserves_hitbox_and_record_placement() {
    let a = Analysis::new();
    let row = capabilities::find("pos_z").unwrap();
    let boundary = BOUNDARIES.iter().find(|b| b.function == "target_trace::root_z").unwrap();
    assert_eq!(boundary.owner, None);
    let reader = a.graph.find(boundary.function)[0];
    let guard = &a.graph.funcs[a.graph.find("target_trace::depth_granted")[0]];
    assert_eq!(a.own_offsets(guard), BTreeSet::from([row.offset]));
    let check = callgraph::lex("game::granted(");
    assert!(guard.body.windows(check.len()).any(|tokens| tokens == check));
    let held = a.graph.find("target_trace::held_root")[0];
    assert!(a.graph.callees(a.graph.find("target_trace::hold_result")[0]).contains(&held));
    for entry in [a.graph.find("target_trace::sample")[0], held] {
        assert!(a.graph.callees(entry).contains(&reader), "{}", a.graph.funcs[entry].key());
    }
    let review = "target_trace::camera_frame_current";
    let (calls, boundaries) = a.reach(a.graph.find("btt_camera::frame")[0]);
    assert!(boundaries.contains(review), "the optional Review camera must reach its placement guard");
    let review_calls = a.reach(a.graph.find(review)[0]).0;
    for name in ["state_object_is_active", "state_object_module_accessor"] {
        let object = capabilities::find(name).unwrap().offset;
        assert!(review_calls.contains(&object));
        assert!(!calls.contains(&object), "ordinary camera relies on optional {name}");
    }
    let rejected: Vec<_> = capabilities::equivalent_rows(row).map(|same| same.name).collect();
    let usable = |site: &model::sites::Site| !rejected.contains(&site.name);
    for unit in [Feature::Hitbox, Feature::RecordPlace] {
        assert!(capabilities::unit_usable(unit, &usable), "{}", unit.name());
    }
    assert!(!Granted::from_usable(&usable).allows(row.offset));
}


#[test]
fn a_refused_animation_read_stores_no_pose_and_keeps_its_units_installed() {
    let a = Analysis::new();
    let sample = "replay_capture::sampled_pose";
    let start = a.graph.find(sample)[0];
    let reached = a.reach(start).0;
    let boundary = BOUNDARIES.iter().find(|b| b.function == sample).unwrap();
    assert_eq!(boundary.owner, None);
    let Gate::Flag(name) = boundary.gate else { panic!("expected a flag boundary") };
    let guard = &a.graph.funcs[a.graph.find(&format!("replay_capture::{name}"))[0]];
    for (name, offset) in [("motion_kind", "MOTION_KIND_OFFSET"), ("motion_frame", "MOTION_FRAME_OFFSET")] {
        let row = capabilities::find(name).unwrap();
        assert!(reached.contains(&row.offset), "pose sampling must reach {name}");
        assert!(a.own_offsets(guard).contains(&row.offset));
        let check = callgraph::lex(&format!("game::granted({offset})"));
        assert!(guard.body.windows(check.len()).any(|ts| ts == check));
        let rejected: Vec<_> = capabilities::equivalent_rows(row).map(|same| same.name).collect();
        let usable = |site: &model::sites::Site| !rejected.contains(&site.name);
        for unit in [Feature::Recording, Feature::NamedMacros, Feature::StateCore] {
            assert!(capabilities::unit_usable(unit, &usable), "{name} disabled {}", unit.name());
        }
        assert!(!Granted::from_usable(&usable).allows(row.offset));
    }
}

#[test]
fn link_bomb_and_guarded_practice_actors_use_the_object_registry() {
    let a = Analysis::new();
    let grant = &a.graph.funcs[a.graph.find("niche_pad::link_bomb_reads_granted")[0]];
    let offsets = a.own_offsets(grant);
    let object_rows = ["state_object_is_active", "state_object_module_accessor"];
    let expected: BTreeSet<_> = object_rows.into_iter().chain(["work_get_int"])
        .map(|name| capabilities::find(name).unwrap().offset)
        .collect();
    assert_eq!(offsets, expected);
    let grant_check = callgraph::lex(".all(game::granted)");
    assert!(grant.body.windows(grant_check.len()).any(|ts| ts == grant_check));
    for name in object_rows {
        let row = capabilities::find(name).unwrap();
        let rejected: Vec<_> = capabilities::equivalent_rows(row).map(|same| same.name).collect();
        let usable = |site: &model::sites::Site| !rejected.contains(&site.name);
        for unit in [Feature::EdgeJuggle, Feature::RecordPlace, Feature::NamedMacros, Feature::Recording] {
            assert!(capabilities::blocked_by(unit, &usable).is_some(), "{name} must protect {} actor access", unit.name());
        }
        for unit in [Feature::CpuCore, Feature::ResetHub] {
            assert!(capabilities::unit_usable(unit, &usable), "{name} disabled independent {}", unit.name());
        }
        let granted = Granted::from_usable(&usable);
        assert!(!granted.allows(row.offset), "{name} must stay ungranted");
        assert!(!offsets.iter().copied().all(|offset| granted.allows(offset)));
    }
}

#[test]
fn optional_tech_poison_preserves_existing_features() {
    use model::install_line::{FeatureReport, InstallLine};
    for poison in ["tech_cos", "tech_magnitude", "state_set_sleep", "tech_guard_count"].into_iter()
        .chain(model::sites_tech_surfaces::SITES.iter().map(|row| row.name))
        .chain(model::sites_tech_hitlag::SITES.iter().map(|row| row.name)) {
        let row = capabilities::find(poison).expect("poison names a real guarded row");
        let names: Vec<_> = capabilities::equivalent_rows(row).map(|site| site.name).collect();
        let usable = |s: &model::sites::Site| !names.contains(&s.name);
        for unit in [Feature::CpuCore, Feature::CpuCommon, Feature::Hitbox] {
            assert!(capabilities::unit_usable(unit, &usable), "{poison} disabled {}", unit.name());
        }
        assert!(!Granted::from_usable(&usable).allows(row.offset));
        let site = capabilities::blocked_by(Feature::TechPractice, &usable);
        assert_eq!(site, Some(poison));
        let report = FeatureReport { feature: Feature::TechPractice.name(), installed: false, reason: None, site };
        let line = InstallLine {
            tick: 1, version: "test", display: b"13.0.5", build_id: None,
            verdict: model::version::Verdict::Supported, sites: &[], features: &[report],
            seams: None, developer: None, settings: None, migration: None, main_image: None, heap_allocations: Some(0),
        }.to_string();
        assert!(line.contains(&format!(" tech_practice=not_installed reason=site:{poison} ")), "{line}");
    }
    for row in &model::sites_tech_surfaces::SPEED_NOTICE_SITES {
        let usable = |site: &model::sites::Site| site.name != row.name;
        assert!(!Granted::from_usable(&usable).allows(row.offset));
        assert!(capabilities::unit_usable(Feature::TechPractice, &usable));
    }
    let a = Analysis::new();
    let init = &a.graph.funcs[a.graph.find("tech_decision::init_passive_speed")[0]];
    let (notice_offsets, _) = a.reach(a.graph.find("tech_decision::passive_floor_speed")[0]);
    assert!(notice_offsets.is_subset(&a.own_offsets(init)));
    let grants = callgraph::lex("].into_iter().all(game::granted)");
    assert!(init.body.windows(grants.len()).any(|words| words == grants));
}

#[test]
fn ui_tech_frame_is_once_after_adapter_and_independent_of_hitbox() {
    let a = Analysis::new();
    let frame = a.graph.find("cpu::on_frame")[0];
    let body = &a.graph.funcs[frame].body;
    let position = |snippet: &str| {
        let wanted = callgraph::lex(snippet);
        let positions: Vec<_> = body.windows(wanted.len()).enumerate()
            .filter_map(|(i, w)| (w == wanted.as_slice()).then_some(i)).collect();
        assert_eq!(positions.len(), 1, "one dispatch: {snippet}");
        positions[0]
    };
    let hitbox = position("unsafe { crate::runtime::features::hitbox::frame(a0, origin, &mut kept_cursor) };");
    let adapter = position("unsafe { super::tech_adapter::frame(a0, receipt, origin) };");
    let ui = position("unsafe { crate::runtime::features::tech::frame(a0, origin) };");
    assert!(hitbox < adapter && adapter < ui);
    // The calls are sibling statements: no Hitbox condition encloses either Tech pass.
    // Checking the complete interval also rejects a newly inserted early return.
    assert_eq!(&body[adapter..ui], callgraph::lex("unsafe { super::tech_adapter::frame(a0, receipt, origin) };"));
    assert_eq!(&body[hitbox..adapter], callgraph::lex("unsafe { crate::runtime::features::hitbox::frame(a0, origin, &mut kept_cursor) };"));
    let (_, reached) = a.reach(frame);
    assert!(reached.contains("tech::frame"));
    let boundary = BOUNDARIES.iter().find(|b| b.function == "tech::frame").unwrap();
    assert_eq!(boundary.owner, Some(Feature::TechPractice));
    assert_eq!(boundary.gate, Gate::Flag("tech_ready"));
    let hitbox_only = model::sites_hitbox::SITES.iter()
        .find(|row| row.name == "hitbox_attack").unwrap();
    let usable = |row: &model::sites::Site| row.name != hitbox_only.name;
    assert!(!capabilities::unit_usable(Feature::Hitbox, &usable));
    assert!(capabilities::unit_usable(Feature::TechPractice, &usable), "Hitbox refusal must leave the Tech frame admitted");
    let usable = |row: &model::sites::Site| row.name != "tech_cos";
    assert!(!capabilities::unit_usable(boundary.owner.unwrap(), &usable), "tech_ready must stay false when its closure is refused");
    let tech = &a.graph.funcs[a.graph.find("tech::frame")[0]].body;
    let first = callgraph::lex("if !super::tech_adapter::tech_ready() { return; }");
    assert!(tech.starts_with(&first), "refused Tech returns before any UI/native work");
}

#[test]
fn edge_releases_before_the_shared_hb1_player_sample() {
    let a = Analysis::new();
    let body = &a.graph.funcs[a.graph.find("cpu::on_frame")[0]].body;
    let sequence = callgraph::lex(
        "unsafe { super::edge_juggle::frame(a0, origin) };
         unsafe { crate::runtime::features::hitbox::frame(a0, origin, &mut kept_cursor) };",
    );
    assert!(
        body.windows(sequence.len()).any(|calls| calls == sequence),
        "the release callback must open the live plan before HB1 can sample P1",
    );
}

#[test]
fn surface_rows_are_registered_through_boot() {
    let boot = include_str!("../src/runtime/boot.rs");
    for step in [
        "game::outcomes(&crate::model::sites_tech_surfaces::SITES)",
        "crate::model::sites_tech_surfaces::SITES.iter().zip(tech_surfaces_found.iter_mut())",
        "by_name(&crate::model::sites_tech_surfaces::SITES, &tech_surfaces_found)",
        "crate::model::sites_tech_surfaces::SITES.iter().zip(tech_surfaces_found.iter())",
        "crate::model::sites_tech_surfaces::SITES.iter().any(|row| row.name == name)",
    ] {
        assert!(boot.contains(step), "missing boot surface pipeline step: {step}");
    }
    let granted = Granted::from_usable(&|_| true);
    for row in &model::sites_tech_surfaces::SITES {
        assert!(capabilities::all_sites().any(|registered| registered.name == row.name));
        assert!(granted.allows(row.offset), "stock surface row {} was not granted", row.name);
    }
}

#[test]
fn tech_stage_and_kind_dependencies_are_admission_requirements() {
    let needed = capabilities::CROSS_NEEDS.iter()
        .find(|(unit, _)| *unit == Feature::TechPractice).unwrap().1;
    for name in ["camera_limit_range", "stage_id_call", "utility_get_kind"] {
        assert!(needed.contains(&name), "actual Tech frame dependency {name}");
        let row = capabilities::find(name).expect("existing guarded native");
        let usable = |site: &model::sites::Site| site.name != name;
        assert_eq!(capabilities::blocked_by(Feature::TechPractice, &usable), Some(name));
        assert!(!capabilities::unit_usable(Feature::TechPractice, &usable));
        assert!(!Granted::from_usable(&usable).allows(row.offset));
    }
}

#[test]
fn capture_stage_dependencies_are_admission_requirements() {
    for name in ["stage_id_call", "stage_table"] {
        let usable = |site: &model::sites::Site| site.name != name;
        assert_eq!(capabilities::blocked_by(Feature::NamedMacros, &usable), Some(name));
        assert!(!capabilities::unit_usable(Feature::NamedMacros, &usable));
    }
}

#[test]
fn contact_query_requires_both_installed_observer_prerequisites() {
    let a = Analysis::new();
    let body = |key: &str| a.graph.funcs[a.graph.find(key)[0]].body.clone();
    assert_eq!(body("cpu_common::contact_ready"), callgraph::lex(
        "ORIGINAL_CHANGE_STATUS.load(Ordering::Acquire) != 0 && IS_ENABLE_PASSIVE.load(Ordering::Acquire) != 0"
    ));
    let query = body("tech_adapter::attempt");
    let required = callgraph::lex("if !super::cpu_common::contact_ready() { return Err(Error::Guards); }");
    let at = query.windows(required.len()).position(|w| w == required.as_slice()).expect("query refuses unavailable provider");
    let ownership = query.iter().position(|t| matches!(t, Tok::Ident(s) if s == "OWNED")).unwrap();
    assert!(at < ownership, "provider refusal precedes ownership/native reads");
    assert!(!query.iter().any(|t| matches!(t, Tok::Ident(s) if s == "DECISION_OBSERVER" || s == "decision_observer_ready")), "contact query does not require optional UI recorder");
    for key in ["tech_adapter::place", "tech_adapter::launch"] {
        assert!(!body(key).iter().any(|t| matches!(t, Tok::Ident(s) if s == "contact_ready")), "observer installation is not launch admission");
    }
}

#[test]
fn decision_recorder_runs_after_ownership_release_on_first_contact_only() {
    let a = Analysis::new();
    let body = &a.graph.funcs[a.graph.find("tech_adapter::decision")[0]].body;
    let position = |snippet: &str| {
        let wanted = callgraph::lex(snippet);
        body.windows(wanted.len()).position(|w| w == wanted.as_slice()).unwrap_or_else(|| panic!("missing decision invariant: {snippet}"))
    };
    let state = position("matches!(owned.attempt.state, AttemptState::Stopped | AttemptState::Flying");
    let record = position("owned.attempt.record_contact(contact)");
    let released = position("drop(slot)");
    let snapshot = position("let mut snapshot = super::tech_decision::snapshot(accessor, owned.attempt.id, contact");
    let speed = position("snapshot.passive_speed = super::tech_decision::passive_floor_speed(accessor, snapshot)");
    let retained = position("owned.decision.capture_first(snapshot)");
    let deliver = position("deliver_decision()");
    assert!(state < record && record < snapshot && snapshot < speed && speed < retained
        && retained < released && released < deliver);
    let delivery = &a.graph.funcs[a.graph.find("tech_adapter::deliver_decision")[0]].body;
    let at = |snippet: &str| {
        let wanted = callgraph::lex(snippet);
        delivery.windows(wanted.len()).position(|w| w == wanted.as_slice()).unwrap_or_else(|| panic!("missing delivery invariant: {snippet}"))
    };
    assert!(at("drop(slot)") < at("if observer(snapshot)"));
    assert!(at("if observer(snapshot)") < at("active.decision.acknowledge_decision(snapshot.attempt)"));
    assert!(!delivery.iter().any(|t| matches!(t, Tok::Ident(s) if s == "tech_decision")), "delivery retry never resamples native fields");
}

#[test]
fn grounded_launch_refusal_precedes_publication_and_wake() {
    let a = Analysis::new();
    let body = &a.graph.funcs[a.graph.find("tech_adapter::launch")[0]].body;
    let at = |snippet: &str| {
        let wanted = callgraph::lex(snippet);
        body.windows(wanted.len()).position(|w| w == wanted.as_slice()).unwrap_or_else(|| panic!("missing grounded admission invariant: {snippet}"))
    };
    let grounded = at("if owned.launch.grounded_hit && (natives::situation_kind(accessor) != owned.prepared.ground || !natives::is_grounded(accessor)) { return Err(Error::NativeValue); }");
    assert!(grounded < at("owned.phase = Phase::Flying"));
    assert!(grounded < at("*slot = Some(owned)"));
    assert!(at("let accessor = current(owned)?") < grounded);
    assert!(grounded < at("change_sleep(owned, false, || active(owned))"));
    assert!(grounded < at("tech_launch_native::launch(accessor, plan, || active(owned) == Ok(accessor)"));
}

/// Input Delay installs on its own rows: the input display's reads in its hook are behind the display's flag
/// (lead ruling 2026-11-02), so rejecting `status_kind` or `fighter_manager_get_entry` turns the display off and
/// leaves Input Delay installed.
#[test]
fn the_input_display_degrades_apart_from_input_delay() {
    for row in ["status_kind", "fighter_manager_get_entry"] {
        let usable = |s: &model::sites::Site| s.name != row;
        assert_eq!(capabilities::blocked_by(Feature::InputDelay, &usable), None, "{row} must not block Input Delay");
        assert_eq!(capabilities::blocked_by(Feature::InputDisplay, &usable), Some(row));
    }
    // The CPU core's role test is the core's own: its two reset-hub rows stay in its closure.
    let usable = |s: &model::sites::Site| s.name != "is_operation_cpu";
    assert_eq!(capabilities::blocked_by(Feature::CpuCore, &usable), Some("is_operation_cpu"));
}

#[test]
fn rejecting_either_second_damage_lock_site_leaves_save_states_available() {
    use model::sites_pkg3 as s;
    for offset in [s::STATE_READ_DAMAGE_LOCK_2ND_OFFSET, s::STATE_SET_DAMAGE_LOCK_2ND_OFFSET] {
        let usable = |site: &model::sites::Site| site.offset != offset;
        for unit in [Feature::StateCore, Feature::EdgeJuggle, Feature::RecordPlace, Feature::TechPractice] {
            assert!(capabilities::unit_usable(unit, &usable), "{unit:?}");
        }
        let granted = Granted::from_usable(&usable);
        assert!(!granted.allows(offset));
        assert!(granted.allows(s::STATE_HEAL_OFFSET));
        assert!(granted.allows(s::STATE_ADD_DAMAGE_OFFSET));
    }
}

#[test]
fn unreadable_aura_table_preserves_ordinary_loads_and_the_notice_path() {
    let offset = model::sites_pkg3::STATE_LUCARIO_DAMAGE_TABLE_OFFSET;
    let usable = |site: &model::sites::Site| site.offset != offset;
    assert!(capabilities::unit_usable(Feature::StateCore, &usable));
    assert!(!Granted::from_usable(&usable).allows(offset));
}

/// Count reads through the same dispatcher the installed hook uses, after
/// poisoning a native dependency of either consumer or their shared site.
#[test]
fn native_damage_consumers_have_independent_admission_and_zero_refused_reads() {
    for (poisoned, expected) in [
        ("", [1, 1]),
        ("spacing_hit_handler", [0, 0]),
        ("spacing_hit_entry", [0, 0]),
        ("hurt_shape_radius", [0, 1]),
        ("cancel_is_enable", [0, 1]),
        ("prev_status_kind", [0, 0]),
        ("motion_kind", [1, 0]),
        ("state_object_module_accessor", [1, 1]),
        ("attack_data", [0, 0]),
    ] {
        let usable = |site: &model::sites::Site| site.name != poisoned;
        let display = capabilities::unit_usable(Feature::InputDisplay, &usable);
        let hitbox = capabilities::unit_usable(Feature::CpuCore, &usable) && capabilities::unit_usable(Feature::Hitbox, &usable);
        let readers = model::sites_hitbox::DamageReaders::admit(display, hitbox, &usable);
        let (mut grade_reads, mut egg_reads) = (0, 0);
        readers.dispatch(|| grade_reads += 1, || egg_reads += 1);
        assert_eq!([grade_reads, egg_reads], expected, "{poisoned}");
        assert_eq!(readers.any(), expected != [0, 0], "physical hook {poisoned}");
    }
}

#[test]
fn physical_damage_hook_has_only_the_two_checked_native_consumers() {
    let analysis = Analysis::new();
    let (offsets, consumers) = analysis.reach(analysis.graph.find("input_display::spacing_hit")[0]);
    assert!(offsets.is_empty(), "unguarded native read in the dispatcher: {offsets:?}");
    assert_eq!(consumers, ["input_display::grade_native_hit".to_owned(), "hitbox::egg_native_hit".to_owned()].into());
    let accessor = model::sites_pkg3::STATE_OBJECT_MODULE_ACCESSOR_OFFSET;
    let fn_index = analysis.graph.find("hitbox::optional_actor_accessor")[0];
    assert_eq!(analysis.reach(fn_index).0, [accessor].into());
    let hitbox = include_str!("../src/runtime/features/hitbox.rs");
    assert!(hitbox.contains("if !game::granted(crate::model::sites_pkg3::STATE_OBJECT_MODULE_ACCESSOR_OFFSET)"));
    let display = include_str!("../src/runtime/features/input_display.rs");
    assert_eq!(display.matches("skyline::install_hook!(spacing_hit)").count(), 1);
    assert!(display.contains("DamageReaders::dispatch(readers, || grade_native_hit(module, entry)"));
    assert!(display.contains("FIGHTER_READ.store(readers.grader") && display.contains("EGG_CONTACT_READ.store(readers.eggs"));
    let boot = include_str!("../src/runtime/boot.rs");
    assert!(boot.contains("DamageReaders::admit(display_on, hitbox_on, &usable)"));
    assert!(boot.contains(r#"feature: "spacing_contact", installed: damage_readers.grader"#));
    assert!(boot.contains(r#"feature: "eggs_cpu_contact", installed: damage_readers.eggs"#));
}

#[test]
fn optional_grader_rows_disable_only_grading() {
    let boot = include_str!("../src/runtime/boot.rs");
    assert!(boot.contains(
        "sites_hitbox::DamageReaders::admit(display_on, hitbox_on, &usable);"
    ));
    for (name, offset) in model::sites_hitbox::GRADER_ROWS {
        let usable = |site: &model::sites::Site| site.name != name;
        assert!(capabilities::unit_usable(Feature::InputDisplay, &usable), "{name} disabled Input Display");
        assert!(capabilities::unit_usable(Feature::Hitbox, &usable), "{name} disabled Hitbox");
        assert!(!Granted::from_usable(&usable).allows(offset), "{name} remained granted");
    }
}

#[test]
fn grader_hook_needs_the_hurt_layout_rows() {
    for name in model::sites_hitbox::GRADER_NEEDS {
        let usable = |site: &model::sites::Site| site.name != name;
        assert!(!model::sites_hitbox::grader_usable(usable), "{name} left the fighter hook enabled");
        assert!(capabilities::unit_usable(Feature::InputDisplay, &usable), "{name} disabled the strip");
    }
}

/// The seam installer sizes its own-write records with `WRITING_SITES` (`runtime::seams::seam_install::prime`).
#[test]
fn writing_sites_counts_every_row_that_writes_code() {
    assert_eq!(capabilities::all_sites().filter(|site| capabilities::writes_code(site)).count(), capabilities::WRITING_SITES);
}


#[test]
fn projectile_accessor_failure_leaves_hitbox_and_btt_melee_installed() {
    let a = Analysis::new();
    let row = capabilities::find("state_object_module_accessor").unwrap();
    let usable = |site: &model::sites::Site| site.name != row.name;
    assert!(capabilities::unit_usable(Feature::CpuCore, &usable));
    assert!(capabilities::unit_usable(Feature::Hitbox, &usable));
    assert_eq!(capabilities::blocked_by(Feature::BttProjectiles, &usable), Some(row.name));
    assert!(!Granted::from_usable(&usable).allows(row.offset));
    for entry in ["hitbox::frame", "hitbox::draw_orbs", "btt::frame"] {
        let start = a.graph.find(entry)[0];
        assert!(!a.reach(start).0.contains(&row.offset), "{entry} reaches optional accessor");
    }
    let camera = a.graph.find("btt_camera::frame")[0];
    let callers: Vec<_> = (0..a.graph.funcs.len()).filter(|&i| a.graph.callees(i).contains(&camera)).map(|i| a.graph.funcs[i].key()).collect();
    assert_eq!(callers, ["cpu::on_frame"], "only the game callback accesses camera state");
    let (prune_offsets, prune_boundaries) = a.reach(a.graph.find("hitbox::prune_trace_writes")[0]);
    let source_guard = "btt_projectiles::retains_trace_source";
    assert!(!prune_offsets.contains(&row.offset));
    assert!(prune_boundaries.contains(source_guard), "pruning must leave identity checks to the optional owner");
    assert!(a.reach(a.graph.find(source_guard)[0]).0.contains(&row.offset));
    let hit = a.graph.find("btt_projectiles::hit")[0];
    let walker = "btt_projectiles::visit_articles";
    for start in [hit, a.graph.find("hitbox::visit_trace_slots")[0]] {
        let (offsets, boundaries) = a.reach(start);
        assert!(!offsets.contains(&row.offset), "the accessor belongs behind the article walker");
        assert!(boundaries.contains(walker), "{} must reach the guarded walker", a.graph.funcs[start].key());
    }
    let service = "macros::practice_frame_after";
    assert!(a.reach(a.graph.find("cpu::on_frame")[0]).1.contains(service));
    assert_eq!(BOUNDARIES.iter().find(|b| b.function == service).unwrap().owner, Some(Feature::NamedMacros));
    assert!(a.reach(a.graph.find(service)[0]).0.contains(&row.offset));
    let boundary = BOUNDARIES.iter().find(|boundary| boundary.function == walker).unwrap();
    assert_eq!(boundary.owner, Some(Feature::BttProjectiles));
    assert_eq!(boundary.gate, Gate::Flag("READY"));
    let walk = a.graph.find(walker)[0];
    assert!(a.reach(walk).0.contains(&row.offset), "the guarded walker depends on the poisoned accessor");
    let worker = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/runtime/ui/worker.rs")).unwrap();
    assert!(worker.contains("btt_projectiles_ready: crate::runtime::features::btt_projectiles::ready()"));
}

#[test]
fn the_entry_manager_guard_belongs_to_the_practice_service_and_pilot_that_call_it() {
    let a = Analysis::new();
    let row = capabilities::find("fighter_manager_get_entry").unwrap();
    let usable = |site: &model::sites::Site| site.name != row.name;
    let (direct, boundaries) = a.reach(a.graph.find("cpu::on_frame")[0]);
    assert!(!direct.contains(&row.offset));
    assert!(capabilities::unit_usable(Feature::CpuCore, &usable));
    for (entry, owner, reader) in [
        ("macros::practice_frame_after", Feature::NamedMacros, "recorder::body_of_while"),
        ("p1::incoming", Feature::P1Cpu, "p1::player_body"),
    ] {
        assert!(boundaries.contains(entry), "{entry}");
        assert_eq!(BOUNDARIES.iter().find(|b| b.function == entry).unwrap().owner, Some(owner));
        let chain = witness(&a, a.graph.find(entry)[0], row.offset);
        assert!(chain.iter().any(|f| f == reader), "{entry}: {chain:?}");
        assert_eq!(chain.last().map(String::as_str), Some("natives::fighter_entry"));
        assert_eq!(capabilities::blocked_by(owner, &usable), Some(row.name));
    }
}

#[test]
fn lockon_guard_failure_keeps_practice_scoring_installed() {
    for name in ["lockon_create", "lockon_damage_source", "state_work_off_flag"] {
        let row = capabilities::find(name).unwrap();
        let usable = |site: &model::sites::Site| site.name != name;
        assert_eq!(capabilities::blocked_by(Feature::Lockon, &usable), Some(name));
        assert!(capabilities::unit_usable(Feature::Hitbox, &usable));
        if name == "lockon_create" {
            assert!(!Granted::from_usable(&usable).allows(row.offset));
        }
    }
}

#[test]
fn lockon_requires_the_existing_hit_record_layout() {
    let usable = |site: &model::sites::Site| site.name != "damage_record_hit_ids";
    assert_eq!(capabilities::blocked_by(Feature::Lockon, &usable), Some("damage_record_hit_ids"));
}

#[test]
fn native_confirmation_is_after_original_and_retried_on_owned_frame() {
    let a = Analysis::new();
    let body = |name: &str| &a.graph.funcs[a.graph.find(name)[0]].body;
    let at = |body: &[Tok], snippet: &str| {
        let wanted = callgraph::lex(snippet);
        body.windows(wanted.len()).position(|w| w == wanted.as_slice())
            .unwrap_or_else(|| panic!("missing native confirmation invariant: {snippet}"))
    };
    at(body("cpu_common::change_status_hook"), r#""b {body}", body = sym change_status_body"#);
    let hook = body("cpu_common::change_status_body");
    assert!(at(hook, "tech_adapter::decision(accessor, requested, passive, native_frame, native_return)") < at(hook, "original(fighter, status, unk)"));
    assert!(at(hook, "original(fighter, status, unk)") < at(hook, "tech_adapter::confirm_decision(accessor, attempt)"));
    let confirm = body("tech_adapter::confirm_decision");
    assert!(at(confirm, "owned.attempt.id != attempt") < at(confirm, "current(*owned)"));
    assert!(at(confirm, "current(*owned)") < at(confirm, "if fresh != accessor"));
    assert!(at(confirm, "if fresh != accessor") < at(confirm, "observe_entry(owned, fresh)"));
    assert!(at(confirm, "drop(slot)") < at(confirm, "deliver_decision()"));
    let frame = body("tech_adapter::frame");
    assert!(at(frame, "receipt != Some(owned.receipt) || fresh.is_err()") < at(frame, "observe_entry(&mut owned, accessor)"));
    let delivery = body("tech_adapter::deliver_decision");
    assert!(at(delivery, "owned.decision.confirmed_decision()") < at(delivery, "observer(snapshot)"));
    let observed = body("tech_decision::entered_status");
    assert!(at(observed, "game::granted(p2::STATUS_KIND_OFFSET)") < at(observed, "natives::status_kind(accessor)"));
}

#[test]
fn unbound_native_hitlag_cannot_construct_launch_adapter() {
    let a = Analysis::new();
    let body = &a.graph.funcs[a.graph.find("tech::frame")[0]].body;
    let at = |snippet: &str| {
        let wanted = callgraph::lex(snippet);
        body.windows(wanted.len()).position(|w| w == wanted.as_slice())
            .unwrap_or_else(|| panic!("missing native hitlag admission: {snippet}"))
    };
    assert!(at("let Some(hitlag) = HITLAG.get().copied() else { return; };") < at("Adapter::new(hitlag, origin)"));
    let runtime = std::fs::read_to_string("src/runtime/features/tech.rs").unwrap();
    assert!(runtime.contains("static HITLAG: OnceLock<HitlagResolver> = OnceLock::new()"));
}

#[test]
fn pending_snapshot_query_preserves_owner_and_contention_boundaries() {
    let a = Analysis::new();
    let body = &a.graph.funcs[a.graph.find("tech_adapter::pending_decision")[0]].body;
    let at = |snippet: &str| {
        let wanted = callgraph::lex(snippet);
        body.windows(wanted.len()).position(|w| w == wanted.as_slice())
            .unwrap_or_else(|| panic!("missing raw pending query invariant: {snippet}"))
    };
    assert!(at("OWNED.try_lock().ok_or(Error::Busy)?") < at("owned.owner == self.owner"));
    assert!(at("owned.owner == self.owner") < at("current(*owned)"));
    assert!(at("current(*owned)") < at("owned.decision.pending_decision()"));
    at("s.attempt == owned.attempt.id");
    for forbidden in ["lock", "capture_first", "acknowledge_decision", "observe_entered_status", "tech_decision", "observer", "elapsed", "HOLD"] {
        assert!(!body.iter().any(|t| matches!(t, Tok::Ident(name) if name == forbidden)), "query must be read-only, nonblocking and clock-free: {forbidden}");
    }
}

#[test]
fn pending_query_busy_defers_ui_before_delivery_and_existing_hold_clock() {
    let a = Analysis::new();
    let body = &a.graph.funcs[a.graph.find("tech::frame")[0]].body;
    let at = |snippet: &str| {
        let wanted = callgraph::lex(snippet);
        body.windows(wanted.len()).position(|w| w == wanted.as_slice())
            .unwrap_or_else(|| panic!("missing retained UI delivery ordering: {snippet}"))
    };
    let query = at("let Ok(raw) = run.adapter.pending_decision() else { return; };");
    assert!(query < at("DECISIONS.drain"));
    assert!(query < at("run.controller.retained_snapshot(snapshot, *ids, age)"));
    assert!(query < at("Controller::tick"));
    assert!(at("Controller::tick") < at("age.saturating_add(1)"));
    at("snapshot.attempt == attempt.id");
    at("raw.filter(|s| s.attempt == attempt.id)");
}

#[test]
fn injected_hitlag_callback_reaches_all_four_guarded_native_readers() {
    let a=Analysis::new();
    let launch=a.graph.find("tech_adapter::launch")[0];
    let boundary=BOUNDARIES.iter().find(|b| b.function=="tech_adapter::launch").unwrap();
    assert_eq!(boundary.owner,Some(Feature::TechPractice));
    for row in &model::sites_tech_hitlag::SITES[..4] {
        let chain=witness(&a,launch,row.offset);
        assert!(chain.iter().any(|key|key=="tech_hitlag::resolve"),"{} missing production provider: {chain:?}",row.name);
        assert!(chain.iter().any(|key|key=="tech_hitlag_read::resolve"),"{} missing actual shared reader: {chain:?}",row.name);
    }
}

#[test]
fn mashout_rows_are_registered_without_new_writes() {
    use model::guard::SeamKind;
    let rows = &model::sites_mashout::SITES;
    for name in ["tech_surface_normal_layout", "tech_surface_wall_bits_layout"] {
        let stock = capabilities::find(name).unwrap();
        let row = rows.iter().find(|site| site.offset == stock.offset).unwrap();
        assert_eq!(row.kind, SeamKind::Relied);
        assert_eq!(row.guard, stock.guard);
        assert!(model::sites_mashout::placement_floor(row));
    }
    assert_eq!(rows.len(), 32);
    assert_eq!(rows.iter().filter(|site| site.kind == SeamKind::Relied).count(), 26);
    assert_eq!(rows.iter().filter(|site| site.kind == SeamKind::Called).count(), 4);
    let mut others = Vec::new();
    for unit in capabilities::all_sites().map(capabilities::unit_of_row).filter(|unit| *unit != Feature::Mashout) {
        if !others.contains(&unit) { others.push(unit); }
    }
    for row in rows {
        assert_eq!(row.feature, Feature::Mashout);
        assert_eq!(capabilities::all_sites().filter(|site| site.name == row.name).count(), 1);
        assert!(!capabilities::writes_code(row));
        let usable = |site: &model::sites::Site| site.name != row.name;
        let move_specific = model::sites_mashout::move_specific(row);
        assert_eq!(capabilities::blocked_by(Feature::Mashout, &usable), (!move_specific).then_some(row.name));
        assert!(!Granted::from_usable(&usable).allows(row.offset));
        for &other in &others {
            assert!(capabilities::unit_usable(other, &usable), "{} must not disable {}", row.name, other.name());
        }
    }
}

#[test]
fn mashout_required_rows_disable_only_their_reachable_units() {
    use model::mashout::{
        admission::Admission,
        grade::{grade, Bounds},
    };
    let calls = capabilities::CROSS_NEEDS.iter().find(|(unit, _)| *unit == Feature::Mashout).unwrap().1;
    assert_eq!(calls.len(), 37);
    assert!(calls.contains(&"article_get_from_no") && calls.contains(&"state_object_by_id"));
    for name in ["state_get_param_int", "work_get_float", "work_get_param_float", "work_set_float"] {
        assert!(calls.contains(&name), "attacker resource refill must fail closed with {name}");
    }
    assert!(calls.contains(&"prev_status_kind"), "row 121 names its slam contact by the victim's previous statuses");
    assert!(calls.contains(&"work_get_int"), "Lucas release counter must fail closed with its existing native guard");
    assert!(calls.contains(&"work_is_flag"), "Corrin attack window must fail closed with its existing native guard");
    assert!(calls.contains(&"utility_get_kind"), "Egg Lay must qualify the victim's native shell");
    assert!(calls.contains(&"attack_is_attack"), "Egg Lay must reject an active shell hitbox");
    let required = model::sites_mashout::SITES.iter()
        .filter(|row| !model::sites_mashout::move_specific(row))
        .map(|row| row.name).chain(calls.iter().copied()).chain(["clatter_start_hook", "entry_active_cell", "is_training_mode"]);
    for name in required {
        let row = capabilities::find(name).unwrap();
        let names: Vec<_> = capabilities::equivalent_rows(row).map(|site| site.name).collect();
        let usable = |site: &model::sites::Site| !names.contains(&site.name);
        assert!(capabilities::blocked_by(Feature::Mashout, &usable).is_some(), "{name}");
        assert!(!Granted::from_usable(&usable).allows(row.offset), "rejected row {name} granted a thunk");
        let admitted = capabilities::mashout_ready(capabilities::unit_usable(Feature::Mashout, &usable), true, true, true, true);
        let admission = Admission::new(admitted);
        let mut reads = 0;
        let mut scores = 0;
        assert_eq!(
            admission.with(|| {
                reads += 1;
                Bounds { fastest: 10, no_input: Some(90) }
            }),
            None
        );
        assert_eq!(
            admission.with(|| {
                scores += 1;
                grade(30, Bounds { fastest: 10, no_input: Some(90) })
            }),
            None
        );
        assert_eq!((reads, scores), (0, 0), "{name}");
    }
    // Exercise every installed prerequisite through the same production conjunction boot calls.
    for missing in 0..5 {
        let mut passed = [true; 5];
        passed[missing] = false;
        let admitted = capabilities::mashout_ready(passed[0], passed[1], passed[2], passed[3], passed[4]);
        assert_eq!(Admission::new(admitted).with(|| panic!("missing prerequisite ran native/grade work")), None::<()>);
    }
    assert_eq!(Admission::new(capabilities::mashout_ready(true, true, true, true, true)).with(|| 7), Some(7));
}

#[test]
fn mashout_closure_failures_do_not_broaden_cpu_defence() {
    for name in ["sdi_hook", "stick_x_hook", "stick_y_hook"] {
        let usable = |site: &model::sites::Site| site.name != name;
        assert!(!capabilities::unit_usable(Feature::CpuDefence, &usable));
        assert!(capabilities::unit_usable(Feature::Mashout, &usable), "{name} must not enter Mash closure");
    }
    for name in ["clatter_start_hook", "entry_active_cell", "state_set_lr", "mashout_threshold"] {
        let usable = |site: &model::sites::Site| site.name != name;
        assert!(!capabilities::unit_usable(Feature::Mashout, &usable));
        assert_eq!(capabilities::unit_usable(Feature::CpuDefence, &usable), name != "clatter_start_hook");
    }
}

#[test]
fn mashout_boot_checks_rows_then_final_readiness_before_admission() {
    let compact = |text: &str| text.split_whitespace().collect::<String>();
    let boot = compact(include_str!("../src/runtime/boot.rs"));
    let at = |text: &str| boot.find(&compact(text)).unwrap_or_else(|| panic!("missing boot wiring {text}"));
    assert!(at("diag_log::set_tick(mashout::service)") < at("diag_log::start_drain_thread()"));
    assert!(at("game::outcomes(&sites_mashout::SITES)") < at("game::grant(Granted::from_usable(&usable))"));
    assert!(at("by_name(&sites_mashout::SITES, &mashout_found)") < at("game::grant(Granted::from_usable(&usable))"));
    assert!(boot.contains(&compact("poison(&sites_mashout::SITES, mashout, name)")));
    assert!(at("init_roster_cycle();") < at("let mashout_roster_ready = roster::character_roster::mashout_ready();"));
    assert!(boot.contains(&compact("capabilities::mashout_ready(mashout_closure, cpu_core_on, recording_on, mashout_active_cell, roster_on && mashout_roster_ready)")));
    let late = &boot[at("if mashout_on && !cpu_defence_on {")..at("mashout::set_admission(mashout_on);")];
    assert!(late.contains("skyline::install_hook!(cpu::cpu_clatter_start_hook)"));
    assert!(late.contains(&compact("mark(\"clatter_start_hook\", Written::Far)")));
    assert_eq!(boot.matches("skyline::install_hook!(cpu::cpu_clatter_start_hook)").count(), 2, "existing defence plus mutually exclusive late Mash branch");
    assert!(boot.contains(&compact("report(Feature::Mashout, mashout_on, mashout_reason)")));
    let reports = &boot[at("reports.extend(sites_mashout::SITES.iter()")..at("let blocked = |feature:")];
    assert!(reports.contains("Written::Checked") && reports.contains("Written::Skipped"));
    assert!(!reports.contains("Written::Far") && !reports.contains("Written::Near"));
}

#[test]
fn hide_cpu_identity_availability_does_not_require_calling_the_registry() {
    let a = Analysis::new();
    let [probe] = a.graph.find("hide_cpu_tags::identity_grants")[..] else { panic!("Hide CPU availability"); };
    let [reader] = a.graph.find("hide_cpu_tags::same_body")[..] else { panic!("Hide CPU identity reader"); };
    let (query, _) = a.reach(probe);
    let (native, _) = a.reach(reader);
    for row in ["state_object_is_active", "state_object_module_accessor"] {
        let offset = capabilities::find(row).unwrap().offset;
        assert!(!query.contains(&offset), "query only checks {row}");
        assert!(native.contains(&offset), "identity reader calls {row}");
    }
}
