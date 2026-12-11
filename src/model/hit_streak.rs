//! An attack is one fighter motion plus its live damaging articles.

use core::fmt::{self, Write};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Motion {
    pub status: i32,
    pub kind: u64,
    pub frame: f32,
}

impl Motion {
    const EMPTY: Self = Self { status: 0, kind: 0, frame: 0.0 };

    pub fn practice(mut self) -> Self {
        let rapid = super::hash40::hash40("attack_100");
        if [rapid, super::hash40::hash40("attack_100_start"), super::hash40::hash40("attack_100_end")].contains(&self.kind) { (self.kind, self.frame) = (rapid, 0.0); }
        self
    }

    fn follows(self, before: Self) -> bool {
        self.status == before.status && self.kind == before.kind
            && !(self.frame <= 1.0 && before.frame >= 2.0)
    }
}

// The owned pool has 64 entries. Leave room for ArticleModule instances alongside it.
const WEAPONS: usize = 128;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Sample { Unseen, Seen, ImpactOnly }

#[derive(Clone, Copy)]
struct Projectile {
    id: u32,
    motion: u32,
    sample: Sample,
    attack: bool,
    hit: bool,
}

impl Projectile {
    const EMPTY: Self = Self { id: 0, motion: 0, sample: Sample::Unseen, attack: false, hit: false };

    fn occupied(self) -> bool { self.motion != 0 || self.sample == Sample::ImpactOnly }
}

struct Body {
    owner: Option<u32>,
    egg_spent: bool,
    egg_life: (u64, u32),
    motion: Motion,
    serial: u32,
    attack: bool,
    hit: bool,
    weapons: [Projectile; WEAPONS],
}

impl Body {
    const EMPTY: Self = Self {
        owner: None,
        egg_spent: false,
        egg_life: (0, 0),
        motion: Motion::EMPTY,
        serial: 1,
        attack: false,
        hit: false,
        weapons: [Projectile::EMPTY; WEAPONS],
    };

    fn has_weapon(&self, serial: u32) -> bool {
        self.weapons.iter().any(|weapon| weapon.motion == serial)
    }

    fn begin(&mut self, motion: Motion, attack: bool, held: u32) -> bool {
        let mut missed = false;
        if !motion.follows(self.motion) {
            missed = self.attack && !self.hit && held != self.serial && !self.has_weapon(self.serial);
            self.serial = self.serial.wrapping_add(1).max(1);
            self.egg_spent = false;
            (self.attack, self.hit) = (false, false);
        }
        self.motion = motion;
        if attack && !self.attack {
            self.arm(self.serial);
        }
        missed
    }

    fn arm(&mut self, serial: u32) {
        if serial == self.serial {
            self.attack = true;
        }
        for weapon in self.weapons.iter_mut().filter(|weapon| weapon.motion == serial) {
            weapon.attack = true;
        }
    }

    fn weapon_slot(&self, id: u32) -> Option<usize> {
        self.weapons.iter().position(|w| w.occupied() && w.id == id)
            .or_else(|| self.weapons.iter().position(|w| !w.occupied()))
    }

    fn expired_miss(&mut self, held: u32, mut live: impl FnMut(u32) -> bool) -> bool {
        let mut missed = false;
        for i in 0..self.weapons.len() {
            let weapon = self.weapons[i];
            if !weapon.occupied() {
                continue;
            }
            if weapon.sample == Sample::Seen {
                self.weapons[i].sample = Sample::Unseen;
            } else {
                if weapon.sample == Sample::ImpactOnly && live(weapon.id) { continue; }
                self.weapons[i] = Projectile::EMPTY;
                missed |= weapon.attack && !weapon.hit && weapon.motion != self.serial && weapon.motion != held && !self.has_weapon(weapon.motion);
            }
        }
        missed
    }

    fn family(&self, source: u32) -> Option<(u32, bool)> {
        if self.owner == Some(source) {
            Some((self.serial, self.attack && !self.hit))
        } else {
            self.weapons.iter().find(|w| w.motion != 0 && w.id == source).map(|w| (w.motion, !w.hit))
        }
    }

