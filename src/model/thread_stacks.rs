//! Every thread the plugin spawns, with its stack size, from one table (stream/stack, 2026-11-02).
//!
//! Eden s4-07 and u4b-02 faulted at boot with `Unmapped Write64` just below a 64 KiB stack: `tr-trace-writer`'s body had a
//! 59,712 B frame (an 11 KB Mii editor trace moved by value three times) on a 65,536 B stack, so the first SDK call under it
//! ran off the bottom. A size per call site, chosen by eye, could not show that. Here each thread has a row with its size,
//! the deepest static path of its entry (`tools/stack_depth.py`, direct calls only: a lower bound) and the high-water
//! mark measured in Eden by the diag build (`[ThreadStack]` lines: the stack is painted at spawn and the untouched depth
//! read back). The host test requires every row to cover both, plus a margin and the SDK reserve, so a frame that grows
//! fails the gate instead of a console.
//!
//! `runtime::threads::spawn` is the only way the runtime starts a thread; `tests/thread_stacks.rs` checks that no other
//! `stack_size(` call remains under `src/runtime`.

/// Room kept for what neither number sees: SDK code under a Rust frame (the s4-07 fault ran a 6,240 B SDK frame there),
/// indirect calls the static walk does not follow, and paths Eden did not drive.
pub const SDK_RESERVE: usize = 16 * 1024;

/// The word painted over a fresh stack; a word that no longer holds it was used.
pub const PAINT: u64 = 0x5452_5354_4143_4b21; // "TRSTACK!"

/// The threads, in the order the diag build reports them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum ThreadId {
    Heartbeat,
    SettingsLoad,
    StateLoad,
    StateWriter,
    StateDiag,
    IniWriter,
    TraceWriter,
    DiagReload,
    Import,
    ImportCaptures,
    Menu,
    Archive,
    Probe,
    MacroDiag,
    ReplaySave,
    MiiCatalog,
    PracticeTrace,
    StallWatch,
    MoveNames,
}

/// One row: what runs on the thread and the numbers its size is checked against.
#[derive(Clone, Copy, Debug)]
pub struct ThreadStack {
    pub id: ThreadId,
    /// The thread's name (`nn::os::SetThreadNamePointer`; a static C string, nothing allocated).
    pub c_name: &'static core::ffi::CStr,
    pub name: &'static str,
    pub bytes: usize,
    /// Deepest observed static path from the thread's entry in the release or diag NRO (`stack_depth.py <elf> table`): a lower bound.
    pub static_bound: usize,
    /// Qualified callees outside the owned ELF, in addition to its static path.
    pub external_bound: usize,
    /// Highest `used=` of the thread's `[ThreadStack]` lines over the Eden runs named in `measured_in` (0: not measured).
    pub measured: usize,
    pub measured_in: &'static str,
    /// A part of the entry symbol's name that picks this thread's `spawn_unchecked` shim in the ELF.
    pub symbol: &'static str,
}

const KIB: usize = 1024;

