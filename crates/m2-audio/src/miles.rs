//! The parts of Miles Sound System 7.2g (mss32.dll, image base 0x21100000)
//! that decide what a positioned sound sounds like, as mss.dll drives them:
//! distance attenuation, angle-weighted speaker panning and the 11-bit gain
//! steps of the mixer.
//!
//! The x87 code keeps intermediates in registers; here they are computed in
//! f64 and rounded to f32 wherever the original stores a float.

pub type Vec3 = [f32; 3];

/// The tolerance Miles uses everywhere in its 3-D code.
pub const EPS: f32 = 0.0001;
/// `3.1415927f` (0x2115c1e0).
const PI_F32: f32 = std::f32::consts::PI;

/// Speaker directions Miles assigns at driver open (0x21133be0), in listener
/// space (x right, y up, z forward). Stereo is what `use_system_settings`
/// gives on a two-speaker system.
pub const STEREO: [Vec3; 2] = [[-0.707_106_77, 0.0, 0.707_106_77], [0.707_106_77, 0.0, 0.707_106_77]];
pub const MONO: [Vec3; 1] = [[0.0, 0.0, 1.0]];
/// The falloff power passed to `AIL_set_speaker_configuration` at open.
pub const DEFAULT_FALLOFF_POWER: f32 = 3.0;

fn len3(v: Vec3) -> f32 {
    let (x, y, z) = (v[0] as f64, v[1] as f64, v[2] as f64);
    (x * x + y * y + z * z).sqrt() as f32
}

fn scale(v: Vec3, s: f64) -> Vec3 {
    [(v[0] as f64 * s) as f32, (v[1] as f64 * s) as f32, (v[2] as f64 * s) as f32]
}

/// Normalise when longer than [`EPS`], else leave alone (0x21103ec0).
fn normalize_if(v: Vec3) -> Vec3 {
    let l = len3(v);
    if l > EPS {
        scale(v, 1.0 / l as f64)
    } else {
        v
    }
}

fn dot(a: Vec3, b: Vec3) -> f32 {
    (a[2] as f64 * b[2] as f64 + a[1] as f64 * b[1] as f64 + a[0] as f64 * b[0] as f64) as f32
}

/// `a × b`.
pub fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [
        (a[1] as f64 * b[2] as f64 - a[2] as f64 * b[1] as f64) as f32,
        (a[2] as f64 * b[0] as f64 - a[0] as f64 * b[2] as f64) as f32,
        (a[0] as f64 * b[1] as f64 - a[1] as f64 * b[0] as f64) as f32,
    ]
}

/// Distance attenuation (0x2112a430 with the default falloff callback at
/// 0x2112a410). Returns `None` when Miles mutes the sound (beyond `max` with
/// mute-at-max on, the driver default), else the clamped distance and the
/// attenuation `min / (min + rolloff * (dist - min))`, 1 inside `min`.
pub fn falloff(dist: f32, min: f32, max: f32, rolloff: f32, mute_at_max: bool) -> Option<(f32, f32)> {
    let mut dist = dist;
    if max < dist {
        if mute_at_max {
            return None;
        }
        dist = max;
    }
    let m = if min < EPS { EPS } else { min };
    let mut atten = 1.0f32;
    if (m as f64 + EPS as f64) < dist as f64 {
        let (d, m, r) = (dist as f64, m as f64, rolloff as f64);
        atten = (m / ((d - m) * r + m)) as f32;
    }
    Some((dist, atten))
}

#[derive(Debug, Clone)]
struct Group {
    dir: Vec3,
    /// (3-D speaker index, weight)
    members: Vec<(usize, f32)>,
}

/// The driver's listener and speaker layout.
#[derive(Debug, Clone)]
pub struct Listener3d {
    pub position: Vec3,
    face: Vec3,
    up: Vec3,
    right: Vec3,
    /// `AIL_set_3D_rolloff_factor` (driver+0x5c); the game sets `snd_rolloff`.
    pub rolloff: f32,
    /// `AIL_set_3D_distance_factor` (driver+0x60); only Doppler reads it, and
    /// mss.dll never sets velocities, so it has no audible effect.
    pub distance_factor: f32,
    /// driver+0x68, the exponent of the angle weights.
    pub falloff_power: f32,
    /// driver+0x1c: sounds past their max distance are silenced (default on).
    pub mute_at_max: bool,
    speakers: Vec<Vec3>,
    channel_of: Vec<i32>,
    zero: Vec<usize>,
    groups: Vec<Group>,
}