    fn mark_hit(&mut self, serial: u32) {
        if serial == self.serial {
            self.hit = true;
        }
        for weapon in self.weapons.iter_mut().filter(|weapon| weapon.motion == serial) {
            weapon.hit = true;
        }
    }

    fn credit(&mut self, source: u32, expected: Option<u32>) -> bool {
        let Some((serial, true)) = self.family(source) else { return false; };
        if expected.is_some_and(|s| s != serial) { return false; }
        self.mark_hit(serial);
        true
    }
}

pub struct Streak {
    enabled: bool,
    reserved: bool,
    current: u32,
    best: u32,
    bodies: [Body; 2],
    helper: Option<HelperReceipt>,
}

/// The move at contact pays for the disc; only its source's known family can earn Streak credit.
#[derive(Clone, Copy)]
pub struct DiscIssuer { pub source: u32, body: usize, serial: u32, family: u32 }

/// Practice identity and allowance when the geometry existed (not when the keeper reads it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RuledSample { body: usize, life: (u64, u32), serial: u32, fresh: bool }

/// Raw fighter evidence recorded beside all article pills in one simulation pass.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArticleMotion { pub fighter: u64, pub restore: u32, pub partner: Option<bool>, pub motion: Option<Motion> }

#[derive(Clone, Copy)]
pub struct RuledMoves { current: RuledSample, article: Option<u32> }

impl RuledSample {
    pub fn with_articles(self, prior: Option<Self>) -> RuledMoves {
        let article = prior.filter(|p| p.body == self.body && p.life == self.life && p.fresh
            && (p.serial != self.serial || self.fresh)).map(|p| p.serial);
        RuledMoves { current: self, article }
    }
}

impl RuledMoves {
    pub fn serial(self, source: u32) -> Option<u32> {
        if source == self.current.life.0 as u32 { self.current.fresh.then_some(self.current.serial) } else { self.article }
    }
}

#[derive(Clone, Copy)]
struct HelperReceipt { target: u64, life: (u64, u32), issuer: DiscIssuer, credit: bool }

pub struct PositiveDamage(());

impl PositiveDamage {
    pub fn checked(before: f32, increment: f32) -> Option<Self> {
        let after = before + increment;
        (before.is_finite() && after.is_finite() && after > before).then_some(Self(()))
    }
}

impl Streak {
    fn held_family(&self, body: usize) -> u32 {
        self.helper.filter(|h| h.credit && h.issuer.body == body && h.life == self.bodies[body].egg_life).map_or(0, |h| h.issuer.family)
    }

    /// The partner's native life can retire before its next body sample. Check before retaining or using a receipt.
    pub fn validate_helper(&mut self, target: u64, lives: &super::hitbox::FighterGenerations) {
        if self.helper.is_some_and(|h| h.target != target || !lives.is_current(super::hitbox::FighterLife::from_bits(h.life.0))) { self.helper = None; }
    }

    pub fn observe_helper(&mut self, (partner, fighter, restore): (bool, u64, u32), motion: Motion, target: u64,
        source: u32, damage: PositiveDamage, lives: &super::hitbox::FighterGenerations) {
        let body = self.begin_disc(partner, fighter, restore, motion, false);
        self.validate_helper(target, lives);
        self.helper_damage(target, body, source, damage);
    }

    pub fn helper_damage(&mut self, target: u64, body: usize, source: u32, _: PositiveDamage) {
        if self.bodies[body].owner != Some(source) { self.sample_projectile(body, source, true, || true); }
        if self.helper.is_some() || !self.egg_available(body) { return; }
        let b = &mut self.bodies[body];
        if self.enabled && b.owner == Some(source) && !b.attack { b.arm(b.serial); }
        let (family, credit) = if self.enabled { b.family(source).unwrap_or_default() } else { (0, false) };
        self.helper = Some(HelperReceipt { target, life: b.egg_life, issuer: DiscIssuer { body, source, serial: b.serial, family }, credit });
    }

