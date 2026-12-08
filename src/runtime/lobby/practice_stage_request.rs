//! Feature-gated request API. Called by the verified StageManager update entry hook.
//! No global match selector, stage/resource pointer, task, or refcount writes.
//! UI integration is feature-gated; actual native mutation acceptance is pending.

use crate::engine::stages::practice_stage_request_policy as policy;
use policy::{ActivationRead, Commit, Resource, Scene, View};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use hos_lock::Mutex;
use crate::runtime::scene::{self, Session, PRACTICE};
use skyline::hooks::{getRegionAddress, Region};
use crate::engine::stages::lobby_stages::{native_stage, Selection};

include!("practice_stage_request_words.rs");

static VERIFIED: AtomicBool = AtomicBool::new(false);
static EPOCH: AtomicU64 = AtomicU64::new(1);
static STATE: Mutex<State> = Mutex::new(State::new());

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Queued,
    NativeOwned,
    Complete,
    Refused(&'static str),
    /// Native task/stage destruction remains native-owned after publication.
    Departed { published: bool },
    /// No rollback, timeout release, or subsequent request in this scene.
    Retained(&'static str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Status {
    pub id: u64,
    /// Resolved native ID, including the requested alternate form.
    pub stage: u32,
    /// Stable base catalog ID and requested form.
    pub selection: Selection,
    pub phase: Phase,
}

#[derive(Clone, Copy)]
struct Ticket { id: u64, selection: Selection, scene: Scene, original: usize }

struct State {
    next: u64,
    seen: Option<MenuContext>,
    queued: Option<Ticket>,
    live: Option<Commit>,
    custom_rule: Option<super::custom_stages::RuleReceipt>,
    settled: Option<Commit>,
    status: Option<Status>,
    last_activation: Option<ActivationRead>,
}
impl State {
    const fn new() -> Self {
        Self { next: 0, seen: None, queued: None, live: None, custom_rule: None, settled: None, status: None, last_activation: None }
    }
    fn phase(&mut self, phase: Phase) {
        if let Some(mut status) = self.status {
            if status.phase != phase {
                status.phase = phase;
                crate::engine::compat::logging::diagnostic(format_args!("[PracticeStageRequest] {status:?}"));
                self.status = Some(status);
                let message = match phase {
                    Phase::Complete => Some("Stage ready".to_owned()),
                    // rc.14: the custom stage's approved notice is already up.
                    Phase::Refused(why) if why == crate::runtime::lobby::custom_stages::NOTICE_POSTED => None,
                    Phase::Refused(why) => Some(format!("Stage unchanged: {why}")),
                    Phase::Retained(why) => Some(format!("Stage request stopped: {why}")),
                    _ => None,
                };
                if let Some(message) = message {
                    crate::runtime::lobby::training::ui::notifications::clear_notification("Practice Stage");
                    crate::runtime::lobby::training::ui::notifications::notification("Practice Stage".into(), message.into(), 180);
                }
            }
        }
    }
    fn retire(&mut self) {
        if let (Some(_), Some(MenuContext { scene, .. })) = (self.live, self.seen) {
            // Published but not completed: the departing scene's live stage is unknown.
            crate::runtime::lobby::training_stage_rotation::direct_uncertain(scene.mode, scene.melee);
        }
        if let (Some(lease),Some(last))=(self.live,self.last_activation) {
            crate::engine::compat::logging::diagnostic(format_args!(
                "[PracticeStageRequest] departed_last_activation lease={lease:?} last_observed={last:?}"));
        }
        if self.queued.is_some() || self.live.is_some() {
            self.phase(Phase::Departed { published: self.live.is_some() });
        }
        self.queued=None; self.live=None; self.custom_rule=None; self.settled=None; self.seen=None; self.last_activation=None;
    }
}

/// Exact scene/active identity seen when this menu opened. Never dereferenced by UI.
#[derive(Clone, Copy)]
pub struct MenuContext { scene: Scene, original: usize, origin: Session }

pub fn menu_context() -> Option<MenuContext> {
    if !VERIFIED.load(Ordering::Acquire) { return None; }
    let state = STATE.try_lock()?;
    let context = state.seen?;
    (context.scene.epoch == EPOCH.load(Ordering::Acquire) && PRACTICE.owns(context.origin)).then_some(context)
}

/// A UI request may only address the scene/active stage that opened that menu.
pub fn request_in(context: MenuContext, stage: impl Into<Selection>) -> Result<u64, &'static str> {
    queue(stage.into(), context)
}