impl Listener3d {
    /// A driver with these speakers, in its open state: listener at the
    /// origin facing +z with +y up, rolloff and distance factor 1.
    pub fn new(speakers: &[Vec3]) -> Self {
        let mut l = Listener3d {
            position: [0.0; 3],
            face: [0.0, 0.0, 1.0],
            up: [0.0, 1.0, 0.0],
            right: [1.0, 0.0, 0.0],
            rolloff: 1.0,
            distance_factor: 1.0,
            falloff_power: DEFAULT_FALLOFF_POWER,
            mute_at_max: true,
            speakers: speakers.to_vec(),
            channel_of: Vec::new(),
            zero: Vec::new(),
            groups: Vec::new(),
        };
        l.rebuild();
        l
    }

    pub fn stereo() -> Self {
        Listener3d::new(&STEREO)
    }

    pub fn channels(&self) -> usize {
        self.speakers.len()
    }

    pub fn orientation(&self) -> (Vec3, Vec3, Vec3) {
        (self.face, self.up, self.right)
    }

    /// `AIL_set_listener_3D_orientation` (0x21103ec0): both vectors are
    /// normalised, right = up × face, and the speakers are laid out again.
    pub fn set_orientation(&mut self, face: Vec3, up: Vec3) {
        self.face = normalize_if(face);
        self.up = normalize_if(up);
        self.right = normalize_if(cross(self.up, self.face));
        self.rebuild();
    }

    /// Speaker layout in world space (0x2112a0d0): one group per speaker, and
    /// a virtual speaker opposite their mean direction when none points that
    /// way. Its share is spread over the real speakers.
    fn rebuild(&mut self) {
        self.channel_of.clear();
        self.zero.clear();
        self.groups.clear();
        let mut sum = [0f32; 3];
        let mut dirs: Vec<Vec3> = Vec::new();
        let (f, u, r) = (self.face, self.up, self.right);
        for (ch, &p) in self.speakers.iter().enumerate() {
            let l = len3(p);
            if l >= EPS {
                let q = scale(p, 1.0 / l as f64);
                let (x, y, z) = (q[0] as f64, q[1] as f64, q[2] as f64);
                let w = [
                    (r[0] as f64 * x + u[0] as f64 * y + f[0] as f64 * z) as f32,
                    (r[1] as f64 * x + u[1] as f64 * y + f[1] as f64 * z) as f32,
                    (x * r[2] as f64 + f[2] as f64 * z + u[2] as f64 * y) as f32,
                ];
                let k = self.channel_of.len();
                self.channel_of.push(ch as i32);
                for i in 0..3 {
                    sum[i] += w[i];
                }
                dirs.push(w);
                self.groups.push(Group { dir: w, members: vec![(k, 1.0)] });
            } else {
                self.zero.push(ch);
            }
        }
        let n = self.channel_of.len();
        if n == 0 {
            return;
        }
        let avg = scale(sum, 1.0 / n as f64);
        let l = len3(avg);
        if l > EPS {
            let b = scale(avg, -1.0 / l as f64);
            if !dirs.iter().any(|&d| dot(d, b) > 0.0) {
                self.channel_of.push(-1);
                self.groups.push(Group { dir: b, members: vec![(n, 1.0)] });
            }
        }
    }