/// The table (one row per `ThreadId`, in its order).
// rc.15 static-bound refresh: IniWriter/Import/Menu from diag 1d619d6b, ELF6b2b58db (2026-11-15).
// Menu catalog v2: max of exact release and diag c5a5740c (2026-11-19) for Menu, IniWriter, TraceWriter, Archive, MacroDiag.
// Intermediate c7c17f3e (2026-11-23): SettingsLoad from diag, Menu from release.
// Runtime paint marks and stack allocations retain their recorded provenance below.
// 0.3.0 (2026-12-02): StateLoad, IniWriter, Menu and the native service from the exact release and diag ELFs of cbd7e493
// (stack_depth.py table). The writer's settings path is 13,200 B (13,168 B already in v0.2.0), so its stack grows from
// 28 to 36 KiB to keep the margin and the SDK reserve.
pub const THREADS: [ThreadStack; 19] = [
    // Includes the registered TICK steps (indirect calls, outside the static walk): the drain closure's 2,928 B frame plus the
    // deeper step, `p1::service` 5,168 B (diag ELF of the rc.6 hook-allocation fix; report_late's path was 5696 in all); measured11184 dominates.
    // See docs/SH01-MEASURED-STACK-REVIEW.md (removed after v0.2.0-rc.1; see that tag); margin and SDK reserve are unchanged.
    // the diagnostics drain (open, append, close every 50 ms), the late seam report, the CPU-as-P1 fallback's request.json read
    // and receipts, diag hook_stats and stack reports
    row(ThreadId::Heartbeat, c"tr-heartbeat", 32 * KIB, 8_096, 11_840, "Eden st-02..st-12, f6-37/sh-01, final-surface-cov-4e336da4", "diag_log::start_drain_thread::{closure#0}"),
    // settings.json read, recovery and the JSON parse, joined by the boot thread
    row(ThreadId::SettingsLoad, c"tr-settings-load", 32 * KIB, 7_840, 9_904, "Eden st-02..st-12, f6-37/sh-01/s6-10", "boot::load_settings_boxed"),
    // save_states.json read and parse, joined by the boot thread
    row(ThreadId::StateLoad, c"tr-state-load", 40 * KIB, 18_224, 18_624, "Eden st-02..st-12", "states::load_file"),
    // save_states.json serialise and atomic replace
    row(ThreadId::StateWriter, c"tr-state-writer", 40 * KIB, 15_184, 18_320, "Eden st-02..st-12, s6-13 save-state write, final-surface-acc-r2", "states::start_writer::{closure#0}"),
    // diag: request files, diag-settings.json parse, publish and apply
    row(ThreadId::StateDiag, c"tr-state-diag", 40 * KIB, 17_616, 8_960, "Eden st-02..st-12, final-surface-of-1261f56c", "states::start_diag_triggers::{closure#0}"),
    // button_config.ini, replay_capture.ini and settings.json atomic writes, plus course loads.
    // BTT course load through RecordingIndex::load: c975ebf39, 15,008 B release and 15,024 B diag.
    row(ThreadId::IniWriter, c"tr-ini-writer", 36 * KIB, 15_024, 9_344, "Eden st-02..st-12", "features::writer::run"),
    // mii-editor-last.json (and the diag results observer trace): serialise from the boxed slot, atomic replace
    // Static depth on bac7a4d5 diag: operator ruling 2026-11-26 ~02:45Z (raising stack limit is fine).
    row(ThreadId::TraceWriter, c"tr-trace-writer", 28 * KIB, 2_896, 8_624, "Eden st-02..st-12, ui18-02 native Mii editor", "compat::filesystem::init::{closure#0}"),
    // diag: diag-settings-next.json parse, publish and apply
    row(ThreadId::DiagReload, c"tr-diag-reload", 40 * KIB, 17_696, 15_712, "Eden final-rc8-chain-test-722525a5-r2, the rc.8 pass's chained 9d6c7e02 sessions", "diag_reload::start::{closure#0}"),
    // first-boot import of the fork's files (blocking part), joined with a deadline
    row(ThreadId::Import, c"tr-import", 32 * KIB, 8_064, 10_080, "Eden st-02..st-12", "import::start::{closure#0}"),
    // first-boot import of the fork's captures in the background
    row(ThreadId::ImportCaptures, c"tr-import-captures", 24 * KIB, 4_336, 0, "", "import::start_background::{closure#0}"),
    // the menu worker: model steps, screens, settings JSON on close. Its deepest static path is the recording host's tick
    // into a menu effect that lists the combo store: `port::worker_tick` -> `rr_host::service_at` -> `apply_menu` ->
    // `Store<ComboRecord>::list` -> `decode`, then the SDK's file reads (diag ELF of rc.6 `4e336da4` and of the fix). On
    // 56 KiB, final-surface-cov-4e336da4's combo crop overflowed in SDK code: its stores reached 0x130 B below the stack's
    // base (0x1101726000, size 0xe000), so it needed at least 57,344 + 0x130 = 57,648 B (its last paint mark was 54,960).
    // rc.7 svc clobbers (2026-11-11): with hos-lock's arbiter calls declaring clobber_abi("C"), values no longer ride in
    // x8-x17 across them, and the static path grew from 50,208 to 50,368 B (diag ELF of p23/rc7-svc-clobber).
    // Install 4 (2026-11-24): with the move names folded onto the travel parts the static path, now a combo save listing
    // the combo folder (`save_combo` -> `Store<ComboRecord>::list` -> `decode`), reached 57,728 B (release) and 57,744 B
    // (diag, gate 81324d41); 58,982 B is the most the 88 KiB stack covers with the margin and the SDK reserve. Boxing the
    // record and a frame of its own for `ComboRecord::from_value` were measured and did not help (probes 1fa8e40c,
    // 48f7b8ef). Reading the links straight into the record did: `decode::<ComboRecord>` went from 11,520 to 7,680 B and
    // the path to 53,888 B (release) and 53,904 B (diag).
    // Merge 3D (2026-11-25): a special's own travel keeps its entry velocity, so a combo's four-entry travel table grew
    // from 96 to 120 B and the same path, which holds combos by value, to 54,144 B (release) and 54,176 B (diag, gate
    // fdd7994d). The stack's size is unchanged: the measured 57,648 B still decides what it needs.
    // Smoke fix 1 on merge 3D (2026-11-25): the release path is unchanged at 54,144 B; the diag build's
    // `decode::<ComboRecord>` frame is 16 B larger (7,792 B), so the path reads 54,192 B there (gate 074fd9c3).
    // Trim preview ownership: 54,080 B release and 54,112 B diag in ELFs 15c3e619.
    // Trim and smoke fix 1 fold: 54,352 B release and 54,384 B diag in ELFs b0272197.
    // With the replay editor on merge 3D (its strip, marks, the bridge line and the ZR tap), the ELF path is 55,376 B
    // (release) and 55,392 B (diag, gate dae6dfd6); the larger is recorded.
    // Install 4 integration (2026-11-25): with the replay editor and the drill-step moves both on the merge 7 head,
    // the path is 55,424 B (release) and 55,392 B (diag, scratch gate measure-batch-6abe940a); the larger is recorded.
    // Trim and replay editor fold: 55,600 B release and 55,616 B diag in ELFs cd774f00.
    // Trim and edge attacks fold: 55,600 B release and 55,616 B diag in ELFs 0a6c8bbb.
    // Vault recordings (2026-11-25): a Make drill pass saves through one more frame on the same path
    // (`save_input` -> `save_drill_with_take_named` -> `save_combo` -> `Store<ComboRecord>::list` -> `decode`), and
    // `ui::worker::run` and `service_at` grew: 55,200 B on both the release and the diag ELF of 9e7bfaf8. The 88 KiB
    // stack covers it (required 90,112 B); the allocation is unchanged.
    // The replay editor and the Vault recordings folded with the play-target seam: 56,688 B on both the release and the
    // diag ELF (gate 178a48b2). Required and allocated stay 90,112 B.
    // The same fold on the install 4 head with the editor and the drill-step moves (cdfbd917): 56,720 B (release) and
    // 56,688 B (diag, gate 2c679acb); the larger is recorded.
    // Trim and Vault fold: 56,864 B release and 56,864 B diag in ELFs d3d74eaa.
    // Mark variants (2026-11-25): a take keeps its marks' variants and its recorded fighter, and the save path holds
    // the larger take by value: 57,152 B on both the release and the diag ELF (gate e6e893f5). The allocation is
    // unchanged: the measured 57,648 B still decides what the stack needs.
    row(ThreadId::Menu, c"tr-menu", 88 * KIB, 58_080, 57_648, "Eden st-02..st-12, f6-37/sh-01/ui18-02/p4c02, final-surface-cov-4e336da4 cov-crop", "ui::worker::run"),
    // returns parked layout archives to the pool after their grace
    row(ThreadId::Archive, c"tr-archive", 28 * KIB, 3_216, 7_840, "Eden st-02..st-12, f6-37/sh-01", "ui::archive::prepare::{closure#2}"),
    // ARCropolis read ABI includes a 131904-byte decoder frame. The qualified
    // external path is separate from the owned-ELF scan; see docs/UI16-PROBE-STACK-FAULT.md (removed after v0.2.0-rc.1; see that tag).
    row(ThreadId::Probe, c"tr-probe", 204 * KIB, 3_440, 151_920, "Eden ui-17 same ARC92171b2f full probe", "ui::probe::install::{closure#0}").with_external(143_376),
    // diag: diag-macro.req read and parse
    row(ThreadId::MacroDiag, c"tr-macro-diag", 28 * KIB, 3_392, 9_152, "Eden st-02..st-12, final-surface-of-1261f56c, final-rc8-yoga-1/rc8-surface-1-9d6c7e02", "macros::diag::start::{closure#0}"),
    // the replay capture archive and Mii preset writer
    // Mark variants (2026-11-25): a written capture's header carries each track's fighter identity: 33,248 B on both
    // ELFs (gate e6e893f5). The 60 KiB allocation is unchanged.
    row(ThreadId::ReplaySave, c"replay-capture-save", 60 * KIB, 33_248, 25_344, "Eden st-02..st-12, f6-37/sh-01, final-surface-cov-4e336da4", "replay_store::start_writer::{closure#0}"),
    // the saved Mii catalog read for the library
    row(ThreadId::MiiCatalog, c"mii-catalog", 28 * KIB, 6_048, 8_016, "Eden f6-31/f6-37/sh-01", "replay_store::init_catalog_fallback::{closure#0}::{closure#0}"),
    // console-practice-trace builds only: the practice trace file writer
    row(ThreadId::PracticeTrace, c"tr-practice-trace", 128 * KIB, 0, 0, "", "practice_trace::writer"),
    // diag: the stall watchdog (samples the hooks' entry count, prints held locks through svcOutputDebugString)
    // The static bound is the `diag,hang-trace` ELF's: `held_locks` puts 32 `owners::Held` (768 B) in the frame. At "z" it is
    // 4,016 B (plain diag 3,344; at "s" 3,776 and 3,104: B's rc.8 review, then the docs lane's), so 24 KiB.
    row(ThreadId::StallWatch, c"tr-stall-watch", 24 * KIB, 4_016, 2_608, "final-surface-cov-4e336da4", "stall_watch::start::{closure#0}"),
    // The move names' one read of `arc:/ui/message/msg_name.msbt`, on a stack that exists only while it runs (`transient`).
    // The external bound and the size are the Probe row's: the same ARCropolis read, measured there. Static: fdf49c31
    // diag 2,768 B (release 1,520). Not measured in Eden.
    row(ThreadId::MoveNames, c"tr-move-names", 204 * KIB, 2_768, 0, "", "move_names::load").with_external(143_376),
];