fn queue(selection: Selection, context: MenuContext) -> Result<u64, &'static str> {
    if !VERIFIED.load(Ordering::Acquire) { return Err("native contract not verified"); }
    let stage = native_stage(selection)?;
    let mut state=STATE.try_lock().ok_or("request busy")?;
    if state.queued.is_some() || state.live.is_some() { return Err("request already owned"); }
    let MenuContext { scene, original, origin } = state.seen.ok_or("no current practice update")?;
    if scene.epoch != EPOCH.load(Ordering::Acquire) || origin != context.origin || !PRACTICE.owns(origin) {
        return Err("scene departed");
    }
    if !policy::current_request(context.scene, scene, context.original, original) {
        return Err("practice changed while menu was open");
    }
    state.next=state.next.checked_add(1).ok_or("request id exhausted")?;
    let id=state.next;
    state.queued=Some(Ticket { id, selection, scene, original });
    state.status=Some(Status { id, stage, selection, phase: Phase::Queued });
    crate::engine::compat::logging::diagnostic(format_args!("[PracticeStageRequest] queued id={id} selection={selection:?} stage={stage} scene={scene:?} original=0x{original:x}"));
    crate::runtime::lobby::training::ui::notifications::clear_notification("Practice Stage");
    crate::runtime::lobby::training::ui::notifications::notification("Practice Stage".into(), "Stage requested".into(), 180);
    Ok(id)
}

/// Invalidate plugin tickets, even when a departing allocation address is reused.
/// No native dereference or cleanup occurs here. StageManager owns accepted work.
pub(crate) fn depart() {
    EPOCH.fetch_add(1, Ordering::AcqRel);
    if let Some(mut state)=STATE.try_lock() { state.retire(); }
    // rc.14: once the scene has changed, the rule gets back what it held before a custom stage was loaded into it.
    crate::runtime::lobby::custom_stages::depart();
}

#[repr(C)]
#[derive(Default)]
struct MemoryInfo { address:u64,size:u64,kind:u32,attributes:u32,permission:u32,ipc:u32,device:u32,padding:u32 }
// Pinned QueryMemory ABI reused from mii_ordinary_native::span. Mapping is not
// lifetime: only the current native update's fresh owner chain authorizes access.
unsafe fn span(address:usize,size:usize,write:bool)->bool {
    let Some(end)=address.checked_add(size) else { return false };
    if address<0x10000 || size==0 { return false; }
    let mut info=MemoryInfo::default(); let result:u64;
    core::arch::asm!("svc 0x6",inout("x0") &mut info as *mut MemoryInfo as u64=>result,
        lateout("x1") _,in("x2") address as u64,clobber_abi("C"),options(nostack));
    let required=if write { 3 } else { 1 };
    result as u32==0 && info.permission & required==required && info.address<=address as u64
        && info.address.checked_add(info.size).is_some_and(|v| end as u64<=v)
}
// span() and the fresh StageManager callback qualify these required fields.
// Mapping checks remain local; they do not replace native lifetime authority.
#[inline]
unsafe fn rd<T:Copy>(at:usize)->T { crate::engine::seams::native_fields::read_unchecked(at,0) }
#[inline]
unsafe fn wr<T:Copy>(at:usize,value:T) { crate::engine::seams::native_fields::write_unchecked(at,0,value); }
fn check(ok:bool,why:&'static str)->Result<(),&'static str> { if ok {Ok(())} else {Err(why)} }
unsafe fn pointer(at:usize,size:usize)->Result<usize,&'static str> {
    check(span(at,8,false),"pointer slot unavailable")?;
    let p:usize=rd(at);
    check(p & 7==0 && span(p,size,false),"native object span unavailable")?;
    Ok(p)
}

