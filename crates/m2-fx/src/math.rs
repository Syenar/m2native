//! Small vector and matrix helpers in the game's convention: 3x4 matrices of
//! three rotation rows and a translation row, applied to row vectors
//! (`p' = p.x * r0 + p.y * r1 + p.z * r2 + t`), like `m2_world::Matrix34`.

pub type V3 = [f32; 3];

#[inline]
pub fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

#[inline]
pub fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
pub fn mul(a: V3, k: f32) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}

#[inline]
pub fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
pub fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

#[inline]
pub fn len(a: V3) -> f32 {
    dot(a, a).sqrt()
}

/// The unit vector, or None when it is too short to have a direction
/// (the game's checks compare the squared length with about 1e-10).
pub fn normalize(a: V3) -> Option<V3> {
    let l2 = dot(a, a);
    if l2 <= 1e-10 || !l2.is_finite() {
        None
    } else {
        Some(mul(a, 1.0 / l2.sqrt()))
    }
}

#[inline]
pub fn lerp(a: V3, b: V3, t: f32) -> V3 {
    add(a, mul(sub(b, a), t))
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mat {
    pub r: [V3; 3],
    pub t: V3,
}

impl Default for Mat {
    fn default() -> Self {
        Mat::IDENTITY
    }
}

impl Mat {
    pub const IDENTITY: Mat = Mat { r: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], t: [0.0; 3] };

    pub fn from_rows(m: [[f32; 3]; 4]) -> Mat {
        Mat { r: [m[0], m[1], m[2]], t: m[3] }
    }

    pub fn rows(&self) -> [[f32; 3]; 4] {
        [self.r[0], self.r[1], self.r[2], self.t]
    }

    pub fn vector(&self, v: V3) -> V3 {
        let r = &self.r;
        [0, 1, 2].map(|k| v[0] * r[0][k] + v[1] * r[1][k] + v[2] * r[2][k])
    }

    pub fn point(&self, p: V3) -> V3 {
        add(self.vector(p), self.t)
    }

    /// `self` applied first, then `o` (`p * self * o`).
    pub fn then(&self, o: &Mat) -> Mat {
        Mat { r: self.r.map(|row| o.vector(row)), t: o.point(self.t) }
    }

    pub fn inverse(&self) -> Mat {
        let m = &self.r;
        let c = |a: usize, b: usize, d: usize, e: usize| m[a][b] * m[d][e] - m[a][e] * m[d][b];
        let det = m[0][0] * c(1, 1, 2, 2) - m[0][1] * c(1, 0, 2, 2) + m[0][2] * c(1, 0, 2, 1);
        let k = if det.abs() > 1e-12 { 1.0 / det } else { 0.0 };
        let r = [
            [c(1, 1, 2, 2) * k, -c(0, 1, 2, 2) * k, c(0, 1, 1, 2) * k],
            [-c(1, 0, 2, 2) * k, c(0, 0, 2, 2) * k, -c(0, 0, 1, 2) * k],
            [c(1, 0, 2, 1) * k, -c(0, 0, 2, 1) * k, c(0, 0, 1, 1) * k],
        ];
        let inv = Mat { r, t: [0.0; 3] };
        Mat { r, t: mul(inv.vector(self.t), -1.0) }
    }

    pub fn scale(s: V3) -> Mat {
        Mat { r: [[s[0], 0.0, 0.0], [0.0, s[1], 0.0], [0.0, 0.0, s[2]]], t: [0.0; 3] }
    }

    pub fn translate(t: V3) -> Mat {
        Mat { t, ..Mat::IDENTITY }
    }

    /// pf.dll 0x10001690: y' = y c - z s, z' = y s + z c.
    pub fn rot_x(a: f32) -> Mat {
        let (s, c) = a.sin_cos();
        Mat { r: [[1.0, 0.0, 0.0], [0.0, c, s], [0.0, -s, c]], t: [0.0; 3] }
    }

    /// pf.dll 0x100015f0: x' = x c + z s, z' = z c - x s.
    pub fn rot_y(a: f32) -> Mat {
        let (s, c) = a.sin_cos();
        Mat { r: [[c, 0.0, -s], [0.0, 1.0, 0.0], [s, 0.0, c]], t: [0.0; 3] }
    }

    /// pf.dll 0x10001550 and render.dll turns: x' = x c - y s, y' = x s + y c.
    pub fn rot_z(a: f32) -> Mat {
        let (s, c) = a.sin_cos();
        Mat { r: [[c, s, 0.0], [-s, c, 0.0], [0.0, 0.0, 1.0]], t: [0.0; 3] }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: V3, b: V3) -> bool {
        (0..3).all(|k| (a[k] - b[k]).abs() < 1e-5)
    }

    #[test]
    fn rotations_follow_row_vectors() {
        let q = std::f32::consts::FRAC_PI_2;
        assert!(close(Mat::rot_z(q).vector([1.0, 0.0, 0.0]), [0.0, 1.0, 0.0]));
        assert!(close(Mat::rot_y(q).vector([1.0, 0.0, 0.0]), [0.0, 0.0, -1.0]));
        assert!(close(Mat::rot_y(q).vector([0.0, 0.0, 1.0]), [1.0, 0.0, 0.0]));
        assert!(close(Mat::rot_x(q).vector([0.0, 1.0, 0.0]), [0.0, 0.0, 1.0]));
    }

    #[test]
    fn inverse_and_compose() {
        let m = Mat::rot_z(0.7).then(&Mat::scale([2.0, 2.0, 2.0])).then(&Mat::translate([1.0, -2.0, 3.0]));
        let p = [0.3, 0.4, -0.5];
        assert!(close(m.inverse().point(m.point(p)), p));
        assert!(close(m.then(&m.inverse()).point(p), p));
    }
}
