//! Default-off ordinary CPU1 cycle adapter. Original index0 and retained destination1 are distinct.
//! INSTALL submission and phase-time publication are distinct commits.
use super::*;
use std::sync::Arc;
use crate::engine::mii::ordinary_player::{cpu_receipt,expiry_notice,persists_selection,Requester};
use hos_lock::Mutex as OwnerMutex;
use std::convert::TryInto;
use crate::engine::mii::{
    inventory::{MiiClass,Snapshot as Catalog}, lifetime::Configuration,
    ordinary_player::{Gate,Phase,SameClass,Ticket},
    ordinary_cpu::{Destination,NonRankDiff,RecaptureFlags,Request,Target,TargetKind,
        non_rank_descriptor_diff,recapture_observation_seen,write_recapture_diagnostic,
        RECAPTURE_DIAGNOSTIC_BYTES},
    selection::Action,
    identity::Identity as TxnIdentity,
    transition::{Outcome,ReadyReceipt,Refusal},
};
use crate::engine::mii_root::mii_menu::Context as MenuContext;
use crate::engine::swap::mii_cycle::{self,Identity,Live};
use crate::engine::swap::source_load::{Blocker,Waiting};
use crate::engine::swap::body_bank::memory::{ReloadRoom, ReloadWait};
#[path="mii_ordinary_cpu_native.rs"] mod native;
use super::mii_ordinary_player::native::{self as provenance,Scalars};

static ENABLED:AtomicBool=AtomicBool::new(false);
const MEMORY_REFUSAL:&str="fighter does not fit in memory";
// Const kernel lock: the first native callback must not allocate a pthread
// mutex. Keep exclusion for all callers; no game-thread-only assumption.
static STATE:OwnerMutex<State>=OwnerMutex::new(State {
    owner:None,track:None,catalog:None,capture:false,capture_at:(0,0),menu_valid:false,request:None,next:1,
    reservation:crate::engine::mii::ordinary_cpu::Reservation::empty(),departed:false,replay_result:None,generic:None,restore:None,
    recapture_log:None,waiting:Waiting::new(),
    bank:None,
    mii_exit:None,demand:None,reload_wait:ReloadWait::NEW,
});
struct Owner {
    origin:native::Snapshot,
    expected:native::Snapshot,
    origin_saved:Option<Configuration>,
    live:Destination,
}
#[derive(Clone)]
struct Track {
    ticket:Ticket, gate:Gate, token:InstallToken, installing:bool, retained_o:bool,
    /// WP5b: set once when a committed track can no longer be adopted and waits for exact
    /// destruction (`transition::Recovery::AwaitDestruction`); the reason names the outcome.
    recovering:Option<&'static str>,
    data:Arc<Prepared>,
}
/// WP5b: a newly noted recovery, traced by the caller after the STATE lock is dropped.
#[derive(Clone,Copy)]
struct RecoveringNote {ticket:Ticket,reason:&'static str,loader:Option<u8>,published:bool}
impl std::ops::Deref for Track {
    type Target=Prepared;
    fn deref(&self)->&Prepared {&self.data}
}
struct Prepared {
    before:native::Snapshot, origin_scalars:Scalars,
    hat_change:bool,
    origin_index:u16,origin_record:Option<[u8;104]>,
    descriptor:[u8;0x70], publish:Option<Configuration>, destination:Destination, same_class:Option<SameClass>, replay:Option<crate::engine::mii::replay::Selection>,
    /// Physical same-entry bank build (the target at its own cell, `ReloadTarget`); see the
    /// Player adapter.
    bank:bool,
    /// Who asked: the CPU Character receipt and the persisted choice follow it (`cpu_receipt`).
    requester:Requester,
    partner_preference:Option<bool>,
}
impl Prepared {
    /// The cell native activates at Ready and the logical target this transaction settles on.
    fn reload_target(&self)->crate::engine::swap::body_bank::ReloadTarget {
        crate::engine::swap::body_bank::ReloadTarget::of(&self.descriptor,self.bank)
    }
}
/// Same-entry bank member switch: no phase-6 publication and no new physical
/// receipt. `before` stays the owner's expected snapshot; logical is this token's
/// requested member and `retained` the same_owned record mode used at preflight.
#[derive(Clone,Copy)]
struct BankTrack {
    ticket:Ticket, token:InstallToken, before:native::Snapshot, logical:u32,
    destination:Destination, retained:bool, replay:Option<crate::engine::mii::replay::Selection>,
    /// A Mii one-member group switch (MII-GROUPS-DESIGN §5): the exact configuration
    /// published onto the destination record before the switch and proven at
    /// settlement; `descriptor` is the request's staged exact-Mii bytes naming its
    /// identity; the origin index/record are the retained-origin proof's inputs.
    publish:Option<Configuration>, descriptor:[u8;0x70], hat_change:bool,
    origin_index:u16, origin_record:Option<[u8;104]>,
    /// MII-PHASEB: what `bank_publish` wrote (configuration, pre-publish record, `E+0x1a8`
    /// and scalars), recorded with the write; `bank_refused` puts it back (see the Player).
    published:Option<(Configuration,native::BankPublished)>,
    /// rc.6 warm exit: this switch leaves the live Mii group for the window it displaced (`MiiExit`).
    exit:bool,
    /// Who asked: the CPU Character receipt and the persisted choice follow it (`cpu_receipt`).
    requester:Requester,
    partner_preference:Option<bool>,
}
/// rc.6 warm exit (operator decision 2026-11-08): a settled Mii group switch's publication, kept while the
/// owner's receipt is the one that switch adopted, so the exit to the window it displaced can put it back
/// (`native::exit_settled`).
#[derive(Clone,Copy)]
struct MiiExit {mii:BankTrack,configuration:Configuration,published:native::BankPublished,adopted:native::Snapshot}
/// Read-only receipt for an ordinary load kept on the generic roster path.
struct Generic {
    token:InstallToken,before:native::Snapshot,expected:native::Snapshot,live:Destination,
    descriptor:[u8;0x70],
}
struct State {
    reload_wait:ReloadWait,
    owner:Option<Owner>,track:Option<Track>,catalog:Option<Arc<Catalog>>,
    capture:bool,capture_at:(u64,u64),menu_valid:bool,request:Option<Request>,next:u64,
    reservation:crate::engine::mii::ordinary_cpu::Reservation,departed:bool,
    replay_result:Option<crate::engine::mii::replay::SelectionReceipt>,
    generic:Option<Generic>,
    restore:Option<WaitingValue>,
    /// Last printed non-rank recapture tuple. Not read on an accepted capture.
    recapture_log:Option<(u64,NonRankDiff,RecaptureFlags)>,
    /// FAIL 2: the queued request's last noted blocker; one line per change, not per callback.
    waiting:Waiting<Request>,
    bank:Option<BankTrack>,
    mii_exit:Option<MiiExit>,
    /// rc.14 cycle fix: the request that waits for its own `body_bank::demand` group.
    demand:Option<Request>,
}
impl State {
    /// An owned phase-6 transaction or bank member switch holds this adapter.
    fn busy(&self)->bool {
        if self.bank.is_some() {return true;}
        self.track.is_some()
    }
    /// A Mii group's record publication may run (`mii_publish::publication_idle`).
    fn publication_idle(&self)->bool {
        crate::engine::swap::body_bank::mii_publish::publication_idle(self.busy(),self.request.is_some(),
            self.request.is_some() && self.demand==self.request)
    }
}
fn base()->usize { BASE.load(Ordering::Acquire) }
fn epoch()->u64 { mii_saved_alpha::current_generation(1) }
fn note(reason:impl std::fmt::Display) { trace!("[MiiOrdinaryCpu] {reason}"); }

/// rc.6 item 3 (Mii groups built in the background): no transaction holds this adapter, so a background Mii setup's
/// record change (`adopt_background_record`) is the only change between its snapshots and native.
pub(super) fn background_idle()->bool {
    let s=STATE.lock();
    !s.busy() && s.generic.is_none()
}

/// rc.6 item 3: the bank's background Mii setup changed selector record `index` from `before` to `after` (the pair
/// `0x3759500` publishes) while this adapter was idle. Every stored snapshot takes it (`Snapshot::adopt_record`), as a
/// switch-time build's settle adopts the owner's new snapshot. Returns how many record copies changed.
pub(super) fn adopt_background_record(index:u16,before:&[u8;crate::engine::mii::native_values::RECORD_LEN],
    after:&[u8;crate::engine::mii::native_values::RECORD_LEN])->usize {
    let mut s=STATE.lock();
    let mut changed=0;
    if let Some(o)=s.owner.as_mut() {
        changed+=o.origin.adopt_record(index,before,after)+o.expected.adopt_record(index,before,after);
    }
    if let Some(x)=s.mii_exit.as_mut() {
        changed+=x.adopted.adopt_record(index,before,after)+x.mii.before.adopt_record(index,before,after);
    }
    changed
}
/// lobby-preload A: the CPU's visible exact Mii for extra-capacity creation. Only the authority
/// this adapter committed for the CPU owner (1 Training, 4 waiting), rederived now under G with
/// the CPU's original row kind, proves it. Reads only.
pub(super) unsafe fn visible_exact(current:*const u8,kind:u32)->Result<provenance::VisibleMii,&'static str> {
    let original=original_kind(Role::Cpu).ok_or("CPU original absent")?;
    let now=native::snapshot(current as usize,epoch(),original)?;
    let authority=now.authority();
    provenance::check(provenance::visible_committed(authority,original,kind),
        "CPU visible Mii is not its committed exact authority")?;
    Ok(provenance::VisibleMii {authority,descriptor:now.descriptor,record:now.record})
}

/// The CPU cycle's Mii admission (`cycle_members::cpu_admission`) from the owner's state: qualified as `intercept`'s
/// `ordinary_cycle` is (not departed, menu valid, no capture, a catalog, this epoch), and the captured saved original
/// is slot 0. The menu shows it (`publish_admission`) and every CPU walker walks it (P-CYCLE).
fn cycle_admission(s:&State)->crate::engine::swap::cycle_members::MiiAdmission {
    let (Some(o),Some(catalog))=(s.owner.as_ref(),s.catalog.as_ref()) else {return crate::engine::swap::cycle_members::NO_MII;};
    let qualified=!s.departed && s.menu_valid && !s.capture && o.origin.binding.epoch==epoch();
    crate::engine::swap::cycle_members::cpu_admission(qualified,catalog,o.origin_saved.map(|c|c.canonical()))
}
static ADMISSION:core::sync::atomic::AtomicU8=core::sync::atomic::AtomicU8::new(0);
fn publish_admission(admitted:crate::engine::swap::cycle_members::MiiAdmission) {
    ADMISSION.store(admitted.iter().enumerate().fold(0u8,|acc,(i,on)|acc|(u8::from(*on)<<i)),Ordering::Release);
}
pub(super) fn published_admission()->crate::engine::swap::cycle_members::MiiAdmission {
    let bits=ADMISSION.load(Ordering::Acquire);
    [bits&1!=0,bits&2!=0,bits&4!=0]
}