    /// Per-speaker levels of a sound at `pos` (0x2112a640), attenuation
    /// included, each in [0, 1]. All zero when the sound is muted.
    pub fn levels(&self, pos: Vec3, min: f32, max: f32, out: &mut [f32]) {
        let n = self.speakers.len();
        let out = &mut out[..n];
        out.iter_mut().for_each(|v| *v = 0.0);
        let d = [pos[0] - self.position[0], pos[1] - self.position[1], pos[2] - self.position[2]];
        let dist = {
            let (x, y, z) = (d[0] as f64, d[1] as f64, d[2] as f64);
            (z * z + x * x + y * y).sqrt() as f32
        };
        let dir = if dist >= EPS { scale(d, 1.0 / dist as f64) } else { [1.0, 0.0, 0.0] };
        let Some((dist, atten)) = falloff(dist, min, max, self.rolloff, self.mute_at_max) else {
            return;
        };
        if dist <= EPS {
            let s = ((1.0 / n as f64).sqrt() * atten as f64) as f32;
            out.iter_mut().for_each(|v| *v = s);
            return;
        }
        let mut lv = vec![0f32; n];
        for &ch in &self.zero {
            lv[ch] = ((1.0 / n as f64).sqrt() * atten as f64) as f32;
        }
        let mut angle = Vec::with_capacity(self.groups.len());
        let mut sum = 0f32;
        for g in &self.groups {
            let c = dot(g.dir, dir);
            let a = if c > 0.9999 {
                PI_F32
            } else if c >= -0.9999 {
                (PI_F32 as f64 - (c as f64).acos()) as f32
            } else {
                0.0
            };
            angle.push(a);
            sum += a;
        }
        let inv_sum = (1.0 / sum as f64) as f32;
        let two_g = 2.0 * self.groups.len() as f64;
        for (gi, g) in self.groups.iter().enumerate() {
            let w = ((angle[gi] as f64).powf(self.falloff_power as f64) * inv_sum as f64).sqrt();
            for &(k, weight) in &g.members {
                let v = weight as f64 * w;
                let ch = self.channel_of[k];
                if ch == -1 {
                    for g2 in &self.groups {
                        for &(k2, _) in &g2.members {
                            let c2 = self.channel_of[k2];
                            if c2 != -1 {
                                lv[c2 as usize] = (v / two_g + lv[c2 as usize] as f64) as f32;
                            }
                        }
                    }
                } else {
                    lv[ch as usize] = (v + lv[ch as usize] as f64) as f32;
                }
            }
        }
        let norm = 1.0 / (self.falloff_power as f64).sqrt();
        for ch in 0..n {
            let x = lv[ch] as f64 * norm;
            let x = if x.is_nan() || x > 0.0 { x.min(1.0) } else { 0.0 };
            out[ch] = (x * atten as f64) as f32;
        }
    }
}

