//! Déviations officielles publiées par le réseau (GTFS-RT TripModifications) : tracé de remplacement par course.
//!
//! Le flux complet de bus-tracker (`?tcar=1&format=json`, ~90 ko compressé) contient, pour chaque déviation,
//! les courses concernées et leur nouveau tracé. Un bus dévié est alors placé et avancé sur ce tracé au lieu
//! d'être figé à son dernier relevé. Rien n'est appris sur ces courses (ligne perturbée).

use crate::data::{dist, key, Geo, Net};
use serde_json::Value;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

#[derive(Default)]
struct Det {
    /// course → tracé de remplacement
    trips: HashMap<String, (Rc<Geo>, Rc<Vec<(f64, f64)>>)>,
    /// lignes ayant au moins une course déviée aujourd'hui
    routes: HashSet<String>,
    /// portions qui s'écartent du tracé habituel, pour la carte
    /// portions déviées à dessiner, avec leur ligne
    draw: Vec<(String, Vec<(f64, f64)>)>,
}

thread_local! {
    static D: RefCell<Det> = RefCell::new(Det::default());
    /// diagnostic : contrôle de cohérence de chaque tracé de déviation
    pub static REJ: RefCell<Vec<String>> = const { RefCell::new(vec![]) };
}

pub fn geo(tk: &str) -> Option<Rc<Geo>> {
    D.with(|d| d.borrow().trips.get(tk).map(|t| t.0.clone()))
}

/// Tracé de déviation et portions (début, fin, en m le long de ce tracé) qui s'écartent du tracé habituel.
pub fn trip(tk: &str) -> Option<(Rc<Geo>, Rc<Vec<(f64, f64)>>)> {
    D.with(|d| d.borrow().trips.get(tk).cloned())
}

pub fn official(rk: &str) -> bool {
    D.with(|d| d.borrow().routes.contains(rk))
}

pub fn portions() -> Vec<Vec<(f64, f64)>> {
    D.with(|d| d.borrow().draw.iter().map(|x| x.1.clone()).collect())
}

/// Portions déviées des lignes retenues.
pub fn portions_of(keep: &dyn Fn(&str) -> bool) -> Vec<Vec<(f64, f64)>> {
    D.with(|d| d.borrow().draw.iter().filter(|x| keep(&x.0)).map(|x| x.1.clone()).collect())
}

/// Polyligne encodée façon Google (précision 1e-5).
fn polyline(s: &str) -> Vec<(f64, f64)> {
    let b = s.as_bytes();
    let (mut i, mut la, mut lo) = (0usize, 0i64, 0i64);
    let mut out = vec![];
    let next = |i: &mut usize| -> Option<i64> {
        let (mut r, mut sh) = (0i64, 0u32);
        loop {
            let c = (*b.get(*i)? as i64) - 63;
            *i += 1;
            r |= (c & 0x1f) << sh;
            sh += 5;
            if c < 0x20 || sh > 60 {
                break;
            }
        }
        Some(if r & 1 != 0 { !(r >> 1) } else { r >> 1 })
    };
    while i < b.len() {
        let (Some(a), Some(o)) = (next(&mut i), next(&mut i)) else { break };
        la += a;
        lo += o;
        out.push((la as f64 / 1e5, lo as f64 / 1e5));
    }
    out
}

fn geo_of(pts: Vec<(f64, f64)>) -> Geo {
    let mut cum = vec![0.0];
    for k in 1..pts.len() {
        cum.push(cum[k - 1] + dist(pts[k - 1].0, pts[k - 1].1, pts[k].0, pts[k].1));
    }
    Geo { pts, cum }
}

/// Écart (m) d'un point au tracé, sans tenir compte du sens.
fn off(g: &Geo, lat: f64, lon: f64) -> f64 {
    g.proj(lat, lon, 0.0).map(|p| p.1).unwrap_or(1e9)
}

fn today() -> String {
    let d = js_sys::Date::new_0();
    format!("{:04}{:02}{:02}", d.get_full_year(), d.get_month() + 1, d.get_date())
}