unsafe fn item_ready(base:usize)->Result<bool,&'static str> {
    // Same bounded predicate as the accepted passive observer, with span checks.
    let manager=pointer(base+0x52c4070,0xa8)?;
    let a=pointer(manager+0xa0,8)?;
    let b=pointer(a,8)?;
    let input=pointer(b,8)?;
    let control=pointer(input,0x30)?;
    let counts=pointer(manager+0x58,0xaa8)?;
    let flags:u32=rd(control+0x2c);
    let dragoon:u64=rd(counts+0x348);
    let blocked=[0xa6,0xab,0xd8,0xb8,0xca,0x128,0x148,0x137,0x102,0x103,0x106,0x10d,0xfd,0xf2,0xe4,0xe1,0x153,0x154];
    Ok(u64::from((flags&7).count_ones()).min(dragoon)<=2 && flags&8==0
        && blocked.iter().all(|k| rd::<u64>(counts+k*8)==0))
}

unsafe fn read(scene:Scene)->Result<View,&'static str> {
    let base=getRegionAddress(Region::Text) as usize;
    check(pointer(base+0x532a9d8,8)?==scene.wrapper,"manager wrapper changed")?;
    check(pointer(scene.wrapper,0x260)?==scene.core && span(scene.core,0x260,true),"manager core changed/unwritable")?;
    let mode=crate::runtime::lobby::game_mode::current().ok_or("mode unavailable")?;
    check(mode.initialized && mode.mode==scene.mode && mode.melee==scene.melee,"scene changed")?;
    let owner=pointer(base+0x532a9d0,32)?;
    let task_owner=pointer(base+0x532f488,8)?;
    let task=pointer(task_owner,16)?;
    let mut resources=[None;4];
    for (i,slot) in resources.iter_mut().enumerate() {
        let p:usize=rd(owner+i*8);
        if p!=0 {
            check(p&7==0 && span(p,0x30,false),"resource span unavailable")?;
            *slot=Some(Resource { address:p,state:rd(p),kind:rd(p+0x20),hash:rd(p+0x28) });
        }
    }
    let core=scene.core;
    let active:i32=rd(core+0x17c);
    check((0..3).contains(&active),"invalid active slot")?;
    let slots:[usize;3]=std::array::from_fn(|i|rd(core+0x110+i*8));
    let object=slots[active as usize];
    check(object&7==0 && span(object,0xb8,false),"active descriptor unavailable")?;
    let descriptor=std::array::from_fn(|i|rd::<u8>(object+8+i));
    Ok(View { scene,resource_owner:owner,task_owner,task,task_state:rd(task),task_fiber:rd(task+8),
        disabled:rd(core+0x178),stop_mask:rd::<u32>(core+0x250)&rd::<u32>(core+0x254),
        state:rd(core+0xbc),active,incoming:rd(core+0xb0),outgoing:rd(core+0xb4),slots,resources,
        descriptor,waiting_ready:crate::runtime::lobby::training::lobby::active(),
        ui_busy:crate::runtime::lobby::training::lobby::native_ui_busy(),roster_busy:crate::runtime::roster::character_roster::busy(),
        item_ready:item_ready(base).unwrap_or(false) })
}

/// Native task finalization precedes state6. Read the constructed incoming
/// allocation only here; no new per-frame stage-object walk during loading.
unsafe fn activation_read(v:View,c:Commit)->Result<ActivationRead,&'static str> {
    check(c.incoming<3 && c.outgoing<3 && c.incoming!=c.outgoing,"invalid activation pair")?;
    let target=v.slots[c.incoming];
    check(target!=0 && target&7==0 && span(target,0xb8,false),"activation target span unavailable")?;
    let resource=v.resources[c.incoming].ok_or("activation target resource absent")?.address;
    check(resource&7==0 && span(resource,0x501,false),"activation target resource span unavailable")?;
    Ok(ActivationRead { native_ready:rd(v.scene.core+0xdc),ready_bits:rd(v.scene.core+0xe0),
        readiness_stop_mask:rd::<u32>(v.scene.core+0x250)&rd::<u32>(v.scene.core+0x254).wrapping_shl(1),
        target_kind:rd(target+8),target_hash:rd(target+16),target_flag_500:rd(resource+0x500),
        request_kind:rd(v.scene.core),request_hash:rd(v.scene.core+8) })
}