/// A mixer gain in 1/2048 steps (0x21130720): `x * 2048 + 0.5` rounded to
/// nearest-even by `fistp`, values above 2047 becoming 2048.
pub fn gain_q11(x: f64) -> i32 {
    let v = (x * 2048.0 + 0.5).round_ties_even();
    if v > 2047.0 {
        2048
    } else if v > 0.0 {
        v as i32
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() <= 1e-6 * b.abs().max(1.0)
    }

    #[test]
    fn falloff_inverse_distance() {
        // The game: rolloff 5 (snd_rolloff), "default" loudness 15..100,
        // max 1e38 because snd_useMaxDistance is off.
        assert_eq!(falloff(10.0, 15.0, 1e38, 5.0, true), Some((10.0, 1.0)));
        assert_eq!(falloff(15.0, 15.0, 1e38, 5.0, true), Some((15.0, 1.0)));
        let (_, a) = falloff(30.0, 15.0, 1e38, 5.0, true).unwrap();
        assert_eq!(a, (15.0f64 / (15.0 * 5.0 + 15.0)) as f32);
        let (_, a) = falloff(115.0, 15.0, 1e38, 5.0, true).unwrap();
        assert_eq!(a, (15.0f64 / 515.0) as f32);
        assert_eq!(falloff(101.0, 15.0, 100.0, 5.0, true), None);
        assert_eq!(falloff(101.0, 15.0, 100.0, 1.0, false).unwrap().0, 100.0);
        // min below 0.0001 is raised to it
        let (_, a) = falloff(1.0, 0.0, 1e38, 1.0, true).unwrap();
        assert_eq!(a, (0.0001f32 as f64 / (1.0 - 0.0001f32 as f64 + 0.0001f32 as f64)) as f32);
    }

    #[test]
    fn stereo_layout_adds_rear_virtual_speaker() {
        let l = Listener3d::stereo();
        assert_eq!(l.channel_of, [0, 1, -1]);
        let b = l.groups[2].dir;
        assert!(b[0] == 0.0 && b[1] == 0.0 && (b[2] + 1.0).abs() < 1e-6, "{b:?}");
    }

    /// Hand computation of 0x2112a640 for the stereo layout, power 3:
    /// angle weights a = pi - acos(dir . speaker) over the left, right and
    /// rear-virtual groups, level = sqrt(a^3 / sum a), the rear share split
    /// as v / (2 * 3) into both channels, then * 1/sqrt(3), clamp, * atten.
    #[test]
    fn stereo_pan_law() {
        let l = Listener3d::stereo();
        let mut out = [0f32; 2];
        let pi = PI_F32 as f64;
        let lvl = |a: [f64; 3], ch: usize| -> f32 {
            let sum = (a[0] as f32 + a[1] as f32 + a[2] as f32) as f64;
            let w: Vec<f64> = a.iter().map(|x| (x.powi(3) * (1.0 / sum) as f32 as f64).sqrt()).collect();
            let v = w[ch] + w[2] / 6.0;
            ((v / 3f64.sqrt()).min(1.0)) as f32
        };
        // straight ahead, inside min distance: a = (3pi/4, 3pi/4, 0)
        l.levels([0.0, 0.0, 10.0], 15.0, 1e38, &mut out);
        let a = [pi - (0.707_106_77f64).acos(), pi - (0.707_106_77f64).acos(), 0.0];
        assert!(close(out[0], lvl(a, 0)), "{out:?}");
        assert!(close(out[1], out[0]));
        assert!((out[0] - 0.9617).abs() < 1e-3);
        // hard right: left gets the rear share only, right clamps to 1
        l.levels([10.0, 0.0, 0.0], 15.0, 1e38, &mut out);
        let a = [pi - (-0.707_106_77f64).acos(), pi - (0.707_106_77f64).acos(), pi - 0f64.acos()];
        assert!(close(out[0], lvl(a, 0)), "{out:?}");
        assert_eq!(out[1], 1.0);
        assert!((out[0] - 0.2724).abs() < 1e-3);
        // behind
        l.levels([0.0, 0.0, -10.0], 15.0, 1e38, &mut out);
        assert!((out[0] - 0.4319).abs() < 1e-3 && close(out[0], out[1]), "{out:?}");
        // at the listener: sqrt(1/2) each
        l.levels([0.0, 0.0, 0.0], 15.0, 1e38, &mut out);
        assert_eq!(out, [0.70710677f32; 2]);
        // attenuated: rolloff 1, 30 m with min 15 halves
        let mut l = Listener3d::stereo();
        l.rolloff = 1.0;
        l.levels([0.0, 0.0, 30.0], 15.0, 1e38, &mut out);
        assert!(close(out[0], (lvl([pi - (0.707_106_77f64).acos(), pi - (0.707_106_77f64).acos(), 0.0], 0) as f64 * 0.5) as f32));
    }

    #[test]
    fn game_orientation_maps_right() {
        // audio.dll passes face = (dir.x, dir.y, 0) normalised and up = +z.
        // Miles' right = up x face, so facing +x puts +y on the right speaker.
        let mut l = Listener3d::stereo();
        l.set_orientation([1.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
        assert_eq!(l.orientation().2, [0.0, 1.0, 0.0]);
        let mut out = [0f32; 2];
        l.levels([0.0, 10.0, 0.0], 15.0, 1e38, &mut out);
        assert!(out[1] > out[0]);
    }

    #[test]
    fn gain_steps() {
        assert_eq!(gain_q11(1.0), 2048);
        assert_eq!(gain_q11(0.0), 0); // 0.5 ties to even 0
        assert_eq!(gain_q11(1.0 / 2048.0), 2); // 1.5 ties to 2
        assert_eq!(gain_q11(2.0 / 2048.0), 2); // 2.5 ties to 2
        assert_eq!(gain_q11(0.5), 1024);
        assert_eq!(gain_q11(0.9999), 2048);
    }
}
