//! Avancée d'un véhicule après son dernier relevé GPS (le réseau n'en donne qu'un toutes les 30 s).
//!
//! `data/allure.json` (produit par tools/modele_positions.py) contient l'allure habituelle de chaque portion de rue,
//! arrêts et feux compris, et de petits arbres de décision qui la combinent à la vitesse récente du véhicule, à
//! l'horaire en direct et aux arrêts proches. Les véhicules suivis pendant l'utilisation corrigent l'allure du moment.

use crate::data::{Geo, Net, KX, KY};
use serde::Deserialize;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

const B: f64 = 40.0;
const STEP: f64 = 20.0;
/// délais calculés (s) : 0, 10, … 100
pub const NH: usize = 11;
/// informations données aux arbres
const NF: usize = 12;

#[derive(Deserialize)]
struct Raw {
    base: f64,
    trees: Vec<Vec<f64>>,
    cells: Vec<i64>,
}

type Key = (i32, i32, u8);

/// Allure (s pour 20 m) : habituelle et son poids, observée en direct et son poids.
#[derive(Clone, Copy, Default)]
struct Pace {
    p0: f64,
    n0: f64,
    p1: f64,
    n1: f64,
}

#[derive(Default)]
struct Model {
    base: f64,
    trees: Vec<Vec<f64>>,
    cells: HashMap<Key, Pace>,
}

thread_local! {
    static M: RefCell<Model> = RefCell::new(Model::default());
    static CELL: RefCell<HashMap<(usize, i64), Key>> = RefCell::new(HashMap::new());
    static STOPS: RefCell<HashMap<usize, Rc<Vec<f64>>>> = RefCell::new(HashMap::new());
}

pub fn ready() -> bool {
    M.with(|m| !m.borrow().trees.is_empty())
}

pub fn parse(t: &str) -> bool {
    let Ok(r) = serde_json::from_str::<Raw>(t) else { return false };
    // arbres bien formés : des nœuds de 4 nombres dont les renvois restent dans l'arbre et avancent
    let ok = r.trees.iter().all(|a| a.len() % 4 == 0 && !a.is_empty() && a.chunks_exact(4).enumerate().all(|(i, n)| n[0] < 0.0 || n[0] < NF as f64 && [n[2], n[3]].iter().all(|j| *j > i as f64 && (*j as usize) < a.len() / 4)));
    if !ok {
        return false;
    }
    let (mut x, mut y) = (0, 0);
    let cells = r
        .cells
        .chunks_exact(5)
        .map(|c| {
            x += c[0];
            y += c[1];
            ((x as i32, y as i32, c[2] as u8), Pace { p0: c[3] as f64 / 10.0, n0: c[4] as f64, ..Default::default() })
        })
        .collect();
    M.with(|m| *m.borrow_mut() = Model { base: r.base, trees: r.trees, cells });
    true
}

fn cell(g: &Geo, sh: usize, k: i64) -> Key {
    if let Some(c) = CELL.with(|c| c.borrow().get(&(sh, k)).copied()) {
        return c;
    }
    let x = k as f64 * STEP + STEP / 2.0;
    let p = |d: f64| {
        let q = g.at(d);
        (q.1 * KX, q.0 * KY)
    };
    let (a, b, m) = (p(x - 8.0), p(x + 8.0), p(x));
    let h = (((b.0 - a.0).atan2(b.1 - a.1).to_degrees() + 360.0 + 22.5) % 360.0 / 45.0) as u8;
    let c = ((m.0 / B).floor() as i32, (m.1 / B).floor() as i32, h);
    CELL.with(|x| x.borrow_mut().insert((sh, k), c));
    c
}

impl Model {
    fn pace(&self, k: &Key) -> Option<(f64, f64)> {
        let c = self.cells.get(k)?;
        let w = c.n0.min(4.0);
        let n = w + c.n1;
        (n > 0.0).then(|| ((c.p0 * w + c.p1 * c.n1) / n, c.n0 + c.n1))
    }

    fn tree(&self, f: &[f64; NF]) -> f64 {
        self.base
            + self
                .trees
                .iter()
                .map(|a| {
                    let mut i = 0;
                    loop {
                        let n = &a[i * 4..i * 4 + 4];
                        if n[0] < 0.0 {
                            return n[1];
                        }
                        i = if f[n[0] as usize] <= n[1] { n[2] } else { n[3] } as usize;
                    }
                })
                .sum::<f64>()
    }