pub(super) fn preload_pending()->bool {
    let s=STATE.lock(); s.capture || s.request.is_some() || s.busy()
}
/// `preload_pending`'s clause, named for the diag lines (inbox 06:16Z).
pub(super) fn preload_pending_reason()->Option<&'static str> {
    let s=STATE.lock();
    if s.capture {return Some("cpu Mii owner capture");}
    if s.request.is_some() {return Some("cpu Mii owner request");}
    if s.busy() {return Some("cpu Mii owner busy");}
    None
}
/// Primary 2026-11-09 07:34Z: a press (not the partner refresh) this owner keeps while INSTALL is the only `begin`
/// blocker left (`character_roster::foreground`) and, with `resolve`, its target as `begin` resolves it before the
/// qualification: a restore's or a replay's value, a direct pick's step (`mii_cycle::direct`), a menu choice's
/// configuration (a saved Mii as `installable` installs it), a cycle press's next target as the preloader plans it
/// (`mixed_targets`, as `preload_targets`). `Some(None)`: unresolved.
pub(super) unsafe fn foreground(resolve:bool)->Option<Option<crate::runtime::roster::cycle_preload::Target>> {
    use crate::runtime::roster::cycle_preload::Target as Planned;
    let request=STATE.lock().request.filter(|r|!r.refresh_partners())?;
    if blocker(false,request.owner()).is_some() {return None;}
    // `begin` serves a press only with its owner and catalog captured and the CPU not departed (`service`); otherwise
    // it waits for those, not INSTALL.
    let (original,origin_kind,origin_saved,live,catalog,restore,cursor)={
        let s=STATE.lock();
        let (Some(o),Some(catalog),false)=(s.owner.as_ref(),s.catalog.as_ref(),s.departed) else {return None;};
        let live=cycle_live(o.live,o.origin_saved,o.origin.original_kind,logical_kind(&o.expected));
        (o.origin_saved.map_or(Identity::Fighter(o.origin.original_kind),|c|Identity::Saved(c.canonical())),
            o.origin.original_kind,o.origin_saved,live,Arc::clone(catalog),s.restore,o.live.cursor)
    };
    if !resolve {return Some(None);}
    let mii=|c:Configuration|Planned {kind:c.canonical().class as u32,
        configuration:Some(crate::engine::mii_install::installable(c,&catalog.configs))};
    if let Some(value)=restore {
        return Some(Some(value.configuration.map_or(Planned::fighter(value.fighter.kind()),mii)));
    }
    if let Some(replay)=request.replay() {
        return Some(Some(replay.target.configuration().map_or(Planned::fighter(replay.target.kind()),mii)));
    }
    let menu=setting(&MENU);
    let step=if let Some(kind)=request.direct_kind() {
        mii_cycle::direct(kind,&catalog,&menu::mii_preferences(),crate::engine::mii::selection::Role::Cpu,original)
    } else if let Some(choice)=request.choice() {
        Some(mii_cycle::Step {target:mii_cycle::Target::Saved(choice),cursor})
    } else {
        return Some(crate::runtime::roster::cycle_preload::mixed_targets(&menu,1,original,live,&catalog,origin_saved)[0]);
    };
    Some(step.and_then(|step|match step.target {
        mii_cycle::Target::Original=>Some(Planned {kind:origin_kind,configuration:origin_saved}),
        mii_cycle::Target::Saved(choice)=>catalog.configuration(choice).map(mii),
        mii_cycle::Target::Fighter(kind)=>Some(Planned::fighter(kind)),
    }))
}
pub(super) fn preload_targets(menu:&TrainingModpackMenu)->Option<[Option<crate::runtime::roster::cycle_preload::Target>;crate::runtime::roster::cycle_preload::MAX_TARGETS]> {
    let (original,live,catalog,saved)={
        let s=STATE.lock();
        if s.departed || !s.menu_valid || s.capture || s.busy() || s.request.is_some() {return None;}
        let o=s.owner.as_ref()?;
        if o.origin.binding.epoch!=epoch() {return None;}
        let live=cycle_live(o.live,o.origin_saved,o.origin.original_kind,unsafe {logical_kind(&o.expected)});
        (o.origin_saved.map_or(Identity::Fighter(o.origin.original_kind),|c|Identity::Saved(c.canonical())),
            live,Arc::clone(s.catalog.as_ref()?),o.origin_saved)
    };
    Some(crate::runtime::roster::cycle_preload::mixed_targets(menu,1,original,live,&catalog,saved))
}
/// Menu recapture already refused the descriptor. Log the locked snapshots once
/// per owner epoch and observed tuple. Does not accept bytes or change slots.
fn note_non_rank_recapture(expected:&native::Snapshot, now:&native::Snapshot) {
    let diff=non_rank_descriptor_diff(&expected.descriptor,&now.descriptor);
    if diff.count==0 {return;}
    let flags=RecaptureFlags {
        index_eq:expected.index==now.index,
        scalars_eq:expected.scalars==now.scalars,
        selector_record_eq:expected.record==now.record,
        current_record_eq:expected.current_record==now.current_record,
        captured_index:expected.index,
        live_index:now.index,
    };
    let epoch=expected.binding.epoch;
    if recapture_observation_seen(STATE.lock().recapture_log,epoch,diff,flags) {return;}
    let mut buf=[0u8;RECAPTURE_DIAGNOSTIC_BYTES];
    let Some(n)=write_recapture_diagnostic(&mut buf,&diff,&flags) else {return;};
    let Ok(line)=core::str::from_utf8(&buf[..n]) else {return;};
    let print={
        let mut s=STATE.lock();
        if recapture_observation_seen(s.recapture_log,epoch,diff,flags) {false}
        else {s.recapture_log=Some((epoch,diff,flags));true}
    };
    if print {note(line);}
}

/// One line per refused preflight, naming which part of the owner snapshot moved
/// after the idle behavior refresh. Read-only; grants nothing.
fn note_preflight_mismatch(expected:&native::Snapshot, now:&native::Snapshot) {
    let diff=non_rank_descriptor_diff(&expected.descriptor,&now.descriptor);
    let pairs=&diff.pairs[..usize::from(diff.count.min(8))];
    let controller=|d:&[u8;0x70]| i32::from_le_bytes(d[0x10..0x14].try_into().unwrap());
    trace!("[MiiOrdinaryCpu] preflight current configuration changed: descriptor n={} {:02x?} rank={}>{} row_control={:02x?}>{:02x?} index_eq={} scalars_eq={} record_eq={} current_record_eq={} owner_eq={} binding_eq={} controller={}>{}",
        diff.count,pairs,expected.descriptor[0x37],now.descriptor[0x37],expected.control,now.control,
        expected.index==now.index,expected.scalars==now.scalars,expected.record==now.record,
        expected.current_record==now.current_record,
        expected.owners[expected.binding.owner as usize]==now.owners[now.binding.owner as usize],
        expected.binding==now.binding,controller(&expected.descriptor),controller(&now.descriptor));
}

// Called only after the existing ordinary gate's fingerprint/install succeeds.
pub(super) fn init() {
    ENABLED.store(true,Ordering::Release);
    note("enabled: CPU1 ordinary index0/native selector1 cycle alpha; ordered targets and same-class menu reload");
}
pub(super) fn enabled()->bool {ENABLED.load(Ordering::Acquire)}
pub(super) fn writers_reserved(role:usize,record:u16)->bool {
    let s=STATE.lock();
    let physical=s.owner.as_ref().map_or(1,|o|o.origin.binding.owner as usize);
    s.reservation.held() && (role==1 || role==physical || record==physical as u16)
}
pub(super) fn catalog_ready(catalog:Arc<Catalog>,generation:u64,opening:u64)->bool {
    if !ENABLED.load(Ordering::Acquire) {return false;}
    let mut s=STATE.lock();
    if epoch()!=generation || mii_saved_alpha::menu_epoch()!=opening {return false;}
    let complete=catalog.is_complete();
    s.catalog=Some(catalog);s.menu_valid=false;s.capture=complete && !s.busy();
    s.capture_at=(generation,opening);
    s.capture
}
pub(super) fn library_catalog() -> Result<Option<Arc<Catalog>>, ()> {
    let s = STATE.try_lock().ok_or(())?;
    Ok(s.catalog.as_ref().map(Arc::clone))
}
pub(super) fn publish_library(expected: &Arc<Catalog>, prepared: &Arc<Catalog>) -> Result<bool, ()> {
    let mut s = STATE.try_lock().ok_or(())?;
    if !s.catalog.as_ref().is_some_and(|catalog| Arc::ptr_eq(catalog, expected)) { return Ok(false); }
    s.catalog = Some(Arc::clone(prepared));
    Ok(true)
}
pub(super) unsafe fn menu_capture_pending(entry:*const u8)->bool {
    let s=STATE.lock();
    s.capture && (s.owner.as_ref().is_some_and(|o|o.origin.binding.entry==entry as usize)
        || original_kind(Role::Cpu)==Some(read::<u32>(entry,0x18)))
}
pub(super) fn helper_origin_captured()->bool {
    let s=STATE.lock();
    !s.departed && !s.capture && !s.busy()
        && s.owner.as_ref().is_some_and(|o|o.origin.binding.epoch==epoch())
}
pub(super) fn helper_origin_hats()->Option<[u16;2]> {
    let s=STATE.lock();
    s.owner.as_ref().filter(|o|!s.departed && o.origin.binding.epoch==epoch())
        .and_then(|o|o.origin.helper_hats())
}
pub(super) fn menu_qualified()->bool {
    let s=STATE.lock();
    !s.departed && s.menu_valid && !s.capture && !s.busy() && s.request.is_none()
        && s.owner.as_ref().is_some_and(|o|o.origin.binding.epoch==epoch())
}
/// Only the ordinary adapter supplies active CPU canonical identity to the existing menu.
pub(super) fn cpu_context()->Option<(MiiClass,crate::engine::mii::inventory::Canonical)> {
    let s=STATE.lock();
    if s.departed || !s.menu_valid || s.capture || s.busy() || s.request.is_some() {return None;}
    s.owner.as_ref().filter(|o|o.origin.binding.epoch==epoch())
        .and_then(|o|o.live.target.publish(o.origin_saved)).map(|c|(c.canonical().class,c.canonical()))
}
/// Captured saved-Mii original for menu numbered-cycle exposure.
/// The live class is not an original. None leaves the menu unresolved.
pub(super) fn cpu_original_canonical()->Option<crate::engine::mii::inventory::Canonical> {
    let s=STATE.lock();
    if s.departed || !s.menu_valid || s.capture || s.busy() || s.request.is_some() {return None;}
    s.owner.as_ref().filter(|o|o.origin.binding.epoch==epoch())
        .and_then(|o|o.origin_saved).map(|configuration|configuration.canonical())
}
pub(super) fn replay_catalog()->Option<Arc<Catalog>> {
    let s=STATE.lock();
    (!s.departed && s.menu_valid && !s.capture && !s.busy() && s.request.is_none()
        && s.owner.as_ref().is_some_and(|o|o.origin.binding.epoch==epoch()))
        .then(||s.catalog.as_ref().filter(|c|c.is_complete()).map(Arc::clone)).flatten()
}
/// Settled loaded CPU configuration. This is the live original, saved or
/// discovered body, and only when its class is the loaded descriptor kind.
/// A replay receipt that has not become that body is not returned.
pub(super) fn current_configuration()->Option<Configuration> {
    let s=STATE.lock();
    if s.departed || !s.menu_valid || s.capture || s.busy() || s.request.is_some() {return None;}
    let owner=s.owner.as_ref().filter(|o|
        o.origin.binding.epoch==epoch() && o.origin.layout.logical(o.origin.binding.owner)==Some(1))?;
    let configuration=owner.live.target.publish(owner.origin_saved)?;
    (configuration.canonical().class as u32==descriptor_kind(&owner.expected.descriptor))
        .then_some(configuration)
}
pub(super) fn replay_current()->Option<Configuration> {
    let s=STATE.lock();
    s.owner.as_ref().filter(|o|!s.departed && !s.busy() && s.request.is_none()
        && o.origin.binding.epoch==epoch()).and_then(|o|o.live.target.publish(o.origin_saved))
}
pub(super) fn replay_ready(selection:crate::engine::mii::replay::Selection,kind:u32)->bool {
    let s=STATE.lock();
    // #54, reading B (primary 2026-11-08 23:03Z): the CPU holds what the install wrote (`mii_install::installable`), so
    // the selection's target is compared, exactly, as Switch installs it.
    let target=s.catalog.as_ref().filter(|c|c.is_complete())
        .map_or(selection.target,|c|crate::engine::mii_install::installed_target(selection.target,&c.configs));
    s.replay_result.and_then(|receipt|receipt.for_selection(selection,epoch(),super::mii_replay::revision(selection.source)))==Some(Ok(()))
        && !s.departed && !s.busy() && s.request.is_none()
        && s.owner.as_ref().is_some_and(|o|o.origin.binding.epoch==epoch()
            && target.ready(kind,o.live.target.publish(o.origin_saved)))
}
pub(super) fn replay_refusal(selection:crate::engine::mii::replay::Selection)->Option<&'static str> {
    STATE.lock().replay_result
        .and_then(|receipt|receipt.for_selection(selection,epoch(),super::mii_replay::revision(selection.source)))
        .and_then(Result::err)
}
/// The clip editor's fighter switch (`roster_requests::note_drop`): this owner gave a request up after admission.
/// `direct` is the request's own fighter; a cycle or a refresh marks nothing.
#[inline(never)]
fn request_dropped(direct:Option<u32>) {
    if direct.is_some() {crate::runtime::roster::roster_requests::note_drop(false,direct);}
}
/// The same for a track or a bank that ends without the fighter: no other request can own one while the switch waits here.
#[inline(never)]
fn load_dropped() {crate::runtime::roster::roster_requests::note_owner_drop(false);}
fn refuse_request(request:Request,reason:&'static str) {
    let memory=reason==MEMORY_REFUSAL;
    let mut s=STATE.lock();
    let mut restore_refused=false;
    let mut cycle_refused=false;
    if s.request==Some(request) {
        if let Some(selection)=request.replay() {
            s.replay_result=Some(crate::engine::mii::replay::SelectionReceipt {
                selection,outcome:Err(reason)});
        }
        s.request=None;request_dropped(request.clip_kind());
        restore_refused=s.restore.is_some();
        cycle_refused=request==Request::CYCLE && !restore_refused;
        s.restore=None;
    }
    drop(s);
    if restore_refused {
        WAITING_MEMORY.lock().manual_request(Role::Cpu as usize);
        if !memory {notify(Role::Cpu,"Practice fighter could not be restored".into());}
    } else if cycle_refused && !memory {
        notify(Role::Cpu,"This CPU character cannot be loaded".into());
    }
}
pub(super) fn request_replay(selection:crate::engine::mii::replay::Selection)->bool {
    request_replay_intent(selection,false)
}
pub(super) fn request_reacknowledge(selection:crate::engine::mii::replay::Selection)->bool {
    request_replay_intent(selection,true)
}
fn request_replay_intent(selection:crate::engine::mii::replay::Selection,receipt_only:bool)->bool {
    if TrioFighter::from_kind(selection.target.kind()).is_none() {return false;}
    let mut s=STATE.lock();
    if !enabled() || s.departed || !s.menu_valid || s.capture || s.busy() || s.request.is_some()
        || !selection.current(epoch(),super::mii_replay::revision(selection.source))
        || s.owner.as_ref().is_none_or(|o|o.origin.binding.epoch!=epoch()) {return false;}
    s.restore=None;
    if receipt_only {
        let current=s.owner.as_ref().and_then(|o|o.live.target.publish(o.origin_saved));
        if selection.target.configuration().is_none() || current!=selection.target.configuration()
            || s.replay_result.and_then(|r|r.for_selection(selection,epoch(),super::mii_replay::revision(selection.source)))==Some(Ok(())) {
            return false;
        }
        s.request=Request::acknowledge_replay(selection);
    } else {s.request=Request::from_replay(selection);}
    s.request=s.request.map(|r|r.owned(Requester::RecordingSwitch));
    if s.request.is_some() {s.reload_wait=ReloadWait::NEW;s.replay_result=None;true} else {false}
}
fn request_current(request:Request,active:Option<Configuration>)->bool {
    request.current(mii_saved_alpha::menu_epoch(),active.map(|c|c.canonical()))
        && request.replay().is_none_or(|r|r.current(epoch(),super::mii_replay::revision(r.source)))
}
/// Consume ordinary-owner actions even when rejected; never fall through to SavedRole.
pub(super) fn menu_close(context:MenuContext,action:Action)->bool {
    if !matches!(action,Action::ReloadCpu(_)) {return false;}
    let mut s=STATE.lock();
    let Some(o)=s.owner.as_ref() else {return enabled();};
    if !ENABLED.load(Ordering::Acquire) || !s.menu_valid || s.departed || s.busy() || s.request.is_some() {
        drop(s);note("CPU menu-close refused: owned transaction busy");return true;
    }
    let request=Request::from_menu(mii_saved_alpha::menu_epoch(),context.epoch,
        context.active.cpu,o.live.target.publish(o.origin_saved).map(|c|c.canonical()),action);
    s.reload_wait=ReloadWait::NEW;s.request=request;s.restore=None;
    if request.is_some() {WAITING_MEMORY.lock().manual_request(Role::Cpu as usize);}
    if request.is_none() {drop(s);note("CPU menu-close refused: active configuration/epoch changed");}
    true
}
fn clear_request(request:Request) {
    let mut s=STATE.lock();
    let restore_refused=s.request==Some(request) && s.restore.is_some();
    if s.request==Some(request) {s.request=None;s.restore=None;request_dropped(request.clip_kind());}
    drop(s);
    if restore_refused {
        WAITING_MEMORY.lock().manual_request(Role::Cpu as usize);
        notify(Role::Cpu,"Practice fighter could not be restored".into());
    }
}
pub(super) fn owns(entry:usize)->bool {
    STATE.lock().owner.as_ref().is_some_and(|o|o.origin.binding.entry==entry)
}
pub(super) fn request_restore(value:WaitingValue)->bool {
    let mut s=STATE.lock();
    if !mii_backend::current().is_some_and(|l|l.waiting()) || !enabled() {return false;}
    // Qualification precedes continuation, ordinary values included (see Player).
    if unsafe {super::mii_auto_init::origin_capture_pending(Role::Cpu,
        s.owner.as_ref().is_some_and(|o|o.origin.binding.epoch==epoch()),s.capture)} {return true;}
    // A mixed CPU roster is intercepted even when neither current nor remembered body is Mii.
    let mixed=setting(&MENU).cpu_roster.fighters().iter()
        .any(|f|MiiClass::from_kind(f.kind()).is_some());
    let needed=value.owned || original_kind(Role::Cpu).is_some_and(|k|MiiClass::from_kind(k).is_some())
        || s.reservation.held() || mixed || s.owner.as_ref().is_some_and(|o|o.live.target.saved().is_some());
    if !needed {return false;}
    if s.departed || s.capture || s.busy() || s.request.is_some()
        || s.owner.as_ref().is_none_or(|o|o.origin.binding.epoch!=epoch()) {return true;}
    if WAITING_MEMORY.lock().restore_target(Role::Cpu as usize)!=Some(value) {return true;}
    s.reload_wait=ReloadWait::NEW;s.restore=Some(value);s.request=Some(Request::CYCLE);
    true
}
/// LEAD-1 review R3c: `Some` is what became of the request (each refusal shows its notice here), `None` leaves it to the next owner.
pub(super) fn intercept_with(role:Role,selection:Selection,user_request:bool,requester:Requester,read_menu:impl Fn()->TrainingModpackMenu)->Option<crate::engine::swap::cycle_members::Admission> {
    if role!=Role::Cpu || !ENABLED.load(Ordering::Acquire) {return None;}
    let mut s=STATE.lock();
    let Some(owner)=s.owner.as_ref() else {
        // A manual ordinary swap can replace the same origin needed by capture.
        // Consume it without enqueuing a stale choice; the existing loading notice
        // asks the user to retry once the shared catalog is qualified.
        if unsafe {super::mii_auto_init::origin_capture_pending(Role::Cpu,false,s.capture)} {
            drop(s);
            if user_request {notify(Role::Cpu,"Wait for the practice character to finish loading".into());}
            return Some(crate::engine::swap::cycle_members::Admission::Unavailable);
        }
        let wants_mii=read_menu().cpu_roster.fighters_excluding_fixed(None).iter()
            .any(|f|MiiClass::from_kind(f.kind()).is_some());
        let direct=if let Selection::Direct(f)=selection {Some(f.kind())} else {None};
        if crate::engine::mii::auto_init::requires_owner(original_kind(Role::Cpu),wants_mii,direct) {
            drop(s);note("CPU cycle refused: original assignment not captured");
            if user_request && mii_backend::current().is_some() {
                notify(Role::Cpu,"Wait for the practice character to finish loading".into());
            }
            return Some(crate::engine::swap::cycle_members::Admission::Unavailable);
        }
        return None;
    };
    // Same-entry banks: a qualified, captured owner (current epoch, valid menu and
    // catalog, no capture pending, not departed) also keeps ordinary-only cycles. A
    // missing or unqualified owner still takes the fallback above or the roster.
    let ordinary_cycle=matches!(selection,Selection::Cycle) && !s.departed && s.menu_valid && !s.capture
        && s.catalog.is_some() && owner.origin.binding.epoch==epoch();
    let requested=read_menu().cpu_roster.fighters_excluding_fixed(None).iter()
        .any(|f|MiiClass::from_kind(f.kind()).is_some())
        || ordinary_cycle
        || matches!(selection,Selection::Direct(f) if MiiClass::from_kind(f.kind()).is_some());
    if !s.reservation.routes(requested,owner.origin_saved.is_some() || owner.live.target.saved().is_some()) {return None;}
    // Automatic partner reconciliation may repeat while an owned operation
    // waits. Coalesce it without a per-frame synchronous diagnostic write.
    if matches!(selection,Selection::RefreshPartners)
        && (s.departed || s.request.is_some() || s.busy()) {return Some(crate::engine::swap::cycle_members::Admission::Superseded);}
    // Reservation starts at the INSTALL ticket, never at this menu/catalog capture.
    let request=match selection {
        Selection::Cycle=>Some(Request::CYCLE),
        Selection::Direct(f)=>Request::direct(mii_saved_alpha::menu_epoch(),f),
        Selection::RefreshPartners=>Some(Request::REFRESH_PARTNERS),
    }.map(|r|r.owned(requester));
    let manual_direct=user_request && matches!(selection,Selection::Direct(_));
    // Before INSTALL begins, an explicit pick supersedes a pending lobby restore.
    let replace_restore=manual_direct && s.restore.is_some();
    let (admitted,notice)=crate::engine::mii::ordinary_cpu::cpu_intercept_admission(
        s.departed,s.busy(),s.request.is_some(),replace_restore,request.is_some(),
        user_request && matches!(selection,Selection::Cycle));
    if admitted {
        if !clip_commits(role,selection,user_request) {
            return Some(crate::engine::swap::cycle_members::Admission::Unavailable);
        }
        s.restore=None;
        if user_request {WAITING_MEMORY.lock().manual_request(Role::Cpu as usize);}
        s.reload_wait=ReloadWait::NEW;s.request=request;
        s.waiting=Waiting::new();
        drop(s);
        // FAIL 2: an accepted request has a line too; automatic partner refreshes stay quiet.
        if !matches!(selection,Selection::RefreshPartners) {
            trace!("[MiiOrdinaryCpu] request accepted selection={:?} user={} install_active={}",
                selection,user_request,INSTALL.active());
        }
        Some(crate::engine::swap::cycle_members::Admission::Accepted)
    } else {
        drop(s);note("request refused: owned CPU request busy or unsupported");
        if manual_direct {notify(Role::Cpu,"Finish the current practice action first".into());}
        else if let Some(message)=notice {
            notify(Role::Cpu,message.into());
        }
        Some(crate::engine::swap::cycle_members::Admission::Busy)
    }
}

