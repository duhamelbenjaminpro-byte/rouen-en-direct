//! Réseau dessiné « câble par câble » : les lignes qui partagent une rue se rangent côte à côte,
//! avec un décalage qui glisse progressivement au lieu de sauter.

use crate::camera::merc;
use crate::data::{group, hex, Group, Net};
use crate::map::{REF, RS};
use std::collections::{HashMap, HashSet};

/// Largeur totale d'un ruban en px (zoom de la carte).
pub fn lw(z: f64) -> f64 {
    let z = z + 1.0; // échelle Leaflet d'origine
    if z <= 11.0 {
        1.6
    } else if z <= 12.0 {
        2.0
    } else if z <= 13.0 {
        2.6
    } else if z <= 14.0 {
        3.2
    } else if z <= 15.0 {
        4.0
    } else if z <= 16.0 {
        5.0
    } else {
        6.0
    }
}

fn gap(z: f64) -> f64 {
    if z + 1.0 <= 13.0 {
        0.4
    } else {
        1.0
    }
}

fn chaikin(mut p: Vec<(f64, f64)>, n: usize) -> Vec<(f64, f64)> {
    for _ in 0..n {
        if p.len() < 3 {
            return p;
        }
        let mut o = vec![p[0]];
        for w in p.windows(2) {
            let (a, b) = (w[0], w[1]);
            o.push((0.75 * a.0 + 0.25 * b.0, 0.75 * a.1 + 0.25 * b.1));
            o.push((0.25 * a.0 + 0.75 * b.0, 0.25 * a.1 + 0.75 * b.1));
        }
        o.push(*p.last().unwrap());
        p = o;
    }
    p
}

fn simplify(p: &[(f64, f64)], tol: f64) -> Vec<(f64, f64)> {
    let n = p.len();
    if n < 3 {
        return p.to_vec();
    }
    let mut keep = vec![false; n];
    keep[0] = true;
    keep[n - 1] = true;
    let mut st = vec![(0, n - 1)];
    let t2 = tol * tol;
    while let Some((a, b)) = st.pop() {
        let (ax, ay) = p[a];
        let (dx, dy) = (p[b].0 - ax, p[b].1 - ay);
        let l2 = dx * dx + dy * dy;
        let (mut md, mut mi) = (-1.0, 0);
        for (i, q) in p.iter().enumerate().take(b).skip(a + 1) {
            let (mut ex, mut ey) = (q.0 - ax, q.1 - ay);
            if l2 > 0.0 {
                let u = ((ex * dx + ey * dy) / l2).clamp(0.0, 1.0);
                ex -= u * dx;
                ey -= u * dy;
            }
            let d = ex * ex + ey * ey;
            if d > md {
                md = d;
                mi = i;
            }
        }
        if md > t2 {
            keep[mi] = true;
            st.push((a, mi));
            st.push((mi, b));
        }
    }
    p.iter().zip(keep).filter(|x| x.1).map(|x| *x.0).collect()
}

pub struct Style {
    /// toutes les lignes estompées (itinéraire affiché, arrêt choisi…)
    pub dim: bool,
    /// ligne mise en avant : les autres s'estompent
    pub focus: Option<String>,
    /// plan du réseau : toutes les lignes (hors scolaires) à tous les zooms, sans estompage des petites lignes
    pub plan: bool,
}