unsafe fn prepare_acknowledgment(v:View,c:Commit,last:&mut Option<ActivationRead>)->Result<Option<Commit>,&'static str> {
    let first=activation_read(v,c)?;
    if last.is_none() {
        crate::engine::compat::logging::diagnostic(format_args!(
            "[PracticeStageRequest] activation_first lease={c:?} readiness={first:?} task=({},0x{:x}) slots={:?} resources={:?}",
            v.task_state,v.task_fiber,v.slots,v.resources));
    }
    *last=Some(first);
    let result=policy::acknowledge(v,c,first)?;
    if result.is_some() {
        // All authority and target reads must still agree immediately before the
        // only new native write. No cached receiver or scene event is invoked.
        let current=read(c.scene)?;
        check(current==v && activation_read(current,c)?==first,"activation changed during preparation")?;
        check(EPOCH.load(Ordering::Acquire)==c.scene.epoch,"activation scene departed")?;
    }
    Ok(result)
}

unsafe fn prepare(ticket:Ticket,settled:Option<Commit>,origin:Session)->Result<(Commit,[u8;0xb0],Option<super::custom_stages::RuleReceipt>),&'static str> {
    let first=read(ticket.scene)?;
    check(policy::current_request(ticket.scene,first.scene,ticket.original,first.slots[first.active as usize]),
        "active stage changed after request")?;
    let base=getRegionAddress(Region::Text) as usize;
    // Resolve again at admission: alternate IDs and hashes are one native row.
    // The full selection stays in the ticket, never reconstructed by arithmetic.
    let stage=native_stage(ticket.selection)?;
    let hash_at=base+0x454a7e8+stage as usize*72+24;
    check(span(hash_at,8,false),"stage catalog span unavailable")?;
    let hash=rd::<u64>(hash_at)&0xffffffffff;
    let mut plan=policy::plan_selection(first,settled,ticket.selection,hash)?;
    // This is our uncommitted descriptor, not a shared rule or live stage.
    // Native setter178a9c0 and stage-change14a5314 carry hazards at +0x10.
    // Use the current waiting setting even if it changed since stage entry.
    let mode=crate::runtime::lobby::game_mode::current().ok_or("mode unavailable")?;
    if let Some(hazards)=crate::runtime::compat::hazard_manager::waiting_hazards(mode) {
        plan.1[0x10]=hazards;
    }
    // All fallible reads/checks precede publication, under the current update.
    check(read(ticket.scene)?==first,"native admission changed during preparation")?;
    check(EPOCH.load(Ordering::Acquire)==ticket.scene.epoch && scene::receipt()==Some(origin),"scene epoch changed")?;
    // rc.14: a custom stage goes into the rule first (the game's loader), and the descriptor carries the byte the setter
    // copies for stage 325. The last fallible step: nothing is written unless every guard holds; otherwise the stage on
    // screen stays and the approved notice says which custom stage was not loaded.
    let same = || scene::receipt() == Some(origin) && EPOCH.load(Ordering::Acquire) == ticket.scene.epoch
        && read(ticket.scene) == Ok(first);
    let mut rule = None;
    if let Some(id)=crate::engine::stages::custom_stages::decode(ticket.selection.stage) {
        match crate::runtime::lobby::custom_stages::load(id, Some(origin), &same) {
            Ok(loan) => { plan.1[0x98]=loan.byte; rule=Some(loan); }
            Err(why) => {
                if same() { crate::runtime::lobby::custom_stages::refused(id,why); }
                return Err(crate::runtime::lobby::custom_stages::NOTICE_POSTED);
            }
        }
    }
    check(same(), "native stage changed during prepare")?;
    Ok((plan.0,plan.1,rule))
}

