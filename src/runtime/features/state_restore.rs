//! The fighter-specific restores and the held-item restore of the save states (SPEC-state-05,
//! SPEC-state-04, SPEC-state-02 §5.1): Steve's materials and tools, Olimar's Pikmin line, Sora's spell,
//! the player's held item with the turnip face override, and the Pikmin autonomy gate. No allocation, no
//! lock held across a game call. NOT YET SWITCH-RUN.

use std::sync::atomic::Ordering;

use crate::model::sites_pkg3 as s;
pub use crate::model::state::charge::Line;
use crate::model::state::{charge, steve as steve_layout};
use crate::model::state::ids::{Table, C, UNRESOLVED};
use crate::model::state::record::Steve;
use crate::runtime::alloc::HookScope;
use crate::runtime::game::natives;
use crate::runtime::{scene, state_natives as n};

mod turnip;

fn id(ids: &Table, c: C) -> Option<i32> {
    ids.resolved(c).then(|| ids.get(c))
}

// ---- Steve ------------------------------------------------------------------------------------------

unsafe fn steve_buffer(accessor: usize, ids: &Table) -> Option<usize> {
    let buffer = usize::try_from(n::work_get_int64(accessor, id(ids, C::SteveExtendBuffer)?)).ok()?;
    (buffer != 0 && buffer.is_multiple_of(std::mem::align_of::<f32>())).then_some(buffer)
}

/// Read Steve's materials and tool records. The tool buffer's address is re-read on every use.
///
/// # Safety
/// The restore sites passed their guards; `accessor` is Steve's.
pub unsafe fn steve_read(accessor: usize, ids: &Table, live: &dyn Fn() -> bool) -> Option<Steve> {
    use crate::model::state::read_while_current;
    let mut counts = [0i32; 7];
    for (slot, c) in counts.iter_mut().zip(steve_layout::COUNT_IDS) {
        let field = id(ids, c)?;
        *slot = read_while_current(live, || natives::get_int(accessor, field))?;
    }
    let buffer = read_while_current(live, || steve_buffer(accessor, ids))??;
    let mut tools = [(0u8, 0.0f32); steve_layout::TOOLS];
    for (i, tool) in tools.iter_mut().enumerate() {
        let at = buffer + steve_layout::tool_offset(i);
        *tool = (
            ((at + steve_layout::TOOL_MATERIAL_OFFSET) as *const u8).read(),
            ((at + steve_layout::TOOL_DURABILITY_OFFSET) as *const f32).read(),
        );
    }
    Some(steve_layout::from_parts(&steve_layout::Parts { counts, tools }))
}

/// Write Steve's materials and tools, then refresh the HUD bar with seven zero-subtractions.
///
/// # Safety
/// As `steve_read`.
pub unsafe fn steve_write(origin: crate::runtime::scene::Session, accessor: usize, ids: &Table, steve: &Steve) {
    let mut parts = steve_layout::parts(steve);
    steve_layout::cap_counts(&mut parts.counts, [true; 7]);
    steve_write_parts(origin, accessor, ids, &parts, None);
}

/// `cells` limits a buff to the selected fields. A numbered restore writes the whole record.
unsafe fn steve_write_parts(origin: crate::runtime::scene::Session, accessor: usize, ids: &Table, parts: &steve_layout::Parts, cells: Option<&[u8; 11]>) {
    if !super::states::origin_live(origin) { return; }
    for (i, (value, c)) in parts.counts.iter().zip(steve_layout::COUNT_IDS).enumerate() {
        if cells.is_none_or(|cells| cells[steve_layout::COUNT_CELLS[i]] != 0) {
            if let Some(slot) = id(ids, c) {
                if !super::states::origin_live(origin) { return; }
                natives::set_int(accessor, *value, slot);
            }
        }
    }

    // A direct buff can run mid-attack, while the displayed article still uses the old tool data.
    if !super::states::origin_live(origin) { return; }
    let tools_ready = cells.is_none_or(|cells| cells[7..] != [0; 4]
        && id(ids, C::SteveHeldTool).is_some_and(|held| natives::get_int(accessor, held) == -1));
    if let Some(buffer) = tools_ready.then(|| steve_buffer(accessor, ids)).flatten() {
        for (i, (material, durability)) in parts.tools.iter().enumerate() {
            if !super::states::origin_live(origin) { return; }
            let at = buffer + steve_layout::tool_offset(i);
            if cells.is_none_or(|cells| steve_layout::TOOL_CELLS.get(i).is_some_and(|&cell| cells[cell] != 0)) {
                ((at + steve_layout::TOOL_MATERIAL_OFFSET) as *mut u8).write(*material);
            }
            if cells.is_none_or(|cells| i < steve_layout::TOOL_CELLS.len() && cells[steve_layout::DURABILITY_CELL] != 0) {
                ((at + steve_layout::TOOL_DURABILITY_OFFSET) as *mut f32).write(*durability);
                ((at + steve_layout::TOOL_BROKEN_OFFSET) as *mut u8).write(u8::from(*durability <= 0.0));
            }
        }
    }
    for material in 0..7 {
        if !super::states::origin_live(origin) { return; }
        n::sub_material_num(accessor, material);
    }
}

