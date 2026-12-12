//! Caméra Web Mercator (tuiles de 512 px, comme MapLibre) avec rotation et inclinaison.

use std::f64::consts::PI;

pub type M4 = [f64; 16];

pub fn merc(lat: f64, lon: f64) -> (f64, f64) {
    let s = (lat.clamp(-85.0, 85.0) * PI / 180.0).sin();
    ((lon + 180.0) / 360.0, 0.5 - ((1.0 + s) / (1.0 - s)).ln() / (4.0 * PI))
}

pub fn unmerc(x: f64, y: f64) -> (f64, f64) {
    ((PI * (1.0 - 2.0 * y)).sinh().atan() * 180.0 / PI, x * 360.0 - 180.0)
}

/// mètres par unité Mercator (0..1) à une latitude
pub fn meters_per_unit(lat: f64) -> f64 {
    40_075_016.686 * (lat * PI / 180.0).cos()
}

fn mul(a: &M4, b: &M4) -> M4 {
    let mut o = [0.0; 16];
    for c in 0..4 {
        for r in 0..4 {
            o[c * 4 + r] = (0..4).map(|k| a[k * 4 + r] * b[c * 4 + k]).sum();
        }
    }
    o
}

fn invert(m: &M4) -> Option<M4> {
    let mut inv = [0.0; 16];
    inv[0] = m[5] * m[10] * m[15] - m[5] * m[11] * m[14] - m[9] * m[6] * m[15] + m[9] * m[7] * m[14] + m[13] * m[6] * m[11] - m[13] * m[7] * m[10];
    inv[4] = -m[4] * m[10] * m[15] + m[4] * m[11] * m[14] + m[8] * m[6] * m[15] - m[8] * m[7] * m[14] - m[12] * m[6] * m[11] + m[12] * m[7] * m[10];
    inv[8] = m[4] * m[9] * m[15] - m[4] * m[11] * m[13] - m[8] * m[5] * m[15] + m[8] * m[7] * m[13] + m[12] * m[5] * m[11] - m[12] * m[7] * m[9];
    inv[12] = -m[4] * m[9] * m[14] + m[4] * m[10] * m[13] + m[8] * m[5] * m[14] - m[8] * m[6] * m[13] - m[12] * m[5] * m[10] + m[12] * m[6] * m[9];
    inv[1] = -m[1] * m[10] * m[15] + m[1] * m[11] * m[14] + m[9] * m[2] * m[15] - m[9] * m[3] * m[14] - m[13] * m[2] * m[11] + m[13] * m[3] * m[10];
    inv[5] = m[0] * m[10] * m[15] - m[0] * m[11] * m[14] - m[8] * m[2] * m[15] + m[8] * m[3] * m[14] + m[12] * m[2] * m[11] - m[12] * m[3] * m[10];
    inv[9] = -m[0] * m[9] * m[15] + m[0] * m[11] * m[13] + m[8] * m[1] * m[15] - m[8] * m[3] * m[13] - m[12] * m[1] * m[11] + m[12] * m[3] * m[9];
    inv[13] = m[0] * m[9] * m[14] - m[0] * m[10] * m[13] - m[8] * m[1] * m[14] + m[8] * m[2] * m[13] + m[12] * m[1] * m[10] - m[12] * m[2] * m[9];
    inv[2] = m[1] * m[6] * m[15] - m[1] * m[7] * m[14] - m[5] * m[2] * m[15] + m[5] * m[3] * m[14] + m[13] * m[2] * m[7] - m[13] * m[3] * m[6];
    inv[6] = -m[0] * m[6] * m[15] + m[0] * m[7] * m[14] + m[4] * m[2] * m[15] - m[4] * m[3] * m[14] - m[12] * m[2] * m[7] + m[12] * m[3] * m[6];
    inv[10] = m[0] * m[5] * m[15] - m[0] * m[7] * m[13] - m[4] * m[1] * m[15] + m[4] * m[3] * m[13] + m[12] * m[1] * m[7] - m[12] * m[3] * m[5];
    inv[14] = -m[0] * m[5] * m[14] + m[0] * m[6] * m[13] + m[4] * m[1] * m[14] - m[4] * m[2] * m[13] - m[12] * m[1] * m[6] + m[12] * m[2] * m[5];
    inv[3] = -m[1] * m[6] * m[11] + m[1] * m[7] * m[10] + m[5] * m[2] * m[11] - m[5] * m[3] * m[10] - m[9] * m[2] * m[7] + m[9] * m[3] * m[6];
    inv[7] = m[0] * m[6] * m[11] - m[0] * m[7] * m[10] - m[4] * m[2] * m[11] + m[4] * m[3] * m[10] + m[8] * m[2] * m[7] - m[8] * m[3] * m[6];
    inv[11] = -m[0] * m[5] * m[11] + m[0] * m[7] * m[9] + m[4] * m[1] * m[11] - m[4] * m[3] * m[9] - m[8] * m[1] * m[7] + m[8] * m[3] * m[5];
    inv[15] = m[0] * m[5] * m[10] - m[0] * m[6] * m[9] - m[4] * m[1] * m[10] + m[4] * m[2] * m[9] + m[8] * m[1] * m[6] - m[8] * m[2] * m[5];
    let det = m[0] * inv[0] + m[1] * inv[4] + m[2] * inv[8] + m[3] * inv[12];
    if det.abs() < 1e-30 {
        return None;
    }
    Some(inv.map(|v| v / det))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    /// centre en Mercator unitaire
    pub cx: f64,
    pub cy: f64,
    pub zoom: f64,
    /// degrés, sens horaire depuis le nord
    pub bearing: f64,
    /// degrés, 0 = vue de dessus
    pub pitch: f64,
    /// taille de la vue en px CSS
    pub w: f64,
    pub h: f64,
}