/// What `begin` waits on, in `permitted()`'s order.
unsafe fn begin_blocker(owner:Requester)->Option<Blocker> {blocker(true,owner)}
/// [`begin_blocker`]; without `install`, every blocker but INSTALL (`foreground`).
unsafe fn blocker(install:bool,owner:Requester)->Option<Blocker> {
    if !mii_backend::ready() {Some(Blocker::Backend)}
    else if !crate::runtime::compat::common::is_ready_go() {Some(Blocker::ReadyGo)}
    else if menu::captures_input() {Some(Blocker::Menu)}
    else if lobby::native_ui_busy() {Some(Blocker::NativeUi)}
    else if button_config::has_pending_request() {Some(Blocker::Shortcut)}
    else if install && INSTALL.active() {Some(Blocker::Install)}
    else if training::save_states::is_loading() {Some(Blocker::SaveState)}
    else if super::recording_blocks(owner) {Some(Blocker::Recording)}
    else if !STATES.iter().all(|s| {let s=s.lock();s.active.is_none()&&s.pending.is_none()}) {Some(Blocker::Roster)}
    else if portrait_render_held() {Some(Blocker::Portrait)}
    else {None}
}
/// The CPU's HUD portrait render holds a helper (sequencing: the press runs after the render, never dropped).
fn portrait_render_held()->bool {
    super::mii_hud_portrait::render_holds_helper(1)
}
unsafe fn permitted(owner:Requester)->bool {begin_blocker(owner).is_none()}