    pub fn read_helper(&mut self, observing: bool, target: u64, poll: impl FnOnce(&mut Self) -> Option<(usize,u32)>) -> Option<DiscIssuer> {
        self.helper.filter(|h| h.target == target && h.life == self.bodies[h.issuer.body].egg_life).map(|h| h.issuer)
            .or_else(|| if observing { None } else { poll(self).map(|(body,id)| self.issuer(body, id)) })
    }

    /// Drain at the scoring boundary. A receipt holds its family open just like a live article;
    /// only an accepted winner of that family gets the credit. Never charge the current move by ID alone.
    pub fn finish_disc(&mut self, target_after: u64, event: super::eggs::TargetEvent, winner: Option<DiscIssuer>) {
        use super::eggs::TargetEvent::{Hit, Pending, Recovered, Miss};
        let mut paid = false;
        if let Some(h) = self.helper.filter(|h| winner.is_some() || h.target != target_after) {
            self.helper = None;
            let body = &mut self.bodies[h.issuer.body];
            if h.credit && body.egg_life == h.life {
                if winner.is_some_and(|w| w.body == h.issuer.body && w.family == h.issuer.family) {
                    body.mark_hit(h.issuer.family);
                    paid = true;
                } else if body.serial != h.issuer.family && !body.has_weapon(h.issuer.family) { self.current = 0; }
            }
        }
        if matches!(event, Hit | Pending) {
            let credit = paid || winner.is_some_and(|w| self.enabled && w.family != 0 && self.bodies[w.body].credit(w.source, Some(w.family)));
            if event == Pending { self.reserved = credit; } else if credit { self.increment(); }
        } else if event == Recovered { self.recover(); } else if event == Miss { self.miss(); }
    }
}

impl Streak {
    pub const EMPTY: Self = Self {
        enabled: false,
        reserved: false,
        current: 0,
        best: 0,
        bodies: [Body::EMPTY; 2],
        helper: None,
    };

    pub fn enabled(&self) -> bool {
        self.enabled
    }

    /// Fresh round (or Off). The best stays with the game for the session.
    pub fn restart(&mut self, enabled: bool) {
        self.helper = None;
        for body in &mut self.bodies {
            *body = Body::EMPTY;
        }
        (self.enabled, self.reserved, self.current) = (enabled, false, 0);
    }

    pub fn counts(&self) -> (u32, u32) {
        (self.current, self.best)
    }

    pub fn write(&self, out: &mut impl Write) -> fmt::Result {
        if self.enabled {
            write!(out, "  Streak {} (best {})", self.current, self.best)?;
        }
        Ok(())
    }

    /// Begin a sample for one of P1's bodies. A new motion closes the fighter's portion of its old attack.
    pub fn begin(&mut self, owner: u32, motion: Motion, attack: bool) -> usize {
        let index = self.bodies.iter().position(|body| body.owner == Some(owner))
            .or_else(|| self.bodies.iter().position(|body| body.owner.is_none()))
            .unwrap_or(0);
        self.begin_at(index, owner, motion, attack)
    }

    fn begin_at(&mut self, index: usize, owner: u32, motion: Motion, attack: bool) -> usize {
        let held = self.held_family(index);
        let body = &mut self.bodies[index];
        if body.owner != Some(owner) {
            *body = Body::EMPTY;
            body.owner = Some(owner);
        }
        if body.begin(motion, attack && self.enabled, held) && self.enabled {
            self.current = 0;
        }
        index
    }

    /// Attribute a weapon to the move that spawned it. Its first damaging frame can come after that motion ends.
    /// A weapon without a damaging frame opens no attempt by itself.
    pub fn projectile(&mut self, index: usize, id: u32, attacking: impl FnOnce() -> bool) {
        self.sample_projectile(index, id, false, attacking);
    }