const fn row(
    id: ThreadId,
    c_name: &'static core::ffi::CStr,
    bytes: usize,
    static_bound: usize,
    measured: usize,
    measured_in: &'static str,
    symbol: &'static str,
) -> ThreadStack {
    let name = match c_name.to_str() {
        Ok(name) => name,
        Err(_) => panic!("thread names are ASCII"),
    };
    ThreadStack { id, c_name, name, bytes, static_bound, external_bound: 0, measured, measured_in, symbol }
}

impl ThreadStack {
    const fn with_external(mut self, bytes: usize) -> Self {
        self.external_bound = bytes;
        self
    }

    #[cfg(test)]
    pub const fn required(&self) -> usize {
        required(self.static_bound + self.external_bound, self.measured)
    }
}

/// The row of a thread.
pub const fn of(id: ThreadId) -> &'static ThreadStack {
    &THREADS[id as usize]
}

/// The boot loaders, joined one after the other by the boot thread before the next starts: they share one static stack,
/// sized for the largest of them (`runtime::threads` refuses a second start while the stack is in use).
#[cfg(test)]
pub const BOOT_LOADERS: [ThreadId; 3] = [ThreadId::Import, ThreadId::SettingsLoad, ThreadId::StateLoad];

/// The last user of the boot loaders' stack: a detached thread started at the end of boot (after the loaders and the
/// install line), which keeps the stack until it ends; nothing starts on that stack after it.
#[cfg(test)]
pub const BOOT_STACK_LAST: ThreadId = ThreadId::ImportCaptures;