/// FAIL 2: one line when the queued request starts waiting or its blocker changes. Values only;
/// the INSTALL holder is read after STATE is released.
fn note_waiting(blocker:Option<Blocker>) {
    let noted={
        let mut s=STATE.lock();
        let Some(request)=s.request else {return;};
        s.waiting.note(request,blocker).map(|blocker|(request,blocker))
    };
    if let Some((request,blocker))=noted {
        let holder=if blocker==Blocker::Install {sources::install_holder()} else {None};
        trace!("[MiiOrdinaryCpu] request waiting request={:?} on=\"{}\" install_holder(slot,kind,ticks,speculative)={:x?}",
            request,blocker.reason(),holder);
    }
}
unsafe fn ready(entry:*const u8,kind:u32)->bool {
    let Some(owner)=mii_backend::cpu() else{return false;};
    if MiiClass::from_kind(kind).is_some() {ready_single_mii(entry,owner)==Some(kind)}
    else {ready_forms(entry,owner).is_some_and(|(_,k)|k==kind)}
}
fn descriptor_forms(d:&[u8;0x70])->Forms {
    let kind=descriptor_kind(d);
    if kind==0x4b && u32::from_le_bytes(d[0x14..0x18].try_into().unwrap())==1 {
        Forms::solo_popo()
    } else {Forms::starting(kind)}
}
unsafe fn ready_descriptor(entry:*const u8,d:&[u8;0x70])->bool {
    if MiiClass::from_kind(descriptor_kind(d)).is_some() {ready(entry,descriptor_kind(d))}
    else {mii_backend::cpu().is_some_and(|owner|ready_forms(entry,owner).is_some_and(|(forms,_)|forms==descriptor_forms(d))
        || bank_live(entry,owner,d).is_some())}
}
/// Live member of this CPU owner's ready same-entry bank when `d` is exactly that
/// bank's physical group. Value only; the bank module proves bodies under its lock.
unsafe fn bank_live(entry:*const u8,owner:u32,d:&[u8;0x70])->Option<u32> {
    let members=super::body_bank::ready_members(entry,owner)?;
    let word=|at:usize|u32::from_le_bytes(d[at..at+4].try_into().unwrap());
    if word(0x14) as usize==members.count() && word(0x28)==members.actor_count()
        && (0..3).all(|i|word(0x18+i*4)==members.kinds()[i]) {
        super::body_bank::ready_kind(entry,owner)
    } else {None}
}
/// The live fighter of this CPU owner's entry (the outgoing one of a request); see the Player
/// adapter. Current native callback only, before the request changes the bank.
unsafe fn live_kind(entry:*const u8,owner:u32,d:&[u8;0x70])->u32 {bank_live(entry,owner,d).unwrap_or_else(||descriptor_kind(d))}
/// Logical form of a bank member from the physical window words: a pair-lead
/// window's Popo is the normal pair, otherwise the member's single form.
fn bank_member_forms(d:&[u8;0x70],kind:u32)->Forms {
    let word=|at:usize|u32::from_le_bytes(d[at..at+4].try_into().unwrap());
    crate::engine::swap::body_bank::member_forms_in(word(0x14),[word(0x18),word(0x1c),word(0x20)],word(0x28),kind)
}
/// Logical CPU fighter of the owned physical receipt, for value planning only. Uses
/// the bank's value receipt (no entry read), so it is safe outside the native
/// callback; request/settlement proofs keep the strict `bank_live`.
unsafe fn logical_kind(expected:&native::Snapshot)->u32 {
    super::body_bank::cached_kind(expected.binding.entry,expected.binding.owner,&expected.descriptor)
        .unwrap_or_else(||descriptor_kind(&expected.descriptor))
}
fn cycle_live(destination:Destination,origin_saved:Option<Configuration>,original_kind:u32,kind:u32)->Live {
    let identity=destination.target.publish(origin_saved).map_or(Identity::Fighter(kind),|c|Identity::Saved(c.canonical()));
    Live::from_owner(identity,destination.cursor,original_kind,destination.target==Target::ORIGINAL)
}
/// The bank module disproved this owner's operation after native settlement.
fn bank_failed(entry:*const u8,owner:u32)->bool {super::body_bank::failed(entry,owner)}
/// Native loader idle with no pending/active change: nothing remains to force.
unsafe fn settled(entry:*const u8)->bool {
    read::<u8>(entry,0x5920)==6 && read::<u8>(entry,0x591c)==14 && read::<u8>(entry,0x591a)==0xff
        && read::<u8>(entry,0x5934)==0 && read::<u8>(entry,0x5935)==0
}
fn descriptor_kind(d:&[u8;0x70])->u32 {u32::from_le_bytes(d[0x18..0x1c].try_into().unwrap())}
#[inline(never)]
pub(super) unsafe fn service(origin:Option<scene::Session>,entry:*mut u8,owner:u32)->bool {
    if !matches!(owner,1|4) || !ENABLED.load(Ordering::Acquire) {return false;}
    // P-CYCLE: the admission the menu shows is the one the walkers walk, refreshed every frame from this state.
    publish_admission(cycle_admission(&STATE.lock()));
    {
        let bank=STATE.lock().bank;
        if let Some(b)=bank {
            if b.ticket.entry!=entry as usize {return false;}
            bank_service(entry,&b);
            return true;
        }
    }
    let tracked=STATE.lock().track.clone();
    if let Some(t)=tracked {
        if t.ticket.entry!=entry as usize {return false;}
        if matches!(t.gate.phase(),Phase::Refused|Phase::Departed) {
            if t.requester == Requester::SavedCostume && t.recovering.is_some() && INSTALL.owns(t.token) {
                crate::runtime::features::states::refuse_setup_costume_reload(
                    Role::Cpu as usize, t.ticket.entry, t.reload_target().kind, t.descriptor[0x41],
                );
            }
            // A refused bank build still finished its native Reload; once native is
            // settled release INSTALL instead of retaining it for this cache. A plain-kind
            // track whose refusal continued natively (D-PTA1b) settles the same way.
            if matches!(t.gate.phase(),Phase::Refused) && settled(entry) && (t.bank || t.gate.native_only()) {
                bank_build_refused(&t,if t.bank {"CPU bank build publication refused"}
                    else {"CPU publication refused; native Reload settled"});
            }
            return true;
        }
        // Native is ready at the staged starting cell (`ReloadTarget`): the target's own cell
        // of a PinCell0 window, 0 for a fighter request.
        if t.gate.can_complete(t.ticket) && ready_descriptor(entry,&t.descriptor)
            && t.reload_target().ready_at(read::<u8>(entry,0x5918)) {complete(entry,&t);}
        else if t.bank && t.gate.can_complete(t.ticket) && (bank_failed(entry,owner)
            || (settled(entry) && !ready_descriptor(entry,&t.descriptor))) {
            bank_build_refused(&t,"CPU native settled without the staged bank");
        }
        return true;
    }
    if STATE.lock().departed {return true;}
    if mii_backend::cpu()!=Some(owner) {return false;}
    let needs_capture=STATE.lock().capture;
    if needs_capture {capture(entry);}
    // Primary 2026-11-09 07:34Z: a press waits the tick a group's CharInfo goes on the record, so the bank's next
    // lifecycle tick can start that group's prefetch first when it serves the press (`body_bank::serving_step`).
    if mii_group_record_publication(entry,owner) {return false;}
    {
        let mut s=STATE.lock();
        // FAIL 2: an idle owner forgets the last noted wait, so the next request's wait is noted.
        if s.request.is_none() {s.waiting=Waiting::new();return false;}
    }
    origin.is_some_and(|origin| begin(origin,entry))
}

/// A planned CPU Mii group's CharInfo goes onto the destination record before the
/// bank requests the group's keys (the key request copies the record at `R+0x68`,
/// MII-GROUPS-DESIGN §1.4/§5.2). Idle owner only, or a press waiting for this group (`State::publication_idle`). A busy refusal is retried next
/// frame at no cost; a read/write race counts against the group; a refusal that
/// cannot clear while the owner idles fails the group at once
/// (`crate::engine::swap::body_bank::mii_publish`). The refusal reason is noted once.
#[inline(never)] // stream/stack: its own frame, not `service`'s
unsafe fn mii_group_record_publication(entry:*mut u8,owner:u32)->bool {
    use crate::engine::swap::body_bank::mii_publish::PublishRefusal;
    let Some((group,identity,c))=super::body_bank::pending_mii_publication(owner) else {return false;};
    if INSTALL.active() || !mii_backend::ready() {return false;}
    let outcome=native::prefetch_publish(entry as usize,c,identity);
    match outcome {
        Ok(())=>trace!("[MiiOrdinaryCpu] Mii group record published owner={} group={} kind={:#x} index={} hat={}",
            owner,group,identity.kind(),identity.index,identity.hat()),
        Err(PublishRefusal::Busy)=>return false,
        Err(_)=>{}
    }
    let published=outcome.is_ok();
    if let Some(reason)=super::body_bank::mii_charinfo_published(owner,group,identity,outcome) {note(reason);}
    published
}

#[inline(never)]
unsafe fn complete(entry:*const u8,t:&Track) {
            let result=native::completed(t);
            // Diagnostic only: bounded read-only values for a refused comparison, read under G
            // before STATE (existing G->STATE order). No decision depends on them.
            let failure=if result.is_err() {native::completion_failure(t)} else {None};
            let mut s=STATE.lock();
            if !s.track.as_ref().is_some_and(|now|now.ticket==t.ticket) {return;}
            match result {
                Ok(now) if epoch()==t.ticket.epoch => {
                    let Some(o)=s.owner.as_mut() else {
                        s.track.as_mut().unwrap().gate.refuse();return;
                    };
                    // Native completion committed owner/foreign-kind evidence under G -> STATE.
                    debug_assert_eq!(o.expected,now);s.track=None;s.request=None;s.restore=None;
                    s.replay_result=t.replay.filter(|r|r.current(epoch(),super::mii_replay::revision(r.source)))
                        .map(|selection|crate::engine::mii::replay::SelectionReceipt {selection,outcome:Ok(())});
                    drop(s);
                    // The delivered fighter: the member at the staged starting cell for a bank
                    // build (never `+0x18[0]`, a pinned Kirby/Solo Popo), the request's kind otherwise.
                    let target=t.reload_target().kind;
                    publish_mii_presentation(entry,t.before.binding.owner,t.ticket.epoch,target,
                        if t.destination.target==Target::ORIGINAL {
                            super::PortraitIntent::Original {
                                original_kind: super::original_kind(super::Role::Cpu).unwrap_or(u32::MAX),
                            }
                        } else if let Some(c)=t.publish {
                            super::PortraitIntent::Exact(c)
                        } else {
                            super::PortraitIntent::NotMii
                        }, t.requester);
                    crate::runtime::roster::cycle_preload::foreground_settled();
                    let released=settle_outcome(Outcome::Applied {receipt:receipt_of(&now,target),lease:t.token},t.ticket,None,true);
                    if t.replay.is_none() {state_for(Role::Cpu).lock().commit_slot(t.destination.cursor,t.partner_preference);}
                    let forms=if t.bank {bank_member_forms(&t.descriptor,target)}
                        else {descriptor_forms(&t.descriptor)};
                    publish_partners(Role::Cpu,forms);
                    if t.replay.is_none() {commit_owned_pick(Role::Cpu,t.ticket.epoch,target,t.descriptor[0x41],forms,
                        t.publish,t.destination.cursor,t.destination.target==Target::ORIGINAL,t.requester);}
                    crate::runtime::roster::cycle_preload::completed(1,false,target);
                    trace!("[MiiOrdinaryCpu] ready ticket={:?} target={:#x} index={} resource={:02x?} released={} saved_files_written=false",
                        t.ticket,target,now.index,
                        &now.record[88..104],released);
                    trace!("[MiiOrdinaryCpu] completion ticket={:?} current={:?}",t.ticket,now);
                    let receipt=match t.destination.target.kind() {
                        TargetKind::Saved=>persists_selection(t.requester).then_some("Saved Mii applied"),
                        TargetKind::Original=>cpu_receipt(true,false,t.requester),
                        TargetKind::Fighter(_)=>cpu_receipt(false,false,t.requester)};
                    if let Some(text)=receipt {notify(Role::Cpu,text.into());}
                }
                _ if t.bank => {drop(s);bank_build_refused(t,"CPU terminal bank ready comparison refusal");}
                other => {
                    let note={let now_t=s.track.as_mut().unwrap();now_t.gate.refuse();
                        note_recovering(now_t,"terminal ready comparison refusal; INSTALL retained until exact destruction",None)};
                    drop(s);trace_recovering(note);
                    let reason=other.err().unwrap_or("ticket epoch changed before completion");
                    match failure {
                        Some(native::Failure {now,mirrors,kinds,fe_tokens,d_tokens,o_init,o_words,task,outstanding}) => {
                            trace!("[MiiOrdinaryCpu] terminal ready comparison refusal; INSTALL retained ticket={:?} reason={} mirrors(E1a8,FE46,D72,O68)={:?} kinds(FE18,E8)={:?} FEtokens={:?} Dtokens={:?} Oinit={:?} O54..7b={:x?} task={:x?} outstanding={:?} now={:?}",
                                t.ticket,reason,mirrors,kinds,fe_tokens,d_tokens,o_init,o_words,task,outstanding,now);
                        }
                        None => {
                            trace!("[MiiOrdinaryCpu] terminal ready comparison refusal; INSTALL retained ticket={:?} reason={} failure_values=unavailable",
                                t.ticket,reason);
                        }
                    }
                }
            }
}

#[inline(never)]
unsafe fn capture(entry:*mut u8) {
    let kind=read::<u32>(entry,0x18);
    let captured=STATE.lock().owner.as_ref().map(|o|o.origin.original_kind);
    let Some(original)=captured.or_else(||original_kind(Role::Cpu)) else {return;};
    // An owned bank can display any member while +0x18 remains member zero.
    // Prove native readiness here; capture_origin below compares the physical
    // ownership receipt and finishes a stale receipt as refused, not busy.
    let ready_now=match captured {
        Some(_)=>mii_backend::cpu().is_some_and(|owner|
            ready_forms(entry,owner).is_some() || ready_single_mii(entry,owner).is_some()),
        None=>ready(entry,kind),
    };
    if (captured.is_none() && original!=kind) || !ready_now
        || INSTALL.active() || !mii_backend::ready() {return;}
    let (catalog,at)={let s=STATE.lock();(s.catalog.as_ref().map(Arc::clone),s.capture_at)};
    let Some(catalog)=catalog else {return;};
    // Keep the arm's generation/opening through native capture; never adopt a later lifetime.
    let result=if at==(epoch(),mii_saved_alpha::menu_epoch()) {
        native::capture_origin(entry as usize,at.0,original,&catalog,at.1)
    } else {Err(provenance::helpers::CaptureError::Refused("catalog capture retired"))};
    match result {
        Ok(())=>note("catalog owner qualified; immutable origin retained"),
        Err(provenance::helpers::CaptureError::Busy)=>{},
        Err(provenance::helpers::CaptureError::Refused(reason))=>{
            let mut s=STATE.lock();
            if s.capture_at==at {s.capture=false;}
            drop(s);note(reason);
        }
    }
}

/// One idle snapshot. A busy read, a failed protected-union compare, or a
/// changed reservation/epoch leaves `expected` unchanged. The returned value
/// replaces only the descriptor; records, scalars, owners, and control stay
/// the caller's expected snapshot. rc.8 R5: its snapshots live in its own frame, not in `begin_prepare`'s.
#[inline(never)]
unsafe fn refresh_idle_metadata(entry:*mut u8,kind:u32,expected:native::Snapshot,live:Destination,request:Request,retained:bool,active_present:bool)->native::Snapshot {
    let generation=epoch();
    let reservation={
        let state=STATE.lock();
        if INSTALL.active() || state.reservation.held()!=retained {return expected;}
        state.reservation
    };
    let Ok(now)=native::snapshot(entry as usize,generation,kind) else {return expected;};
    if now.binding.epoch!=generation {return expected;}
    let Ok(descriptor)=crate::engine::mii::ordinary_cpu::recapture_rank(
        now.layout,expected.binding,now.binding,&expected.descriptor,&now.descriptor) else {return expected;};
    if descriptor==expected.descriptor {return expected;}
    let comparison=native::Snapshot {descriptor,..expected};
    // Protected union first. A mismatch returns the caller's expected snapshot
    // and does not write STATE.
    if !native::same_owned(&now,&comparison,retained || active_present) {return expected;}
    let mut state=STATE.lock();
    if INSTALL.active() || state.reservation!=reservation || epoch()!=generation
        || state.departed || state.busy() || state.generic.is_some() || state.request!=Some(request)
        || !state.owner.as_ref().is_some_and(|owner|owner.expected==expected && owner.live==live) {
        return expected;
    }
    state.owner.as_mut().unwrap().expected.descriptor=comparison.descriptor;
    drop(state);
    comparison
}

/// A bank member switch `begin_prepare` admitted, submitted here once its frame is gone.
type BankSubmit=(Option<super::body_bank::Plan>,OwnedReloadPose);

