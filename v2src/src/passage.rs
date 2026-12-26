//! Heures de passage recalées sur la vraie place du véhicule.
//!
//! Le réseau continue parfois d'annoncer l'heure prévue alors que le bus n'a pas quitté son terminus. Quand le GPS
//! contredit nettement l'horaire annoncé, on compte le temps qu'il lui faut vraiment jusqu'à l'arrêt. On ne fait que
//! retarder : annoncer un bus plus tôt que le réseau ferait courir pour rien.

use crate::data::{dist, Net};
use crate::live::Fleet;
use crate::rt::Rt;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// Retard constaté d'une course.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Held {
    /// à ajouter aux heures annoncées (ms), à partir de l'arrêt de rang `from`
    pub shift: f64,
    pub from: usize,
    /// le véhicule n'a pas encore quitté son terminus de départ
    pub term: bool,
}

/// En deçà, l'écart peut venir de la mesure ; au-delà du maximum, le véhicule fait sans doute une autre course.
const MIN: f64 = 45_000.0;
const MAX: f64 = 15.0 * 60_000.0;
/// position trop ancienne pour contredire l'horaire
const FRESH: f64 = 120_000.0;

/// `st` : (arrivée, départ, avancée) des arrêts annoncés ; `d` : avancée du véhicule, relevée à `ts`.
fn held(st: &[(f64, f64, Option<f64>)], d: f64, ts: f64, now: f64, term: bool) -> Option<Held> {
    let n = st.iter().position(|x| x.2.is_some_and(|p| p > d + 40.0))?;
    let (a, pn) = (st[n].0, st[n].2?);
    if term && n > 0 && st[n - 1].1 > now {
        // il attend son heure de départ : pas en retard
        return None;
    }
    let left = match st[..n].iter().rev().find_map(|x| x.2.map(|p| (x.1, p))) {
        Some((d0, p0)) if pn > p0 + 1.0 && a > d0 => (a - d0) * ((pn - d) / (pn - p0)).clamp(0.0, 1.0),
        // l'arrêt précédent n'est plus annoncé : allure de bus en ville
        _ if pn - d < 3000.0 => (pn - d) / 5.5 * 1000.0,
        _ => return None,
    };
    let real = if term { now + left } else { (ts + left).max(now) };
    let shift = real - a;
    (MIN..=MAX).contains(&shift).then_some(Held { shift, from: n, term })
}

type Along = Rc<Vec<Option<f64>>>;

thread_local! {
    /// avancée des arrêts de chaque course le long de son tracé, tant que les horaires ne changent pas
    static POS: RefCell<HashMap<String, (f64, Along)>> = RefCell::new(HashMap::new());
}

fn along(net: &Net, rt: &Rt, tk: &str, sh: usize) -> Option<Along> {
    if let Some(v) = POS.with(|p| p.borrow().get(tk).filter(|x| x.0 == rt.ts).map(|x| x.1.clone())) {
        return Some(v);
    }
    let (g, t) = (net.geo(sh)?, rt.trips.get(tk)?);
    let mut f = 0.0;
    let v: Along = Rc::new(t.s.iter().map(|x| g.proj(net.s[x.i].1, net.s[x.i].2, f).filter(|p| p.1 < 200.0).map(|p| { f = p.0; f })).collect());
    POS.with(|p| {
        let mut p = p.borrow_mut();
        if p.len() > 800 {
            p.clear();
        }
        p.insert(tk.to_string(), (rt.ts, v.clone()));
    });
    Some(v)
}

