//! Apprentissage local de la marche réelle des véhicules, pour affiner leur position entre deux relevés GPS.
//!
//! Ce qui est appris, uniquement à partir des relevés GPS bruts publiés par le réseau (jamais de nos propres estimations,
//! sinon l'appli apprendrait ses erreurs) :
//! - la vitesse réelle par tronçon de 100 m de chaque tracé, arrêts et feux compris, par type de jour et tranche horaire ;
//! - l'écart systématique de notre modèle (en secondes d'avance ou de retard) par ligne et tranche horaire.
//!
//! Biais prévus et parades :
//! - l'appli n'apprend que quand elle est ouverte, donc surtout aux heures où tu l'utilises : chaque tranche horaire
//!   et type de jour est appris à part, et une tranche peu observée retombe sur la moyenne toutes tranches, puis sur
//!   les horaires (rétrécissement : poids n / (n + k)) ;
//! - travaux, déviations, changement d'horaires : oubli progressif (une mesure ne pèse jamais moins de 8 %),
//!   effacement des données non revues depuis 45 jours, et rien n'est appris sur une ligne perturbée ou déviée ;
//! - terminus (battements de plusieurs minutes), dépôts, sauts GPS : mesures écartées près des extrémités du tracé,
//!   au-delà de 22 m/s, ou sur des intervalles de moins de 5 s ou de plus de 2 min ;
//! - un seul véhicule très lent ne fausse pas tout : moyenne glissante bornée, corrections plafonnées à ±45 s ;
//! - données propres au téléphone, sans rien de personnel (vitesses de bus), jamais envoyées ; effaçables dans les réglages.

use std::cell::RefCell;
use std::collections::HashMap;

const BIN: f64 = 100.0;
const KEEP_MS: f64 = 45.0 * 86_400_000.0;
const MAX_KEYS: usize = 6000;

#[derive(Clone, Copy, Default)]
struct Cell {
    m: f64,
    n: f64,
    t: f64,
}

impl Cell {
    fn add(&mut self, x: f64, now: f64) {
        self.n += 1.0;
        let a = (1.0 / self.n).max(0.08);
        self.m += (x - self.m) * a;
        self.t = now;
    }
}

#[derive(Default)]
struct Learn {
    speed: HashMap<String, Cell>,
    bias: HashMap<String, Cell>,
    samples: f64,
    dirty: bool,
    on: bool,
}

thread_local! {
    static L: RefCell<Learn> = RefCell::new(Learn { on: true, ..Default::default() });
}

/// Tranche : type de jour (semaine, samedi, dimanche) × période (matin, journée, soir, nuit).
pub fn band(ts: f64) -> u8 {
    let d = js_sys::Date::new(&ts.into());
    let wd = d.get_day();
    let day = if wd == 0 { 2 } else if wd == 6 { 1 } else { 0 };
    let h = d.get_hours();
    let per = if (5..9).contains(&h) { 0 } else if (9..16).contains(&h) { 1 } else if (16..19).contains(&h) { 2 } else { 3 };
    day * 4 + per
}

pub fn enabled() -> bool {
    L.with(|l| l.borrow().on)
}

/// Deux relevés successifs d'un même véhicule sur la même course : vitesse réelle sur les tronçons parcourus.
pub fn observe(sh: usize, d0: f64, d1: f64, dt_s: f64, ts: f64, len: f64) {
    if !(5.0..=120.0).contains(&dt_s) || d1 < d0 - 15.0 {
        return;
    }
    let sp = ((d1 - d0).max(0.0) / dt_s).min(22.0);
    if (d1 - d0) / dt_s > 22.0 || d0 < 300.0 || d1 > len - 300.0 {
        return;
    }
    let b = band(ts);
    L.with(|l| {
        let mut l = l.borrow_mut();
        if !l.on {
            return;
        }
        let (b0, b1) = ((d0 / BIN) as i64, (d1 / BIN) as i64);
        if b1 - b0 > 25 {
            return;
        }
        for k in b0..=b1 {
            l.speed.entry(format!("{sh}|{k}|{b}")).or_default().add(sp, ts);
            l.speed.entry(format!("{sh}|{k}|a")).or_default().add(sp, ts);
        }
        l.samples += 1.0;
        l.dirty = true;
    });
}

/// Vitesse apprise au point `d` du tracé (m/s), rétrécie vers la moyenne toutes tranches ; None si trop peu observé.
pub fn speed(sh: usize, d: f64, ts: f64) -> Option<f64> {
    let k = (d / BIN) as i64;
    let b = band(ts);
    L.with(|l| {
        let l = l.borrow();
        if !l.on {
            return None;
        }
        let all = l.speed.get(&format!("{sh}|{k}|a")).copied()?;
        if all.n < 3.0 {
            return None;
        }
        let w = l.speed.get(&format!("{sh}|{k}|{b}")).map(|c| (c.m, c.n / (c.n + 4.0))).unwrap_or((0.0, 0.0));
        Some((w.0 * w.1 + all.m * (1.0 - w.1)).max(0.5))
    })
}

