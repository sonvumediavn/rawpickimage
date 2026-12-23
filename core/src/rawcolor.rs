//! White balance of RAW files the way Lightroom and Camera Raw show it: a temperature in kelvin
//! and a tint, worked out from the camera's own colour matrices (Adobe's, which rawler carries
//! for each camera model: one for tungsten light, illuminant A, one for daylight, D65).
//!
//! The white balance itself is applied as three gains on the camera's channels before its
//! colour matrix (as the camera and rawler do), so «as shot» looks exactly as before; this
//! module only turns a chosen light (K, tint) into those gains, and the camera's gains back into
//! the K and tint it stands for (the numbers Lightroom would show).

pub type Mat3 = [[f64; 3]; 3];

pub fn mul(a: &Mat3, b: &Mat3) -> Mat3 {
    let mut m = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            m[i][j] = (0..3).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    m
}

pub fn mul_v(a: &Mat3, v: [f64; 3]) -> [f64; 3] {
    [0, 1, 2].map(|i| a[i][0] * v[0] + a[i][1] * v[1] + a[i][2] * v[2])
}

/// Inverse of a 3×3 matrix (None when it has none).
pub fn inv(a: &Mat3) -> Option<Mat3> {
    let c = |r: usize, s: usize| a[(r + 1) % 3][(s + 1) % 3] * a[(r + 2) % 3][(s + 2) % 3] - a[(r + 1) % 3][(s + 2) % 3] * a[(r + 2) % 3][(s + 1) % 3];
    let det = a[0][0] * c(0, 0) + a[0][1] * c(0, 1) + a[0][2] * c(0, 2);
    if !det.is_finite() || det.abs() < 1e-12 {
        return None;
    }
    let mut m = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            m[i][j] = c(j, i) / det;
        }
    }
    Some(m)
}

/// Linear sRGB → XYZ (D65), the same numbers rawler uses, so «as shot» matches it exactly.
pub const SRGB_TO_XYZ_D65: Mat3 = [[0.4124564, 0.3575761, 0.1804375], [0.2126729, 0.7151522, 0.0721750], [0.0193339, 0.1191920, 0.9503041]];
const BRADFORD: Mat3 = [[0.8951, 0.2664, -0.1614], [-0.7502, 1.7135, 0.0367], [0.0389, -0.0685, 1.0296]];
pub const D50: [f64; 2] = [0.34567, 0.35850];
pub const D65: [f64; 2] = [0.31271, 0.32902];
/// The two lights Adobe's camera matrices are measured under.
const TEMP_A: f64 = 2856.0;
const TEMP_D65: f64 = 6504.0;

pub fn xy_to_xyz(xy: [f64; 2]) -> [f64; 3] {
    [xy[0] / xy[1], 1.0, (1.0 - xy[0] - xy[1]) / xy[1]]
}

pub fn xyz_to_xy(v: [f64; 3]) -> [f64; 2] {
    let s = v[0] + v[1] + v[2];
    if s.abs() < 1e-12 {
        return D65;
    }
    [v[0] / s, v[1] / s]
}

/// Bradford chromatic adaptation between two whites (XYZ).
pub fn bradford(from: [f64; 3], to: [f64; 3]) -> Mat3 {
    let (s, d) = (mul_v(&BRADFORD, from), mul_v(&BRADFORD, to));
    let diag = [[d[0] / s[0], 0.0, 0.0], [0.0, d[1] / s[1], 0.0], [0.0, 0.0, d[2] / s[2]]];
    mul(&inv(&BRADFORD).expect("Bradford"), &mul(&diag, &BRADFORD))
}