/// Every thread on the boot stack: the joined loaders, then `BOOT_STACK_LAST`.
#[cfg(test)]
pub const BOOT_STACK: [ThreadId; 4] = [ThreadId::Import, ThreadId::SettingsLoad, ThreadId::StateLoad, ThreadId::ImportCaptures];

/// The threads that are joined (the boot thread waits for them); every other thread runs for the session or ends on its own.
pub const fn joined(id: ThreadId) -> bool {
    matches!(id, ThreadId::Import | ThreadId::SettingsLoad | ThreadId::StateLoad)
}

pub const fn transient(id: ThreadId) -> bool { matches!(id, ThreadId::MoveNames) }

/// The size of the static stack shared by `ids`: the largest of their rows.
pub const fn slot_bytes(ids: &[ThreadId]) -> usize {
    let mut i = 0;
    let mut most = 0;
    while i < ids.len() {
        let bytes = of(ids[i]).bytes;
        if bytes > most {
            most = bytes;
        }
        i += 1;
    }
    most
}

/// Stacks the plugin owns for its work inside a game callback that runs on a game thread whose stack it does not size.
///
/// rc.7 FLAG 6 (integration 2026-11-11 01:20Z, Eden `final-surface-acc-d8679593-r2`): the native service `main+0x650010`
/// runs on whatever stack its caller has: a 1 MiB thread stack in most runs (S3 `rc7ku-s3s`: 1,032,992 B free), but at
/// `acc-rename` a 64 KiB stack inside a heap block (`[HookStack] site=native_service … kind=0x5`: 63,728 B free). The
/// plugin ran all its pre-service work there: a 236,608 B static path, `sources::service` alone a 77,808 B frame, so
/// that dispatch wrote under the stack and faulted. The rows above cover only threads the plugin spawns. Now the
/// plugin's part runs on one of these stacks and only the game's own call stays on the game's stack; both halves are
/// checked here and by `tools/stack_depth.py <elf> table`.
#[derive(Clone, Copy, Debug)]
pub struct CallbackStack {
    pub name: &'static str,
    /// Bytes of each stack, and how many there are (one per dispatch in flight, nested ones included).
    pub bytes: usize,
    pub count: usize,
    /// Deepest static path of the functions that run on these stacks, plus the trampoline's frame: a lower bound.
    pub static_bound: usize,
    /// The least room measured at the callback's entry on the game's stack (`[HookStack]` `min_free`).
    pub native_room: usize,
    /// Deepest static path that stays on the game's stack: the entry, the dispatch and its direct callees.
    pub native_bound: usize,
    pub measured_in: &'static str,
    /// The functions run on these stacks; then the entry, whose path stays on the game's stack.
    pub on_stack: &'static [&'static str],
    pub entry: &'static str,
}