/// Steve's buff cells over his live materials and tools (`steve::patch`), written back with the HUD refresh.
///
/// # Safety
/// As `steve_read`.
pub unsafe fn steve_patch(origin: crate::runtime::scene::Session, accessor: usize, ids: &Table, cells: &[u8; 11]) {
    if !super::states::origin_live(origin) { return; }
    if let Some(live) = steve_read(accessor, ids, &|| super::states::origin_live(origin)) {
        let mut parts = steve_layout::parts(&live);
        steve_layout::patch(&mut parts, cells);
        steve_write_parts(origin, accessor, ids, &parts, Some(cells));
    }
}

// ---- Olimar -----------------------------------------------------------------------------------------

/// The troops manager's work int64 id (SPEC-state-02 §5.1) and its layout at 13.0.5.
const TROOPS_MANAGER_ID: i32 = 0x100000C0;
const TROOPS_FOLLOW_COUNT: usize = 0x10;
const TROOPS_FOLLOWERS: usize = 0x20;
const TROOPS_HELD_COUNT: usize = 0x80;
/// The held Pikmin ids, in attack order.
const HOLDS: [C; 3] = [C::OlimarHold0, C::OlimarHold1, C::OlimarHold2];

/// Count the live troops for recovery physics. The same guarded WorkModule
/// getter and count fields are used when reading a save state's Pikmin line.
///
/// # Safety
/// `accessor` belongs to a live Olimar body.
fn olimar_reads_granted() -> bool {
    crate::runtime::game::granted(crate::model::sites_pkg3::STATE_WORK_GET_INT64_OFFSET)
}

pub(super) unsafe fn olimar_pikmin_count(accessor: usize) -> Option<u8> {
    if !olimar_reads_granted() {
        return None;
    }
    let manager = usize::try_from(n::work_get_int64(accessor, TROOPS_MANAGER_ID)).ok()?;
    if manager == 0 || !manager.is_multiple_of(std::mem::align_of::<u32>()) {
        return None;
    }
    let following = (manager.checked_add(TROOPS_FOLLOW_COUNT)? as *const u32).read();
    let held = (manager.checked_add(TROOPS_HELD_COUNT)? as *const u32).read();
    u8::try_from(following.checked_add(held)?).ok().filter(|count| *count <= 3)
}

/// Resolve troop manager entries to live, owned Pikmin. Follower addresses are opaque identity keys:
/// no possibly retired follower pointer is dereferenced to obtain an ID.
unsafe fn olimar_troops(accessor: usize, ids: &Table, live: &dyn Fn() -> bool) -> Option<[Option<(u32, usize)>; 3]> {
    use crate::model::state::read_while_current;
    let manager = read_while_current(live, || n::work_get_int64(accessor, TROOPS_MANAGER_ID))? as usize;
    let article = id(ids, C::ArticleOlimarPikmin)?;
    if manager == 0 {
        return None;
    }
    if !read_while_current(live, || n::article_is_exist(accessor, article))? {
        return Some([None; 3]);
    }
    // The live owned Pikmin `hit` names: the article's matching-kind ring is read until its first null (the active
    // count has another predicate, docs/TECHNICAL.md "Indexed article seam").
    let owned = |hit: &dyn Fn(usize, u32) -> bool| {
        for no in 0.. {
            let child = read_while_current(live, || n::article_get_from_no(accessor, article, no))?;
            if child == 0 { return None; }
            let object = read_while_current(live, || n::article_object_id(child))?;
            if object >> 28 != 1 || !read_while_current(live, || n::object_is_active(object))? { continue; }
            let body = read_while_current(live, || n::object_by_id(object))?;
            let module = read_while_current(live, || n::object_accessor(object))?;
            if body != 0 && module != 0 && hit(body, object) { return Some((object, module)); }
        }
        None
    };
    let manager_live = || live() && n::work_get_int64(accessor, TROOPS_MANAGER_ID) as usize == manager && live();
    if !manager_live() { return None; }
    let count = |at: usize| (((manager + at) as *const u32).read() as usize).min(3);
    let (held, follow) = (count(TROOPS_HELD_COUNT), count(TROOPS_FOLLOW_COUNT));
    let mut troops = [None; 3];
    for (slot, c) in troops.iter_mut().zip(HOLDS).take(held) {
        let field = id(ids, c)?;
        let object = read_while_current(live, || natives::get_int(accessor, field))? as u32;
        *slot = Some(owned(&|_, found| found == object)?);
    }
    for (i, slot) in troops[held..].iter_mut().enumerate().take(follow) {
        if !manager_live() { return None; }
        let body = ((manager + TROOPS_FOLLOWERS + 8 * i) as *const usize).read();
        *slot = Some(owned(&|found, _| body != 0 && found == body)?);
    }
    Some(troops)
}

