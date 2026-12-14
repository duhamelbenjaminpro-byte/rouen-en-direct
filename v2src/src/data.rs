//! Données du réseau Astuce (lignes, arrêts, tracés) et géométrie le long des tracés.

use serde::Deserialize;
use std::cell::OnceCell;
use std::collections::{BTreeMap, HashMap};

#[derive(Deserialize, Clone)]
pub struct Route {
    pub n: String,
    pub l: String,
    pub c: String,
    #[serde(default)]
    pub tc: String,
    pub t: i32,
    pub s: Vec<usize>,
    pub h: Vec<String>,
    pub st: Vec<usize>,
}

#[derive(Deserialize)]
struct Raw {
    r: BTreeMap<String, Route>,
    sh: Vec<Vec<i64>>,
    hd: Vec<String>,
    t: HashMap<String, (usize, usize)>,
    s: Vec<(String, f64, f64)>,
    sid: HashMap<String, usize>,
    #[serde(default)]
    wa: Vec<usize>,
    #[serde(default, rename = "nbB")]
    nb_b: Vec<Vec<String>>,
    #[serde(default, rename = "nbS")]
    nb_s: Vec<(String, Vec<i64>, Vec<i64>)>,
}

pub struct Geo {
    pub pts: Vec<(f64, f64)>,
    pub cum: Vec<f64>,
}

pub struct Net {
    pub r: BTreeMap<String, Route>,
    sh: Vec<Vec<i64>>,
    geo: Vec<OnceCell<Geo>>,
    pub hd: Vec<String>,
    pub t: HashMap<String, (usize, usize)>,
    pub s: Vec<(String, f64, f64)>,
    pub sid: HashMap<String, usize>,
    pub wa: Vec<usize>,
    pub nb_b: Vec<Vec<String>>,
    /// tronçons du réseau groupé : ligne, points, (bloc, sens inversé) par segment (bloc -1 = hors bloc)
    pub nb: Vec<(String, Vec<(f64, f64)>, Vec<(i64, bool)>)>,
    pub by_name: HashMap<String, Vec<usize>>,
}

pub const KX: f64 = 111_320.0 * 0.651_294; // cos(49,43°)
pub const KY: f64 = 111_320.0;

pub fn dist(a: f64, b: f64, c: f64, d: f64) -> f64 {
    ((d - b) * KX).hypot((c - a) * KY)
}

pub fn dec(a: &[i64]) -> Vec<(f64, f64)> {
    let (mut la, mut lo) = (0i64, 0i64);
    a.chunks_exact(2)
        .map(|c| {
            la += c[0];
            lo += c[1];
            (la as f64 / 1e5, lo as f64 / 1e5)
        })
        .collect()
}

pub fn key(id: &str) -> &str {
    id.rsplit(':').next().unwrap_or(id)
}

impl Net {
    pub fn parse(json: &str) -> Result<Net, String> {
        let r: Raw = serde_json::from_str(json).map_err(|e| e.to_string())?;
        let geo = (0..r.sh.len()).map(|_| OnceCell::new()).collect();
        let nb = r
            .nb_s
            .into_iter()
            .filter(|x| r.r.contains_key(&x.0))
            .map(|(k, e, rle)| {
                let pts = dec(&e);
                let mut seg = vec![];
                for c in rle.chunks_exact(3) {
                    for _ in 0..c[0] {
                        seg.push((c[1], c[2] != 0));
                    }
                }
                (k, pts, seg)
            })
            .collect();
        let mut by_name: HashMap<String, Vec<usize>> = HashMap::new();
        for (i, s) in r.s.iter().enumerate() {
            by_name.entry(s.0.clone()).or_default().push(i);
        }
        // lignes absentes du réseau groupé (scolaires, Filo'r, lignes d'autres exploitants) : tracées d'après leurs parcours
        let mut nb: Vec<(String, Vec<(f64, f64)>, Vec<(i64, bool)>)> = nb;
        let have: std::collections::HashSet<String> = nb.iter().map(|x| x.0.clone()).collect();
        for (k, rt) in &r.r {
            if have.contains(k) {
                continue;
            }
            let mut seen: Vec<(i64, i64, usize)> = vec![];
            for &si in &rt.s {
                let Some(e) = r.sh.get(si) else { continue };
                let pts = dec(e);
                if pts.len() < 2 {
                    continue;
                }
                // un parcours déjà dessiné dans l'autre sens n'est pas repris
                let sig = ((pts[0].0 * 1e3) as i64 + (pts[pts.len() - 1].0 * 1e3) as i64, (pts[0].1 * 1e3) as i64 + (pts[pts.len() - 1].1 * 1e3) as i64, pts.len() / 20);
                if seen.contains(&sig) {
                    continue;
                }
                seen.push(sig);
                let n = pts.len();
                nb.push((k.clone(), pts, vec![(-1, false); n - 1]));
            }
        }
        Ok(Net { r: r.r, sh: r.sh, geo, hd: r.hd, t: r.t, s: r.s, sid: r.sid, wa: r.wa, nb_b: r.nb_b, nb, by_name })
    }

