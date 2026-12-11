//! An attack is one fighter motion plus its live damaging articles.

use core::fmt::{self, Write};

#[derive(Clone, Copy)]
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

#[derive(Clone, Copy)]
struct Projectile {
    id: u32,
    egg_spent: bool,
    motion: u32,
    seen: bool,
    attack: bool,
    hit: bool,
}

impl Projectile {
    const EMPTY: Self = Self { id: 0, motion: 0, seen: false, attack: false, hit: false, egg_spent: false };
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
        self.weapons.iter().position(|w| (w.motion != 0 || w.egg_spent) && w.id == id)
            .or_else(|| self.weapons.iter().position(|w| w.motion == 0 && !w.egg_spent))
    }

    fn expired_miss(&mut self, held: u32, mut live: impl FnMut(u32) -> bool) -> bool {
        let mut missed = false;
        for i in 0..self.weapons.len() {
            let weapon = self.weapons[i];
            if weapon.motion == 0 && !weapon.egg_spent {
                continue;
            }
            if weapon.seen {
                self.weapons[i].seen = false;
            } else {
                self.weapons[i] = Projectile { id: weapon.id, egg_spent: weapon.egg_spent && live(weapon.id), ..Projectile::EMPTY };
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

    fn credit(&mut self, source: u32) -> bool {
        let Some((serial, true)) = self.family(source) else { return false; };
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

/// Source as it existed at contact. A projectile's full object ID names its lifetime;
/// only a fighter's allowance is renewed by advancing the owning body's move serial.
#[derive(Clone, Copy)]
pub struct DiscIssuer { pub source: u32, serial: u32 }

#[derive(Clone, Copy)]
pub struct HelperReceipt { target: u64, life: (u64, u32), issuer: DiscIssuer, credit: bool }

impl HelperReceipt {
    pub fn positive(before: f32, increment: f32) -> bool {
        let after = before + increment;
        before.is_finite() && after.is_finite() && after > before
    }
}

impl Streak {
    fn held_family(&self, body: usize) -> u32 {
        self.helper.filter(|h| h.credit && h.life == self.bodies[body].egg_life).map_or(0, |h| h.issuer.serial)
    }

    pub fn helper_damage(&mut self, target: u64, body: usize, source: u32, change: (f32, f32)) {
        if !HelperReceipt::positive(change.0, change.1) || self.helper.is_some() || !self.egg_available(body, source, false) { return; }
        if self.bodies[body].owner != Some(source) { self.projectile(body, source, || true); }
        let b = &self.bodies[body];
        let (serial, credit) = b.family(source).unwrap_or_default();
        self.helper = Some(HelperReceipt { target, life: b.egg_life, issuer: DiscIssuer { source, serial }, credit: self.enabled && credit });
    }

    pub fn read_helper(&self, observing: bool, target: u64, body: usize, poll: impl FnOnce() -> Option<u32>) -> Option<DiscIssuer> {
        if observing { self.helper.filter(|h| h.target == target && h.life == self.bodies[body].egg_life).map(|h| h.issuer) }
        else { poll().map(|id| self.issuer(body, id)) }
    }

    /// Drain at the scoring boundary. A receipt holds its family open just like a live article;
    /// only an accepted winner of that family gets the credit. Never charge the current move by ID alone.
    pub fn finish_disc(&mut self, target_after: u64, event: super::eggs::TargetEvent, winner: Option<(usize, DiscIssuer)>) {
        use super::eggs::TargetEvent::{Hit, Pending, Recovered, Miss};
        let mut paid = false;
        if let Some(h) = self.helper.filter(|h| winner.is_some() || h.target != target_after) {
            self.helper = None;
            if let Some(b) = self.bodies.iter_mut().position(|b| b.owner.is_some() && b.egg_life == h.life).filter(|_| h.credit) {
                let body = &mut self.bodies[b];
                if winner.is_some_and(|(i, w)| i == b && w.serial == h.issuer.serial) {
                    body.mark_hit(h.issuer.serial);
                    paid = true;
                } else if body.serial != h.issuer.serial && !body.has_weapon(h.issuer.serial) { self.current = 0; }
            }
        }
        if matches!(event, Hit | Pending) {
            let credit = paid || winner.is_some_and(|(i,w)| self.enabled && !self.rolled(i,w) && self.bodies[i].credit(w.source));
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
        if !self.enabled {
            return;
        }
        let body = &mut self.bodies[index];
        let index = body.weapon_slot(id);
        let Some(index) = index else { return };
        let weapon = &mut body.weapons[index];
        if weapon.motion == 0 {
            *weapon = Projectile { id, motion: body.serial, seen: true, attack: body.attack, hit: body.hit, egg_spent: weapon.egg_spent };
        }
        weapon.seen = true;
        let serial = weapon.motion;
        if !weapon.attack && attacking() {
            body.arm(serial);
        }
    }

    pub fn end(&mut self, index: usize) {
        if self.enabled { self.end_disc(index, |_| false); }
    }

    pub fn end_disc(&mut self, index: usize, live: impl FnMut(u32) -> bool) {
        let held = self.held_family(index);
        if self.bodies[index].expired_miss(held, live) && self.enabled { self.current = 0; }
    }

    pub fn begin_disc(&mut self, partner: bool, fighter: u64, restore: u32, motion: Motion, attack: bool) -> usize {
        let index = usize::from(partner);
        let b = &mut self.bodies[index];
        if self.helper.is_some_and(|h| h.life.1 != restore || h.life == b.egg_life && b.owner.is_some() && h.life.0 != fighter) { self.helper = None; }
        if b.egg_life != (fighter, restore) || b.owner != Some(fighter as u32) {
            *b = Body { owner: Some(fighter as u32), egg_life: (fighter, restore), ..Body::EMPTY };
        }
        self.begin_at(index, fighter as u32, motion, attack)
    }

    /// Query during selection; spend only the winning issuer, independently of streak-family credit.
    pub fn egg_available(&mut self, index: usize, source: u32, spend: bool) -> bool {
        let b = &mut self.bodies[index];
        let mark = if b.owner == Some(source) { &mut b.egg_spent } else {
            let Some(i) = b.weapon_slot(source) else { return true; }; // Full pool: keep the untracked article eligible.
            let w = &mut b.weapons[i];
            if spend { w.id = source; }
            &mut w.egg_spent
        };
        let available = !*mark;
        *mark |= spend;
        available
    }

    pub fn issuer(&self, body: usize, source: u32) -> DiscIssuer {
        let b = &self.bodies[body];
        DiscIssuer { source, serial: if self.helper.is_some() && b.owner != Some(source) { b.family(source).map_or(0, |f| f.0) } else { b.serial } }
    }

    pub fn rolled(&self, body: usize, issuer: DiscIssuer) -> bool {
        self.bodies[body].owner == Some(issuer.source) && issuer.serial != self.bodies[body].serial
    }

    fn accept_disc(&mut self, body: usize, issuer: DiscIssuer, melee: bool, depth: Option<f32>) -> (DiscIssuer, bool, Option<f32>) {
        if !self.rolled(body, issuer) { self.egg_available(body, issuer.source, true); }
        (issuer, melee, depth)
    }

    pub fn ruled_disc(&mut self, body: usize, contact: (u32, f32)) -> (DiscIssuer, bool, Option<f32>) {
        let (id, depth) = contact;
        self.accept_disc(body, self.issuer(body, id), self.bodies[body].owner == Some(id), Some(depth))
    }

    /// Preserve body, helper, article priority. A helper may carry the preceding move's serial.
    pub fn plain_disc(&mut self, body: usize, melee_depth: impl FnOnce() -> Option<f32>, helper: Option<DiscIssuer>, graded: bool,
        articles: impl FnOnce(bool, &mut dyn FnMut(u32) -> bool) -> Option<(u32, f32)>) -> Option<(DiscIssuer, bool, Option<f32>)> {
        let fighter = self.bodies[body].owner?;
        if let Some(depth) = self.egg_available(body, fighter, false).then(melee_depth).flatten() {
            return Some(self.accept_disc(body, self.issuer(body, fighter), true, Some(depth)));
        }
        let mut winner = helper.filter(|&h| self.rolled(body, h) || self.egg_available(body, h.source, false));
        let depth = super::eggs::other_break(graded, winner.is_some(), |deepest| {
            let (source, depth) = articles(deepest, &mut |id| self.egg_available(body, id, false))?;
            winner.get_or_insert(self.issuer(body, source));
            Some(depth)
        })?;
        Some(self.accept_disc(body, winner?, false, depth))
    }

    fn credit(&mut self, owner: u32, source: u32) -> bool {
        self.enabled && self.bodies.iter_mut().find(|body| body.owner == Some(owner))
            .is_some_and(|body| body.credit(source))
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