/// The Planckian locus (Kim et al. 2002), 1667–25000 K, as CIE xy.
pub fn planck_xy(t: f64) -> [f64; 2] {
    let t = t.clamp(1667.0, 25000.0);
    let (t2, t3) = (t * t, t * t * t);
    let x = if t <= 4000.0 {
        -0.2661239e9 / t3 - 0.2343589e6 / t2 + 0.8776956e3 / t + 0.179910
    } else {
        -3.0258469e9 / t3 + 2.1070379e6 / t2 + 0.2226347e3 / t + 0.240390
    };
    let (x2, x3) = (x * x, x * x * x);
    let y = if t <= 2222.0 {
        -1.1063814 * x3 - 1.34811020 * x2 + 2.18555832 * x - 0.20219683
    } else if t <= 4000.0 {
        -0.9549476 * x3 - 1.37418593 * x2 + 2.09137015 * x - 0.16748867
    } else {
        3.0817580 * x3 - 5.87338670 * x2 + 3.75112997 * x - 0.37001483
    };
    [x, y]
}

fn xy_to_uv(p: [f64; 2]) -> [f64; 2] {
    let d = -2.0 * p[0] + 12.0 * p[1] + 3.0;
    [4.0 * p[0] / d, 6.0 * p[1] / d]
}

fn uv_to_xy(p: [f64; 2]) -> [f64; 2] {
    let d = 2.0 * p[0] - 8.0 * p[1] + 4.0;
    [3.0 * p[0] / d, 2.0 * p[1] / d]
}

/// The locus at `t` in CIE 1960 uv, and its unit normal pointing to green (higher v).
fn locus(t: f64) -> ([f64; 2], [f64; 2]) {
    let p = xy_to_uv(planck_xy(t));
    let (a, b) = (xy_to_uv(planck_xy(t * 0.995)), xy_to_uv(planck_xy(t * 1.005)));
    let (tu, tv) = (b[0] - a[0], b[1] - a[1]);
    let len = (tu * tu + tv * tv).sqrt().max(1e-12);
    let mut n = [-tv / len, tu / len];
    if n[1] < 0.0 {
        n = [-n[0], -n[1]];
    }
    (p, n)
}

/// The light a white balance corrects for, Lightroom style. Tint + is a magenta correction, so
/// the light itself was greener: its white sits off the locus towards green by tint/3000 in CIE
/// 1960 uv (the DNG SDK's scale).
pub fn white_xy(temp_k: f64, tint: f64) -> [f64; 2] {
    let (p, n) = locus(temp_k);
    uv_to_xy([p[0] + n[0] * tint / 3000.0, p[1] + n[1] * tint / 3000.0])
}

/// The temperature and tint of a white: the point of the locus whose normal passes through it,
/// and how far off the locus it is.
pub fn temp_tint(xy: [f64; 2]) -> (f64, f64) {
    let q = xy_to_uv(xy);
    // Along the locus (in mired, where it is even), the sign change of (q − p)·tangent.
    let f = |mired: f64| {
        let t = 1e6 / mired;
        let (p, n) = locus(t);
        let tangent = [n[1], -n[0]];
        (q[0] - p[0]) * tangent[0] + (q[1] - p[1]) * tangent[1]
    };
    let (lo_m, hi_m) = (1e6 / 25000.0, 1e6 / 1667.0);
    let steps = 200;
    let mut best: Option<(f64, f64)> = None;
    let mut prev = (lo_m, f(lo_m));
    for i in 1..=steps {
        let m = lo_m + (hi_m - lo_m) * i as f64 / steps as f64;
        let v = f(m);
        if prev.1 == 0.0 || prev.1.signum() != v.signum() {
            // Refine between prev and m.
            let (mut a, mut b, mut fa) = (prev.0, m, prev.1);
            for _ in 0..50 {
                let c = 0.5 * (a + b);
                let fc = f(c);
                if fc.signum() == fa.signum() {
                    a = c;
                    fa = fc;
                } else {
                    b = c;
                }
            }
            let mired = 0.5 * (a + b);
            let (p, _) = locus(1e6 / mired);
            let d = (q[0] - p[0]).hypot(q[1] - p[1]);
            if best.map(|(_, bd)| d < bd).unwrap_or(true) {
                best = Some((mired, d));
            }
        }
        prev = (m, v);
    }
    // Outside the range: the nearest end.
    let mired = best.map(|b| b.0).unwrap_or_else(|| if f(lo_m).abs() < f(hi_m).abs() { lo_m } else { hi_m });
    let t = 1e6 / mired;
    let (p, n) = locus(t);
    let tint = ((q[0] - p[0]) * n[0] + (q[1] - p[1]) * n[1]) * 3000.0;
    (t, tint)
}