/// Construit le maillage du réseau pour un zoom donné : (sommets, couleurs, indices, demi-largeur).
pub fn build(net: &Net, z: f64, shown: &dyn Fn(&str) -> bool, st: &Style) -> (Vec<f32>, Vec<u8>, Vec<u32>, f32) {
    // plan du réseau : traits plus épais en vue large, pour lire chaque ligne
    let w = if st.plan { lw(z) * (1.0 + 0.5 * ((14.0 - z) / 3.0).clamp(0.0, 1.0)) } else { lw(z) };
    let gp = gap(z);
    let sc = 512.0 * 2f64.powf(z);
    let far = z + 1.0 < 13.5;
    let mut cache: HashMap<(i64, String), f64> = HashMap::new();
    // vue d'ensemble : seules les lignes structurantes (métro, TEOR, Fast) ; les bus apparaissent en zoomant
    let structuring = |k: &str| net.r.get(k).map(|r| matches!(group(r), Group::Metro | Group::Teor | Group::Fast)).unwrap_or(false);
    let school = |k: &str| net.r.get(k).map(|r| group(r) == Group::School).unwrap_or(false);
    let shown_set: HashSet<&str> = net
        .r
        .keys()
        .map(|k| k.as_str())
        .filter(|k| shown(k))
        .filter(|k| st.focus.as_deref() == Some(*k) || structuring(k) || ((z >= 12.8 || st.plan) && !school(k)) || z >= 14.5)
        .collect();
    let mut slot = |b: i64, k: &str| -> f64 {
        if let Some(v) = cache.get(&(b, k.to_string())) {
            return *v;
        }
        let m: Vec<&String> = net.nb_b.get(b as usize).map(|v| v.iter().filter(|x| shown_set.contains(x.as_str())).collect()).unwrap_or_default();
        let i = m.iter().position(|x| x.as_str() == k);
        let v = match i {
            Some(i) if m.len() >= 2 => (i as f64 - (m.len() as f64 - 1.0) / 2.0) * (w + gp),
            _ => 0.0,
        };
        cache.insert((b, k.to_string()), v);
        v
    };
    let (mut v, mut col, mut idx) = (vec![], vec![], vec![]);
    // lignes majeures dessinées en dernier (au-dessus)
    let mut order: Vec<usize> = (0..net.nb.len()).collect();
    order.sort_by_key(|&i| {
        let k = &net.nb[i].0;
        let g = net.r.get(k).map(group).unwrap_or(Group::Other);
        (st.focus.as_deref() == Some(k.as_str()), std::cmp::Reverse(g))
    });
    for i in order {
        let (k, pts, seg) = &net.nb[i];
        if !shown_set.contains(k.as_str()) || pts.len() < 2 {
            continue;
        }
        let Some(r) = net.r.get(k) else { continue };
        let g = group(r);
        let minor = !matches!(g, Group::Metro | Group::Teor | Group::Fast);
        let alpha: f64 = match &st.focus {
            Some(f) if f == k => 1.0,
            Some(_) if st.plan => 0.10,
            Some(_) => 0.14,
            None if st.dim => 0.18,
            None if st.plan => 0.92,
            None if far && minor => 0.22,
            None if minor && z < 14.0 => 0.45,
            None => 0.95,
        };
        let c = hex(&r.c);
        let pc = [(c[0] as f64 * alpha) as u8, (c[1] as f64 * alpha) as u8, (c[2] as f64 * alpha) as u8, (255.0 * alpha) as u8];
        let n = pts.len();
        let u: Vec<(f64, f64)> = pts.iter().map(|p| merc(p.0, p.1)).collect();
        let so: Vec<f64> = (0..n - 1).map(|j| seg.get(j).map(|&(b, rv)| if b < 0 { 0.0 } else { slot(b, k) * if rv { -1.0 } else { 1.0 } }).unwrap_or(0.0)).collect();
        let vo: Vec<f64> = (0..n).map(|j| ((if j > 0 { so[j - 1] } else { so[0] }) + (if j < n - 1 { so[j] } else { so[n - 2] })) / 2.0).collect();
        let sm: Vec<f64> = (0..n)
            .map(|j| {
                let (a, b) = (j.saturating_sub(3), (j + 3).min(n - 1));
                let (mut s, mut c) = (0.0, 0.0);
                for (q, val) in vo.iter().enumerate().take(b + 1).skip(a) {
                    let wt = 4.0 - (j as f64 - q as f64).abs();
                    s += val * wt;
                    c += wt;
                }
                s / c
            })
            .collect();
        let xy: Vec<(f64, f64)> = (0..n)
            .map(|j| {
                let (a, b) = (u[if j > 0 { j - 1 } else { 0 }], u[if j < n - 1 { j + 1 } else { n - 1 }]);
                let (mut dx, mut dy) = ((b.0 - a.0) * sc, (b.1 - a.1) * sc);
                let l = dx.hypot(dy).max(1e-9);
                dx /= l;
                dy /= l;
                (u[j].0 * sc - dy * sm[j], u[j].1 * sc + dx * sm[j])
            })
            .collect();
        // morceaux continus (segments hors réseau groupé exclus)
        let mut pieces = vec![];
        let mut s0: Option<usize> = None;
        for j in 0..n - 1 {
            // hors réseau groupé : dessiné sans décalage, sauf un saut (> 400 m) entre deux morceaux
            let ok = seg.get(j).map(|x| x.0 >= 0).unwrap_or(false) || crate::data::dist(pts[j].0, pts[j].1, pts[j + 1].0, pts[j + 1].1) < 400.0;
            if ok && s0.is_none() {
                s0 = Some(j);
            }
            if !ok {
                if let Some(a) = s0.take() {
                    pieces.push((a, j));
                }
            }
        }
        if let Some(a) = s0 {
            pieces.push((a, n - 1));
        }
        for (a, b) in pieces {
            let p = simplify(&chaikin(xy[a..=b].to_vec(), 2), 0.5);
            let rp: Vec<(f32, f32)> = p.iter().map(|q| (((q.0 / sc - REF.0) * RS) as f32, ((q.1 / sc - REF.1) * RS) as f32)).collect();
            // la ligne mise en avant est de classe 1 : sa largeur est animée à part
            let cls = if st.focus.as_deref() == Some(k.as_str()) { 1.0 } else { 0.0 };
            push_line_cls(&mut v, &mut col, &mut idx, &rp, pc, cls);
        }
    }
    (v, col, idx, (w / 2.0) as f32)
}