/// The live attack order is held first, followed by the remaining troops; the last pluck even when they are unreadable.
pub unsafe fn olimar_line(accessor: usize, ids: &Table, live: &dyn Fn() -> bool) -> Line {
    let troops = olimar_troops(accessor, ids, live).unwrap_or_default();
    let read = |c| troops.map(|pikmin| {
        let (object, body) = pikmin?;
        let slot = id(ids, c)?;
        (live() && n::object_is_active(object) && live() && n::object_accessor(object) == body && live())
            .then(|| natives::get_int(body, slot))
    });
    Line {
        colour: read(C::PikminVariation), bloom: read(C::PikminBloomCount),
        pre: id(ids, C::OlimarPreVariation).filter(|_| live()).map(|slot| natives::get_int(accessor, slot)),
    }
}

/// An in-place edit of the selected maturities of the live troops, the stock growth callback's way (count, the leaf
/// group's mesh, BLOOM_STATE, a visibility refresh): a count alone cannot demote a flower.
pub unsafe fn olimar_bloom(origin: crate::runtime::scene::Session, olimar: usize, ids: &Table, bloom: [Option<i32>; 3]) {
    if !super::states::origin_live(origin) { return; }
    let (Some(count), Some(state)) = (id(ids, C::PikminBloomCount), id(ids, C::PikminBloomState)) else { return };
    let troops = olimar_troops(olimar, ids, &|| super::states::origin_live(origin)).unwrap_or_default();
    for (pikmin, bloom) in troops.into_iter().zip(bloom) {
        if let (Some((_object, pikmin)), Some(frames)) = (pikmin, bloom) {
            let maturity = (frames / 1200).clamp(0, 2);
            let mesh = [0x0fe69f6e64, 0x0ec36ededb, 0x111d73660d][maturity as usize];
            if !super::states::origin_live(origin) { return; }
            natives::set_int(pikmin, frames, count);
            if !super::states::origin_live(origin) { return; }
            n::visibility_set_status_default(pikmin, 0x082aef2fed, mesh);
            if !super::states::origin_live(origin) { return; }
            natives::set_int(pikmin, maturity, state);
            if !super::states::origin_live(origin) { return; }
            n::visibility_set_default_all(pikmin);
        }
    }
}

/// Remove Olimar's Pikmin, respawn the line in order, order the followers to follow at once and give each its bloom (its
/// count, state and leaf), then write the last pluck the line names.
///
/// # Safety
/// As `olimar_line`.
pub unsafe fn olimar_respawn(origin: crate::runtime::scene::Session, accessor: usize, ids: &Table, line: &Line) {
    if !super::states::origin_live(origin) { return; }
    let (Some(article), Some(target), Some(pre)) = (
        id(ids, C::ArticleOlimarPikmin), id(ids, C::ArticleAllTarget), id(ids, C::OlimarPreVariation),
    ) else { return };
    n::article_remove_exist(accessor, article, target);
    for (i, colour) in line.colour.iter().copied().map_while(|c| c).enumerate() {
        if !super::states::origin_live(origin) { return; }
        if n::article_active_num(accessor, article) != i as i32 {
            break;
        }
        natives::set_int(accessor, charge::prev_colour(colour), pre);
        if !super::states::origin_live(origin) { return; }
        n::article_generate(accessor, article, -1);
    }
    if let Some(last) = line.pre {
        if !super::states::origin_live(origin) { return; }
        natives::set_int(accessor, last, pre);
    }
    if !super::states::origin_live(origin) { return; }
    let (Some(troops), Some(follow)) = (olimar_troops(accessor, ids, &|| super::states::origin_live(origin)), id(ids, C::PikminStatusAirFollow)) else { return };
    for (pikmin, bloom) in troops.into_iter().zip(line.bloom) {
        if let Some((_object, pikmin)) = pikmin {
            if !super::states::origin_live(origin) { return; }
            n::status_request(pikmin, follow);
            if let (Some(frames), Some(count)) = (bloom, id(ids, C::PikminBloomCount)) {
                if !super::states::origin_live(origin) { return; }
                natives::set_int(pikmin, frames, count);
            }
        }
    }
}