impl CallbackStack {
    /// The plugin's part fits its own stack, and what stays on the game's stack fits the room measured there; each with
    /// the rows' margin and SDK reserve.
    #[cfg(test)]
    pub const fn covers(&self) -> bool {
        self.bytes.is_multiple_of(4096) && self.bytes >= required(self.static_bound, 0) && required(self.native_bound, 0) <= self.native_room
    }
}

/// The native service's stacks (`runtime::roster::native_service`). Only the pre-service poll runs on them, each claimed
/// for one poll; the owners' gates and leaves stay on the game's stack (`native_bound`), so the leaves never wait for a
/// stack, and a poll that finds none free is skipped. The size is the smallest page multiple the rule allows for the poll's
/// path. rc.8 §4/§7: two stacks, from rc.7's four. Every rc.7 diag run reported `[NativeService] service stacks peak=1 of 4
/// skipped_polls=0` (S3, `nt`, `f9`, `rc8-chain-test`, the docs lane's GIF runs), and a poll with none free is skipped,
/// never waited for; the second covers a nested or concurrent poll none of them showed. The rc.8 pass on `9d6c7e02` (271
/// Yoga rows) reported `peak=1 of 2 skipped_polls=0` in every session. rc.8 R5 cut the poll's path to 145,504 B at "s";
/// at R6's "z" it is 177,200 B in the diag ELF (the CPU's `begin_prepare`; the diag stack paint adds 16 B to the poll's
/// entry), so 2 × 236 KiB: 472 KiB of `.bss`, from rc.7's 1.25 MiB.
pub const SERVICE_STACK: CallbackStack = CallbackStack {
    name: "native-service",
    bytes: 236 * KIB,
    count: 2,
    // Standalone 0.4.0 fb8811abf diagnostic ELF direct-call depth.
    static_bound: 178_272,
    native_room: 63_728,
    native_bound: 1_936,
    measured_in: "Eden final-surface-acc-d8679593-r2 ([HookStack] site=native_service min_free=63728)",
    on_stack: &["training_mod_native_service_pre"],
    entry: "training_mod_native_service_entry",
};

