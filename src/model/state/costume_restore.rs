/// A state-owned palette restore interrupts a take only after roster admission.
pub fn recording_blocks_swap(saved_costume: bool, recording: bool) -> bool {
    recording && !saved_costume
}

pub fn admit_load_swap(request: impl FnOnce() -> bool, on_accepted: impl FnOnce()) -> bool {
    let accepted = request();
    if accepted { on_accepted(); }
    accepted
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fighter {
    pub entry: usize,
    pub body: u32,
    pub kind: i32,
    pub costume: Option<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Reload { role: usize, kind: u32, costume: u8 },
    Ready,
    Refused,
}

/// Freeze both bodies before asking the roster to change one. Only the role
/// being reloaded may replace its body, and it must return with the exact palette.
#[derive(Clone, Copy, Debug)]
pub struct Restore {
    fighters: [Fighter; 2],
    costumes: [Option<u8>; 2],
    reloading: Option<usize>,
}

impl Restore {
    pub fn new(fighters: [Fighter; 2], saved: [(i32, Option<u8>); 2]) -> Self {
        let costumes = std::array::from_fn(|role| {
            let (kind, costume) = saved[role];
            costume.filter(|_| kind == fighters[role].kind)
        });
        Self { fighters, costumes, reloading: None }
    }

    pub fn reloading(&self) -> Option<(usize, u32, u8)> {
        let role = self.reloading?;
        Some((role, self.fighters[role].kind as u32, self.costumes[role]?))
    }

    pub fn matches_reload(&self, role: usize, entry: usize, kind: u32, costume: u8) -> bool {
        self.reloading() == Some((role, kind, costume)) && self.fighters[role].entry == entry
    }

    /// Call after the roster reports the pending reload has settled.
    pub fn step(&mut self, live: [Fighter; 2]) -> Step {
        for (role, (before, now)) in self.fighters.iter().zip(live).enumerate() {
            if before.entry != now.entry || before.kind != now.kind
                || (self.reloading != Some(role) && *before != now)
                || (self.costumes[role].is_some() && now.costume.is_none())
            {
                return Step::Refused;
            }
        }
        if let Some(role) = self.reloading.take() {
            if live[role].costume != self.costumes[role] {
                return Step::Refused;
            }
            self.fighters[role] = live[role];
        }
        for (role, (wanted, fighter)) in self.costumes.into_iter().zip(live).enumerate() {
            if let Some(costume) = wanted.filter(|wanted| Some(*wanted) != fighter.costume) {
                self.reloading = Some(role);
                return Step::Reload { role, kind: fighter.kind as u32, costume };
            }
        }
        Step::Ready
    }
}
