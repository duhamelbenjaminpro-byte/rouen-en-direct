//! Horaires théoriques (GTFS compacté) et calcul d'itinéraires RAPTOR, corrigés par le temps réel.

use crate::data::{dist, Net};
use crate::rt::Rt;
use serde::Deserialize;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

#[derive(Deserialize)]
struct Raw {
    d0: String,
    sv: Vec<Vec<i64>>,
    sq: Vec<Vec<usize>>,
    oq: Vec<Vec<i64>>,
    p: Vec<(String, usize, usize, i64, i64, Vec<i64>)>,
}

pub struct Pattern {
    pub rk: String,
    pub st: Vec<usize>,
    /// décalages (ms) depuis le départ de course
    pub off: Vec<f64>,
    pub sh: i64,
    pub h: i64,
    /// (départ en ms depuis minuit, service, course)
    pub trips: Vec<(f64, i64, String)>,
}

pub struct Tt {
    pub d0: f64,
    pub sv: Vec<HashSet<i64>>,
    pub pat: Vec<Pattern>,
    /// arrêt → (motif, rang)
    pub spj: Vec<Vec<(usize, usize)>>,
    /// correspondances à pied ≤ 300 m
    pub trf: Vec<Vec<(usize, f64)>>,
    day: RefCell<HashMap<(usize, i64), Vec<TripOn>>>,
}

#[derive(Clone, Debug)]
pub struct TripOn {
    /// début de course (ms)
    pub b: f64,
    pub tk: String,
    pub today: bool,
}

thread_local! {
    pub static TT: RefCell<Option<std::rc::Rc<Tt>>> = const { RefCell::new(None) };
}

pub fn get() -> Option<std::rc::Rc<Tt>> {
    TT.with(|t| t.borrow().clone())
}

pub fn midnight(t: f64) -> f64 {
    let d = js_sys::Date::new(&t.into());
    d.set_hours(0);
    d.set_minutes(0);
    d.set_seconds(0);
    d.set_milliseconds(0);
    d.get_time()
}

impl Tt {
    pub fn parse(json: &str, net: &Net) -> Result<Tt, String> {
        let r: Raw = serde_json::from_str(json).map_err(|e| e.to_string())?;
        let (y, m, d) = (r.d0[0..4].parse::<u32>().map_err(|_| "d0")?, r.d0[4..6].parse::<i32>().map_err(|_| "d0")? - 1, r.d0[6..8].parse::<i32>().map_err(|_| "d0")?);
        let d0 = js_sys::Date::new_with_year_month_day(y, m, d).get_time();
        let sv = r
            .sv
            .iter()
            .map(|l| {
                let mut s = HashSet::new();
                let mut x = 0;
                for (i, v) in l.iter().enumerate() {
                    x = if i > 0 { x + v } else { *v };
                    s.insert(x);
                }
                s
            })
            .collect();
        let n = net.s.len();
        let mut spj = vec![vec![]; n];
        let mut pat = vec![];
        for (pi, (rk, sqi, oqi, sh, h, flat)) in r.p.into_iter().enumerate() {
            let st = r.sq.get(sqi).cloned().unwrap_or_default();
            let mut off = vec![];
            let mut c = 0;
            for (i, v) in r.oq.get(oqi).map(|v| v.as_slice()).unwrap_or(&[]).iter().enumerate() {
                c = if i > 0 { c + v } else { *v };
                off.push(c as f64 * 60000.0);
            }
            let mut trips = vec![];
            let mut k = 0i64;
            for t in flat.chunks_exact(3) {
                k += t[2];
                trips.push((t[0] as f64 * 60000.0, t[1], k.to_string()));
            }
            for (j, &s) in st.iter().enumerate() {
                if s < n {
                    spj[s].push((pi, j));
                }
            }
            pat.push(Pattern { rk, st, off, sh, h, trips });
        }
        let mut trf = vec![vec![]; n];
        for a in 0..n {
            for b in a + 1..n {
                let m = dist(net.s[a].1, net.s[a].2, net.s[b].1, net.s[b].2);
                if m <= 300.0 {
                    trf[a].push((b, m));
                    trf[b].push((a, m));
                }
            }
        }
        Ok(Tt { d0, sv, pat, spj, trf, day: RefCell::new(HashMap::new()) })
    }