/// The free stack among `count` whose bit `i` in `held` marks stack `i` in use: the lowest free one.
pub const fn free_stack(held: u32, count: usize) -> Option<usize> {
    let free = (!held).trailing_zeros() as usize;
    if free < count { Some(free) } else { None }
}

/// The size of `nn::os::ThreadType` the static thread objects reserve (the SDK's 0x1c0, as the playbook's plugins use).
pub const THREAD_OBJECT_BYTES: usize = 0x1c0;

/// The core the game's MainThread runs on. Proposal (rc.8 "Add New…" hang, defence in depth): every GDB dump of a frozen
/// b showed it there (`rc6-qpf3` 2026-11-09, B's 2026-11-11 host-thread sample: `CPUCore_0` pegged), and the diag build
/// logs the core each plugin thread and the boot thread start on (`[ThreadCores]`).
pub const MAIN_CORE: u32 = 0;

/// The cores plugin threads may use: 1-3.
pub const PLUGIN_CORES: u64 = 0b1110;

/// Where a plugin thread runs, from the process's available core mask: `(ideal core, affinity mask)`, the cores 1-3 the
/// process may use minus the MainThread's, ideal the lowest of them. `None` (keep the SDK's default, the creator's
/// core) when none is left. A plugin thread there can't starve the MainThread, and the MainThread spinning can't starve
/// it (rc.6 and rc.8 freezes: a plugin thread "Runnable, never scheduled" on core 0 under a busy MainThread).
pub const fn plugin_core_mask(available: u64, main_core: u32) -> Option<(i32, u64)> {
    let mask = available & PLUGIN_CORES & !(1u64 << main_core);
    if mask == 0 { None } else { Some((mask.trailing_zeros() as i32, mask)) }
}

/// The smallest stack a row may have: the larger of its static bound and its measured high-water mark, plus a quarter, plus
/// the SDK reserve, rounded up to a page.
#[cfg(test)]
pub const fn required(static_bound: usize, measured: usize) -> usize {
    let need = if static_bound > measured { static_bound } else { measured };
    let total = need + need / 4 + SDK_RESERVE;
    total.div_ceil(4096) * 4096
}

/// Bytes used of a stack whose lowest `untouched` bytes still hold the paint.
pub const fn used(size: usize, untouched: usize) -> usize {
    size.saturating_sub(untouched)
}

/// Whether a measured high-water mark leaves less than the SDK reserve free (the diag build logs it as `low=true`).
pub const fn low(size: usize, used: usize) -> bool {
    size.saturating_sub(used) < SDK_RESERVE
}

/// The untouched depth of a painted stack, from its lowest word up (`words[0]` is the bottom).
#[cfg(test)]
pub fn untouched(words: &[u64]) -> usize {
    words.iter().take_while(|w| **w == PAINT).count() * 8
}
