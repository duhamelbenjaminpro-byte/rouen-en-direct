//! Transforme une tuile décodée en triangles prêts pour le GPU.

use crate::mvt::{self, Kind, Layer};
use crate::style::{self, Rgba, Theme};

#[derive(Default)]
pub struct Mesh {
    /// surfaces : x, y (coordonnées de tuile)
    pub fpos: Vec<f32>,
    pub fcol: Vec<u8>,
    pub fidx: Vec<u32>,
    /// bâtiments, à part pour pouvoir les dessiner en volume
    pub bpos: Vec<f32>,
    pub bidx: Vec<u32>,
    /// bâtiments avec leur hauteur (tuiles de rue seulement), pour la vue en relief
    pub bld: Vec<crate::relief::Bld>,
    /// traits : x, y, décalage x, décalage y (unités de demi-largeur), classe
    pub lv: Vec<f32>,
    pub lcol: Vec<u8>,
    pub lidx: Vec<u32>,
    pub labels: Vec<Label>,
}

#[derive(Clone)]
pub struct Label {
    pub text: String,
    pub x: f32,
    pub y: f32,
    /// plus petit = plus important
    pub rank: u8,
    /// angle du texte (radians) pour les noms de rues, 0 sinon
    pub angle: f32,
    pub kind: LabelKind,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LabelKind {
    Place,
    Street,
    Water,
}

pub const WANT: &[&str] = &["water", "waterway", "landcover", "landuse", "park", "building", "transportation", "transportation_name", "place", "water_name"];

fn area(r: &[[i32; 2]]) -> f64 {
    let mut a = 0.0;
    for w in r.windows(2) {
        a += w[0][0] as f64 * w[1][1] as f64 - w[1][0] as f64 * w[0][1] as f64;
    }
    a
}

/// Regroupe les anneaux en polygones (extérieur puis trous) et les triangule.
fn polys(geom: &[Vec<[i32; 2]>], pos: &mut Vec<f32>, idx: &mut Vec<u32>, col: Option<(&mut Vec<u8>, Rgba)>) {
    let mut groups: Vec<Vec<&Vec<[i32; 2]>>> = vec![];
    for r in geom {
        if r.len() < 4 {
            continue;
        }
        let a = area(r);
        if a > 0.0 || groups.is_empty() {
            groups.push(vec![r]);
        } else if let Some(g) = groups.last_mut() {
            g.push(r);
        }
    }
    let mut colv = col;
    for g in groups {
        let mut flat: Vec<f64> = vec![];
        let mut holes = vec![];
        for (k, r) in g.iter().enumerate() {
            if k > 0 {
                holes.push(flat.len() / 2);
            }
            // le dernier point répète le premier
            for p in &r[..r.len() - 1] {
                flat.push(p[0] as f64);
                flat.push(p[1] as f64);
            }
        }
        let Ok(tri) = earcutr::earcut(&flat, &holes, 2) else { continue };
        let base = (pos.len() / 2) as u32;
        for c in flat.chunks_exact(2) {
            pos.push(c[0] as f32);
            pos.push(c[1] as f32);
        }
        if let Some((cv, c)) = colv.as_mut() {
            for _ in 0..flat.len() / 2 {
                cv.extend_from_slice(c);
            }
        }
        idx.extend(tri.into_iter().map(|i| base + i as u32));
    }
}

fn line(m: &mut Mesh, pts: &[[i32; 2]], cls: u8, c: Rgba) {
    for w in pts.windows(2) {
        let (ax, ay, bx, by) = (w[0][0] as f32, w[0][1] as f32, w[1][0] as f32, w[1][1] as f32);
        let (dx, dy) = (bx - ax, by - ay);
        let l = (dx * dx + dy * dy).sqrt();
        if l < 0.01 {
            continue;
        }
        let (ux, uy) = (dx / l, dy / l);
        let (nx, ny) = (-uy, ux);
        let b = (m.lv.len() / 5) as u32;
        // bouts carrés : chaque segment déborde d'une demi-largeur, ce qui ferme les jointures
        for (px, py, ox, oy) in [(ax, ay, -ux + nx, -uy + ny), (ax, ay, -ux - nx, -uy - ny), (bx, by, ux + nx, uy + ny), (bx, by, ux - nx, uy - ny)] {
            m.lv.extend_from_slice(&[px, py, ox, oy, cls as f32]);
            m.lcol.extend_from_slice(&c);
        }
        m.lidx.extend_from_slice(&[b, b + 1, b + 2, b + 1, b + 3, b + 2]);
    }
}

fn longest(geom: &[Vec<[i32; 2]>]) -> Option<(f32, f32, f32, f32)> {
    // milieu du plus long tronçon et son angle
    let mut best: Option<(f32, f32, f32, f32)> = None;
    for g in geom {
        for w in g.windows(2) {
            let (dx, dy) = ((w[1][0] - w[0][0]) as f32, (w[1][1] - w[0][1]) as f32);
            let l = (dx * dx + dy * dy).sqrt();
            if best.map_or(true, |b| l > b.0) {
                let mut a = dy.atan2(dx);
                if a > std::f32::consts::FRAC_PI_2 {
                    a -= std::f32::consts::PI;
                } else if a < -std::f32::consts::FRAC_PI_2 {
                    a += std::f32::consts::PI;
                }
                best = Some((l, (w[0][0] as f32 + w[1][0] as f32) / 2.0, (w[0][1] as f32 + w[1][1] as f32) / 2.0, a));
            }
        }
    }
    best
}

pub fn build(layers: &[Layer], t: &Theme, tz: u8) -> Mesh {
    let mut m = Mesh::default();
    let get = |n: &str| layers.iter().find(|l| l.name == n);
    let fill = |m: &mut Mesh, _l: &Layer, f: &mvt::Feature, c: Rgba| {
        if f.kind == Kind::Poly {
            polys(&f.geom, &mut m.fpos, &mut m.fidx, Some((&mut m.fcol, c)));
        }
    };
    // ordre de dessin : végétation, eau, bâtiments
    for name in ["landcover", "landuse", "park"] {
        if let Some(l) = get(name) {
            for f in &l.features {
                let c = l.str(f, "class");
                let green = matches!(c, "grass" | "wood" | "forest" | "park" | "cemetery" | "garden" | "meadow" | "scrub" | "farmland" | "pitch" | "playground" | "recreation_ground" | "golf_course") || name == "park";
                if green {
                    fill(&mut m, l, f, t.green);
                }
            }
        }
    }
    if let Some(l) = get("water") {
        for f in &l.features {
            if l.str(f, "class") != "swimming_pool" {
                fill(&mut m, l, f, t.water);
            }
        }
    }
    if tz >= 13 {
        if let Some(l) = get("building") {
            for f in &l.features {
                if f.kind == Kind::Poly {
                    polys(&f.geom, &mut m.bpos, &mut m.bidx, None);
                    if tz >= 14 && l.get(f, "hide_3d").is_none() {
                        let h = l.num(f, "render_height").unwrap_or(6.0) as f32;
                        let min = l.num(f, "render_min_height").unwrap_or(0.0) as f32;
                        for r in f.geom.iter().filter(|r| r.len() >= 4) {
                            let q: Vec<[i16; 2]> = r[..r.len() - 1].iter().map(|p| [p[0] as i16, p[1] as i16]).collect();
                            if area(r) > 0.0 || m.bld.is_empty() {
                                m.bld.push(crate::relief::Bld { h: h.clamp(3.0, 160.0), min: min.min(h), rings: vec![q] });
                            } else if let Some(b) = m.bld.last_mut() {
                                b.rings.push(q);
                            }
                        }
                    }
                }
            }
        }
    }
    // traits : cours d'eau puis routes, des plus petites aux plus grandes (les grandes passent dessus)
    if let Some(l) = get("waterway") {
        for f in &l.features {
            let cls = if matches!(l.str(f, "class"), "river" | "canal") { style::RIVER } else { style::STREAM };
            for g in &f.geom {
                line(&mut m, g, cls, t.water);
            }
        }
    }
    if let Some(l) = get("transportation") {
        let mut fs: Vec<(u8, bool, &mvt::Feature)> = l
            .features
            .iter()
            .filter(|f| f.kind == Kind::Line)
            .filter_map(|f| style::road_class(l.str(f, "class")).map(|c| (c, l.str(f, "brunnel") == "tunnel", f)))
            .collect();
        // tunnels d'abord, puis par importance
        fs.sort_by_key(|(c, tun, _)| (!*tun, if *c == style::RAIL { 0 } else { *c + 1 }));
        for (cls, tun, f) in fs {
            let mut c = t.road(cls);
            if tun {
                c = style::mix(c, t.land, 0.55);
            }
            for g in &f.geom {
                line(&mut m, g, cls, c);
            }
        }
    }
    // étiquettes
    if let Some(l) = get("place") {
        for f in &l.features {
            let name = l.str(f, "name");
            if name.is_empty() {
                continue;
            }
            let rank = match l.str(f, "class") {
                "city" => 0,
                "town" => 1,
                "village" | "suburb" => 2,
                "quarter" | "neighbourhood" => 3,
                _ => 4,
            };
            if let Some(p) = f.geom.first().and_then(|g| g.first()) {
                m.labels.push(Label { text: name.to_string(), x: p[0] as f32, y: p[1] as f32, rank, angle: 0.0, kind: LabelKind::Place });
            }
        }
    }
    if let Some(l) = get("transportation_name") {
        for f in &l.features {
            let name = l.str(f, "name");
            let cls = style::road_class(l.str(f, "class"));
            if name.is_empty() || cls.map_or(true, |c| c == style::PATH || c == style::RAIL) {
                continue;
            }
            if let Some((len, x, y, a)) = longest(&f.geom) {
                if len < 300.0 {
                    continue;
                }
                let rank = 10 - cls.unwrap_or(0).min(7);
                m.labels.push(Label { text: name.to_string(), x, y, rank, angle: a, kind: LabelKind::Street });
            }
        }
    }
    if let Some(l) = get("water_name") {
        for f in &l.features {
            let name = l.str(f, "name");
            if let (false, Some(p)) = (name.is_empty(), f.geom.first().and_then(|g| g.first())) {
                m.labels.push(Label { text: name.to_string(), x: p[0] as f32, y: p[1] as f32, rank: 5, angle: 0.0, kind: LabelKind::Water });
            }
        }
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn maillage_rouen() {
        let Ok(b) = std::fs::read("/tmp/tiles/t14.pbf") else { return };
        let ls = mvt::decode(&b, &|n| WANT.contains(&n));
        let m = build(&ls, &style::LIGHT, 14);
        println!("surfaces {} tri, bâtiments {} tri, traits {} seg, étiquettes {}", m.fidx.len() / 3, m.bidx.len() / 3, m.lidx.len() / 6, m.labels.len());
        assert!(m.fidx.len() > 30 && m.bidx.len() > 1000 && m.lidx.len() > 1000);
        assert!(m.fidx.iter().all(|&i| (i as usize) < m.fpos.len() / 2));
        assert_eq!(m.lcol.len() / 4, m.lv.len() / 5);
    }
}