/// Keep the queued request and its refusal out of the large native snapshot frame.
#[inline(never)]
unsafe fn begin_admitted()->bool {
    let Some(queued) = STATE.lock().request else { return false; };
    if super::recording_blocks(queued.owner()) {
        refuse_request(queued, super::RECORDING_BUSY);
        notify(Role::Cpu, super::RECORDING_BUSY.into());
        return false;
    }
    let blocker=begin_blocker(queued.owner());
    note_waiting(blocker);
    blocker.is_none()
}

/// rc.8 §7: `begin_prepare` holds the snapshots it copied (about 100 KB of frame); a bank switch is submitted after it
/// returns, so that frame and `submit_bank`'s chain no longer stack on the native service poll's deepest path.
#[inline(never)]
unsafe fn begin(origin:scene::Session,entry:*mut u8)->bool {
    if scene::receipt()!=Some(origin) || !begin_admitted() {return false;}
    let mut bank:Option<BankSubmit>=None;
    let started=begin_prepare(origin,entry,&mut bank);
    match bank {
        Some((plan,pose))=>submit_bank(entry,plan,pose),
        _=>started,
    }
}

/// rc.8 R5: `begin_prepare`'s preflight snapshot, in its own frame: the current owner's, or `None` after a busy read
/// (kept), a refused read or an owner that changed (the request refused and the mismatch noted).
#[inline(never)]
unsafe fn preflight_current(entry:*mut u8,kind:u32,expected:&native::Snapshot,retained:bool,request:Request)
    ->Option<native::Snapshot> {
    match native::snapshot(entry as usize,epoch(),kind) {
        Ok(now) if native::same_owned(&now,expected,retained)=>Some(now),
        Err(provenance::helpers::BUSY)=>None,
        Err(reason)=>{refuse_request(request,reason);note(reason);None}
        Ok(now)=>{refuse_request(request,"preflight current configuration changed");note_preflight_mismatch(expected,&now);None}
    }
}

/// rc.8 R5: whether the preflight snapshot changed before INSTALL, in its own frame (a fresh snapshot and its `Ok` copy).
#[inline(never)]
unsafe fn snapshot_changed(entry:*mut u8,epoch:u64,kind:u32,current:&native::Snapshot)->bool {
    native::snapshot(entry as usize,epoch,kind)!=Ok(*current)
}