    fn sample_projectile(&mut self, index: usize, id: u32, impact: bool, attacking: impl FnOnce() -> bool) {
        if !self.enabled {
            return;
        }
        let body = &mut self.bodies[index];
        let index = body.weapon_slot(id);
        let Some(index) = index else { return };
        let weapon = &mut body.weapons[index];
        // Native ownership proves the ID, not a spawning move. Later samples of this same ID add no birth evidence.
        if weapon.sample == Sample::ImpactOnly { return; }
        if weapon.motion == 0 {
            if impact { weapon.id = id; weapon.sample = Sample::ImpactOnly; return; }
            *weapon = Projectile { id, motion: body.serial, attack: body.attack, hit: body.hit, ..*weapon };
        }
        if impact && (self.helper.is_some() || body.egg_spent) { return; } // A skipped hit cannot arm a Streak attempt.
        weapon.sample = Sample::Seen;
        let serial = weapon.motion;
        if !weapon.attack && attacking() {
            body.arm(serial);
        }
    }

    pub fn end(&mut self, index: usize) {
        self.end_disc(index, |_| false);
    }

    pub fn end_disc(&mut self, index: usize, live: impl FnMut(u32) -> bool) {
        if !self.enabled { return; }
        let held = self.held_family(index);
        if self.bodies[index].expired_miss(held, live) { self.current = 0; }
    }

    pub fn begin_disc(&mut self, partner: bool, fighter: u64, restore: u32, motion: Motion, attack: bool) -> usize {
        let index = usize::from(partner);
        let b = &mut self.bodies[index];
        if self.helper.is_some_and(|h| h.life.1 != restore || h.issuer.body == index && h.life.0 != fighter) { self.helper = None; }
        if b.egg_life != (fighter, restore) || b.owner != Some(fighter as u32) {
            *b = Body { owner: Some(fighter as u32), egg_life: (fighter, restore), ..Body::EMPTY };
        }
        self.begin_at(index, fighter as u32, motion, attack)
    }

    /// Query during selection; spend only the winning issuer, independently of streak-family credit.
    pub fn egg_available(&self, body: usize) -> bool { !self.bodies[body].egg_spent }

    pub fn bound_egg_body(&self, life: super::hitbox::FighterLife, restore: u32) -> Option<(usize, bool)> {
        self.bodies.iter().enumerate().find(|(_, b)| b.owner == Some(life.id) && b.egg_life == (life.bits(), restore)).map(|(i,b)| (i, b.motion.status == super::eggs::ATTACK_AIR))
    }

    fn issuer(&self, body: usize, source: u32) -> DiscIssuer {
        let b = &self.bodies[body];
        DiscIssuer { source, body, serial: b.serial, family: if self.enabled { b.family(source).map_or(0, |f| f.0) } else { 0 } }
    }

    fn accept_disc(&mut self, issuer: DiscIssuer, melee: bool, depth: Option<f32>) -> (DiscIssuer, bool, Option<f32>) {
        let b = &mut self.bodies[issuer.body];
        if issuer.serial == b.serial { b.egg_spent = true; }
        (issuer, melee, depth)
    }

    pub fn ruled_sample(&self, body: usize) -> RuledSample {
        let b = &self.bodies[body];
        RuledSample { body, life: b.egg_life, serial: b.serial, fresh: !b.egg_spent }
    }

    pub fn ruled_keeper(&mut self, (partner, fighter, restore): (bool, u64, u32), raw: Option<ArticleMotion>, ids: impl Iterator<Item=u32>,
        current: impl FnOnce(&mut Self) -> Option<(u32, usize)>) -> Option<((u32, usize), RuledMoves)> {
        let raw = raw.filter(|r| r.fighter == fighter && r.restore == restore && r.partner.is_none_or(|p| p == partner));
        let prior = raw.and_then(|r| r.motion).map(|motion| {
            let body = self.begin_disc(partner, fighter, restore, motion, false);
            if self.enabled { for id in ids { self.projectile(body, id, || true); } }
            self.ruled_sample(body)
        });
        let owner = current(self)?; // Only now advance the same allowance to the keeper's move.
        let now = self.ruled_sample(owner.1);
        // Explicit fallback for an unreadable motion on a valid batch, never for a stale identity.
        let article = if raw.is_some_and(|r| r.motion.is_none()) { Some(now) } else { prior };
        Some((owner, now.with_articles(article)))
    }