    pub fn geo(&self, i: usize) -> Option<&Geo> {
        let cell = self.geo.get(i)?;
        Some(cell.get_or_init(|| {
            let pts = dec(&self.sh[i]);
            let mut cum = vec![0.0];
            for k in 1..pts.len() {
                cum.push(cum[k - 1] + dist(pts[k - 1].0, pts[k - 1].1, pts[k].0, pts[k].1));
            }
            Geo { pts, cum }
        }))
    }

    /// Arrêts voisins portant le même nom (les deux quais d'un arrêt).
    pub fn stop_group(&self, i: usize) -> Vec<usize> {
        let s = &self.s[i];
        self.by_name.get(&s.0).map(|v| v.iter().copied().filter(|&j| dist(s.1, s.2, self.s[j].1, self.s[j].2) < 500.0).collect()).unwrap_or_else(|| vec![i])
    }
}

impl Geo {
    /// Projection d'un point sur le tracé : distance le long du tracé et écart latéral (m).
    pub fn proj(&self, lat: f64, lon: f64, from: f64) -> Option<(f64, f64)> {
        let p = &self.pts;
        let (mut best, mut bo) = (None, 1e9);
        let (x, y) = (lon * KX, lat * KY);
        for k in 0..p.len().saturating_sub(1) {
            if self.cum[k + 1] < from - 80.0 {
                continue;
            }
            let (ax, ay, bx, by) = (p[k].1 * KX, p[k].0 * KY, p[k + 1].1 * KX, p[k + 1].0 * KY);
            let (dx, dy) = (bx - ax, by - ay);
            let l2 = dx * dx + dy * dy;
            let t = if l2 > 0.0 { (((x - ax) * dx + (y - ay) * dy) / l2).clamp(0.0, 1.0) } else { 0.0 };
            let o = (x - ax - t * dx).hypot(y - ay - t * dy);
            if o < bo - 1.0 {
                bo = o;
                best = Some(self.cum[k] + t * (self.cum[k + 1] - self.cum[k]));
            }
        }
        best.map(|d| (d, bo))
    }

    pub fn at(&self, d: f64) -> (f64, f64) {
        let (c, p) = (&self.cum, &self.pts);
        if p.is_empty() {
            return (0.0, 0.0);
        }
        if d <= 0.0 {
            return p[0];
        }
        if d >= *c.last().unwrap_or(&0.0) {
            return *p.last().unwrap_or(&p[0]);
        }
        let (mut lo, mut hi) = (0, c.len() - 1);
        while hi - lo > 1 {
            let m = (lo + hi) / 2;
            if c[m] <= d {
                lo = m
            } else {
                hi = m
            }
        }
        let f = (d - c[lo]) / (c[hi] - c[lo]).max(1e-9);
        (p[lo].0 + (p[hi].0 - p[lo].0) * f, p[lo].1 + (p[hi].1 - p[lo].1) * f)
    }

    /// Cap (degrés depuis le nord) du tracé à la distance d.
    pub fn heading(&self, d: f64) -> Option<f64> {
        let (a, b) = (self.at((d - 15.0).max(0.0)), self.at(d + 15.0));
        if a == b {
            return None;
        }
        Some((((b.1 - a.1) * (a.0.to_radians()).cos()).atan2(b.0 - a.0).to_degrees() + 360.0) % 360.0)
    }
}

// ---------- présentation des lignes ----------

pub fn hex(s: &str) -> [u8; 3] {
    if s.len() == 6 {
        if let Ok(v) = u32::from_str_radix(s, 16) {
            return [(v >> 16) as u8, (v >> 8) as u8, v as u8];
        }
    }
    [0x77, 0x77, 0x77]
}

