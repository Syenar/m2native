//! Path handle and animation FSM state logic.
//! See docs/simulation.md §2.4 (PathHandle) and §5.6-5.7 (eFsm).

/// PathHandle state / command values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Cmd {
    #[default]
    Stop = 0,
    Rotate = 1,
    Move = 2,
}

pub mod status {
    pub const FOUND: u32 = 2;
    pub const NOT_FOUND: u32 = 4;
    pub const MOVING: u32 = 8;
    pub const DONE: u32 = 0x10;
    pub const FAILED: u32 = 0x20;
}

/// `m2PathStruckCount`: repaths in a row before the move fails.
pub const PATH_STRUCK_COUNT: u32 = 5;

#[derive(Debug, Clone, Default)]
pub struct PathHandle {
    pub state: Cmd,
    pub command: Cmd,
    /// Only 0 and 2 are ever assigned.
    pub phase: u8,
    pub status: u32,
    pub repath_request: bool,
    pub repath_count: u32,
    /// -1 = disabled.
    pub arrive_radius: f32,
}

/// What `Update` decided to do this quant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    None,
    Failed,
    Rotate,
    Move,
}

impl PathHandle {
    pub fn new() -> Self {
        PathHandle { arrive_radius: -1.0, ..Default::default() }
    }

    fn reset(&mut self) {
        self.command = Cmd::Stop;
        self.state = Cmd::Stop;
        self.phase = 0;
        self.repath_count = 0;
    }

    /// `Done`: `(status & !0x28) | 0x10` (also clears FAILED).
    pub fn done(&mut self) {
        self.status = (self.status & !0x28) | status::DONE;
        self.reset();
    }

    /// `Fail`: `(status & !0x18) | 0x20` (the caller stops the animation).
    pub fn fail(&mut self) {
        self.status = (self.status & !0x18) | status::FAILED;
        self.reset();
    }

    /// `Update` (0x4bd150) gate. `rotate_applies` is whether `Rotate` had
    /// something to do (heading error over 1 degree toward the look-at point).
    pub fn update(&mut self, rotate_applies: bool) -> Step {
        if (self.state != Cmd::Stop && self.command == Cmd::Stop) || self.repath_count >= PATH_STRUCK_COUNT {
            self.fail();
            return Step::Failed;
        }
        // Rotate first; Move only if Rotate did not apply.
        if rotate_applies {
            return Step::Rotate;
        }
        if self.command == Cmd::Move { Step::Move } else { Step::None }
    }

    /// `MoveStep` phase 0: a motionless arming quant. Returns true if this
    /// quant was the arming one.
    pub fn arm(&mut self) -> bool {
        if self.phase == 0 {
            self.state = Cmd::Move;
            self.phase = 2;
            self.status |= status::MOVING;
            self.repath_count = 0;
            true
        } else {
            false
        }
    }

    /// The obstacle check blocked the next placement.
    pub fn blocked(&mut self) {
        self.repath_count += 1;
        self.repath_request = true;
    }

    /// Arrival test: `arrive_radius > 0.1 && d2 < r^2` (strict).
    pub fn arrived(&self, d2: f32) -> bool {
        self.arrive_radius > 0.1 && d2 < self.arrive_radius * self.arrive_radius
    }
}

/// One state of an animation FSM graph.
#[derive(Debug, Clone)]
pub struct State {
    pub name: String,
    pub tags: Vec<String>,
    /// Successors, from the state's `from` lines.
    pub next: Vec<usize>,
    pub enabled: bool,
}

/// `HandleRequest` search: breadth first from `current` to the nearest
/// enabled state carrying `tag`; successors are visited last to first. The
/// current state matches itself (it re-enters). Returns the path of states
/// after `current`, or None.
pub fn find_path(states: &[State], current: usize, tag: &str) -> Option<Vec<usize>> {
    let has = |i: usize| states[i].enabled && states[i].tags.iter().any(|t| t == tag);
    if has(current) {
        return Some(vec![current]);
    }
    let mut prev = vec![usize::MAX; states.len()];
    let mut seen = vec![false; states.len()];
    let mut q = std::collections::VecDeque::from([current]);
    seen[current] = true;
    while let Some(s) = q.pop_front() {
        for &n in states[s].next.iter().rev() {
            if seen[n] || !states[n].enabled {
                continue;
            }
            seen[n] = true;
            prev[n] = s;
            if has(n) {
                let mut path = vec![n];
                let mut c = s;
                while c != current {
                    path.push(c);
                    c = prev[c];
                }
                path.reverse();
                return Some(path);
            }
            q.push_back(n);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn done_and_fail_bits() {
        let mut p = PathHandle::new();
        p.command = Cmd::Move;
        assert!(p.arm());
        assert_eq!(p.status, status::MOVING);
        assert!(!p.arm());
        p.status |= status::FAILED | status::FOUND;
        p.done();
        assert_eq!(p.status, status::FOUND | status::DONE);
        assert_eq!((p.state, p.command, p.phase), (Cmd::Stop, Cmd::Stop, 0));
        p.status |= status::MOVING;
        p.fail();
        assert_eq!(p.status, status::FOUND | status::FAILED);
    }

    #[test]
    fn struck_and_stop_fail() {
        let mut p = PathHandle::new();
        p.command = Cmd::Move;
        for _ in 0..5 {
            p.blocked();
        }
        assert_eq!(p.update(false), Step::Failed);
        let mut p = PathHandle::new();
        p.state = Cmd::Move;
        assert_eq!(p.update(false), Step::Failed);
        let mut p = PathHandle::new();
        p.command = Cmd::Move;
        assert_eq!(p.update(false), Step::Move);
        p.arrive_radius = 0.5;
        assert!(p.arrived(0.2) && !p.arrived(0.25));
    }

    #[test]
    fn fsm_bfs() {
        let s = |n: &str, t: &[&str], next: Vec<usize>| State { name: n.into(), tags: t.iter().map(|x| x.to_string()).collect(), next, enabled: true };
        let mut g = vec![s("idle", &["idle"], vec![1, 2]), s("pose_to_walk", &[], vec![3]), s("walk_a", &["move"], vec![0]), s("walk", &["move"], vec![0])];
        // Successors visited last to first: walk_a (2) is found before pose_to_walk's walk.
        assert_eq!(find_path(&g, 0, "move"), Some(vec![2]));
        g[2].enabled = false;
        assert_eq!(find_path(&g, 0, "move"), Some(vec![1, 3]));
        assert_eq!(find_path(&g, 3, "move"), Some(vec![3]));
        assert_eq!(find_path(&g, 0, "attack"), None);
    }
}