pub fn ingest(j: &Value, net: &Net) {
    let Some(ents) = j["entity"].as_array() else { return };
    let day = today();
    let mut shapes: HashMap<&str, &str> = HashMap::new();
    for e in ents {
        if let (Some(id), Some(p)) = (e["shape"]["shapeId"].as_str(), e["shape"]["encodedPolyline"].as_str()) {
            if p.len() < 200_000 {
                shapes.insert(id, p);
            }
        }
    }
    let mut by_route: HashMap<usize, String> = HashMap::new();
    for (k, r) in &net.r {
        for &s in &r.s {
            by_route.insert(s, k.clone());
        }
    }
    let numbers = crate::ids::numbers_match();
    let mut det = Det::default();
    let mut built: HashMap<&str, Rc<Geo>> = HashMap::new();
    let mut drawn: HashSet<(&str, usize)> = HashSet::new();
    let mut spans: HashMap<(&str, usize), Rc<Vec<(f64, f64)>>> = HashMap::new();
    let mut plausible: HashMap<(&str, String), bool> = HashMap::new();
    REJ.with(|x| x.borrow_mut().clear());
    for e in ents {
        let tm = &e["tripModifications"];
        let Some(sel) = tm["selectedTrips"].as_array() else { continue };
        if let Some(ds) = tm["serviceDates"].as_array() {
            if !ds.is_empty() && !ds.iter().any(|d| d.as_str() == Some(day.as_str())) {
                continue;
            }
        }
        for s in sel {
            let Some(sid) = s["shapeId"].as_str() else { continue };
            let Some(poly) = shapes.get(sid) else { continue };
            let g = built
                .entry(sid)
                .or_insert_with(|| Rc::new(geo_of(polyline(poly))))
                .clone();
            if g.pts.len() < 2 || g.pts.iter().any(|p| !(p.0 > 48.9 && p.0 < 50.0 && p.1 > 0.3 && p.1 < 1.9)) {
                continue;
            }
            for t in s["tripIds"].as_array().into_iter().flatten() {
                let Some(t) = t.as_str() else { continue };
                // ces listes ne donnent que des numéros de course : inutilisables si l'offre a été renumérotée
                if !numbers {
                    continue;
                }
                let tk = key(t).to_string();
                let Some(&(shi, _)) = net.t.get(&tk) else { continue };
                let rk = by_route.get(&shi).cloned().unwrap_or_default();
                // tracés habituels de la ligne (tous sens et variantes) : un point n'est dévié que loin de tous
                let refs: Vec<&Geo> = net.r.get(&rk).map(|r| r.s.iter().filter_map(|&x| net.geo(x)).collect()).unwrap_or_default();
                let offr = |p: (f64, f64)| refs.iter().map(|g| off(g, p.0, p.1)).fold(1e9, f64::min);
                // une déviation suit surtout le tracé habituel : un tracé qui ne le recoupe presque pas est un
                // rattachement faux (course d'une autre ligne, données incohérentes) et serait dangereux à suivre
                let ok = *plausible.entry((sid, rk.clone())).or_insert_with(|| {
                    let on = g.pts.iter().filter(|&&p| offr(p) <= 40.0).count();
                    let r = !refs.is_empty() && on * 10 >= g.pts.len() * 3;
                    let n = net.r.get(&rk).map(|r| r.n.clone()).unwrap_or_default();
                    REJ.with(|x| x.borrow_mut().push(format!("{n} {sid} {on}/{} {}", g.pts.len(), if r { "ok" } else { "REJET" })));
                    r
                });
                if !ok {
                    continue;
                }
                det.routes.insert(rk.clone());
                // portions déviées : points du nouveau tracé à plus de 40 m du tracé habituel de la course
                if drawn.insert((sid, shi)) {
                    {
                        let mut run: Vec<(f64, f64)> = vec![];
                        let mut prev: Option<(f64, f64)> = None;
                        for &p in &g.pts {
                            if offr(p) > 40.0 {
                                if run.is_empty() {
                                    if let Some(q) = prev {
                                        run.push(q);
                                    }
                                }
                                run.push(p);
                            } else if !run.is_empty() {
                                run.push(p);
                                det.draw.push((rk.clone(), std::mem::take(&mut run)));
                            }
                            prev = Some(p);
                        }
                        if run.len() >= 2 {
                            det.draw.push((rk.clone(), run));
                        }
                    }
                }
                let sp = spans
                    .entry((sid, shi))
                    .or_insert_with(|| {
                        let mut v = vec![];
                        {
                            let mut cur: Option<f64> = None;
                            for (i, &p) in g.pts.iter().enumerate() {
                                let far = offr(p) > 40.0;
                                match (far, cur) {
                                    (true, None) => cur = Some(g.cum[i.saturating_sub(1)]),
                                    (false, Some(a)) => {
                                        v.push((a, g.cum[i]));
                                        cur = None;
                                    }
                                    _ => {}
                                }
                            }
                            if let Some(a) = cur {
                                v.push((a, *g.cum.last().unwrap_or(&a)));
                            }
                        }
                        Rc::new(v)
                    })
                    .clone();
                det.trips.insert(tk, (g.clone(), sp));
            }
        }
    }
    D.with(|d| *d.borrow_mut() = det);
}

/// Toutes les 5 min (et pas quand l'appli est en arrière-plan) : ~90 ko compressés par requête.
pub async fn poll() {
    // les déviations ne citent que des numéros de course : on attend de savoir si ces numéros sont ceux des horaires embarqués
    for _ in 0..20 {
        if crate::ids::health().1 > 0 {
            break;
        }
        crate::app::sleep(500).await;
    }
    loop {
        let vis = web_sys::window().and_then(|w| w.document()).map(|d| !d.hidden()).unwrap_or(true);
        if vis {
            if let Ok(t) = crate::net::fetch_text(&format!("{}?tcar=1&format=json", crate::app::BASE), true, 30000).await {
                if let Ok(j) = serde_json::from_str::<Value>(&t) {
                    crate::app::with(|a| {
                        ingest(&j, &a.net);
                        crate::more::redraw_detours();
                        crate::app::refresh_sheet(a);
                    });
                }
            }
        }
        crate::app::sleep(if vis { 300_000 } else { 30_000 }).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn polyligne() {
        // exemple de la documentation Google
        let p = polyline("_p~iF~ps|U_ulLnnqC_mqNvxq`@");
        assert_eq!(p.len(), 3);
        assert!((p[0].0 - 38.5).abs() < 1e-9 && (p[0].1 + 120.2).abs() < 1e-9);
        assert!((p[2].0 - 43.252).abs() < 1e-9 && (p[2].1 + 126.453).abs() < 1e-9);
    }
}

pub fn each_portion(f: &mut dyn FnMut(&str, &[(f64, f64)])) {
    D.with(|d| d.borrow().draw.iter().for_each(|x| f(&x.0, &x.1)));
}