#[inline(never)]
unsafe fn begin_prepare(session:scene::Session,entry:*mut u8,bank:&mut Option<BankSubmit>)->bool {
    let pending={
        let s=STATE.lock();
        let admitted=cycle_admission(&s);
        s.owner.as_ref().zip(s.request).map(|(o,r)|
             (o.origin,o.origin_saved,o.expected,o.live,r,s.catalog.as_ref().map(Arc::clone),s.reservation.held(),s.restore,admitted))
    };
    let Some((origin,origin_saved,expected,live,request,Some(catalog),retained,restore,admitted))=pending else{return false;};
    let active=live.target.publish(origin_saved);
    if !request_current(request,active) {
        clear_request(request);note("CPU request epoch/configuration changed");
        if let Some(text)=request.direct_kind().and(expiry_notice(request.owner())) {notify(Role::Cpu,text.into());}
        return false;
    }
    if !ready_descriptor(entry,&expected.descriptor) {return false;}
    // No ticket exists yet. Native Training CPU behavior (stop, attack, level,
    // Control) and waiting practice can change the CPU's live behavior bytes after
    // capture: the controller word FE+0x10..0x14 (Behavior=Control assigns a pad,
    // C104 #336: ffffffff>00000001) and FE+0x34..=0x37. Use the same descriptor-only
    // qualification as menu recapture. Every other byte and protected owner field must still match;
    // commit rechecks INSTALL, reservation, and epoch. The later fresh preflight
    // and all transaction phases remain byte-exact; origin is never updated.
    let expected=refresh_idle_metadata(entry,origin.original_kind,expected,live,request,retained,active.is_some());
    // Keep the immutable identity origin, but carry the CPU's live behavior so the
    // install preserves it. The fresh preflight and every transaction phase
    // below remain byte-exact against this refreshed expected descriptor.
    let live_origin=match crate::engine::mii::ordinary_cpu::with_native_live_metadata(origin.descriptor,&expected.descriptor) {
        Ok(descriptor)=>descriptor,
        Err(reason)=>{refuse_request(request,reason);note(reason);return false;}
    };
    let menu=setting(&MENU);
    let requester=request.owner();
    let direct=request.direct_choice().is_some_and(|look|user_form_pick(requester,look));
    let mut preference=None;
    let keep_partners=requester==Requester::SavedCostume && state_for(Role::Cpu).lock().partner_preference.is_some();
    // Only source/catalog/row target qualification can skip a cycle choice.
    // Current-owner, SameClass, INSTALL and publication checks remain below this resolver.
    let mii_target=|c:Configuration|->Result<(Target,[u8;0x70]),&'static str> {
        // #54/#68: a replay's Mii has no create ID or name, and the game's Mii setup binds no resource pair to such a
        // record. Install the saved Mii with this look, else this one with an identity filled in.
        let c=crate::engine::mii_install::installable(c,&catalog.configs);
        if !crate::engine::mii::ordinary_cpu::supported_kind(c.canonical().class as u32) {
            return Err("CPU class not qualified");
        }
        if crate::engine::mii::ordinary_cpu::cpu_hat_route(origin.layout,origin.binding.owner as usize,expected.scalars.e.hat,c.tokens().hat)?
            && !provenance::cpu_headgear_fingerprints() {return Err("CPU headgear fingerprint mismatch");}
        native::target_rows(c)?;
        Ok((Target::mii(c),crate::engine::mii::ordinary_cpu::staged_descriptor_in(origin.layout,origin.binding.owner as usize,live_origin,Some(c)).ok_or("CPU backend selector changed")?))
    };
    let mut qualify=|step:mii_cycle::Step|->Result<(Target,[u8;0x70]),&'static str> {
        let mut descriptor=live_origin;
        let target=match step.target {
            mii_cycle::Target::Saved(choice)=>{
                let c=catalog.configuration(choice)
                    .ok_or("saved target unavailable")?;
                return mii_target(c);
            }
            mii_cycle::Target::Original=>{
                if let Some(c)=origin_saved {native::target_rows(c)?;}
                // P-HOT B: an origin captured after H3 carries the start-up window; the original is its single form.
                descriptor=crate::engine::swap::entry_window::original_request(descriptor,origin.original_kind);
                Target::ORIGINAL
            },
            mii_cycle::Target::Fighter(kind)=>{
                let configured=requested_forms(&menu,Role::Cpu,kind);
                let saved=saved_partner_forms(entry,expected.binding.owner,kind,keep_partners);
                let forms=picked_forms(configured,direct,Some(origin.original_kind),restore.map(|v|v.forms).or(saved));
                preference=partner_preference(configured,forms);
                let inherited = expected.descriptor[0x41];
                let colour = if let Some(value) = restore {
                    value.costume.or_else(|| resolve_form_palette(Role::Cpu, FighterLook::relative(value.fighter), inherited))
                } else if let Some(look) = request.direct_choice() {
                    resolve_form_palette(Role::Cpu, look, inherited)
                } else {
                    step.cursor.and_then(|_| menu.cpu_roster.choice(kind))
                        .and_then(|fighter| resolve_form_palette(Role::Cpu, FighterLook::relative(fighter), inherited))
                };
                if let Some(colour) = colour {
                    descriptor[0x41] = colour;
                }
                descriptor[0x14..0x18].copy_from_slice(&forms.count.to_le_bytes());
                for (i,k) in forms.kinds.iter().enumerate() {
                    descriptor[0x18+i*4..0x1c+i*4].copy_from_slice(&k.to_le_bytes());
                }
                descriptor[0x28..0x2c].copy_from_slice(&forms.actor_count.to_le_bytes());
                descriptor[0x43]=0;
                let index=if origin.layout.waiting() {origin.index}else{0};
                descriptor[0x46..0x48].copy_from_slice(&index.to_le_bytes());
                if kind==origin.original_kind && (descriptor==live_origin
                    || descriptor==crate::engine::swap::entry_window::original_request(live_origin,origin.original_kind)) {Target::ORIGINAL}
                else {Target::fighter(kind)}
            }
        };
        Ok((target,descriptor))
    };
    let resolved=if let Some(value)=restore {
        let colour = origin.descriptor[0x41];
        let original = TrioFighter::at_costume(origin.original_kind, colour).is_some_and(|fighter|
            value.matches_original(fighter, descriptor_forms(&origin.descriptor), origin_saved, fighter.form().map(|_| colour)));
        let step=mii_cycle::Step {cursor:value.cursor,target:if original {mii_cycle::Target::Original}
            else {mii_cycle::Target::Fighter(value.fighter.kind())}};
        let result=if original {qualify(step)} else if let Some(c)=value.configuration {mii_target(c)}else{qualify(step)};
        match result {Ok(value)=>Some((step,value)),Err(reason)=>{refuse_request(request,reason);note(reason);return false;}}
    } else if request.refresh_partners() {
        mii_cycle::refresh_partners(logical_kind(&expected),origin.original_kind,live.cursor,false)
            .and_then(|step|match qualify(step) {
                Ok(value)=>Some((step,value)),
                Err(reason)=>{note(reason);None}
            })
    } else if let Some(replay)=request.replay() {
        let step=mii_cycle::Step {target:mii_cycle::Target::Fighter(replay.target.kind()),cursor:live.cursor};
        let result=match replay.target.configuration() {Some(c)=>mii_target(c),None=>qualify(step)};
        match result {Ok(value)=>Some((step,value)),Err(reason)=>{
            refuse_request(request,reason);note(reason);return false;
        }}
    } else if let Some(kind)=request.direct_kind() {
        let result=mii_cycle::direct(kind,&catalog,&menu::mii_preferences(),
            crate::engine::mii::selection::Role::Cpu,
            origin_saved.map_or(Identity::Fighter(origin.original_kind),|c|Identity::Saved(c.canonical())))
            .ok_or("selected CPU character unavailable")
            .and_then(|step|qualify(step).map(|value|(step,value)));
        match result {Ok(value)=>Some(value),Err(reason)=>{
            refuse_request(request,reason);note(reason);
            notify(Role::Cpu,"This CPU character cannot be loaded".into());return false;
        }}
    } else if let Some(choice)=request.choice() {
        let step=mii_cycle::Step{target:mii_cycle::Target::Saved(choice),cursor:live.cursor};
        match qualify(step) {
            Ok(value)=>Some((step,value)),
            Err(reason)=>{
                clear_request(request);
                trace!("[MiiOrdinaryCpu] menu-close choice refused class={:?} slot={:?} reason={}",
                    choice.canonical.class,choice.slot_id,reason);
                notify(Role::Cpu,"This CPU Mii configuration cannot be loaded".into());
                return false;
            }
        }
    } else {
        let current=cycle_live(live,origin_saved,origin.original_kind,live_kind(entry,expected.binding.owner,&expected.descriptor));
        // P-CYCLE: the cycle the menu numbers (`cycle_members` with this owner's admission), not the unfiltered roster.
        mii_cycle::next_qualified_cpu(&crate::engine::swap::cycle_members::cycle_members(menu.cpu_roster,admitted),
            &catalog,&menu::mii_preferences(),
            origin_saved.map_or(Identity::Fighter(origin.original_kind),|c|Identity::Saved(c.canonical())),current,separate_original_group(&menu,1),|step|match qualify(step) {
                Ok(value)=>Some(value),
                Err(reason)=>{
                    // Source-only refusal; no ticket, live cursor or preference publication.
                    if let mii_cycle::Target::Saved(choice)=step.target {
                        trace!("[MiiOrdinaryCpu] skipped unqualified cycle choice class={:?} slot={:?} reason={}",
                            choice.canonical.class,choice.slot_id,reason);
                        notify_args(Role::Cpu,format_args!("CPU {:?} choice skipped",choice.canonical.class));
                    }
                    None
                }
            })
    };
    let Some((step,(target,mut descriptor)))=resolved else {
        clear_request(request);
        if !request.refresh_partners() {
            note("CPU cycle has no qualified choice");
            notify(Role::Cpu,"No available CPU cycle characters".into());
        }
        return false;
    };
    let destination=Destination{target,cursor:step.cursor};
    let publish=target.publish(origin_saved);
    let Some(current)=preflight_current(entry,origin.original_kind,&expected,retained || active.is_some(),request) else {return false;};
    // Include saved/ordinary returns. Admission and phase publication both recheck
    // the current-to-target transition; the origin's hat alone is insufficient.
    let hat_change=match crate::engine::mii::ordinary_cpu::cpu_hat_route(current.layout,
        current.binding.owner as usize,current.scalars.e.hat,publish.map_or(origin.scalars.e.hat,|c|c.tokens().hat)) {
        Ok(changed) if !changed || provenance::cpu_headgear_fingerprints()=>changed,
        Ok(_)=>{refuse_request(request,"CPU headgear fingerprint mismatch");note("CPU headgear fingerprint mismatch");return false;}
        Err(reason)=>{refuse_request(request,reason);note(reason);return false;}
    };
    // A qualified already-active group/configuration advances only its numbered cursor;
    // no INSTALL or record publication is needed.
    // A ready owned bank whose live member is already this ordinary target needs
    // only the same cursor/receipt update, never a member switch or INSTALL.
    if request.refresh_partners() {
        descriptor[0x41] = current.descriptor[0x41];
        if restore.is_none() && !current.layout.waiting() {
            crate::runtime::diag_log::ic_refresh(true, descriptor_kind(&descriptor), descriptor[0x41], descriptor[0x28] == 1);
        }
    }
    let colour_change = descriptor[0x41] != current.descriptor[0x41];
    let bank_same=bank_live(entry,current.binding.owner,&current.descriptor).is_some_and(|live|
        live==descriptor_kind(&descriptor) && descriptor_forms(&descriptor)==bank_member_forms(&current.descriptor,live));
    let same_payload = if request.replay().is_some() || restore.is_some() {active==publish} else {
        crate::engine::mii::role_owner::payload_already_active(active,publish, destination.target==Target::ORIGINAL)
    };
    if !colour_change && (bank_same || (descriptor==current.descriptor && ready(entry,descriptor_kind(&descriptor))))
        && same_payload {
        let mut s=STATE.lock();
        if !s.departed && !s.busy() && s.request==Some(request)
            && request_current(request,active) {
            if let Some(o)=s.owner.as_mut().filter(|o|o.expected==expected && o.live==live) {
                let Ok(registry)=provenance::final_registry(&current.helpers,None) else{return false;};
                // A deduplicated canonical choice may name another saved-row copy.
                // Keep the actually qualified payload; only its cycle position changes.
                o.live=Destination {cursor:destination.cursor,..o.live};
                s.replay_result=request.replay().map(|selection|crate::engine::mii::replay::SelectionReceipt {selection,outcome:Ok(())});s.request=None;s.restore=None;drop(registry);drop(s);
                if request.replay().is_none() {state_for(Role::Cpu).lock().commit_slot(destination.cursor,preference);}
                publish_partners(Role::Cpu,descriptor_forms(&descriptor));
                if request.replay().is_none() {commit_owned_pick(Role::Cpu,current.binding.epoch,descriptor_kind(&descriptor),
                    descriptor[0x41],descriptor_forms(&descriptor),active,destination.cursor,destination.target==Target::ORIGINAL,request.owner());}
                if !request.refresh_partners() && persists_selection(request.owner()) {
                    notify(Role::Cpu,"CPU choice already active".into());
                }
            }
        }
        return false;
    }
    // Receipt renewal cannot become a fighter change if user intent or native
    // state changed since it was queued. Only the qualified no-INSTALL branch above applies.
    if !request.can_install() {clear_request(request);return false;}
    // A bank-built Mii window (`+0x591f == 4`) has no retained canonical resource pair
    // for `prepare_same_class` (WP-M2): its same-class change takes the fresh-O path.
    let mii_window=MiiClass::from_kind(descriptor_kind(&descriptor)).is_some()
        && read::<u8>(current.binding.entry as *const u8,0x591f)==crate::engine::mii::ordinary_player::MII_BANK_WINDOW_FLAGS;
    let same_class=match (active,publish) {
        (Some(before),Some(after)) if !hat_change && !mii_window
            && crate::engine::mii::ordinary_cpu::retained_same_class_candidate(before,after)
            && current.index==current.binding.record_index
            && u16::from_le_bytes([descriptor[0x46],descriptor[0x47]])==current.binding.record_index=>
            match native::prepare_same_class(current,before,after) {
                Ok(proof)=>Some(proof),Err(reason)=>{refuse_request(request,reason);note(reason);return false;}
            },
        _=>None,
    };
    // Ordinary cycle/direct/restored/replayed fighters may use this owner's same-entry
    // bank, and so may an ordinary single-body original while `original_bank` is on
    // (EXCLUSIONS row 4); saved, same-class and every Mii keep the phase-6 path. The
    // bank planner owns eligibility and budget; upcoming kinds come from the real
    // mixed CPU cycle after this destination.
    // rc.6 warm exit: out of a live Mii group whose publication this owner kept, the window it displaced is warm.
    let exit=active.is_some() && publish.is_none()
        // rc.8 R5: borrowed, not a copy of the kept MiiExit (18.5 KB of `begin_prepare`'s frame).
        && STATE.lock().mii_exit.as_ref().is_some_and(|x|x.mii.ticket.epoch==current.binding.epoch
            && x.adopted==expected);
    let plan=if colour_change { None } else {
        let after=match destination.target.kind() {
            TargetKind::Fighter(kind) if publish.is_none() && same_class.is_none()
                && descriptor_kind(&descriptor)==kind =>
                Some(Live::Numbered {identity:Identity::Fighter(kind),cursor:destination.cursor}),
            // rc.6: the normal Ice Climbers pair original too, while the pair bank is on (`original_member`).
            TargetKind::Original if publish.is_none() && same_class.is_none() && origin_saved.is_none()
                && descriptor_kind(&descriptor)==origin.original_kind
                && super::body_bank::original_member(origin.original_kind,&descriptor) => Some(Live::Original),
            // A saved/preset Mii with no same-class proof may be served by its own
            // one-member group (MII-GROUPS-DESIGN §5.1 G10); a replay "switch to the
            // recorded fighter" is not a lane target and stays canonical.
            TargetKind::Saved => match publish {
                Some(c) if same_class.is_none() && request.replay().is_none()
                    && MiiClass::from_kind(descriptor_kind(&descriptor)).is_some()
                    && crate::runtime::roster::cycle_preload_config::snapshot().mii_groups_enabled()
                    && super::body_bank::reachable_mii_group(current.binding.owner,descriptor_kind(&descriptor))
                        .is_some_and(|(_,group_c)|group_c==c)
                    // Interim rule (WP-M2): the native Mii-setup preflight must hold
                    // before any group mutation; otherwise canonical.
                    && match super::body_bank::mii_setup_admitted(current.binding.entry,current.binding.owner,descriptor_kind(&descriptor)) {
                        Ok(())=>true,
                        Err(reason)=>{note(format_args!("[MiiOrdinaryCpu] Mii group canonical before mutation: {}",reason));false}
                    } =>
                    Some(Live::Numbered {identity:Identity::Saved(c.canonical()),cursor:destination.cursor}),
                _=>None,
            },
            _=>None,
        };
        after.map(|after| {
            let upcoming:Vec<u32>=crate::runtime::roster::cycle_preload::mixed_targets(&menu,1,
                origin_saved.map_or(Identity::Fighter(origin.original_kind),|c|Identity::Saved(c.canonical())),
                after,&catalog,origin_saved).iter().flatten()
                .filter(|target|target.configuration.is_none()).map(|target|target.kind).collect();
            if exit {super::body_bank::plan_mii_exit(entry,current.binding.owner,descriptor,&upcoming)}
            else {super::body_bank::plan(entry,current.binding.owner,descriptor,&upcoming)}
        })
    };
    let (physical,bank_build,reuse)=plan.map_or((descriptor,false,false),
        |p|(p.descriptor,!p.reuse && p.is_bank(),p.reuse));
    // rc.14 cycle fix (Design A): a cycle press onto a fighter no reachable group serves waits for its own group
    // (`body_bank::demand`), served like any group swap, instead of the Reload that tore down every resident fighter.
    // Phase 2a: a direct pick, a menu choice and a restore too; a replay's recorded fighter keeps its own path.
    // Gap 3: a press out of the live Mii group (`exit`) too; it waits until its group is Built for the warm exit.
    // rc.14 mii-freed: a saved Mii whose hat differs from the CPU's (`hat_change`) waits for its own Mii group too; that
    // group's plan carries the configuration's hat (`demand_gate`). Eden rr2-n3 #880-#900: the Reload instead.
    let kind=descriptor_kind(&descriptor);
    let configuration=match destination.target.kind() {
        TargetKind::Fighter(_)=>Some(None),
        TargetKind::Original if origin_saved.is_none()=>Some(None),
        TargetKind::Saved=>publish.filter(|_|MiiClass::from_kind(kind).is_some()).map(Some),
        _=>None,
    };
    if !colour_change && crate::engine::mii::ordinary_cpu::demand_gate(reuse,request.replay().is_some(),request.refresh_partners(),
        same_class.is_some(),hat_change,matches!(configuration,Some(Some(_)))) {
        // The press waits; its group's CharInfo publication may run beside it (`State::publication_idle`).
        let waits=configuration.is_some_and(|c|super::body_bank::demand(current.binding.owner,kind,c,exit));
        STATE.lock().demand=waits.then_some(request);
        if waits {return false;}
    }
    let costume_write = if !reuse {
        let mut wait=STATE.lock().reload_wait;
        match super::body_bank::reload_room(current.binding.owner,&physical,&current.descriptor,&mut wait) {
            Ok((ReloadRoom::Fits, write))=>write,
            Ok((ReloadRoom::Freeing, _))=>{
                let mut s=STATE.lock();if s.request==Some(request) {s.reload_wait=wait;}
                return false;
            }
            Ok((ReloadRoom::Short, _))=>{
                refuse_request(request,MEMORY_REFUSAL);
                // restriction: reload-short-memory
                notify(Role::Cpu,"Not enough memory to load this fighter".into());return false;
            }
            Err(reason)=>{refuse_request(request,reason);note(reason);return false;}
        }
    } else { None };
    if !permitted(request.owner()){return false;}
    let Some(pose)=capture_reload_pose(session,entry,current.binding.owner) else {
        refuse_request(request,"CPU position not ready before reload");return false;
    };
    let Some(token)=INSTALL.try_begin(true) else{return false;};
    if snapshot_changed(entry,current.binding.epoch,origin.original_kind,&current) {
        refused_before_submit(token,"CPU preflight changed before INSTALL ownership");return false;
    }
    if !pose.owned.permits(token) {
        refused_before_submit(token,"issuing practice or actor retired before ordinary Mii submit");
        return false;
    }
    let track={
        let mut s=STATE.lock();
        if !scene::PRACTICE.owns(session) || s.departed || s.busy() || s.request!=Some(request) || epoch()!=current.binding.epoch
            || !request_current(request,active)
            || !s.owner.as_ref().is_some_and(|o|o.expected==expected && o.live==live) {
            drop(s);refused_before_submit(token,"ordinary pre-submit refusal");return false;
        }
        let sequence=s.next;
        let Some(next)=sequence.checked_add(1) else {
            s.request=None;drop(s);request_dropped(request.clip_kind());refused_before_submit(token,"ordinary ticket exhausted");return false;
        };
        let ticket=Ticket{epoch:epoch(),entry:entry as usize,sequence};
        let registry=match provenance::final_registry(&current.helpers,Some(token)) {
            Ok(registry)=>registry,
            Err(_)=>{drop(s);refused_before_submit(token,"CPU source provenance changed before submit");return false;}
        };
        if !s.reservation.acquire(INSTALL.owns(token)) {
            drop(registry);drop(s);refused_before_submit(token,"CPU reservation refused before INSTALL");return false;
        }
        s.next=next;s.request=None;
        if reuse {
            // Published before the native request; settled only by bank_service.
            {s.bank=Some(BankTrack {ticket,token,before:current,logical:descriptor_kind(&descriptor),
                destination,retained:retained || active.is_some(),replay:request.replay(),
                publish,descriptor,hat_change,origin_index:origin.index,
                origin_record:crate::engine::mii::role_owner::current_record_claim(origin.original_kind,origin.index)
                    .then_some(origin.current_record),published:None,exit:exit && reuse,requester,partner_preference:preference});}
            drop(registry);None
        } else {
            let t=Track {ticket,gate:Gate::new(ticket).unwrap(),token,installing:true,retained_o:false,recovering:None,
                data:Arc::new(Prepared {before:current,origin_scalars:origin.scalars,hat_change,
                    origin_index:origin.index,origin_record:crate::engine::mii::role_owner::current_record_claim(origin.original_kind,origin.index)
                        .then_some(origin.current_record),
                    descriptor:physical,publish,destination,same_class,replay:request.replay(),bank:bank_build,
                    requester,partner_preference:preference})};
            s.track=Some(t.clone());drop(registry);Some(t)
        }
    };
    let Some(track)=track else {
        {*bank=Some((plan,pose));return false;}
    };
    let staged=native_fighter_install::Descriptor::from_bytes(&track.descriptor);
    let owned = pose.owned;
    if owned.permits(track.token) { clear_roster_session(false,track.reload_target().kind,track.descriptor[0x41],request.owner() == Requester::SavedCostume); }
    let can_submit = owned.permits(track.token);
    if can_submit { trace!("[MiiOrdinaryCpu] submit ticket={:?} outgoing={:#x} target={:#x} index={} cursor={:?} resource_before={:02x?} saved_files_written=false",
        track.ticket,live_kind(entry,current.binding.owner,&current.descriptor),track.reload_target().kind,current.index,
        track.destination.cursor,&current.record[88..104]); }
    trace!("[MiiOrdinaryCpu] staged ticket={:?} bank_build={} descriptor={:02x?}",track.ticket,track.bank,track.descriptor);
    let submitted = can_submit && match plan {
        Some(p) if track.bank => super::body_bank::submit(entry,current.binding.owner,p,pose,track.token),
        _ => reload_at_pose(base(),&staged,pose,costume_write,track.token)
    };
    if !submitted {
        // The bank refused before any native write: no Reload was issued.
        let owned={
            let mut s=STATE.lock();
            let owned=s.track.as_ref().is_some_and(|t|t.ticket==track.ticket);
            if owned {
                s.track=None;load_dropped();
                if let Some(selection)=track.replay {
                    s.replay_result=Some(crate::engine::mii::replay::SelectionReceipt {
                        selection,outcome:Err("CPU bank build refused")});
                }
            }
            owned
        };
        if owned {settle_refusal(Refusal {reason:"CPU bank build refused before native Reload",lease:track.token},Some(track.ticket));}
        note("bank build refused before native Reload; request cleared");
        return false;
    }
    if let Some(current)=STATE.lock().track.as_mut().filter(|t|t.ticket==track.ticket) {
        current.installing=false;
    }
    true
}