/// A camera's colour matrices (XYZ → camera channels, Adobe's ColorMatrix): under daylight
/// (D65), and under tungsten (A) when known.
#[derive(Debug, Clone, PartialEq)]
pub struct CamMatrices {
    pub d65: Mat3,
    pub a: Option<Mat3>,
}

impl CamMatrices {
    /// The matrix for a light of `temp_k`, blended by 1/T between the two (as the DNG SDK does).
    pub fn at(&self, temp_k: f64) -> Mat3 {
        let Some(a) = &self.a else { return self.d65 };
        let g = ((1.0 / temp_k - 1.0 / TEMP_D65) / (1.0 / TEMP_A - 1.0 / TEMP_D65)).clamp(0.0, 1.0);
        let mut m = [[0.0; 3]; 3];
        for i in 0..3 {
            for j in 0..3 {
                m[i][j] = g * a[i][j] + (1.0 - g) * self.d65[i][j];
            }
        }
        m
    }

    /// How the camera sees the white of light `xy`: its channels, green = 1.
    pub fn neutral_of(&self, xy: [f64; 2]) -> [f64; 3] {
        let (t, _) = temp_tint(xy);
        let n = mul_v(&self.at(t), xy_to_xyz(xy));
        let g = if n[1].abs() > 1e-9 { n[1] } else { 1.0 };
        [n[0] / g, 1.0, n[2] / g]
    }

    /// The light whose white the camera sees as `neutral` (iterated: the matrix depends on it).
    pub fn xy_of_neutral(&self, neutral: [f64; 3]) -> [f64; 2] {
        let mut last = D50;
        for _ in 0..30 {
            let (t, _) = temp_tint(last);
            let Some(mi) = inv(&self.at(t)) else { return last };
            let xy = xyz_to_xy(mul_v(&mi, neutral));
            if !(xy[0].is_finite() && xy[1].is_finite()) || xy[1] <= 0.0 {
                return last;
            }
            let done = (xy[0] - last[0]).abs() + (xy[1] - last[1]).abs() < 1e-8;
            last = xy;
            if done {
                break;
            }
        }
        last
    }

    /// White balance gains (green = 1) that make light `xy` neutral.
    pub fn gains_for(&self, xy: [f64; 2]) -> [f64; 3] {
        let n = self.neutral_of(xy);
        [1.0 / n[0].max(1e-6), 1.0, 1.0 / n[2].max(1e-6)]
    }

    /// The same for a light given as kelvin and tint (the page's GPU preview does exactly this).
    pub fn gains_for_light(&self, temp_k: f64, tint: f64) -> [f64; 3] {
        let n = mul_v(&self.at(temp_k), xy_to_xyz(white_xy(temp_k, tint)));
        let g = if n[1].abs() > 1e-9 { n[1] } else { 1.0 };
        [g / n[0].max(1e-9), 1.0, g / n[2].max(1e-9)]
    }

    /// The temperature and tint that gains (green = 1) stand for.
    pub fn temp_tint_of_gains(&self, gains: [f64; 3]) -> (f64, f64) {
        let n = [1.0 / gains[0].max(1e-6), 1.0, 1.0 / gains[2].max(1e-6)];
        temp_tint(self.xy_of_neutral(n))
    }
}

/// rawler's own camera → sRGB matrix: (XYZ → camera) × (sRGB → XYZ), rows scaled to sum to 1 so
/// that white balanced channels (1, 1, 1) give sRGB white, then inverted.
pub fn cam_to_srgb(xyz_to_cam_d65: &Mat3) -> Option<Mat3> {
    let mut rgb2cam = mul(xyz_to_cam_d65, &SRGB_TO_XYZ_D65);
    for row in rgb2cam.iter_mut() {
        let s: f64 = row.iter().sum();
        if s.abs() > 1e-12 {
            for v in row.iter_mut() {
                *v /= s;
            }
        }
    }
    inv(&rgb2cam)
}