    /// Avancée à chaque délai en suivant l'allure des rues, et part de portions connues.
    fn follow(&self, g: &Geo, sh: usize, x0: f64, v2: f64) -> [(f64, f64); NH] {
        let len = g.cum.last().copied().unwrap_or(0.0);
        let fb = (STEP / v2.clamp(2.5, 12.0)).min(8.0);
        let (mut x, mut el, mut kn, mut tot) = (x0, 0.0, 0.0, 0.0);
        let mut o = [(0.0, 0.0); NH];
        for (i, o) in o.iter_mut().enumerate() {
            let h = i as f64 * 10.0;
            while el < h && x < len - 1.0 {
                let k = (x / STEP).floor();
                tot += 1.0;
                let q = match self.pace(&cell(g, sh, k as i64)) {
                    Some((p, n)) => {
                        kn += 1.0;
                        let w = n / (n + 1.0);
                        p * w + fb * (1.0 - w)
                    }
                    None => fb,
                }
                .max(0.5);
                let dx = (k + 1.0) * STEP - x;
                let t = q * dx / STEP;
                if el + t >= h {
                    x += dx * (h - el) / t;
                    el = h;
                } else {
                    x += dx + 1e-6;
                    el += t;
                }
            }
            *o = (x - x0, if tot > 0.0 { kn / tot } else { 0.0 });
        }
        o
    }
}

/// Position des arrêts le long d'un tracé (course la plus complète).
fn stops(net: &Net, sh: usize) -> Rc<Vec<f64>> {
    if let Some(s) = STOPS.with(|s| s.borrow().get(&sh).cloned()) {
        return s;
    }
    let (Some(tt), Some(g)) = (crate::timetable::get(), net.geo(sh)) else { return Rc::new(vec![]) };
    let mut f = 0.0;
    let v: Vec<f64> = tt
        .pat
        .iter()
        .filter(|p| p.sh == sh as i64)
        .max_by_key(|p| p.st.len())
        .map(|p| p.st.iter().filter_map(|&i| g.proj(net.s[i].1, net.s[i].2, f).filter(|q| q.1 < 200.0).map(|q| { f = q.0; f })).collect())
        .unwrap_or_default();
    let r = Rc::new(v);
    STOPS.with(|s| s.borrow_mut().insert(sh, r.clone()));
    r
}

/// Ce que l'on sait d'un véhicule : relevés récents (instant en s, avancée) et passage à la dernière borne de 20 m.
#[derive(Clone, Default)]
pub struct Track {
    fx: std::collections::VecDeque<(f64, f64)>,
    mark: Option<(i64, f64)>,
}

impl Track {
    pub fn clear(&mut self) {
        self.fx.clear();
        self.mark = None;
    }

    pub fn dump(&self) -> Vec<(f64, f64)> {
        self.fx.iter().copied().collect()
    }

    /// Nouveau relevé. `learn` : le véhicule suit son tracé habituel, son allure renseigne la rue.
    pub fn push(&mut self, net: &Net, sh: usize, ts: f64, x: f64, learn: bool) {
        let x = self.fx.back().map(|l| x.max(l.1)).unwrap_or(x);
        if let Some(&(t0, x0)) = self.fx.back() {
            if ts - t0 > 150.0 {
                self.clear();
            } else if x > x0 {
                if let (Some(g), true) = (net.geo(sh), learn) {
                    for k in (x0 / STEP).floor() as i64 + 1..=(x / STEP).floor() as i64 {
                        let t = t0 + (ts - t0) * (k as f64 * STEP - x0) / (x - x0);
                        if let Some((kp, tp)) = self.mark {
                            if kp == k - 1 {
                                seen(cell(g, sh, kp), (t - tp).clamp(0.5, 90.0));
                            }
                        }
                        self.mark = Some((k, t));
                    }
                }
            }
        }
        self.fx.push_back((ts, x));
        if self.fx.len() > 9 {
            self.fx.pop_front();
        }
    }
}

fn seen(k: Key, s: f64) {
    M.with(|m| {
        let mut m = m.borrow_mut();
        if m.trees.is_empty() {
            return;
        }
        let c = m.cells.entry(k).or_default();
        // moyenne qui oublie : les derniers passages comptent plus
        let n = c.n1.min(5.0);
        c.p1 = (c.p1 * n + s) / (n + 1.0);
        c.n1 = n + 1.0;
    });
}