/// Warm member switch after the BankTrack is published, INSTALL and pose owned.
/// A refusal performed no native write; release only this token's ownership.
#[inline(never)] // rc.8 §7: its own frame, not inside `begin`'s under `begin_prepare`'s
unsafe fn submit_bank(entry:*mut u8,plan:Option<super::body_bank::Plan>,
    pose:OwnedReloadPose)->bool {
    let bank=STATE.lock().bank;
    let Some(b)=bank.filter(|b|b.ticket.entry==entry as usize) else {return false;};
    let owner=b.before.binding.owner;
    if !pose.owned.permits(b.token) {
        bank_refused(&b,"issuing practice or actor retired before bank submit",false);
        return false;
    }
    // A Mii group switch publishes the exact record before the native request
    // (MII-GROUPS-DESIGN §5.2), with the group's own identity as the hat proof. The
    // publication is recorded in the track as it is written; every refusal from here on
    // puts it back in `bank_refused` (MII-PHASEB).
    if let Some(c)=b.publish {
        let Some((identity,group_c))=super::body_bank::reachable_mii_group(owner,b.logical) else {
            bank_refused(&b,"no reachable CPU Mii group for the published configuration",false);
            return false;
        };
        if group_c!=c {
            bank_refused(&b,"reachable CPU Mii group was planned for another configuration",false);
            return false;
        }
        let mut evidence=None;
        match native::bank_publish(pose.owned,&b,c,identity.hat(),&mut evidence) {
            Ok(())=>trace!("[MiiOrdinaryCpu] bank publish ticket={:?} target={:#x} index={}->{} hat={} evidence={} charinfo_written=true scalars_written=true",
                b.ticket,b.logical,b.before.index,b.before.binding.record_index,identity.hat(),evidence.is_some()),
            Err(reason)=>{bank_refused(&b,reason,false);return false;}
        }
    }
    // The outgoing member, read while the bank is still Ready (`switch` clears its observation).
    let outgoing=live_kind(entry,owner,&b.before.descriptor);
    let switched=match plan {
        Some(p) if p.reuse && p.target==b.logical => super::body_bank::submit(entry,owner,p,pose,b.token),
        _ => false,
    };
    if !switched {
        bank_refused(&b,"CPU bank member switch refused before the native request",false);
        return false;
    }
    training::clear_session_state(crate::runtime::roster::roster_requests::owns_install(false,b.logical));
    trace!("[MiiOrdinaryCpu] bank switch ticket={:?} outgoing={:#x} target={:#x} index={} cursor={:?} mii={}",
        b.ticket,outgoing,b.logical,b.before.index,b.destination.cursor,b.publish.is_some());
    true
}

/// Settle a CPU member switch in this owner's ready callback; never forced.
#[inline(never)] // stream/stack: its locals live in its own frame, not in every `service` call's
unsafe fn bank_service(entry:*mut u8,b:&BankTrack) {
    let live=super::body_bank::ready_kind(entry,b.before.binding.owner);
    if STATE.lock().departed {
        if live.is_some() || settled(entry) {bank_refused(b,"CPU scene departed during bank switch",false);}
        return;
    }
    // A failed identity proof is terminal even if the current body reports the same
    // kind; never adopt a new body generation. Set only after native settlement.
    if super::body_bank::failed(entry,b.before.binding.owner) {
        bank_refused(b,"CPU bank identity failed after native settlement",true);
        return;
    }
    match live {
        Some(kind) if kind==b.logical => bank_settle(entry,b),
        // Ready on another member with the same owned bank: nothing to adopt.
        Some(_) => bank_refused(b,"CPU bank settled on another member",false),
        None if settled(entry) => bank_refused(b,"CPU native settled without the requested bank member",true),
        None => {},
    }
}

unsafe fn bank_settle(entry:*mut u8,b:&BankTrack) {
    // rc.6 warm exit: a Mii group switch's publication, read before the settle drops its track, is kept for the
    // exit to the window it displaced; that exit settles through the kept record.
    let published=STATE.lock().bank.as_ref().filter(|t|t.ticket==b.ticket && t.token==b.token).and_then(|t|t.published);
    // rc.8 R5: the settle's result is borrowed, and what follows it runs in `bank_applied`'s own frame, beside the
    // settle's chain (the native service poll's deepest), not under it.
    let result=if b.exit {native::exit_settled(b)} else {native::bank_settled(b)};
    let settled=match &result {
        Ok(settled)=>settled,
        Err(native::BankRefusal::Busy)=>return,
        Err(native::BankRefusal::Kept(reason))=>{bank_refused(b,*reason,false);return;}
        Err(native::BankRefusal::Diverged(reason))=>{bank_refused(b,*reason,true);return;}
    };
    bank_applied(entry,b,settled,published);
}

/// `bank_settle` once the switch settled: the kept Mii publication, the presentation, the outcome and the notices.
#[inline(never)]
unsafe fn bank_applied(entry:*mut u8,b:&BankTrack,settled:&native::Settled,published:Option<(Configuration,native::BankPublished)>) {
    let now=settled.now;let exact=settled.exact;
    STATE.lock().mii_exit=match (exact,published) {
        (Some(c),Some((published_c,published))) if published_c==c=>Some(MiiExit {mii:*b,configuration:c,published,adopted:now}),
        _=>None,
    };
    let logical=b.logical;
    // A Mii group switch whose exact proof was adopted publishes its configuration
    // (the exact HUD portrait); an ordinary switch publishes the live kind.
    publish_mii_presentation(entry,b.before.binding.owner,b.ticket.epoch,logical,
        exact.map_or(super::PortraitIntent::NotMii,super::PortraitIntent::Exact), b.requester);
    crate::runtime::roster::cycle_preload::foreground_settled();
    let released=settle_outcome(Outcome::Applied {receipt:receipt_of(&now,logical),lease:b.token},b.ticket,None,true);
    if b.replay.is_none() {state_for(Role::Cpu).lock().commit_slot(b.destination.cursor,b.partner_preference);}
    let forms=bank_member_forms(&now.descriptor,logical);
    let original=b.destination.target==Target::ORIGINAL;
    publish_partners(Role::Cpu,forms);
    if b.replay.is_none() {commit_owned_pick(Role::Cpu,b.ticket.epoch,logical,b.descriptor[0x41],forms,
        exact,b.destination.cursor,original,b.requester);}
    crate::runtime::roster::cycle_preload::completed(1,false,logical);
    trace!("[MiiOrdinaryCpu] bank ready ticket={:?} target={:#x} physical={:#x} index={} original={} mii={} resource_pair={:?} released={} requester={:?}",
        b.ticket,logical,descriptor_kind(&now.descriptor),now.index,original,exact.is_some(),settled.resource_pair,released,b.requester);
    if let Some(text)=cpu_receipt(original,exact.is_some(),b.requester) {notify(Role::Cpu,text.into());}
}

/// Terminal BankTrack refusal. The pending track, request and restore go; the owner
/// is kept and no authority is retired, whatever the reason (WP-M2 cascade guard,
/// `bank_refusal_effects`; B124PRE D-MII2 `CPU cycle refused: original assignment not
/// captured` followed from the owner drop). The retained G1 reservation still ends
/// only at exact destruction.
///
/// MII-PHASEB: the one compensation point of the switch-time publication, as in the Player
/// adapter: a recorded `bank_publish` is put back and read back under G before INSTALL goes;
/// a restore that met the transient `helpers::BUSY` before writing keeps the track and retries.
unsafe fn bank_refused(b:&BankTrack,reason:&'static str,diverged:bool) {
    let effects=crate::engine::mii::ordinary_player::bank_refusal_effects(diverged);
    let published=match STATE.lock().bank.as_ref() {
        Some(now) if now.ticket==b.ticket && now.token==b.token=>now.published,
        _=>return,
    };
    // Lock order G -> STATE: the restore takes G and STATE itself; STATE is not held across it.
    let restored=published.map(|(c,p)|native::bank_restore(&b,c,p));
    if matches!(restored,Some(Err(why)) if why==provenance::helpers::BUSY) {
        trace!("[MiiOrdinaryCpu] bank publication restore deferred ticket={:?} why=busy reason={}",b.ticket,reason);
        return;
    }
    let mut s=STATE.lock();
    if !s.bank.is_some_and(|now|now.ticket==b.ticket && now.token==b.token) {return;}
    if effects.drop_bank {s.bank=None;load_dropped();}
    if let Some(selection)=b.replay {
        s.replay_result=Some(crate::engine::mii::replay::SelectionReceipt {selection,outcome:Err(reason)});
    }
    if effects.drop_request {request_dropped(s.request.and_then(Request::clip_kind));s.request=None;s.restore=None;}
    if !effects.keep_owner {s.owner=None;s.menu_valid=false;}
    // Native's own pair goes into the receipt only of the owner the restore compared against,
    // and the current record only when this owner claims it (`current_record_claim`).
    if let (Some(Ok(r)),Some(o))=(&restored,s.owner.as_mut()) {
        if r.receipt==crate::engine::mii::ordinary_player::RestoreReceipt::NativePairAdopted
            && native::same_owned(&o.expected,&b.before,b.retained) {
            o.expected.record=r.now.record;
            if r.current_claimed {o.expected.current_record=r.now.current_record;}
        }
    }
    let owner_kept=s.owner.is_some();
    let departed=s.departed;
    drop(s);
    match &restored {
        Some(Ok(r))=>trace!("[MiiOrdinaryCpu] bank publication restored ticket={:?} verified=true receipt={:?} reason={}",b.ticket,r.receipt,reason),
        Some(Err(why))=>trace!("[MiiOrdinaryCpu] bank publication NOT restored ticket={:?} departed={} why={} reason={}",b.ticket,departed,why,reason),
        None=>{}
    }
    let diverged=diverged || (matches!(restored,Some(Err(_))) && !departed);
    if effects.retire_authority {for id in [1,4] {super::mii_ordinary_player::native::retire_authority(id,b.ticket.entry);}}
    // WP5b: diverged = native settled on a body this owner cannot adopt; otherwise nothing native
    // ran, or what ran is compensated (the bank's Phase B rollback, the publication restore above).
    let released=if diverged {settle_outcome(Outcome::NativeSettledUnowned {reason,lease:b.token},b.ticket,None,true)}
        else {settle_refusal(Refusal {reason,lease:b.token},Some(b.ticket))};
    trace!("[MiiOrdinaryCpu] bank switch refused ticket={:?} diverged={} owner_kept={} INSTALL_released={} reason={}",
        b.ticket,diverged,owner_kept,released,reason);
    if b.replay.is_none() {notify(Role::Cpu,"This CPU character cannot be loaded".into());}
}

/// A bank build is a cache load with native already settled. Never adopt the new
/// physical receipt: drop authority (no native writes) and release INSTALL.
fn bank_build_refused(t:&Track,reason:&'static str) {
    let mut s=STATE.lock();
    if !s.track.as_ref().is_some_and(|now|now.ticket==t.ticket) {return;}
    request_dropped(s.request.and_then(Request::clip_kind));load_dropped();
    s.track=None;s.owner=None;s.menu_valid=false;s.request=None;s.restore=None;
    if let Some(selection)=t.replay {
        s.replay_result=Some(crate::engine::mii::replay::SelectionReceipt {selection,outcome:Err(reason)});
    }
    drop(s);
    for id in [1,4] {super::mii_ordinary_player::native::retire_authority(id,t.ticket.entry);}
    let released=settle_outcome(Outcome::NativeSettledUnowned {reason,lease:t.token},t.ticket,None,t.gate.published());
    trace!("[MiiOrdinaryCpu] bank build refused ticket={:?} INSTALL_released={} reason={}",t.ticket,released,reason);
}

/// WP5b: the one INSTALL release site for CPU tracks after their first native effect. Every
/// terminal path builds the `transition::Outcome` that names it; the lease travels inside the
/// outcome, so a path can neither release twice nor forget to release, and this emits the single
/// `[Txn] outcome=` line the Eden rows grep.
fn settle_outcome(outcome:Outcome<InstallToken>,ticket:Ticket,loader:Option<u8>,published:bool)->bool {
    let name=outcome.name();let reason=outcome.reason();
    let released=finish_install(outcome.into_lease(),name);
    trace!("[Txn] outcome={} role=cpu ticket={:?} reason={} loader={:?} published={} INSTALL_released={} INSTALL_active={}",
        name,ticket,reason,loader,published,released,INSTALL.active());
    released
}
/// WP5b: a refusal before any native effect (preflight/submit): nothing to compensate, the lease
/// comes straight back (`transition::Refusal`).
fn settle_refusal(refusal:Refusal<InstallToken>,ticket:Option<Ticket>)->bool {
    let released=finish_install(refusal.lease,refusal.reason);
    trace!("[Txn] outcome=Refused role=cpu ticket={:?} reason={} INSTALL_released={} INSTALL_active={}",
        ticket,refusal.reason,released,INSTALL.active());
    released
}
fn refused_before_submit(token:InstallToken,reason:&'static str)->bool {
    settle_refusal(Refusal {reason,lease:token},None)
}
/// `kind` is the delivered fighter (the transaction's target or the bank's live member), never
/// `+0x18[0]`: a PinCell0 window holds Kirby or Solo Popo there whatever member is live.
fn receipt_of(now:&native::Snapshot,kind:u32)->ReadyReceipt {
    ReadyReceipt {identity:TxnIdentity {entry:now.binding.entry,owner:now.binding.owner,epoch:now.binding.epoch,
        header:now.header,descriptor:now.descriptor,index:now.index,..TxnIdentity::ZERO},
        kind}
}
/// WP5b: a committed track whose native side cannot be adopted enters a named recovery exactly
/// once (`AwaitDestruction`: INSTALL stays owned until exact destruction, as before) instead of
/// an anonymous `Refused` stall — the DEFECT #2 shape `phase=Refused loader=7 INSTALL_active=true`.
fn note_recovering(t:&mut Track,reason:&'static str,loader:Option<u8>)->Option<RecoveringNote> {
    if t.recovering.is_some() {return None;}
    t.recovering=Some(reason);
    Some(RecoveringNote {ticket:t.ticket,reason,loader,published:t.gate.published()})
}
fn trace_recovering(note:Option<RecoveringNote>) {
    if let Some(n)=note {
        trace!("[Txn] recovering role=cpu ticket={:?} how=AwaitDestruction reason={} loader={:?} published={} INSTALL_active={}",
            n.ticket,n.reason,n.loader,n.published,INSTALL.active());
    }
}