    pub fn day_idx(&self, t: f64) -> i64 {
        ((midnight(t) - self.d0) / 86_400_000.0).round() as i64
    }

    /// Courses actives d'un motif pour la journée contenant t (y compris celles d'après minuit de la veille).
    pub fn trips_on(&self, pi: usize, t: f64) -> Vec<TripOn> {
        let ms0 = midnight(t);
        let k = (pi, ms0 as i64);
        if let Some(r) = self.day.borrow().get(&k) {
            return r.clone();
        }
        let di = self.day_idx(t);
        let today = ms0 == midnight(js_sys::Date::now());
        let mut r = vec![];
        for (t0, sv, tk) in &self.pat[pi].trips {
            if *sv < 0 {
                continue;
            }
            let s = &self.sv[*sv as usize];
            if s.contains(&di) {
                r.push(TripOn { b: ms0 + t0, tk: tk.clone(), today });
            } else if *t0 >= 86_400_000.0 && s.contains(&(di - 1)) {
                r.push(TripOn { b: ms0 + t0 - 86_400_000.0, tk: tk.clone(), today: false });
            }
        }
        r.sort_by(|a, b| a.b.partial_cmp(&b.b).unwrap_or(std::cmp::Ordering::Equal));
        let mut d = self.day.borrow_mut();
        if d.len() > 4000 {
            d.clear();
        }
        d.insert(k, r.clone());
        r
    }

    /// Heure (temps réel si disponible) d'une course au rang j.
    pub fn t_at(&self, rt: &Rt, p: &Pattern, tr: &TripOn, j: usize, dep: bool) -> f64 {
        let sched = tr.b + p.off[j];
        if !tr.today {
            return sched;
        }
        let Some(tu) = rt.trips.get(&tr.tk) else { return sched };
        let pick = |jj: usize| -> Option<crate::rt::StopTime> {
            let sc = tr.b + p.off[jj];
            tu.s.iter().enumerate().filter(|(_, x)| x.i == p.st[jj]).map(|(n, _)| rt.fix(tu, n)).min_by(|a, b| (a.a - sc).abs().partial_cmp(&(b.a - sc).abs()).unwrap_or(std::cmp::Ordering::Equal)).filter(|x| (x.a - sc).abs() < 75.0 * 60000.0)
        };
        if let Some(x) = pick(j) {
            return if dep { x.d } else { x.a };
        }
        for k in 1..p.st.len() {
            for jj in [j as isize - k as isize, (j + k) as isize] {
                if jj < 0 || jj as usize >= p.st.len() {
                    continue;
                }
                if let Some(y) = pick(jj as usize) {
                    return sched + (y.a - (tr.b + p.off[jj as usize]));
                }
            }
        }
        sched
    }

    /// Arrivée au rang j après être monté au rang bj : jamais avant le départ, même si le temps réel
    /// des arrêts suivants est incohérent (arrêts déjà passés retirés du flux, boucles).
    pub fn ride_arr(&self, rt: &Rt, p: &Pattern, tr: &TripOn, bj: usize, j: usize) -> f64 {
        let a = self.t_at(rt, p, tr, j, false);
        let d = self.t_at(rt, p, tr, bj, true);
        a.max(d + 0.6 * (p.off[j] - p.off[bj]).max(0.0)).max(d + 30_000.0 * (j - bj) as f64)
    }

    fn first_trip(&self, rt: &Rt, p: &Pattern, tl: &[TripOn], j: usize, ready: f64) -> Option<usize> {
        let lim = ready - 25.0 * 60000.0;
        let (mut lo, mut hi) = (0, tl.len());
        while lo < hi {
            let m = (lo + hi) / 2;
            if tl[m].b + p.off[j] < lim {
                lo = m + 1
            } else {
                hi = m
            }
        }
        let (mut best, mut bt) = (None, f64::INFINITY);
        for (k, tr) in tl.iter().enumerate().skip(lo).take(60) {
            if tr.today && rt.cancelled.contains(&tr.tk) {
                continue;
            }
            let d = self.t_at(rt, p, tr, j, true);
            // plus de 3 h d'attente : ce n'est pas une correspondance (la nuit, le planificateur repart du matin)
            if d > ready + 3.0 * 3_600_000.0 {
                break;
            }
            if d >= ready && d < bt {
                bt = d;
                best = Some(k);
            }
            if tr.b + p.off[j] > ready + 40.0 * 60000.0 {
                break;
            }
        }
        best
    }
}

