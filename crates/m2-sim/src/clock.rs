//! Game clock: `xScene::eQuantControl` (scene.dll) driven by
//! `Game::Application::Working`/`Quant` (Majesty2.exe 0x403660/0x403560).
//!
//! One simulation step ("quant") runs per rendered frame, with a variable
//! length. The frame time is truncated to whole milliseconds and clamped to
//! 1..=100. The game layer then caps it at 70, and it is scaled by the
//! speed factor. The step length in seconds (`delta`) is an `f32`. Game time
//! in milliseconds advances by `trunc(delta * 1000)`. The original evaluates
//! that on the x87 at 53-bit precision, so a 33 ms step advances 32 ms. That
//! quirk is reproduced here, and the recorded run confirms it.

/// `0.001f` as stored in scene.dll (0x3A83126F).
const MS_TO_S: f32 = 0.001;

/// One entry of the speed stack (`+0x24`): the speed ramps towards `target`
/// by `rate` per quant.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct SpeedEntry {
    pub id: u32,
    pub target: f32,
    pub rate: f32,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
pub struct QuantControl {
    /// Game time in milliseconds (`+0x40`).
    pub time_ms: u32,
    /// Current speed scale (`+0x44`), ramped towards the top of the stack.
    pub speed: f32,
    /// Last quant length in milliseconds (`+0x48`).
    pub quant_ms: i32,
    /// Step length in seconds (`eQuantImpl::delta`), read by every system.
    pub delta: f32,
    pub stack: Vec<SpeedEntry>,
    /// Owners of the current pause (`+0x34`); paused while non-empty.
    pub pauses: std::collections::BTreeSet<u32>,
}

impl Default for QuantControl {
    fn default() -> Self {
        QuantControl { time_ms: 0, speed: 1.0, quant_ms: 1, delta: 0.001, stack: Vec::new(), pauses: Default::default() }
    }
}

/// `trunc` as MSVC's `_ftol2` does it: toward zero.
fn ftol(x: f64) -> i64 {
    x.trunc() as i64
}

impl QuantControl {
    pub fn paused(&self) -> bool {
        !self.pauses.is_empty()
    }
    pub fn begin_pause(&mut self, id: u32) {
        self.pauses.insert(id);
    }
    pub fn end_pause(&mut self, id: u32) {
        self.pauses.remove(&id);
    }

    /// `DeltaQuants(ms)` (scene.dll 0x100c9a40).
    pub fn delta_quants(&mut self, ms: i32) {
        let q = ftol(ms as f64 * self.speed as f64).clamp(1, 1000) as i32;
        self.quant_ms = q;
        self.delta = (q as f64 * MS_TO_S as f64) as f32;
    }

    /// `NextQuant()` (scene.dll 0x100c9de0): ramp the speed, then advance
    /// the game time. Returns the advance in milliseconds.
    pub fn next_quant(&mut self) -> u32 {
        self.speed_update();
        let adv = ftol(self.delta as f64 * 1000.0) as u32;
        self.time_ms = self.time_ms.wrapping_add(adv);
        adv
    }

    /// `SpeedUpdate` (0x100c9bd0): one ramp step towards the top target.
    fn speed_update(&mut self) {
        let Some(top) = self.stack.last().copied() else { return };
        if (self.speed - top.target).abs() > 1e-5 {
            let next = self.speed + top.rate;
            let past = if top.rate >= 0.0 { next >= top.target } else { next <= top.target };
            self.speed = if past { top.target } else { next };
        }
    }

    /// `BeginSpeed(id, target, quants)`: ramp to `target` over `quants` steps.
    pub fn begin_speed(&mut self, id: u32, target: f32, quants: f32) {
        self.stack.retain(|e| e.id != id);
        let rate = (target - self.speed) / quants.max(1.0);
        self.stack.push(SpeedEntry { id, target, rate });
    }

    /// One frame of the game loop from the frame's real elapsed time
    /// (`Game::Application::Working` and `Quant`, single player). Returns the
    /// game-time advance, which is 0 while paused.
    pub fn frame(&mut self, real_elapsed_ms: f64) -> u32 {
        let ms = ftol(real_elapsed_ms).clamp(1, 100) as i32;
        let ms = ms.min(70);
        self.delta_quants(ms);
        if self.paused() {
            return 0;
        }
        self.next_quant()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quirk_values_match_the_spec() {
        let mut odd = Vec::new();
        for q in 1..=1000 {
            let mut c = QuantControl::default();
            c.delta_quants(q);
            if c.next_quant() != q as u32 {
                odd.push(q);
            }
        }
        assert_eq!(odd, [33, 66, 132, 147, 257, 264, 294, 505, 514, 528, 551, 565, 588]);
    }
}