/// Wrapper ownership is separate from the observer/service callback's Rust early return.
pub(super) unsafe fn enter_native(entry:*mut u8)->bool {
    let mut s=STATE.lock();
    let Some(t)=s.track.as_mut().filter(|t|t.ticket.entry==entry as usize) else{return true;};
    if t.installing {return false;} // Suppress a same-entry callback nested inside INSTALL.
    if !super::mii_ordinary_player::native::span(entry as usize,0x5a88,false) || epoch()!=t.ticket.epoch {
        t.gate.refuse();return false;
    }
    t.gate.enter(t.ticket,read::<u8>(entry,0x591c))
}
pub(super) unsafe fn leave_native(entry:*mut u8) {
    let event={
        let mut s=STATE.lock();
        s.track.as_mut().filter(|t|t.ticket.entry==entry as usize).and_then(|t| {
            let loader=read::<u8>(entry,0x591c);
            t.gate.leave(t.ticket,loader);
            // WP5b / DEFECT #2: the native loader refused the request (>=7) before publication and
            // this track is not the D-PTA1b native continuation: name the recovery once.
            let note=if loader>=7 && matches!(t.gate.phase(),Phase::Refused) && !t.gate.published() && !t.gate.native_only() {
                note_recovering(t,"native loader refused the request before publication",Some(loader))
            } else {None};
            matches!(t.gate.phase(),Phase::Refused|Phase::Departed)
                .then_some((t.ticket,t.gate.phase(),loader,t.gate.published(),note))
        })
    };
    // This executes after the original service actually returned through its native epilogue.
    // Subsequent refused calls never enter native and cannot flood this event.
    if let Some((ticket,phase,loader,published,note))=event {
        trace!("[MiiOrdinaryCpu] native_return ticket={:?} phase={:?} loader={} published={} INSTALL_active={}",
            ticket,phase,loader,published,INSTALL.active());
        trace_recovering(note);
    }
}
pub(super) fn tracked(entry:usize)->bool {
    STATE.lock().track.as_ref().is_some_and(|t|t.ticket.entry==entry)
}
/// The tracked request's staged descriptor when it carries a Mii payload, and whether it is the
/// same-class retained-O arm (U5: the gate's configure-skip writer reads it; cloned under STATE).
pub(super) fn mii_payload_descriptor(entry:usize)->Option<([u8;0x70],bool)> {
    STATE.lock().track.as_ref().filter(|t|t.ticket.entry==entry && t.publish.is_some())
        .map(|t|(t.descriptor,t.same_class.is_some()))
}
/// `installed`: the configure-equivalent words the gate wrote into the selected O on the skip path
/// (U5, W-M2-4); the publication proof admits exactly them (`ExpectedMutation::ConfigureSkipped`).
pub(super) unsafe fn prequeue(entry:usize,selected:usize,
    installed:Option<crate::engine::swap::identity_view::ConfiguredMiiWords>)->bool {
    let track={
        let s=STATE.lock();
        let Some(t)=s.track.as_ref().filter(|t|t.ticket.entry==entry) else{return true;};
        if !t.gate.may_publish(t.ticket,6) {drop(s);refuse(entry,"duplicate/reentrant gate");return false;}
        t.clone()
    };
    // WP-E (U14): the CPU Mii publication writes native records/scalars; it runs in Training and
    // waiting rooms only. A refusal is the ordinary prequeue refusal (forward continuation follows).
    if !crate::runtime::roster::scope_gate::admitted("mii_ordinary_cpu::prequeue") {
        refuse(entry,"publication outside Training/waiting rooms (scope)");return false;
    }
    let allowed=installed.map_or(crate::engine::mii::identity::ExpectedMutation::None,
        |w|crate::engine::mii::identity::ExpectedMutation::ConfigureSkipped {index:w.index,tokens:w.tokens});
    let mut evidence=None;
    let result=if track.same_class.is_some() {
        native::publish_same_class(&track,selected,&mut evidence)
    } else {native::publish(&track,selected,&mut evidence,allowed).map(|()|false)};
    if let Some(e)=evidence {
        trace!("[MiiOrdinaryCpu] prequeue ticket={:?} selected={:#x} initialized={} header={:x?} Oindex={} Otokens={:x?} task={:#x} outstanding={:?} Dindex={} rebuild={} current={:?}",
            track.ticket,e.selected,e.initialized,e.header,e.o_index,e.o_tokens,e.task,e.outstanding,e.d_index,e.rebuild,e.before);
    }
    match result {
        Ok(retained_o)=>{
            trace!("[MiiOrdinaryCpu] published ticket={:?} target={:#x} O={:#x} index={} retained_same_class_O={} native_resources_untouched=true",
                track.ticket,track.reload_target().kind,selected,track.before.binding.record_index,retained_o);
            true
        }
        Err(reason)=>{refuse(entry,reason);false}
    }
}
pub(super) fn refuse(entry:usize,reason:&str) {
    let mut s=STATE.lock();
    let event=s.track.as_mut().filter(|t|t.ticket.entry==entry).map(|t| {
        t.gate.refuse();(t.ticket,t.gate.phase(),t.gate.published())
    });
    drop(s);
    if let Some((ticket,phase,published))=event {
        trace!("[MiiOrdinaryCpu] refused ticket={:?} phase={:?} published={} INSTALL_active={} reason={}",
            ticket,phase,published,INSTALL.active(),reason);
    }
}
/// D-PTA1b, generalised by WORKAROUND-DECISIONS row 7 (operator-approved root fix): a prequeue
/// refusal after `reload_at_pose` must not strand the entry at loader 6 with its window already
/// destroyed, so every unpublished refused track continues natively — the staged descriptor is what
/// the native state-6 tail installs (a Mii payload installs with the native-current Mii rows, its
/// publication skipped); the track stays `Refused`, is never published, and `service` releases it
/// as `NativeSettledUnowned` when native settles (loader 14). Eden E2 validates the Mii cases.
pub(super) fn continue_natively(entry:usize)->bool {
    let mut s=STATE.lock();
    let event=s.track.as_mut().filter(|t|t.ticket.entry==entry).and_then(|t| {
        t.gate.continue_natively()
            .then_some((t.ticket,t.reload_target().kind,t.bank,t.publish.is_some() || t.same_class.is_some()))
    });
    drop(s);
    if let Some((ticket,target,bank,mii_payload))=event {
        trace!("[MiiOrdinaryCpu] refusal continues natively ticket={:?} target={:#x} bank_build={} INSTALL_active={}",
            ticket,target,bank,INSTALL.active());
        // WP5b: the forward continuation (`RecoveryPlan::{PLAIN_KIND, MII_PAYLOAD}.late_mismatch`);
        // settles in `service` as `NativeSettledUnowned` once the loader is idle.
        trace!("[Txn] recovering role=cpu ticket={:?} how=NativeContinue reason=prequeue refused; staged descriptor installs natively target={:#x} mii_payload={} INSTALL_active={}",
            ticket,target,mii_payload,INSTALL.active());
        true
    } else {false}
}
/// Capture the current qualified owner, including already committed helper/P1
/// changes. A missing receipt never alters the generic load or grants authority.
#[inline(never)]
pub(super) unsafe fn begin_generic(owned:ReloadOwner,token:InstallToken,descriptor:&[u8;0x70]) {
    if !enabled() || !owned.permits(token) {return;}
    let entry=owned.entry;
    let pending={
        let mut s=STATE.lock();
        s.generic=None;
        let busy=s.departed || s.busy() || s.request.is_some() || s.reservation.held();
        s.owner.as_ref().filter(|o|o.origin.binding.entry==entry as usize).map(|o|(
            o.origin.original_kind,o.expected,o.live,
            busy || o.origin_saved.is_some() || o.live.target.saved().is_some()))
    };
    let Some((original_kind,expected,live,busy))=pending else {return;};
    if busy || MiiClass::from_kind(descriptor_kind(descriptor)).is_some() {
        note("generic CPU begin not recorded: owned transaction or Mii target");return;
    }
    let before=match native::snapshot(entry as usize,epoch(),original_kind) {
        Ok(now) if native::same_owned(&now,&expected,false) && now.index==expected.index=>now,
        Ok(_)=>{note("generic CPU began from an unqualified owner state");return;}
        Err(reason)=>{note(reason);return;}
    };
    if !owned.permits(token) {return;}
    let mut s=STATE.lock();
    if !scene::PRACTICE.owns(owned.origin) || !INSTALL.owns(token) || s.departed || s.busy() || s.request.is_some() || s.reservation.held()
        || epoch()!=before.binding.epoch
        || !s.owner.as_ref().is_some_and(|o|o.expected==expected && o.live==live) {
        drop(s);note("generic CPU begin retired");return;
    }
    s.generic=Some(Generic {token,before,expected,live,descriptor:*descriptor});
}
#[inline(never)]
pub(super) fn cancel_generic(token:InstallToken) {
    let mut state=STATE.lock();
    if state.generic.as_ref().is_some_and(|generic|generic.token==token) {state.generic=None;}
}

pub(super) unsafe fn complete_generic(entry:*mut u8,token:InstallToken,kind:u32,cursor:Option<usize>) {
    if !enabled() {return;}
    let generic={
        let mut s=STATE.lock();
        if s.generic.as_ref().is_some_and(|g|g.token==token && g.before.binding.entry==entry as usize) {
            s.generic.take()
        } else {None}
    };
    let Some(g)=generic else {return;};
    match native::generic_completed(&g,kind,cursor) {
        Ok(now)=>trace!("[MiiOrdinaryCpu] generic CPU owner committed kind={:#x} index={} cursor={:?}",
            kind,now.index,cursor),
        Err(reason)=>trace!("[MiiOrdinaryCpu] generic CPU commit refused; owner unchanged reason={}",reason),
    }
}
pub(super) fn scene_changed() {
    publish_admission(crate::engine::swap::cycle_members::NO_MII);
    let mut s=STATE.lock();s.capture=false;s.menu_valid=false;s.catalog=None;s.request=None;s.replay_result=None;s.recapture_log=None;
    s.departed=true;s.generic=None;s.restore=None;
    // A pending bank switch observes departed and settles without publication.
    if let Some(t)=s.track.as_mut(){t.gate.depart();}
    // A completed or returned transaction still retains native G1 until exact destruction.
    if !s.reservation.held() {s.owner=None;s.departed=false;}
}
pub(super) fn on_destroy(entry:*const u8) {
    let token={
        let mut s=STATE.lock();
        if s.generic.as_ref().is_some_and(|g|g.before.binding.entry==entry as usize) {s.generic=None;}
        let exact=s.owner.as_ref().is_some_and(|o|o.origin.binding.entry==entry as usize);
        if exact {load_dropped();s.owner=None;s.request=None;s.restore=None;s.replay_result=None;s.capture=false;s.menu_valid=false;s.recapture_log=None;s.reservation.retire(true);s.departed=false;}
        if let Some(b)=s.bank.filter(|b|b.ticket.entry==entry as usize) {
            s.bank=None;load_dropped();
            let released=settle_outcome(Outcome::Destroyed {reason:"ordinary CPU1 bank switch destructor",lease:b.token},
                b.ticket,None,true);
            trace!("[MiiOrdinaryCpu] destroyed bank ticket={:?} INSTALL_released={} cleanup_writes=false",
                b.ticket,released);
        }
        if s.track.as_ref().is_some_and(|t|t.ticket.entry==entry as usize) {
            load_dropped();
            s.track.take().map(|t|(t.token,t.ticket,t.gate.phase(),t.gate.published(),t.recovering))
        } else {None}
    };
    for id in [1,4] {super::mii_ordinary_player::native::retire_authority(id,entry as usize);}
    if let Some((token,ticket,phase,published,recovering))=token {
        // A recovering track ends here with the reason it was waiting on.
        let released=settle_outcome(Outcome::Destroyed {reason:recovering.unwrap_or("ordinary CPU1 exact destructor"),lease:token},
            ticket,None,published);
        trace!("[MiiOrdinaryCpu] destroyed ticket={:?} phase={:?} INSTALL_released={} cleanup_writes=false",
            ticket,phase,released);
    }
}