/// Recalcule les retards constatés de toutes les courses suivies.
pub fn update(net: &Net, fleet: &Fleet, rt: &mut Rt, now: f64) {
    let mut out = HashMap::new();
    for o in fleet.v.values() {
        let v = &o.v;
        if v.depot || o.no_trip || o.on_det || v.tk.is_empty() || v.ts <= 0.0 || now - v.ts > FRESH || rt.trip_disrupted(v.rk.as_deref().unwrap_or(""), &v.tk, now) {
            continue;
        }
        let Some(sh) = v.shape else { continue };
        let (Some(g), Some(t)) = (net.geo(sh), rt.trips.get(&v.tk)) else { continue };
        let p0 = g.at(0.0);
        let near = dist(v.lat, v.lon, p0.0, p0.1) < 300.0;
        // boucle de retournement ou quai d'attente : hors du tracé, mais tout près de son début
        let (d, term) = match o.fix() {
            Some(d) if near && d < 80.0 => (0.0, true),
            Some(d) => (d, false),
            None if near => (0.0, true),
            None => continue,
        };
        let Some(ps) = along(net, rt, &v.tk, sh) else { continue };
        let st: Vec<_> = t.s.iter().zip(ps.iter()).map(|(x, p)| (x.a, x.d, *p)).collect();
        if let Some(h) = held(&st, d, v.ts, now, term) {
            out.insert(v.tk.clone(), h);
        }
    }
    rt.held = out;
}

/// Le véhicule est-il vraiment devant l'arrêt ?
pub fn at_quay(o: &crate::live::Veh, lat: f64, lon: f64) -> bool {
    dist(o.disp.0, o.disp.1, lat, lon) < 70.0
}

/// Retards constatés en ce moment (tests) : course, arrêt suivant, heure annoncée, heure recalée, avancée de l'arrêt.
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn debug_held() -> String {
    crate::app::with(|a| {
        let v: Vec<_> = a.rt.held.iter().filter_map(|(tk, h)| {
            let t = a.rt.trips.get(tk)?;
            let p = POS.with(|p| p.borrow().get(tk).map(|x| x.1.clone()))?;
            Some(serde_json::json!({"t": tk, "arret": a.net.s[t.s[h.from].i].0, "i": t.s[h.from].i, "annonce": t.s[h.from].a, "recale": t.s[h.from].a + h.shift, "d": p[h.from], "terminus": h.term}))
        }).collect();
        serde_json::json!({"suivis": a.fleet.v.len(), "retards": v}).to_string()
    })
    .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    const M: f64 = 60_000.0;
    /// terminus à 0 m, puis deux arrêts ; départ prévu à 10 min
    fn st() -> Vec<(f64, f64, Option<f64>)> {
        vec![(10.0 * M, 10.0 * M, Some(0.0)), (12.0 * M, 12.0 * M, Some(600.0)), (13.0 * M, 13.0 * M, Some(1000.0))]
    }
    #[test]
    fn encore_au_terminus() {
        // 12 min : annoncé à quai au 2e arrêt, mais toujours au terminus
        let h = held(&st(), 0.0, 11.5 * M, 12.0 * M, true).unwrap();
        assert!(h.term && h.from == 1 && (h.shift - 2.0 * M).abs() < 1.0);
        // avant l'heure de départ : rien à dire
        assert_eq!(held(&st(), 0.0, 9.0 * M, 9.5 * M, true), None);
        // terminus déjà retiré des annonces
        let h = held(&st()[1..], 0.0, 11.5 * M, 12.0 * M, true).unwrap();
        assert!(h.from == 0 && (h.shift - 600.0 / 5.5 * 1000.0).abs() < 1.0);
    }
    #[test]
    fn en_route() {
        // à l'heure : à mi-chemin à mi-temps
        assert_eq!(held(&st(), 300.0, 11.0 * M, 11.2 * M, false), None);
        // en retard de 2 min au même endroit
        let h = held(&st(), 300.0, 13.0 * M, 13.2 * M, false).unwrap();
        assert!(!h.term && (h.shift - 2.0 * M).abs() < 1.0);
        // en avance : on n'annonce pas plus tôt
        assert_eq!(held(&st(), 500.0, 10.2 * M, 10.3 * M, false), None);
        // autre course, une heure d'écart
        assert_eq!(held(&st(), 300.0, 80.0 * M, 80.0 * M, false), None);
    }
}