// ---- Sora -------------------------------------------------------------------------------------------

/// Make `saved` the current spell: write `(saved + 1) mod 3`, raise the change flag, and let the game's
/// routine advance one spell and redraw the HUD.
///
/// # Safety
/// As `steve_read`; `fighter` is Sora's fighter object.
pub unsafe fn sora_spell(origin: crate::runtime::scene::Session, accessor: usize, fighter: usize, ids: &Table, saved: i32) {
    if !super::states::origin_live(origin) { return; }
    if let (Some(kind), Some(flag)) = (id(ids, C::SoraMagicKind), id(ids, C::SoraChangeMagicFlag)) {
        natives::set_int(accessor, charge::sora_written_kind(saved), kind);
        if !super::states::origin_live(origin) { return; }
        natives::set_flag(accessor, true, flag);
        if !super::states::origin_live(origin) { return; }
        n::sora_change_magic(fighter);
    }
}

// ---- the held item ----------------------------------------------------------------------------------

static TURNIP_CHOSEN: turnip::Override = turnip::Override::new();

/// The face applies only inside the stock grant and initial item action.
pub(in crate::runtime) fn with_chosen_face<R>(origin: scene::Session, face: Option<u8>, grant: impl FnOnce() -> R) -> R {
    let _selected = face.and_then(|face| TURNIP_CHOSEN.enter(&scene::PRACTICE, origin, face));
    grant()
}

macro_rules! prob_hooks {
    ($($name:ident = $offset:ident, $n:literal;)*) => {
        $(
            #[skyline::hook(offset = s::$offset)]
            pub unsafe fn $name() -> f32 {
                let _scope = HookScope::enter();
                let origin = scene::receipt().filter(|&owner| super::states::origin_live(owner));
                TURNIP_CHOSEN.probability(&scene::PRACTICE, origin, $n, || call_original!())
            }
        )*

        /// Install the sixteen probability hooks.
        pub fn install_probability_hooks() {
            $( skyline::install_hook!($name); )*
        }
    };
}

prob_hooks! {
    daisy_prob_1 = STATE_DAISY_PROB_1_OFFSET, 1;
    daisy_prob_2 = STATE_DAISY_PROB_2_OFFSET, 2;
    daisy_prob_3 = STATE_DAISY_PROB_3_OFFSET, 3;
    daisy_prob_4 = STATE_DAISY_PROB_4_OFFSET, 4;
    daisy_prob_5 = STATE_DAISY_PROB_5_OFFSET, 5;
    daisy_prob_6 = STATE_DAISY_PROB_6_OFFSET, 6;
    daisy_prob_7 = STATE_DAISY_PROB_7_OFFSET, 7;
    daisy_prob_8 = STATE_DAISY_PROB_8_OFFSET, 8;
    peach_prob_1 = STATE_PEACH_PROB_1_OFFSET, 1;
    peach_prob_2 = STATE_PEACH_PROB_2_OFFSET, 2;
    peach_prob_3 = STATE_PEACH_PROB_3_OFFSET, 3;
    peach_prob_4 = STATE_PEACH_PROB_4_OFFSET, 4;
    peach_prob_5 = STATE_PEACH_PROB_5_OFFSET, 5;
    peach_prob_6 = STATE_PEACH_PROB_6_OFFSET, 6;
    peach_prob_7 = STATE_PEACH_PROB_7_OFFSET, 7;
    peach_prob_8 = STATE_PEACH_PROB_8_OFFSET, 8;
}

// ---- the Pikmin autonomy gate (SPEC-state-05 §5.3) --------------------------------------------------

/// The statuses between which a Pikmin is thrown or attacking; set at boot once the constants resolve.
static PIKMIN_FIRST: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(UNRESOLVED);
static PIKMIN_LAST: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(UNRESOLVED);

pub fn set_pikmin_statuses(first: i32, last: i32) {
    PIKMIN_FIRST.store(first, Ordering::Release);
    PIKMIN_LAST.store(last, Ordering::Release);
}