/// How the temperature slider (−100…100) moves the light, for RAW files: in mired (even to the
/// eye), 1.5 mired a step, so +100 takes 5000 K to about 20000 K and −100 to about 2900 K; the
/// tint slider moves the tint 1.5 a step. Both from the light the photo was shot under.
pub const MIRED_PER_STEP: f64 = 1.5;
pub const TINT_PER_STEP: f64 = 1.5;

/// The light that the sliders `temp`, `tint` (−100…100) give from `as_shot` (K, tint).
pub fn shifted(as_shot: (f64, f64), temp: f64, tint: f64) -> (f64, f64) {
    let mired = (1e6 / as_shot.0 - temp * MIRED_PER_STEP).clamp(1e6 / 50000.0, 1e6 / 1800.0);
    (1e6 / mired, (as_shot.1 + tint * TINT_PER_STEP).clamp(-150.0, 150.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    // Nikon D5500 in rawler's data (Adobe's matrices), as XYZ → camera.
    fn d5500() -> CamMatrices {
        let f = |v: [f64; 9]| [[v[0], v[1], v[2]], [v[3], v[4], v[5]], [v[6], v[7], v[8]]];
        CamMatrices {
            d65: f([0.8821, -0.2938, -0.0785, -0.4178, 1.2142, 0.2287, -0.0824, 0.1651, 0.686]),
            a: Some(f([0.9659, -0.3972, -0.0266, -0.4733, 1.2653, 0.2316, -0.0649, 0.1302, 0.8287])),
        }
    }

    #[test]
    fn temp_tint_round_trip() {
        for (t, tint) in [(2500.0, 0.0), (3200.0, 10.0), (5000.0, -20.0), (6500.0, 5.0), (9000.0, 30.0), (15000.0, -40.0)] {
            let (t2, tint2) = temp_tint(white_xy(t, tint));
            assert!((t2 - t).abs() / t < 0.002, "{t} → {t2}");
            assert!((tint2 - tint).abs() < 0.5, "{tint} → {tint2}");
        }
    }

    #[test]
    fn locus_white_has_no_tint() {
        let (_, tint) = temp_tint(planck_xy(4000.0));
        assert!(tint.abs() < 0.05);
        // Greener than the locus is a + tint.
        let (_, t) = temp_tint(white_xy(5000.0, 20.0));
        assert!(t > 19.0);
    }

    #[test]
    fn gains_round_trip() {
        let m = d5500();
        for (t, tint) in [(2900.0, 0.0), (4300.0, 12.0), (5500.0, 0.0), (7500.0, -8.0)] {
            let g = m.gains_for(white_xy(t, tint));
            let (t2, tint2) = m.temp_tint_of_gains(g);
            assert!((t2 - t).abs() / t < 0.003, "{t} → {t2}");
            assert!((tint2 - tint).abs() < 0.6, "{tint} → {tint2}");
        }
        // Warmer light: the camera sees more red, so red needs less gain.
        let warm = m.gains_for(white_xy(3000.0, 0.0));
        let day = m.gains_for(white_xy(5500.0, 0.0));
        assert!(warm[0] < day[0] && warm[2] > day[2]);
    }

    #[test]
    fn rawler_matrix_keeps_white() {
        let m = cam_to_srgb(&d5500().d65).unwrap();
        let w = mul_v(&m, [1.0; 3]);
        for v in w {
            assert!((v - 1.0).abs() < 1e-9);
        }
    }

    #[test]
    fn slider_steps_in_mired() {
        let (t, tint) = shifted((5000.0, 4.0), 0.0, 0.0);
        assert!((t - 5000.0).abs() < 1e-6 && (tint - 4.0).abs() < 1e-9);
        let (hot, _) = shifted((5000.0, 0.0), 100.0, 0.0);
        let (cold, _) = shifted((5000.0, 0.0), -100.0, 0.0);
        assert!(hot > 15000.0 && cold < 3000.0 && cold > 2500.0);
    }
}