// ---------- prochains départs prévus (sans temps réel) ----------

#[derive(Clone, PartialEq, Debug)]
pub struct Sched {
    pub badge: String,
    pub bg: String,
    pub fg: String,
    pub head: String,
    pub when: String,
}

fn day_label(t: f64) -> &'static str {
    let (d, n) = (midnight(t), midnight(js_sys::Date::now()));
    if (d - n).abs() < 3_600_000.0 {
        ""
    } else if (d - n - 86_400_000.0).abs() < 3_600_000.0 {
        "demain "
    } else {
        ""
    }
}

pub fn next_sched(net: &Net, gr: &[usize], now: f64, n: usize) -> Vec<Sched> {
    let Some(tt) = get() else { return vec![] };
    let mut best: HashMap<String, (f64, String, i64)> = HashMap::new();
    for &s in gr {
        for &(pi, j) in tt.spj.get(s).map(|v| v.as_slice()).unwrap_or(&[]) {
            let p = &tt.pat[pi];
            if j + 1 >= p.st.len() {
                continue;
            }
            let k = format!("{}|{}", p.rk, p.h);
            for d in [0.0, 1.0] {
                let tl = tt.trips_on(pi, now + d * 86_400_000.0);
                if let Some(x) = tl.iter().map(|tr| tr.b + p.off[j]).find(|x| *x >= now + 60000.0) {
                    if best.get(&k).map_or(true, |c| x < c.0) {
                        best.insert(k.clone(), (x, p.rk.clone(), p.h));
                    }
                    break;
                }
            }
        }
    }
    let mut v: Vec<_> = best.into_values().collect();
    v.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    v.into_iter()
        .take(n)
        .filter_map(|(t, rk, h)| {
            let r = net.r.get(&rk)?;
            Some(Sched {
                badge: r.n.clone(),
                bg: crate::data::css(crate::data::badge_bg(r)),
                fg: crate::data::css(crate::data::txt(r)),
                head: if h >= 0 { net.hd.get(h as usize).cloned().unwrap_or_default() } else { r.l.clone() },
                when: format!("{}{}", day_label(t), crate::app::hm(t)),
            })
        })
        .collect()
}

// ---------- itinéraires ----------

#[derive(Clone, Debug)]
pub enum Leg {
    WalkStart { to: usize, m: f64 },
    Walk { from: usize, to: usize, m: f64 },
    Ride { pi: usize, tr: TripOn, bj: usize, j: usize, dep: f64, arr: f64 },
    WalkEnd { from: usize, ms: f64 },
}

#[derive(Clone, Debug)]
pub struct Journey {
    pub legs: Vec<Leg>,
    pub arr: f64,
    pub rides: usize,
}

#[derive(Clone)]
enum Par {
    Src(f64),
    Walk(usize, f64),
    Ride(usize, TripOn, usize, usize),
}