    pub fn ruled_disc(&mut self, moves: RuledMoves, (id, depth): (u32, f32)) -> Option<(DiscIssuer, bool, Option<f32>)> {
        let serial = moves.serial(id)?;
        let issuer = DiscIssuer { serial, ..self.issuer(moves.current.body, id) };
        Some(self.accept_disc(issuer, id == moves.current.life.0 as u32, Some(depth)))
    }

    /// Preserve body, helper, article priority. A helper may carry the preceding move's serial.
    pub fn plain_disc(&mut self, body: usize, melee_depth: impl FnOnce() -> Option<f32>, helper: Option<DiscIssuer>, graded: bool,
        articles: impl FnOnce(bool) -> Option<(u32, f32)>) -> Option<(DiscIssuer, bool, Option<f32>)> {
        let fighter = self.bodies[body].owner?;
        let fresh = self.egg_available(body);
        if let Some(depth) = fresh.then(melee_depth).flatten() {
            return Some(self.accept_disc(self.issuer(body, fighter), true, Some(depth)));
        }
        let mut winner = helper.filter(|h| h.serial != self.bodies[h.body].serial || self.egg_available(h.body));
        let depth = super::eggs::other_break(graded, winner.is_some(), |deepest| {
            let (source, depth) = fresh.then(|| articles(deepest)).flatten()?;
            winner.get_or_insert_with(|| self.issuer(body, source));
            Some(depth)
        })?;
        Some(self.accept_disc(winner?, false, depth))
    }

    fn credit(&mut self, owner: u32, source: u32) -> bool {
        self.enabled && self.bodies.iter_mut().find(|body| body.owner == Some(owner))
            .is_some_and(|body| body.credit(source, None))
    }

    fn increment(&mut self) {
        self.current = self.current.saturating_add(1);
        self.best = self.best.max(self.current);
    }

    /// A scored target hit, using the actual damaging object and its P1 owner.
    pub fn hit(&mut self, owner: u32, source: u32) {
        if self.credit(owner, source) {
            self.increment();
        }
    }

    /// Mark the attack while it is still live. Score it only if recovery succeeds.
    pub fn defer(&mut self, owner: u32, source: u32) {
        self.reserved = self.credit(owner, source);
    }

    pub fn recover(&mut self) {
        if core::mem::take(&mut self.reserved) {
            self.increment();
        }
    }

    pub fn miss(&mut self) {
        (self.current, self.reserved) = (0, false);
    }
}

#[cfg(test)]
#[path = "hit_streak_tests.rs"]
mod tests;

#[cfg(test)]
mod egg_pending_tests {
    lib_unit_tests! {
    use super::*;

    #[test]
    fn reserved_attack_is_counted_on_return_even_after_its_weapon_expires() {
        let mut streak = Streak::EMPTY;
        streak.restart(true);
        let owner = 1;
        let body = streak.begin(owner, Motion { status: 1, kind: 1, frame: 1.0 }, true);
        streak.hit(owner, owner);
        let flight = Motion { status: 2, kind: 2, frame: 1.0 };
        streak.begin(owner, flight, true);
        streak.projectile(body, 99, || true);
        streak.defer(owner, 99);
        streak.begin(owner, Motion::EMPTY, false);
        streak.end(body);
        streak.end(body);
        assert_eq!(streak.counts(), (1, 1));
        streak.recover();
        assert_eq!(streak.counts(), (2, 2));
        streak.recover();
        assert_eq!(streak.counts(), (2, 2));
    }

    #[test]
    fn target_miss_clears_current_and_discards_reserved_credit() {
        let mut streak = Streak::EMPTY;
        streak.restart(true);
        let owner = 1;
        streak.begin(owner, Motion { status: 1, kind: 1, frame: 1.0 }, true);
        streak.hit(owner, owner);
        streak.begin(owner, Motion { status: 2, kind: 2, frame: 1.0 }, true);
        streak.defer(owner, owner);
        streak.miss();
        streak.recover();
        assert_eq!(streak.counts(), (0, 1));
    }
    }
}