unsafe fn publish(c:Commit,descriptor:[u8;0xb0]) {
    // Native 14a544c..5508, using the native full descriptor copy contract.
    // The current update owns core lifetime. No cached pointer is dereferenced
    // without prepare() rederiving the exact singleton/current callback chain.
    for (i,b) in descriptor.iter().copied().enumerate() { wr(c.scene.core+i,b); }
    wr(c.scene.core+0xc8,0x0100u16);
    wr(c.scene.core+0xb0,c.incoming as u32);
    wr(c.scene.core+0xb4,c.outgoing as u32);
    wr(c.scene.core+0xc4,0u32);
    wr(c.scene.core+0xf0,0u8);
    wr(c.scene.core+0xb8,0u8);
    // Publish request state last. Native update owns preload/construction;
    // state6 needs the separately qualified ready acknowledgment below.
    std::sync::atomic::compiler_fence(Ordering::Release);
    wr(c.scene.core+0xbc,1u32);
}

/// Same native entry callback as the passive observer; no competing hook.
pub(crate) unsafe fn update(wrapper:usize,core:usize,mode:u32,melee:u8,active_object:usize) {
    if !VERIFIED.load(Ordering::Acquire) { return; }
    // rc.14: the custom stages' list snapshot and read through the game's save object, in scope (this update runs in
    // Training and the waiting-room practice only).
    let Some(origin)=scene::receipt() else { return };
    let scene=Scene { epoch:EPOCH.load(Ordering::Acquire),wrapper,core,mode,melee };
    let manager_live = || {
        let base = getRegionAddress(Region::Text) as usize;
        EPOCH.load(Ordering::Acquire) == scene.epoch && scene::receipt() == Some(origin)
            && super::game_mode::current().is_some_and(|m| m.initialized && m.mode == mode && m.melee == melee)
            && pointer(base + 0x532a9d8, 8) == Ok(wrapper) && pointer(wrapper, 0x260) == Ok(core)
    };
    crate::runtime::lobby::custom_stages::service(origin, core,
        mode == crate::engine::stages::training_stage_rotation_policy::TRAINING_MODE, &manager_live);
    if !manager_live() { return; }
    super::custom_stages::observe_active(origin, active_object, &|| manager_live() && {
        let slot = rd::<u32>(core + 0x17c);
        slot < 3 && rd::<usize>(core + 0x110 + slot as usize * 8) == active_object
    });
    let Some(mut state)=STATE.try_lock() else { return };
    if state.seen.is_some_and(|old|old.scene!=scene || old.origin!=origin) { state.retire(); }
    state.seen=Some(MenuContext { scene, original: active_object, origin });
    if let Some(c)=state.live {
        if matches!(state.status.map(|s|s.phase),Some(Phase::Retained(_))) { return; }
        match read(scene) {
            Ok(v) if policy::complete(v,c) => {
                crate::engine::compat::logging::diagnostic(format_args!(
                    "[PracticeStageRequest] native_complete lease={c:?} state={} active={} pair=({},{}) task=({},0x{:x}) slots={:?} resources={:?}",
                    v.state,v.active,v.incoming,v.outgoing,v.task_state,v.task_fiber,v.slots,v.resources));
                state.live=None; state.settled=Some(c); state.phase(Phase::Complete);
                crate::runtime::lobby::training_stage_rotation::direct_completed(scene.mode, scene.melee, c.target, c.hash);
            }
            Ok(v) if !policy::same_owner(v,c) => state.phase(Phase::Retained("native owner changed")),
            Ok(v) if v.resources[3].is_some() => state.phase(Phase::Retained("native match preload owns cache")),
            Err(why) => state.phase(Phase::Retained(why)),
            Ok(v) if v.state==6 => match prepare_acknowledgment(v,c,&mut state.last_activation) {
                Ok(Some(acknowledged)) => {
                    if state.custom_rule.is_some_and(|rule| !rule.current()) { return; }
                    if scene::receipt()!=Some(origin) { return; }
                    // Preserve both allocation identities before acknowledging.
                    // Native 14a56b4 / 24b9aac write only state7; dc/e0, stage,
                    // observer, task, resource and global rule ownership stay native.
                    state.live=Some(acknowledged);
                    std::sync::atomic::compiler_fence(Ordering::Release);
                    wr(scene.core+0xbc,7u32);
                    // Native now owns replacement of the outgoing terrain. Its trace cannot follow it.
                    crate::runtime::features::target_trace::session_clear();
                    crate::engine::compat::logging::diagnostic(format_args!(
                        "[PracticeStageRequest] native_ready_ack lease={acknowledged:?} state=6->7"));
                }
                Ok(None) => {}, // Native outgoing readiness has not acknowledged yet.
                Err(why) => state.phase(Phase::Retained(why)),
            },
            Ok(v) if v.state==0 => state.phase(Phase::Retained("native completion does not match acknowledged lease")),
            _ => {}
        }
        return;
    }
    let Some(ticket)=state.queued.take() else { return };
    if !policy::current_request(ticket.scene,scene,ticket.original,active_object)
        || state.status.map(|s|s.id)!=Some(ticket.id) {
        state.phase(Phase::Refused("stale request")); return;
    }
    // rc.14: a custom stage waits, queued, for the game's read of it (`custom_stages::service`).
    if let Some(id)=crate::engine::stages::custom_stages::decode(ticket.selection.stage) {
        use crate::runtime::lobby::custom_stages::{self as custom, Readiness};
        custom::pick(id);
        match custom::readiness(id) {
            Readiness::Waiting => { state.queued=Some(ticket); return; }
            Readiness::Failed => {
                custom::pick(0);
                custom::refused(id,"the game's read of it did not finish");
                state.phase(Phase::Refused(custom::NOTICE_POSTED));
                return;
            }
            Readiness::Ready => custom::pick(0),
        }
    }
    match prepare(ticket,state.settled,origin) {
        Ok((commit,descriptor,rule)) => {
            if rule.is_some_and(|loan| !loan.current()) { return; }
            if scene::receipt()!=Some(origin) { return; }
            // Keep local ownership before the first write; no fallible operation
            // or native call occurs between first write and state publication.
            state.live=Some(commit); state.custom_rule=rule; state.settled=None; state.last_activation=None;
            publish(commit,descriptor);
            crate::engine::compat::logging::diagnostic(format_args!("[PracticeStageRequest] published lease={commit:?}"));
            state.phase(Phase::NativeOwned);
        }
        Err(why) => state.phase(Phase::Refused(why)),
    }
}