/// Avancée (m) à 0, 10, … 100 s après le dernier relevé. `sched` : avancée selon l'horaire en direct, si elle est
/// fiable ; `lag` : retard du véhicule sur cet horaire (s), s'il en a un.
pub fn plan(net: &Net, sh: usize, tr: &Track, rail: bool, sched: Option<[f64; NH]>, lag: Option<f64>) -> Option<[f64; NH]> {
    let g = net.geo(sh)?;
    let &(ts, x) = tr.fx.back()?;
    M.with(|m| {
        let m = m.borrow();
        if m.trees.is_empty() {
            return None;
        }
        let len = *g.cum.last()?;
        let n = tr.fx.len();
        // vitesses inconnues au premier relevé : le modèle a appris ce cas à part (-1)
        let (mut v, mut v2, mut still, mut w) = (-1.0, -1.0, -1.0, 6.0);
        if n > 1 && ts - tr.fx[n - 2].0 >= 5.0 {
            let (a, b) = (tr.fx[n - 2], tr.fx[n.saturating_sub(3)]);
            v = (x - a.1) / (ts - a.0);
            v2 = (x - b.1) / (ts - b.0);
            w = v2;
            still = (ts - tr.fx.iter().rev().find(|q| q.1 < x - 8.0).unwrap_or(&tr.fx[0]).0).min(200.0);
        }
        let f = m.follow(g, sh, x, w);
        let st = stops(net, sh);
        let k = st.partition_point(|s| *s <= x + 12.0);
        let nx = |j: usize| st.get(k + j).map(|s| (s - x).min(1500.0)).unwrap_or(1500.0);
        let near = st.iter().map(|s| (s - x).abs()).fold(300.0, f64::min);
        let lag = lag.map(|l| l.clamp(-600.0, 600.0)).unwrap_or(999.0);
        let mut o = [0.0; NH];
        for i in 1..NH {
            let h = i as f64 * 10.0;
            let cu = sched.map(|s| s[i]).unwrap_or(w * h).clamp(0.0, 15.0 * h);
            let p = m.tree(&[h, v, v2, still, cu, f[i].0, f[i].1, nx(0), nx(1), near, rail as u8 as f64, lag]);
            // jamais en arrière, jamais au-delà du terminus
            o[i] = p.max(o[i - 1]).min(15.0 * h).min((len - x).max(0.0));
        }
        Some(o)
    })
}

/// Valeur de la courbe `p` après `el` secondes.
pub fn at(p: &[f64; NH], el: f64) -> f64 {
    let q = (el / 10.0).max(0.0);
    let i = q.floor() as usize;
    if i + 1 >= NH {
        // relevé très en retard : on ralentit au lieu de foncer dans l'inconnu
        return p[NH - 1] + (el - 100.0).clamp(0.0, 80.0) * 2.0;
    }
    p[i] + (p[i + 1] - p[i]) * (q - i as f64)
}

/// Portions connues, et portions vues en direct (tests).
pub fn stats() -> (usize, usize) {
    M.with(|m| {
        let m = m.borrow();
        (m.cells.len(), m.cells.values().filter(|c| c.n1 > 0.0).count())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn memes_reponses_que_l_entrainement() {
        assert!(parse(include_str!("../../data/allure.json")));
        let j: serde_json::Value = serde_json::from_str(include_str!("../../tests/allure_cas.json")).unwrap();
        for (x, y) in j["x"].as_array().unwrap().iter().zip(j["y"].as_array().unwrap()) {
            let f: Vec<f64> = x.as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
            let r = M.with(|m| m.borrow().tree(&f.try_into().unwrap()));
            assert!((r - y.as_f64().unwrap()).abs() < 3.0, "{r} {y}");
        }
        assert!(!parse("{\"base\":0,\"trees\":[[0,1,0,0]],\"cells\":[]}"));
    }
    #[test]
    fn courbe() {
        let p: [f64; NH] = std::array::from_fn(|i| i as f64 * 50.0);
        assert_eq!(at(&p, 25.0), 125.0);
        assert_eq!(at(&p, 110.0), 520.0);
    }
}