/// Couleur du texte sur la couleur de la ligne.
pub fn txt(r: &Route) -> [u8; 3] {
    if r.tc.len() == 6 {
        return hex(&r.tc);
    }
    let c = hex(&r.c);
    if 0.299 * c[0] as f64 + 0.587 * c[1] as f64 + 0.114 * c[2] as f64 > 165.0 {
        [0x11, 0x11, 0x11]
    } else {
        [255, 255, 255]
    }
}

fn lum(c: [u8; 3]) -> f64 {
    let f = |v: u8| {
        let v = v as f64 / 255.0;
        if v <= 0.03928 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2])
}

pub fn contrast(a: [u8; 3], b: [u8; 3]) -> f64 {
    let (x, y) = (lum(a), lum(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// Fond de pastille : couleur de la ligne, assombrie juste assez pour un contraste ≥ 4,5 avec son texte.
pub fn badge_bg(r: &Route) -> [u8; 3] {
    let fg = txt(r);
    let mut c = hex(&r.c);
    let white = fg == [255, 255, 255];
    for _ in 0..20 {
        if contrast(c, fg) >= 4.5 {
            break;
        }
        c = c.map(|x| if white { (x as f64 * 0.95).round() as u8 } else { (x as f64 + (255.0 - x as f64) * 0.12).round() as u8 });
    }
    c
}

pub fn css(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

pub fn short_name(r: &Route) -> String {
    if r.t == 1 {
        return "M".into();
    }
    if r.n.starts_with("Filo") {
        return r.n.split(' ').last().unwrap_or("").to_string();
    }
    if r.n.chars().count() > 4 {
        r.n.chars().next().map(|c| c.to_string()).unwrap_or_default()
    } else {
        r.n.clone()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord)]
pub enum Group {
    Metro,
    Teor,
    Fast,
    Bus,
    Other,
    School,
}

impl Group {
    pub fn label(self) -> &'static str {
        match self {
            Group::Metro => "Métro",
            Group::Teor => "TEOR",
            Group::Fast => "Lignes Fast",
            Group::Bus => "Bus",
            Group::Other => "Autres",
            Group::School => "Scolaires",
        }
    }
}

fn is_tn(n: &str, p: char) -> bool {
    let mut c = n.chars();
    c.next() == Some(p) && c.clone().count() == 1 && c.all(|x| x.is_ascii_digit())
}

pub fn group(r: &Route) -> Group {
    if r.t == 1 {
        return Group::Metro;
    }
    if is_tn(&r.n, 'T') {
        return Group::Teor;
    }
    if is_tn(&r.n, 'F') {
        return Group::Fast;
    }
    match r.n.parse::<u32>() {
        Ok(x) if x >= 200 => Group::School,
        Ok(x) if x > 0 => Group::Bus,
        _ => Group::Other,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Bus,
    Mini,
    Teor,
    Metro,
    Boat,
}

pub fn kind(r: Option<&Route>) -> Kind {
    let Some(r) = r else { return Kind::Bus };
    if r.t == 1 {
        return Kind::Metro;
    }
    if r.t == 4 {
        return Kind::Boat;
    }
    if is_tn(&r.n, 'T') {
        return Kind::Teor;
    }
    if r.n.starts_with("Filo") || r.n == "Astuce Pro" || r.n == "51" {
        return Kind::Mini;
    }
    Kind::Bus
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn donnees() {
        let Ok(j) = std::fs::read_to_string("/tmp/rs/d.json") else { return };
        let n = Net::parse(&j).unwrap();
        assert!(n.r.len() > 80 && n.s.len() > 1800 && !n.nb.is_empty());
        let r = &n.r["01"];
        assert_eq!(group(r), Group::Fast);
        let g = n.geo(r.s[0]).unwrap();
        let mid = g.at(g.cum.last().unwrap() / 2.0);
        let (d, off) = g.proj(mid.0, mid.1, 0.0).unwrap();
        assert!(off < 1.0 && (d - g.cum.last().unwrap() / 2.0).abs() < 2.0);
        assert!(contrast(badge_bg(r), txt(r)) >= 4.5);
        assert!(n.nb.iter().all(|(_, p, s)| s.len() + 1 >= p.len()));
    }
}