/// Seam rows (`native_seams::rows_a5`) for NATIVE_WORDS; windows over 64 bytes are consecutive rows.
/// The `practice_stage_request` group is authoritative (SEAMS-ALL): the rows decide; NATIVE_WORDS are the
/// shadow compare.
const SEAMS: &[&str] = &["stage_request.native_14a53cc", "stage_request.native_14a5428",
    "stage_request.native_14a5428+0x40", "stage_request.native_14a5428+0x80", "stage_request.native_14a5428+0xc0",
    "stage_request.native_2602b1c", "stage_request.native_26074e0", "stage_request.native_260765c",
    "stage_request.native_260765c+0x40", "stage_request.native_2607930", "stage_request.native_2607ad8",
    "stage_request.native_2602f20", "stage_request.native_2605ee4", "stage_request.native_2605ee4+0x40",
    "stage_request.ack_14a5690", "stage_request.ack_24b9a90", "stage_request.native_2608794",
    "stage_request.native_2608794+0x40", "stage_request.native_26076a8", "stage_request.native_26078ac",
    "stage_request.native_26078ac+0x40", "stage_request.native_26078ac+0x80", "stage_request.native_26086cc"];

pub(crate) fn init(base:usize) {
    let verified=crate::runtime::seams::seam_install::gate("practice_stage_request",SEAMS,
        NATIVE_WORDS.iter().all(|(offset,words)|unsafe {
        span(base+offset,words.len()*4,false)
            && std::slice::from_raw_parts((base+offset) as *const u32,words.len())==*words
    }));
    VERIFIED.store(verified,Ordering::Release);
    crate::engine::compat::logging::diagnostic(format_args!("[PracticeStageRequest] verified={verified} request_driven=true ui_wired=true"));
}
