/// Kinds only; exact Mii configuration, forms and cycle cursor are not restored.
#[derive(Default)]
pub struct EditorReturn {
    targets: [Option<u32>; 2],
    observed: [bool; 2],
}

impl EditorReturn {
    pub const fn new() -> Self {
        Self { targets: [None; 2], observed: [false; 2] }
    }

    pub fn arm(&mut self, targets: [Option<u32>; 2]) {
        self.targets = targets;
        self.observed = [false; 2];
    }

    pub fn scene_changed(&mut self) {
        for role in 0..2 {
            if self.observed[role] {
                self.targets[role] = None;
            }
        }
    }

    pub fn observe(&mut self, role: usize, kind: u32) -> Option<u32> {
        let target = self.targets[role]?;
        self.observed[role] = true;
        if target == kind {
            self.targets[role] = None;
            None
        } else {
            Some(target)
        }
    }

    pub fn accepted(&mut self, role: usize, target: u32) {
        if self.targets[role] == Some(target) {
            self.targets[role] = None;
        }
    }
}
