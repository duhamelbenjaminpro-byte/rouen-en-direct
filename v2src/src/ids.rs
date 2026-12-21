//! Rattachement des courses du temps réel aux horaires embarqués.
//!
//! Le réseau renumérote toutes ses courses à chaque nouvelle offre (plusieurs fois par mois). Se fier au seul numéro
//! donnait alors un tracé, un terminus et des horaires d'une autre ligne (constaté le 21/12/2026 : 341 courses sur 894).
//! Une course est donc reconnue par sa ligne, son heure de départ, son jour et ses arrêts ; le numéro ne sert qu'à confirmer.
//! Une course introuvable reçoit un numéro préfixé « x », qui ne correspond à aucune course embarquée.

use crate::data::Net;
use crate::timetable::{self, Tt};
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

/// (ligne, minute de départ) → (motif, rang de la course dans le motif)
type Index = HashMap<(String, i64), Vec<(usize, usize)>>;

thread_local! {
    static IX: RefCell<Option<(Rc<Tt>, Index)>> = const { RefCell::new(None) };
    /// numéro du flux → numéro embarqué, pour les flux qui ne donnent pas les arrêts
    static MAP: RefCell<HashMap<String, String>> = RefCell::new(HashMap::new());
    /// courses dont le numéro est juste, courses au total (dernière série)
    static HEALTH: Cell<(u32, u32)> = const { Cell::new((0, 0)) };
}

fn index(tt: &Tt) -> Index {
    let mut ix: Index = HashMap::new();
    for (pi, p) in tt.pat.iter().enumerate() {
        for (k, t) in p.trips.iter().enumerate() {
            ix.entry((p.rk.clone(), (t.0 / 60_000.0).round() as i64)).or_default().push((pi, k));
        }
    }
    ix
}

fn minutes(v: &Value) -> Option<i64> {
    let mut it = v.as_str()?.split(':').map(|x| x.trim().parse::<i64>().ok());
    Some(it.next()?? * 60 + it.next()??)
}

/// Choisit la course d'après les candidates (numéro, arrêts, terminus) partant de la même ligne à la même minute.
fn pick(cands: &[(&str, &[usize], &str)], raw: &str, stops: &[usize], head: Option<&str>) -> Option<String> {
    let covers = |st: &[usize]| stops.iter().filter(|s| st.contains(s)).count();
    // au moins 80 % des arrêts annoncés, dont le dernier
    let fits = |st: &[usize]| stops.last().is_none_or(|l| st.contains(l)) && covers(st) * 10 >= stops.len() * 8;
    if let Some(c) = cands.iter().find(|c| c.0 == raw && fits(c.1)) {
        return Some(c.0.to_string());
    }
    if !stops.is_empty() {
        return cands.iter().filter(|c| fits(c.1)).max_by_key(|c| (covers(c.1), std::cmp::Reverse(c.1.len()))).map(|c| c.0.to_string());
    }
    let mut same = cands.iter().filter(|c| head.is_none_or(|h| h == c.2));
    match (same.next(), same.next()) {
        (Some(c), None) => Some(c.0.to_string()),
        _ => None,
    }
}

/// Numéro embarqué de la course `trip` (objet « trip » du GTFS-RT) ; `stops` : arrêts annoncés, s'ils sont connus.
pub fn canon(net: &Net, raw: &str, rk: &str, trip: &Value, stops: &[usize]) -> String {
    if raw.is_empty() {
        return String::new();
    }
    let unknown = || format!("x{raw}");
    let by_shape = || match (net.t.get(raw), net.r.get(rk)) {
        (Some(t), Some(r)) if r.s.contains(&t.0) => raw.to_string(),
        _ => unknown(),
    };
    let Some(tt) = timetable::get() else { return by_shape() };
    let (Some(m), Some(r)) = (minutes(&trip["startTime"]), net.r.get(rk)) else { return by_shape() };
    let date = trip["startDate"].as_str().unwrap_or("");
    let key = format!("{raw}|{date}|{rk}");
    if stops.is_empty() {
        if let Some(c) = MAP.with(|x| x.borrow().get(&key).cloned()) {
            return c;
        }
    }
    let day = match (date.get(0..4).and_then(|x| x.parse::<u32>().ok()), date.get(4..6).and_then(|x| x.parse::<i32>().ok()), date.get(6..8).and_then(|x| x.parse::<i32>().ok())) {
        (Some(y), Some(mo), Some(d)) => js_sys::Date::new_with_year_month_day(y, mo - 1, d).get_time(),
        _ => js_sys::Date::now(),
    };
    let di = tt.day_idx(day);
    let res = IX.with(|x| {
        let mut x = x.borrow_mut();
        if x.as_ref().is_none_or(|(t, _)| !Rc::ptr_eq(t, &tt)) {
            *x = Some((tt.clone(), index(&tt)));
        }
        let ix = &x.as_ref().unwrap().1;
        let cands: Vec<(&str, &[usize], &str)> = ix
            .get(&(rk.to_string(), m))
            .into_iter()
            .flatten()
            .filter_map(|&(pi, k)| {
                let p = &tt.pat[pi];
                let t = &p.trips[k];
                (t.1 >= 0 && tt.sv[t.1 as usize].contains(&di)).then(|| (t.2.as_str(), p.st.as_slice(), net.hd.get(p.h.max(0) as usize).map(|s| s.as_str()).unwrap_or("")))
            })
            .collect();
        let dir = trip["directionId"].as_u64().or_else(|| trip["directionId"].as_str().and_then(|s| s.parse().ok()));
        pick(&cands, raw, stops, dir.and_then(|d| r.h.get(d as usize)).map(|s| s.as_str()))
    });
    let c = res.unwrap_or_else(unknown);
    if !stops.is_empty() {
        MAP.with(|x| {
            let mut x = x.borrow_mut();
            if x.len() > 8000 {
                x.clear();
            }
            x.insert(key, c.clone());
        });
    }
    c
}

pub fn set_health(same: u32, all: u32) {
    HEALTH.with(|h| h.set((same, all)));
}

pub fn health() -> (u32, u32) {
    HEALTH.with(|h| h.get())
}

/// Les numéros du flux sont-ils ceux des horaires embarqués ? (sinon, un numéro seul ne prouve rien)
pub fn numbers_match() -> bool {
    let (s, n) = health();
    n < 20 || s * 100 >= n * 95
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renumerotation() {
        let (a, b): (Vec<usize>, Vec<usize>) = (vec![1, 2, 3, 4], vec![4, 3, 2, 1, 9]);
        let c: Vec<(&str, &[usize], &str)> = vec![("10", &a, "Nord"), ("11", &b, "Sud")];
        // même numéro, mêmes arrêts : gardé
        assert_eq!(pick(&c, "10", &[2, 3, 4], None).as_deref(), Some("10"));
        // le numéro désigne une autre course : les arrêts priment
        assert_eq!(pick(&c, "10", &[2, 1, 9], None).as_deref(), Some("11"));
        assert_eq!(pick(&c, "777", &[2, 3, 4], None).as_deref(), Some("10"));
        // sans arrêts : le sens tranche, sinon rien
        assert_eq!(pick(&c, "777", &[], Some("Sud")).as_deref(), Some("11"));
        assert_eq!(pick(&c, "777", &[], None), None);
        // arrêts inconnus de la ligne : aucune course inventée
        assert_eq!(pick(&c, "10", &[50, 51], None), None);
    }
}