pub const FOV: f64 = 0.6435011087932844; // 36,87°

impl Camera {
    pub fn world(&self) -> f64 {
        512.0 * 2f64.powf(self.zoom)
    }
    fn dist(&self) -> f64 {
        0.5 / (FOV / 2.0).tan() * self.h
    }
    /// Matrice : pixels du monde relatifs au centre (x à droite, y vers le sud, z en px vers le haut) → clip.
    pub fn matrix(&self) -> M4 {
        let d = self.dist();
        let (n, f) = (d * 0.02, d * 8.0 + self.h * 6.0 * (self.pitch.to_radians().sin()));
        let a = self.w / self.h;
        let t = 1.0 / (FOV / 2.0).tan();
        let p: M4 = [t / a, 0.0, 0.0, 0.0, 0.0, t, 0.0, 0.0, 0.0, 0.0, (f + n) / (n - f), -1.0, 0.0, 0.0, 2.0 * f * n / (n - f), 0.0];
        let tz: M4 = [1.0, 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., -d, 1.];
        let pt = -self.pitch.to_radians();
        let (s, c) = pt.sin_cos();
        let rx: M4 = [1., 0., 0., 0., 0., c, s, 0., 0., -s, c, 0., 0., 0., 0., 1.];
        let b = self.bearing.to_radians();
        let (sb, cb) = b.sin_cos();
        let rz: M4 = [cb, sb, 0., 0., -sb, cb, 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.];
        // y du monde vers le sud → y caméra vers le haut
        let fy: M4 = [1., 0., 0., 0., 0., -1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.];
        mul(&p, &mul(&tz, &mul(&rx, &mul(&rz, &fy))))
    }
    /// Mercator → px écran (CSS). None si derrière la caméra.
    pub fn project(&self, x: f64, y: f64, z_px: f64) -> Option<(f64, f64)> {
        let m = self.matrix();
        let w = self.world();
        let (px, py) = ((x - self.cx) * w, (y - self.cy) * w);
        let cx = m[0] * px + m[4] * py + m[8] * z_px + m[12];
        let cy = m[1] * px + m[5] * py + m[9] * z_px + m[13];
        let cw = m[3] * px + m[7] * py + m[11] * z_px + m[15];
        if cw <= 1e-9 {
            return None;
        }
        Some(((cx / cw + 1.0) * 0.5 * self.w, (1.0 - cy / cw) * 0.5 * self.h))
    }
    /// px écran → Mercator sur le sol (z = 0).
    pub fn unproject(&self, sx: f64, sy: f64) -> Option<(f64, f64)> {
        let inv = invert(&self.matrix())?;
        let nx = sx / self.w * 2.0 - 1.0;
        let ny = 1.0 - sy / self.h * 2.0;
        let at = |z: f64| {
            let v = [nx, ny, z, 1.0];
            let mut o = [0.0; 4];
            for r in 0..4 {
                o[r] = (0..4).map(|k| inv[k * 4 + r] * v[k]).sum();
            }
            [o[0] / o[3], o[1] / o[3], o[2] / o[3]]
        };
        let (a, b) = (at(-1.0), at(1.0));
        let dz = b[2] - a[2];
        if dz.abs() < 1e-12 {
            return None;
        }
        let t = -a[2] / dz;
        if !(0.0..=1.0).contains(&t) {
            return None;
        }
        let w = self.world();
        Some((self.cx + (a[0] + (b[0] - a[0]) * t) / w, self.cy + (a[1] + (b[1] - a[1]) * t) / w))
    }
    /// Garde le point Mercator (x, y) sous le pixel (sx, sy).
    pub fn pin(&mut self, x: f64, y: f64, sx: f64, sy: f64) {
        if let Some((ux, uy)) = self.unproject(sx, sy) {
            self.cx += x - ux;
            self.cy += y - uy;
            self.cx = self.cx.rem_euclid(1.0);
            self.cy = self.cy.clamp(0.0, 1.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn aller_retour() {
        for (pitch, bearing) in [(0.0, 0.0), (55.0, 37.0), (60.0, -120.0)] {
            let (cx, cy) = merc(49.44, 1.09);
            let c = Camera { cx, cy, zoom: 16.3, bearing, pitch, w: 390.0, h: 844.0 };
            let (sx, sy) = c.project(cx, cy, 0.0).unwrap();
            assert!((sx - 195.0).abs() < 1e-6 && (sy - 422.0).abs() < 1e-6);
            let (x, y) = c.unproject(100.0, 600.0).unwrap();
            let (bx, by) = c.project(x, y, 0.0).unwrap();
            assert!((bx - 100.0).abs() < 1e-4 && (by - 600.0).abs() < 1e-4, "{bx} {by}");
        }
        // vue de dessus : 1 px CSS = 1/world unités ; le nord est en haut
        let c = Camera { cx: 0.5, cy: 0.5, zoom: 10.0, bearing: 0.0, pitch: 0.0, w: 400.0, h: 400.0 };
        let (sx, sy) = c.project(0.5, 0.5 - 100.0 / c.world(), 0.0).unwrap();
        assert!((sx - 200.0).abs() < 1e-6 && (sy - 100.0).abs() < 1e-6);
        // cap 90 : l'est en haut
        let c = Camera { bearing: 90.0, ..c };
        let (sx, sy) = c.project(0.5 + 100.0 / c.world(), 0.5, 0.0).unwrap();
        assert!((sx - 200.0).abs() < 1e-6 && (sy - 100.0).abs() < 1e-6, "{sx} {sy}");
        let (la, lo) = unmerc(merc(49.44, 1.09).0, merc(49.44, 1.09).1);
        assert!((la - 49.44).abs() < 1e-9 && (lo - 1.09).abs() < 1e-9);
    }
}