/// The Pikmin 'activate autonomy' routine `(weapon, weapon work module)`: in Training, only a thrown or
/// attacking Pikmin runs it, so idle Pikmin never go autonomous and lose their order.
#[skyline::hook(offset = s::STATE_PIKMIN_AUTONOMY_OFFSET)]
pub unsafe fn state_pikmin_autonomy_hook(weapon: usize, work: usize) -> u64 {
    let _scope = HookScope::enter();
    let (first, last) = (PIKMIN_FIRST.load(Ordering::Acquire), PIKMIN_LAST.load(Ordering::Acquire));
    let session = crate::runtime::scene::receipt().filter(|s| s.scene() == crate::model::scene::Scene::Training);
    if let Some(origin) = session.filter(|_| first != UNRESOLVED && last != UNRESOLVED && work != 0) {
        let accessor = ((work + 8) as *const usize).read();
        if accessor != 0 {
            let status = natives::status_kind(accessor);
            if (status < first || status > last) && crate::runtime::scene::receipt() == Some(origin) {
                return 0;
            }
        }
    }
    call_original!(weapon, work)
}

// ---- Pokemon Trainer (SPEC-state-05 §5.1) ----------------------------------------------------------

/// The resolved constants of the trainer rules (any may be `UNRESOLVED`: the rule is then skipped).
#[derive(Clone, Copy, Debug)]
pub struct PtIds {
    pub link: i32,
    pub enable_flag: i32,
    pub mball: i32,
    pub all_target: i32,
    pub run: i32,
    pub ground: i32,
    pub air: i32,
}

/// The accessor of a Pokemon's trainer (`LinkModule::get_parent_object_id` then the battle object's module
/// accessor); 0 when the link does not resolve or the object is not active.
///
/// # Safety
/// The restore sites passed their guards; `accessor` is a live fighter's.
pub unsafe fn trainer_of(accessor: usize, link: i32) -> usize {
    if link == UNRESOLVED {
        return 0;
    }
    let id = n::link_parent_object_id(accessor, link);
    if id < 0 {
        return 0;
    }
    let id = id as u32;
    if !n::object_is_active(id) {
        return 0;
    }
    n::object_accessor(id)
}

/// The pre-death rule (KillPlayer and every WaitForAlive frame): the trainer may not switch, its animation
/// runs at 1000x, and its Poke Ball (when it exists) runs at 1000x and is hidden.
///
/// # Safety
/// As `trainer_of`.
pub unsafe fn pt_predeath(origin: crate::runtime::scene::Session, accessor: usize, ids: &PtIds) {
    if !super::states::origin_live(origin) { return; }
    let trainer = trainer_of(accessor, ids.link);
    if trainer == 0 {
        return;
    }
    if ids.enable_flag != UNRESOLVED {
        if !super::states::origin_live(origin) { return; }
        n::work_off_flag(trainer, ids.enable_flag);
    }
    if !super::states::origin_live(origin) { return; }
    n::motion_set_rate(trainer, 1000.0);
    if !super::states::origin_live(origin) { return; }
    if ids.mball != UNRESOLVED && n::article_is_exist(trainer, ids.mball) {
        if !super::states::origin_live(origin) { return; }
        n::article_set_rate(trainer, ids.mball, 1000.0);
        if ids.all_target != UNRESOLVED {
            if !super::states::origin_live(origin) { return; }
            n::article_hide_whole(trainer, ids.mball, ids.all_target);
        }
    }
}

/// After placement: the trainer may switch again.
///
/// # Safety
/// As `trainer_of`.
pub unsafe fn pt_raise_switch(origin: crate::runtime::scene::Session, accessor: usize, ids: &PtIds) {
    if !super::states::origin_live(origin) { return; }
    let trainer = trainer_of(accessor, ids.link);
    if trainer != 0 && ids.enable_flag != UNRESOLVED {
        if !super::states::origin_live(origin) { return; }
        n::work_on_flag(trainer, ids.enable_flag);
    }
}

/// What one frame of the trainer wait asked for, applied to the trainer's accessor.
///
/// # Safety
/// `trainer` is a live trainer weapon's accessor.
pub unsafe fn pt_apply(origin: crate::runtime::scene::Session, trainer: usize, ids: &PtIds, out: &crate::model::state::pokemon::PtOut) {
    if !super::states::origin_live(origin) { return; }
    if out.rate_one {
        n::motion_set_rate(trainer, 1.0);
    }
    if out.ground_and_run && ids.ground != UNRESOLVED && ids.run != UNRESOLVED {
        if !super::states::origin_live(origin) { return; }
        n::set_situation_kind(trainer, ids.ground);
        if !super::states::origin_live(origin) { return; }
        natives::change_status_force(trainer, ids.run, false);
    }
}