/// Écart du modèle au relevé (m, positif = trop en avance), converti en secondes ; appris par ligne et tranche.
pub fn observe_bias(rk: &str, err_m: f64, v: f64, ts: f64) {
    if err_m.abs() > 500.0 {
        return;
    }
    let s = (err_m / v.max(3.0)).clamp(-120.0, 120.0);
    let b = band(ts);
    L.with(|l| {
        let mut l = l.borrow_mut();
        if !l.on {
            return;
        }
        l.bias.entry(format!("{rk}|{b}")).or_default().add(s, ts);
        l.bias.entry(format!("{rk}|a")).or_default().add(s, ts);
        l.dirty = true;
    });
}

/// Correction (s) à retrancher au temps du modèle pour cette ligne ; nulle tant que peu de mesures.
pub fn bias_s(rk: &str, ts: f64) -> f64 {
    let b = band(ts);
    L.with(|l| {
        let l = l.borrow();
        if !l.on {
            return 0.0;
        }
        let all = l.bias.get(&format!("{rk}|a")).copied().unwrap_or_default();
        let band = l.bias.get(&format!("{rk}|{b}")).copied().unwrap_or_default();
        let wb = band.n / (band.n + 8.0);
        let m = band.m * wb + all.m * (1.0 - wb);
        (m * all.n / (all.n + 8.0)).clamp(-45.0, 45.0)
    })
}

/// (mesures, tronçons appris, lignes corrigées)
pub fn stats() -> (u64, usize, usize) {
    L.with(|l| {
        let l = l.borrow();
        (l.samples as u64, l.speed.keys().filter(|k| k.ends_with("|a")).count(), l.bias.keys().filter(|k| k.ends_with("|a")).count())
    })
}

fn ls() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok().flatten()
}

pub fn load() {
    let on = ls().and_then(|s| s.get_item("rouen-appris-off").ok().flatten()).is_none();
    let raw = ls().and_then(|s| s.get_item("rouen-appris").ok().flatten());
    let now = js_sys::Date::now();
    L.with(|l| {
        let mut l = l.borrow_mut();
        l.on = on;
        let Some(v) = raw.and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()) else { return };
        if v["v"].as_u64() != Some(1) {
            return;
        }
        let rd = |o: &serde_json::Value| -> HashMap<String, Cell> {
            o.as_object()
                .map(|m| {
                    m.iter()
                        .filter_map(|(k, x)| {
                            let a = x.as_array()?;
                            let c = Cell { m: a.first()?.as_f64()?, n: a.get(1)?.as_f64()?.min(500.0), t: a.get(2)?.as_f64()? };
                            (c.m.is_finite() && now - c.t < KEEP_MS && k.len() < 40).then(|| (k.clone(), c))
                        })
                        .collect()
                })
                .unwrap_or_default()
        };
        l.speed = rd(&v["s"]);
        l.bias = rd(&v["b"]);
        l.samples = v["n"].as_f64().unwrap_or(0.0);
    });
}

/// Sauvegarde (appelée régulièrement) : oublie le plus ancien au-delà de la taille maximale.
pub fn save() {
    let json = L.with(|l| {
        let mut g = l.borrow_mut();
        if !g.dirty || !g.on {
            return None;
        }
        g.dirty = false;
        let now = js_sys::Date::now();
        let l = &mut *g;
        for m in [&mut l.speed, &mut l.bias] {
            m.retain(|_, c| now - c.t < KEEP_MS);
            if m.len() > MAX_KEYS {
                let mut ts: Vec<f64> = m.values().map(|c| c.t).collect();
                ts.sort_by(|a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));
                let cut = ts[MAX_KEYS - 1];
                m.retain(|_, c| c.t >= cut);
            }
        }
        let enc = |m: &HashMap<String, Cell>| -> serde_json::Value {
            serde_json::Value::Object(m.iter().map(|(k, c)| (k.clone(), serde_json::json!([(c.m * 100.0).round() / 100.0, c.n, c.t.round()]))).collect())
        };
        Some(serde_json::json!({"v": 1, "n": l.samples, "s": enc(&l.speed), "b": enc(&l.bias)}).to_string())
    });
    if let (Some(j), Some(s)) = (json, ls()) {
        let _ = s.set_item("rouen-appris", &j);
    }
}

pub fn set_enabled(on: bool) {
    L.with(|l| l.borrow_mut().on = on);
    if let Some(s) = ls() {
        if on {
            let _ = s.remove_item("rouen-appris-off");
        } else {
            let _ = s.set_item("rouen-appris-off", "1");
        }
    }
}

pub fn forget() {
    L.with(|l| {
        let mut l = l.borrow_mut();
        l.speed.clear();
        l.bias.clear();
        l.samples = 0.0;
        l.dirty = false;
    });
    if let Some(s) = ls() {
        let _ = s.remove_item("rouen-appris");
    }
}