/// Trait à jointures arrondies (éventail de triangles aux angles) pour des rubans propres.
pub fn push_line(v: &mut Vec<f32>, col: &mut Vec<u8>, idx: &mut Vec<u32>, p: &[(f32, f32)], c: [u8; 4], _ref_per_px: f64) {
    push_line_cls(v, col, idx, p, c, 0.0);
}

pub fn push_line_cls(v: &mut Vec<f32>, col: &mut Vec<u8>, idx: &mut Vec<u32>, p: &[(f32, f32)], c: [u8; 4], cls: f32) {
    for w in p.windows(2) {
        let (a, b) = (w[0], w[1]);
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let l = (dx * dx + dy * dy).sqrt();
        if l < 1e-4 {
            continue;
        }
        let (ux, uy) = (dx / l, dy / l);
        let (nx, ny) = (-uy, ux);
        let base = (v.len() / 5) as u32;
        for (px, py, ox, oy) in [(a.0, a.1, nx, ny), (a.0, a.1, -nx, -ny), (b.0, b.1, nx, ny), (b.0, b.1, -nx, -ny)] {
            v.extend_from_slice(&[px, py, ox, oy, cls]);
            col.extend_from_slice(&c);
        }
        idx.extend_from_slice(&[base, base + 1, base + 2, base + 1, base + 3, base + 2]);
    }
    // disques aux sommets : jointures et bouts ronds (pas sur les traits estompés, ils se marqueraient)
    if c[3] < 200 {
        return;
    }
    for q in p {
        let base = (v.len() / 5) as u32;
        v.extend_from_slice(&[q.0, q.1, 0.0, 0.0, cls]);
        col.extend_from_slice(&c);
        let n = 10;
        for i in 0..n {
            let a = i as f32 / n as f32 * std::f32::consts::TAU;
            v.extend_from_slice(&[q.0, q.1, a.cos(), a.sin(), cls]);
            col.extend_from_slice(&c);
        }
        for i in 0..n as u32 {
            idx.extend_from_slice(&[base, base + 1 + i, base + 1 + (i + 1) % n as u32]);
        }
    }
}

pub fn push_poly(v: &mut Vec<f32>, col: &mut Vec<u8>, idx: &mut Vec<u32>, p: &[(f32, f32)], c: [u8; 4]) {
    push_line(v, col, idx, p, c, 0.0);
}

pub fn push_seg(v: &mut Vec<f32>, col: &mut Vec<u8>, idx: &mut Vec<u32>, a: (f32, f32), b: (f32, f32), c: [u8; 4]) {
    push_line(v, col, idx, &[a, b], c, 0.0);
}