/// RAPTOR : sources (arrêt, heure, mètres à pied), destinations (arrêt → ms à pied jusqu'à l'arrivée).
pub fn raptor(tt: &Tt, rt: &Rt, net: &Net, src: &[(usize, f64, f64)], dst: &HashMap<usize, f64>, t0: f64, kmax: usize, walk_ms: &dyn Fn(f64) -> f64, unserved: &dyn Fn(&str, &str) -> bool) -> Vec<Journey> {
    let n = net.s.len();
    let inf = f64::INFINITY;
    let mut best = vec![inf; n];
    let mut lab: Vec<Vec<f64>> = vec![];
    let mut par: Vec<Vec<Option<Par>>> = vec![];
    let mut l0 = vec![inf; n];
    let mut p0 = vec![None; n];
    let mut marked: HashSet<usize> = HashSet::new();
    for &(s, t, m) in src {
        if t < l0[s] {
            l0[s] = t;
            best[s] = t;
            p0[s] = Some(Par::Src(m));
            marked.insert(s);
        }
    }
    lab.push(l0);
    par.push(p0);
    let mut best_t = inf;
    let mut out = vec![];
    let tgt = |l: &[f64]| dst.iter().map(|(s, w)| (l[*s] + w, *s)).fold((inf, usize::MAX), |a, b| if b.0 < a.0 { b } else { a });
    for k in 1..=kmax {
        if marked.is_empty() {
            break;
        }
        let lp = lab[k - 1].clone();
        let mut lk = lp.clone();
        let mut pk: Vec<Option<Par>> = vec![None; n];
        let mut q: HashMap<usize, usize> = HashMap::new();
        for &s in &marked {
            for &(pi, j) in &tt.spj[s] {
                q.entry(pi).and_modify(|c| *c = (*c).min(j)).or_insert(j);
            }
        }
        let mut nm: HashSet<usize> = HashSet::new();
        for (pi, j0) in q {
            let p = &tt.pat[pi];
            let tl = tt.trips_on(pi, t0);
            if tl.is_empty() {
                continue;
            }
            let (mut ti, mut bj): (Option<usize>, usize) = (None, 0);
            for j in j0..p.st.len() {
                let s = p.st[j];
                let skip = unserved(&p.rk, &net.s[s].0);
                if let (Some(t), false) = (ti, skip) {
                    let a = tt.ride_arr(rt, p, &tl[t], bj, j);
                    if a < best[s] && a < best_t {
                        lk[s] = a;
                        best[s] = a;
                        pk[s] = Some(Par::Ride(pi, tl[t].clone(), bj, j));
                        nm.insert(s);
                    }
                }
                let ready = lp[s] + if k > 1 { 60000.0 } else { 0.0 };
                if !skip && ready < inf && ti.map_or(true, |t| ready <= tt.t_at(rt, p, &tl[t], j, true)) {
                    if let Some(nt) = tt.first_trip(rt, p, &tl, j, ready) {
                        if ti.map_or(true, |t| tt.t_at(rt, p, &tl[nt], j, true) < tt.t_at(rt, p, &tl[t], j, true)) {
                            ti = Some(nt);
                            bj = j;
                        }
                    }
                }
            }
        }
        let mut nw: HashSet<usize> = HashSet::new();
        for &s in &nm {
            for &(s2, m) in &tt.trf[s] {
                let t = lk[s] + walk_ms(m);
                if t < best[s2] && t < best_t {
                    lk[s2] = t;
                    best[s2] = t;
                    pk[s2] = Some(Par::Walk(s, m));
                    nw.insert(s2);
                }
            }
        }
        marked = nm.union(&nw).copied().collect();
        lab.push(lk);
        par.push(pk);
        let (b, bs) = tgt(&lab[k]);
        if b < best_t && bs != usize::MAX {
            best_t = b;
            // reconstruction
            let mut legs = vec![Leg::WalkEnd { from: bs, ms: dst[&bs] }];
            let (mut cur, mut kk) = (bs, k as isize);
            let mut guard = 0;
            while kk >= 0 && guard < 64 {
                guard += 1;
                match &par[kk as usize][cur] {
                    None => kk -= 1,
                    Some(Par::Src(m)) => {
                        legs.insert(0, Leg::WalkStart { to: cur, m: *m });
                        break;
                    }
                    Some(Par::Walk(from, m)) => {
                        legs.insert(0, Leg::Walk { from: *from, to: cur, m: *m });
                        cur = *from;
                    }
                    Some(Par::Ride(pi, tr, bj, j)) => {
                        let p = &tt.pat[*pi];
                        legs.insert(0, Leg::Ride { pi: *pi, tr: tr.clone(), bj: *bj, j: *j, dep: tt.t_at(rt, p, tr, *bj, true), arr: tt.ride_arr(rt, p, tr, *bj, *j) });
                        cur = p.st[*bj];
                        kk -= 1;
                    }
                }
            }
            let rides = legs.iter().filter(|l| matches!(l, Leg::Ride { .. })).count();
            out.push(Journey { legs, arr: b, rides });
        }
    }
    out
}
