//! Guidage : du pas de la porte à la descente du bus.
//!
//! Un trajet est une suite de tronçons (à pied, en ligne), chacun avec son tracé. À chaque seconde, `tick` situe la
//! personne sur le tronçon courant et décide du moment (partir, marcher, attendre, à bord, arrivé) ; à chaque image,
//! `frame` conduit la caméra et le tracé. L'aperçu rejoue le même trajet sur une horloge accélérée, sans GPS.

use crate::app::{self, clean_head, hm, wall, App};
use crate::camera::merc;
use crate::data::{badge_bg, css, dist, hex, txt, Geo};
use crate::map::{self, to_ref, Engine};
use crate::plan;
use crate::timetable::{self, Journey, Leg};
use crate::ui;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashSet};
use wasm_bindgen::prelude::*;

pub struct Stop {
    pub i: usize,
    pub name: String,
    /// distance depuis la montée (m)
    pub d: f64,
}

pub struct Ride {
    rk: String,
    tk: String,
    name: String,
    bg: String,
    fg: String,
    head: String,
    stops: Vec<Stop>,
    dep: f64,
    arr: f64,
}

enum Kind {
    Walk { to: String, turns: Vec<(f64, &'static str, String)>, streets: bool },
    Ride(Ride),
}

struct Seg {
    /// distance de son début depuis le départ du trajet
    d0: f64,
    geo: Geo,
    col: [u8; 3],
    kind: Kind,
}

impl Seg {
    fn len(&self) -> f64 {
        *self.geo.cum.last().unwrap_or(&0.0)
    }
}

struct Sim {
    s: f64,
    play: bool,
}

/// Moment du trajet.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Ph {
    Pre,
    Walk,
    Wait,
    Ride,
    Done,
}

struct Nav {
    segs: Vec<Seg>,
    cur: usize,
    boarded: bool,
    /// avancée sur le tronçon courant (m) et avancée totale affichée, lissée
    prog: f64,
    shown: f64,
    veh: Option<String>,
    dest: String,
    leave: f64,
    t0: f64,
    done: bool,
    sim: Option<Sim>,
    phase_t: f64,
    off_since: f64,
    reached: f64,
    replan_at: f64,
    said: HashSet<String>,
    /// caméra libérée par un geste jusqu'à cet instant (ms, horloge des images)
    free: f64,
    over: bool,
    focus: Option<(f64, f64)>,
    blend: f64,
    ui_t: f64,
    journey: Journey,
    fresh: Vec<String>,
}

thread_local! {
    static NAV: RefCell<Option<Nav>> = const { RefCell::new(None) };
    static LOCK: RefCell<Option<JsValue>> = const { RefCell::new(None) };
}

pub fn on() -> bool {
    NAV.with(|n| n.borrow().is_some())
}

pub fn mk_geo(pts: Vec<(f64, f64)>) -> Geo {
    let mut cum = vec![0.0];
    for w in pts.windows(2) {
        cum.push(cum[cum.len() - 1] + dist(w[0].0, w[0].1, w[1].0, w[1].1));
    }
    Geo { pts, cum }
}

/// Couleur de ligne lisible sur la carte du thème courant.
fn legible(c: [u8; 3], dark: bool) -> [u8; 3] {
    let l = (0.299 * c[0] as f32 + 0.587 * c[1] as f32 + 0.114 * c[2] as f32) / 255.0;
    let (to, k) = if dark && l < 0.36 { (255.0, (0.36 - l) * 1.3) } else if !dark && l > 0.78 { (0.0, (l - 0.78) * 1.2) } else { return c };
    c.map(|v| (v as f32 + (to - v as f32) * k) as u8)
}

fn build(a: &App, j: &Journey, from: (f64, f64), to: (f64, f64), dest: &str) -> Option<Vec<Seg>> {
    let tt = timetable::get()?;
    let net = &a.net;
    let dark = crate::extras::is_dark();
    let blue = if dark { [0x7d, 0xa6, 0xff] } else { [0x2f, 0x6b, 0xff] };
    let mut segs: Vec<Seg> = vec![];
    let mut cur = from;
    let walk = |a: (f64, f64), b: (f64, f64), to: String, segs: &mut Vec<Seg>| {
        let f = plan::walk_path(a, b);
        let streets = f.pts.len() > 2;
        let geo = mk_geo(f.pts);
        let mut at = 0.0;
        let turns = f
            .turns
            .into_iter()
            .filter_map(|(p, k, n)| {
                at = geo.proj(p.0, p.1, at + 80.0)?.0.max(at);
                Some((at, k, n))
            })
            .collect();
        segs.push(Seg { d0: 0.0, geo, col: blue, kind: Kind::Walk { to, turns, streets } });
    };
    for l in &j.legs {
        match l {
            Leg::WalkStart { to: st, .. } | Leg::Walk { to: st, .. } => {
                let p = (net.s[*st].1, net.s[*st].2);
                walk(cur, p, net.s[*st].0.clone(), &mut segs);
                cur = p;
            }
            Leg::Ride { pi, bj, j: jj, dep, arr, tr } => {
                let p = &tt.pat[*pi];
                let r = net.r.get(&p.rk)?;
                let geo = mk_geo(plan::ride_path(net, p, *bj, *jj));
                let mut at = 0.0;
                let stops: Vec<Stop> = p.st[*bj..=*jj]
                    .iter()
                    .map(|&i| {
                        at = geo.proj(net.s[i].1, net.s[i].2, at + 80.0).map(|x| x.0).unwrap_or(at).max(at);
                        Stop { i, name: net.s[i].0.clone(), d: at }
                    })
                    .collect();
                cur = *geo.pts.last()?;
                let head = clean_head(&if p.h >= 0 { net.hd.get(p.h as usize).cloned().unwrap_or_default() } else { String::new() });
                segs.push(Seg {
                    d0: 0.0,
                    geo,
                    col: legible(hex(&r.c), dark),
                    kind: Kind::Ride(Ride { rk: p.rk.clone(), tk: tr.tk.clone(), name: r.n.clone(), bg: css(badge_bg(r)), fg: css(txt(r)), head, stops, dep: *dep, arr: *arr }),
                });
            }
            Leg::WalkEnd { .. } => walk(cur, to, dest.to_string(), &mut segs),
        }
    }
    let mut d = 0.0;
    for s in segs.iter_mut() {
        s.d0 = d;
        d += s.len();
    }
    (!segs.is_empty()).then_some(segs)
}

fn draw_route(n: &Nav) {
    let parts: Vec<_> = n.segs.iter().map(|s| (s.geo.pts.clone(), s.d0, s.col, matches!(s.kind, Kind::Walk { .. }))).collect();
    map::run(move |e| e.set_route(Some(&parts)));
}

fn reduce() -> bool {
    web_sys::window().and_then(|w| w.match_media("(prefers-reduced-motion: reduce)").ok().flatten()).map(|m| m.matches()).unwrap_or(false)
}

/// Lance le guidage du trajet choisi, ou son aperçu accéléré.
pub fn start(sim: bool) {
    let made = plan::ST.with(|s| {
        let s = s.borrow();
        let j = s.res.get(s.sel?)?.clone();
        let to = s.to.clone()?;
        let (a, b) = (plan::resolve(&s.from)?, plan::resolve(&to)?);
        let segs = app::with(|ap| build(ap, &j, a, b, &to.label)).flatten()?;
        let (leave, _) = plan::leave_of(&j, wall(), plan::prefs().0);
        Some((segs, to.label, leave, j))
    });
    let Some((segs, dest, leave, journey)) = made else {
        ui::toast("Trajet introuvable : relance la recherche");
        return;
    };
    let old = NAV.with(|n| n.borrow_mut().take());
    let n = Nav {
        segs,
        cur: 0,
        boarded: false,
        prog: 0.0,
        shown: 0.0,
        veh: None,
        dest,
        leave,
        t0: old.as_ref().filter(|o| o.sim.is_none()).map(|o| o.t0).unwrap_or_else(wall),
        done: false,
        sim: sim.then_some(Sim { s: 0.0, play: true }),
        phase_t: wall(),
        off_since: 0.0,
        reached: 0.0,
        replan_at: wall(),
        said: HashSet::new(),
        free: 0.0,
        over: false,
        focus: None,
        blend: 0.0,
        ui_t: 0.0,
        journey,
        fresh: vec![],
    };
    draw_route(&n);
    NAV.with(|x| *x.borrow_mut() = Some(n));
    let relief = crate::extras::cfg().nav3d;
    map::run(move |e| {
        e.relief = relief;
        e.dirty = true;
    });
    if !sim {
        app::locate(false);
        wake(true);
        buzz(&[18]);
    }
    app::with(|a| a.follow_me = false);
    ui::set_following(false);
    ui::set_nav(view());
}

pub fn stop() {
    NAV.with(|n| *n.borrow_mut() = None);
    wake(false);
    map::run(|e| {
        e.relief = false;
        e.set_route(None);
        e.set_alpha(0, 1.0);
        e.set_alpha(1, 1.0);
        let mut to = e.cam;
        to.pitch = 0.0;
        to.bearing = 0.0;
        to.zoom = to.zoom.min(16.0);
        e.anim_to(to, 700.0);
    });
    ui::set_nav(None);
}

/// Un chemin à pied vient d'arriver par les rues : les tronçons sont refaits sans perdre l'étape en cours.
pub fn refresh_paths() {
    let j = NAV.with(|n| n.borrow().as_ref().map(|n| (n.journey.clone(), n.dest.clone())));
    let Some((j, dest)) = j else { return };
    let ends = plan::ST.with(|s| {
        let s = s.borrow();
        Some((s.from.clone(), s.to.clone()?))
    });
    let Some((from, to)) = ends else { return };
    // le départ reste celui du trajet lancé, pas la position du moment
    let a0 = NAV.with(|n| n.borrow().as_ref().and_then(|n| n.segs.first()).map(|s| s.geo.pts[0]));
    let (Some(a), Some(b)) = (if from.me { a0 } else { plan::resolve(&from) }, plan::resolve(&to)) else { return };
    let Some(segs) = app::with(|ap| build(ap, &j, a, b, &dest)).flatten() else { return };
    NAV.with(|n| {
        let mut n = n.borrow_mut();
        if let Some(n) = n.as_mut() {
            if segs.len() == n.segs.len() {
                let f = n.prog / n.segs[n.cur].len().max(1.0);
                n.segs = segs;
                n.prog = f * n.segs[n.cur].len();
                n.shown = n.segs[n.cur].d0 + n.prog;
                draw_route(n);
            }
        }
    });
}

/// Nouvel itinéraire depuis ta position, sans quitter le guidage.
pub fn replan(why: &str) {
    let ok = NAV.with(|n| {
        let mut n = n.borrow_mut();
        let Some(n) = n.as_mut() else { return false };
        n.replan_at = wall();
        n.sim.is_none()
    });
    if !ok || app::with(|a| a.me.is_none()).unwrap_or(true) {
        return;
    }
    plan::ST.with(|s| {
        let mut s = s.borrow_mut();
        s.from = plan::Pt::me();
        s.when = plan::When::Now;
    });
    plan::compute();
    if plan::ST.with(|s| s.borrow().sel.is_some()) {
        ui::toast(why);
        start(false);
    } else {
        ui::toast("Aucun autre trajet trouvé pour le moment");
    }
}

// ---------- gestes de l'interface ----------

fn edit(f: impl FnOnce(&mut Nav)) {
    NAV.with(|n| {
        if let Some(n) = n.borrow_mut().as_mut() {
            f(n);
            n.ui_t = 0.0;
        }
    });
    map::run(|e| e.dirty = true);
}

pub fn recenter() {
    edit(|n| {
        n.free = 0.0;
        n.over = false;
        n.blend = 1.0;
    });
}

pub fn toggle_over() {
    edit(|n| {
        n.over = !n.over;
        n.free = 0.0;
        n.blend = 1.0;
    });
}

/// « Je suis à bord » / « Je suis descendu » : la main reste à la personne quand le GPS hésite.
pub fn act() {
    let missed = NAV.with(|n| n.borrow().as_ref().map(|n| n.phase() == Ph::Wait && n.missed_at().is_some_and(|t| wall() > t)).unwrap_or(false));
    if missed && app::with(|a| a.me.is_some()).unwrap_or(false) {
        replan("Voici le prochain trajet");
        return;
    }
    edit(|n| match n.phase() {
        Ph::Wait => n.board(None),
        Ph::Ride | Ph::Walk => n.advance(),
        Ph::Pre => n.leave = 0.0,
        Ph::Done => {}
    });
}

pub fn play() {
    edit(|n| {
        let t = n.sim_len();
        if let Some(s) = n.sim.as_mut() {
            if s.s >= t {
                s.s = 0.0;
                s.play = true;
            } else {
                s.play = !s.play;
            }
        }
    });
}

pub fn seek(f: f64) {
    edit(|n| {
        let t = n.sim_len();
        if let Some(s) = n.sim.as_mut() {
            s.s = f.clamp(0.0, 1.0) * t;
            s.play = false;
        }
    });
}

impl Nav {
    fn phase(&self) -> Ph {
        if self.done {
            return Ph::Done;
        }
        match &self.segs[self.cur].kind {
            Kind::Ride(_) if self.boarded => Ph::Ride,
            Kind::Ride(_) => Ph::Wait,
            Kind::Walk { .. } if self.cur == 0 && self.prog < 40.0 && self.sim.is_none() && self.leave - wall() > 90_000.0 => Ph::Pre,
            Kind::Walk { .. } => Ph::Walk,
        }
    }

    fn total(&self) -> f64 {
        self.segs.last().map(|s| s.d0 + s.len()).unwrap_or(0.0)
    }

    fn ride(&self) -> Option<&Ride> {
        match &self.segs[self.cur].kind {
            Kind::Ride(r) => Some(r),
            _ => None,
        }
    }

    /// À partir de quand le bus attendu est considéré comme parti sans toi.
    fn missed_at(&self) -> Option<f64> {
        let r = self.ride()?;
        app::with(|a| times(a, r).0 + 75_000.0)
    }

    fn enter(&mut self) {
        self.prog = 0.0;
        self.phase_t = wall();
        self.off_since = 0.0;
        self.reached = 0.0;
        self.blend = 1.0;
    }

    fn board(&mut self, v: Option<String>) {
        self.boarded = true;
        self.veh = v;
        self.enter();
        if self.sim.is_none() {
            buzz(&[25, 60, 25]);
        }
    }

    fn advance(&mut self) {
        if self.cur + 1 < self.segs.len() {
            self.cur += 1;
            self.boarded = false;
            self.veh = None;
            self.enter();
            if self.sim.is_none() {
                buzz(&[18]);
            }
        } else if !self.done {
            self.prog = self.segs[self.cur].len();
            self.done = true;
            self.phase_t = wall();
            self.blend = 1.0;
            if self.sim.is_none() {
                buzz(&[30, 80, 30, 80, 60]);
                self.fresh = log(self);
                wake(false);
            }
        }
    }

    // ---------- aperçu ----------

    /// Durée (s) de chaque morceau de l'aperçu : (tronçon, à bord, durée).
    fn sim_parts(&self) -> Vec<(usize, bool, f64)> {
        let mut v = vec![];
        for (i, s) in self.segs.iter().enumerate() {
            match s.kind {
                Kind::Walk { .. } => v.push((i, false, (s.len() / 60.0).clamp(2.5, 8.0))),
                Kind::Ride(_) => {
                    v.push((i, false, 2.6));
                    v.push((i, true, (s.len() / 230.0).clamp(6.0, 15.0)));
                }
            }
        }
        v
    }

    fn sim_len(&self) -> f64 {
        self.sim_parts().iter().map(|p| p.2).sum()
    }

    fn sim_step(&mut self, dt: f64) {
        let len = self.sim_len();
        let Some(s) = self.sim.as_mut() else { return };
        if s.play {
            s.s = (s.s + dt).min(len);
            if s.s >= len {
                s.play = false;
            }
        }
        let mut r = s.s;
        let end = s.s >= len - 1e-6;
        let parts = self.sim_parts();
        for (k, (i, b, d)) in parts.iter().enumerate() {
            if r <= *d || k + 1 == parts.len() {
                if (self.cur, self.boarded) != (*i, *b) {
                    self.cur = *i;
                    self.boarded = *b;
                    self.enter();
                }
                let waits = matches!(self.segs[*i].kind, Kind::Ride(_)) && !*b;
                let f = (r / d).clamp(0.0, 1.0);
                // départ et arrivée en douceur
                let f = f * f * (3.0 - 2.0 * f) * 0.6 + f * 0.4;
                self.prog = if waits { 0.0 } else { f * self.segs[*i].len() };
                break;
            }
            r -= d;
        }
        if end != self.done {
            self.done = end;
            self.blend = 1.0;
        }
        self.shown = self.segs[self.cur].d0 + self.prog;
    }

    /// Heure affichée pendant l'aperçu.
    fn sim_now(&self) -> f64 {
        let spd = plan::prefs().0 / 3.6;
        let f = self.prog / self.segs[self.cur].len().max(1.0);
        match &self.segs[self.cur].kind {
            Kind::Ride(r) if self.boarded => r.dep + (r.arr - r.dep) * f,
            Kind::Ride(r) => r.dep - 60_000.0,
            Kind::Walk { .. } => {
                let w = self.segs[self.cur].len() / spd * 1000.0;
                match self.segs.get(self.cur + 1).map(|s| &s.kind) {
                    Some(Kind::Ride(r)) => (r.dep - 90_000.0 - w * (1.0 - f)).max(self.leave),
                    _ => self.journey.arr - w * (1.0 - f),
                }
            }
        }
    }
}

/// Départ et arrivée d'une course sur le tronçon, corrigés par le direct.
fn times(a: &App, r: &Ride) -> (f64, f64, bool) {
    let (Some(t), Some(x), Some(y)) = (a.rt.trips.get(&r.tk), r.stops.first(), r.stops.last()) else { return (r.dep, r.arr, false) };
    let Some(k) = t.s.iter().position(|s| s.i == x.i) else {
        // l'arrêt de montée n'est plus annoncé : la course est déjà passée, l'arrivée reste connue
        return (r.dep, t.s.iter().find(|s| s.i == y.i).map(|s| s.a).unwrap_or(r.arr), true);
    };
    let dep = a.rt.fix(t, k).d;
    let arr = (k..t.s.len()).find(|&n| t.s[n].i == y.i).map(|n| a.rt.fix(t, n).a).unwrap_or(r.arr + dep - r.dep);
    (dep, arr, true)
}

/// Véhicule qui assure la course.
fn vehicle<'a>(a: &'a App, r: &Ride) -> Option<&'a crate::live::Veh> {
    a.fleet.v.values().filter(|o| o.v.tk == r.tk && !o.v.depot && wall() - o.v.ts < 300_000.0).max_by(|x, y| x.v.ts.total_cmp(&y.v.ts))
}

// ---------- état du trajet, chaque seconde ----------

/// Situe la personne sur son trajet. Renvoie ce qu'il faut annoncer ou recalculer.
fn tick(n: &mut Nav, a: &App) -> (Option<(String, String, bool)>, Option<&'static str>) {
    let now = wall();
    let me = a.me.filter(|m| now - m.ts < 15_000.0 && m.acc < 120.0);
    let v = me.map(|m| (m.v.0 * m.v.0 + m.v.1 * m.v.1).sqrt()).unwrap_or(0.0);
    let mut say = None;
    let len = n.segs[n.cur].len();
    match n.phase() {
        Ph::Done => {}
        Ph::Pre | Ph::Walk => {
            let Some(m) = me else { return (None, None) };
            let end = *n.segs[n.cur].geo.pts.last().unwrap_or(&(m.lat, m.lon));
            if let Some((d, off)) = n.segs[n.cur].geo.proj(m.lat, m.lon, n.prog) {
                if off < 60.0_f64.max(m.acc) {
                    n.prog = d.max(n.prog - 40.0);
                    n.off_since = 0.0;
                } else if matches!(n.segs[n.cur].kind, Kind::Walk { streets: true, .. }) && m.acc < 45.0 {
                    if n.off_since == 0.0 {
                        n.off_since = now;
                    } else if now - n.off_since > 12_000.0 && now - n.replan_at > 40_000.0 {
                        return (None, Some("Tu as changé de chemin : trajet recalculé"));
                    }
                }
            }
            if len - n.prog < 18.0 || dist(m.lat, m.lon, end.0, end.1) < 24.0_f64.max(m.acc.min(40.0) * 0.7) {
                n.advance();
            } else if let Kind::Walk { turns, .. } = &n.segs[n.cur].kind {
                if let Some((d, k, s)) = turns.iter().find(|t| t.0 > n.prog - 4.0 && t.0 - n.prog < 38.0) {
                    say = Some((format!("t{}{}", n.cur, d.round()), format!("{}{}", turn_txt(k), if s.is_empty() { String::new() } else { format!(", {s}") }), false));
                }
            }
        }
        Ph::Wait => {
            let r = n.ride().unwrap();
            let (dep, _, _) = times(a, r);
            // à bord : détecté avec le bus, ou parce que tu avances sur le tracé à sa vitesse
            let ob = crate::more::on_board().filter(|id| a.fleet.v.get(id).is_some_and(|o| o.v.rk.as_deref() == Some(r.rk.as_str())));
            let moving = me.and_then(|m| n.segs[n.cur].geo.proj(m.lat, m.lon, 0.0)).is_some_and(|(d, off)| d > 130.0 && off < 45.0 && v > 2.8);
            if ob.is_some() || moving {
                let id = ob.or_else(|| vehicle(a, r).map(|o| o.v.id.clone()));
                n.board(id);
            } else if dep - now < 70_000.0 && dep > now {
                say = Some((format!("a{}", n.cur), format!("Ton {} arrive", r.name), false));
            }
        }
        Ph::Ride => {
            let r = n.ride().unwrap();
            let veh = n.veh.as_ref().and_then(|id| a.fleet.v.get(id)).or_else(|| vehicle(a, r));
            let g = &n.segs[n.cur].geo;
            // ton GPS d'abord ; en tunnel ou sans signal, la position estimée du véhicule
            let d = me.and_then(|m| g.proj(m.lat, m.lon, n.prog)).filter(|x| x.1 < 110.0).or_else(|| veh.and_then(|o| g.proj(o.disp.0, o.disp.1, n.prog)).filter(|x| x.1 < 150.0)).map(|x| x.0);
            let (left, last) = (r.stops.iter().filter(|s| s.d > n.prog + 30.0).count(), r.stops.last().map(|s| s.name.clone()).unwrap_or_default());
            let end = *g.pts.last().unwrap();
            if let Some(d) = d {
                n.prog = d.max(n.prog - 30.0);
            }
            if len - n.prog < 140.0 {
                say = Some((format!("d{}", n.cur), format!("Descends ici, {last}"), true));
            } else if left == 1 {
                say = Some((format!("p{}", n.cur), format!("Descends au prochain arrêt, {last}"), true));
            }
            if len - n.prog < 45.0 && n.reached == 0.0 {
                n.reached = now;
            }
            let away = me.map(|m| dist(m.lat, m.lon, end.0, end.1)).unwrap_or(0.0);
            if n.reached > 0.0 {
                if away > 280.0 && v > 4.0 {
                    return (None, Some("Arrêt dépassé : trajet recalculé"));
                }
                let left_bus = me.is_some() && v < 2.2 && now - n.reached > 6_000.0;
                if left_bus || now - n.reached > 25_000.0 {
                    n.advance();
                }
            }
        }
    }
    if let Some((k, _, _)) = &say {
        if !n.said.insert(k.clone()) {
            say = None;
        }
    }
    (say, None)
}

pub fn turn_txt(k: &str) -> &'static str {
    match k {
        "left" => "Tourne à gauche",
        "right" => "Tourne à droite",
        "sleft" => "Serre à gauche",
        "sright" => "Serre à droite",
        "uturn" => "Fais demi-tour",
        _ => "Continue tout droit",
    }
}

/// Après chaque image, hors de l'emprunt de l'appli : annonces, recalcul, vue de l'interface.
pub fn after_frame(t: f64) {
    let due = NAV.with(|n| n.borrow_mut().as_mut().map(|n| {
        let every = if n.sim.is_some() { 120.0 } else { 1000.0 };
        let d = t - n.ui_t >= every || n.ui_t == 0.0;
        if d {
            n.ui_t = t;
        }
        d
    }));
    if due != Some(true) {
        return;
    }
    let ev = app::with(|a| NAV.with(|n| n.borrow_mut().as_mut().filter(|n| n.sim.is_none()).map(|n| tick(n, a)))).flatten();
    if let Some((say, re)) = ev {
        if let Some((_, text, strong)) = say {
            speak(&text);
            // appli à l'écran : la carte de consigne suffit ; notification seulement si l'on regarde ailleurs
            let hidden = web_sys::window().and_then(|w| w.document()).map(|d| d.hidden()).unwrap_or(false);
            if strong && hidden {
                crate::extras::notify(&text, "Guidage en cours");
            } else {
                buzz(if strong { &[120, 70, 120, 70, 220] } else { &[35] });
            }
        }
        if let Some(why) = re {
            replan(why);
        }
    }
    ui::set_nav(view());
}

// ---------- caméra et tracé, à chaque image ----------

fn ang(a: f64, b: f64) -> f64 {
    (b - a + 540.0) % 360.0 - 180.0
}

fn bearing(a: (f64, f64), b: (f64, f64)) -> f64 {
    ((b.1 - a.1) * a.0.to_radians().cos()).atan2(b.0 - a.0).to_degrees()
}

/// Cap moyen du tracé sur les `l` prochains mètres : la caméra anticipe les virages au lieu de les subir.
fn ahead(g: &Geo, d: f64, l: f64) -> Option<f64> {
    let a = g.at((d - 6.0).max(0.0));
    let b = g.at(d + l);
    (dist(a.0, a.1, b.0, b.1) > 4.0).then(|| bearing(a, b))
}

/// Conduit caméra et tracé. Renvoie vrai si l'image suivante est nécessaire.
pub fn frame(a: &App, e: &mut Engine, t: f64, dt: f64) -> bool {
    NAV.with(|nn| {
        let mut nn = nn.borrow_mut();
        let Some(n) = nn.as_mut() else { return false };
        let calm = reduce();
        if n.sim.is_some() {
            n.sim_step(dt.min(50.0) / 1000.0);
        }
        let ph = n.phase();
        let seg = &n.segs[n.cur];
        let mut busy = n.sim.as_ref().is_some_and(|s| s.play);
        // avancée affichée : rattrape la réalité en douceur
        let goal = seg.d0 + n.prog;
        let k = 1.0 - (-dt / 500.0).exp();
        n.shown += (goal - n.shown) * if calm || (goal - n.shown).abs() > 400.0 { 1.0 } else { k };
        if (goal - n.shown).abs() > 0.2 {
            busy = true;
        }
        // lueur : court devant toi pendant 1,8 s, toutes les 6 s
        let total = n.total();
        if let Some(r) = e.route.as_mut() {
            r.done = n.shown;
            r.alpha = (r.alpha + dt as f32 / 450.0).min(1.0);
            let c = (t % 6000.0) / 1800.0;
            let was = r.pulse;
            r.pulse = if c < 1.0 && !calm && ph != Ph::Done { n.shown + (1.0 - (1.0 - c).powi(2)) * (total - n.shown).min(1400.0) } else { -1e6 };
            if r.alpha < 1.0 || r.pulse != was {
                busy = true;
            }
        }
        e.set_alpha(0, 0.10);
        e.set_alpha(1, 0.0);

        // geste : la carte est à toi 8 s, puis la caméra reprend
        if e.touched {
            e.touched = false;
            n.free = t + 8000.0;
            n.ui_t = 0.0;
        }
        if t < n.free || e.animating() {
            n.focus = None;
            return busy;
        }
        if n.free > 0.0 {
            n.free = 0.0;
            n.blend = 1.0;
            n.ui_t = 0.0;
        }

        // point visé, zoom, inclinaison, cap et hauteur à l'écran selon le moment
        let d3 = crate::extras::cfg().nav3d;
        let here = seg.geo.at(n.shown - seg.d0);
        let me = a.me.filter(|_| a.me_disp.ok && n.sim.is_none()).map(|_| (a.me_disp.lat, a.me_disp.lon));
        let snap = me.map(|m| if dist(m.0, m.1, here.0, here.1) < 25.0 { here } else { m }).unwrap_or(here);
        let (h, top, bot) = (e.cam.h, e.pad_top, e.pad_bottom);
        let vis = (h - top - bot).max(200.0);
        let local = n.shown - seg.d0;
        let (mut p, mut z, mut pitch, mut br, mut ay): ((f64, f64), f64, f64, f64, f64);
        match ph {
            Ph::Pre | Ph::Walk => {
                let near = matches!(&seg.kind, Kind::Walk { turns, .. } if turns.iter().any(|x| x.0 > local - 8.0 && x.0 - local < 45.0));
                p = snap;
                z = if near { 18.1 } else { 17.5 };
                pitch = 57.0;
                br = ahead(&seg.geo, local, 38.0).unwrap_or(e.cam.bearing);
                ay = top + vis * 0.74;
            }
            Ph::Wait => {
                let r = n.ride().unwrap();
                let stop = seg.geo.pts[0];
                let bus = if n.sim.is_some() { None } else { vehicle(a, r).map(|o| (o.disp.0, o.disp.1)).filter(|b| (45.0..2600.0).contains(&dist(stop.0, stop.1, b.0, b.1))) };
                if let Some(b) = bus {
                    // le bus vient du haut de l'écran, l'arrêt reste en bas : la vue se resserre à mesure qu'il approche
                    let l = dist(stop.0, stop.1, b.0, b.1);
                    p = ((stop.0 + b.0) / 2.0, (stop.1 + b.1) / 2.0);
                    pitch = 44.0;
                    let px = vis * 0.62 / (pitch.to_radians().cos());
                    z = ((px / l) * crate::camera::meters_per_unit(stop.0) / 512.0).log2().clamp(13.4, 17.6);
                    br = bearing(stop, b);
                    ay = top + vis * 0.55;
                } else {
                    // pas encore visible : la caméra tourne lentement autour de l'arrêt
                    p = stop;
                    z = 17.0;
                    pitch = 52.0;
                    br = e.cam.bearing + if calm { 0.0 } else { 14.0 };
                    ay = top + vis * 0.6;
                    busy |= !calm;
                }
            }
            Ph::Ride => {
                let near = seg.len() - local < 260.0;
                let bus = (n.sim.is_none() && me.is_none()).then(|| n.veh.as_ref().and_then(|id| a.fleet.v.get(id)).or_else(|| vehicle(a, n.ride().unwrap()))).flatten().map(|o| (o.disp.0, o.disp.1));
                p = bus.unwrap_or(snap);
                z = if near { 17.3 } else { 16.4 };
                pitch = 60.0;
                br = ahead(&seg.geo, local, if near { 60.0 } else { 130.0 }).unwrap_or(e.cam.bearing);
                ay = top + vis * 0.72;
            }
            Ph::Done => {
                p = *seg.geo.pts.last().unwrap();
                z = 17.2;
                pitch = 54.0;
                br = e.cam.bearing + if calm { 0.0 } else { 12.0 };
                ay = top + vis * 0.55;
                busy |= !calm;
            }
        }
        if n.over {
            // vue d'ensemble : ce qu'il reste à faire, à plat, nord en haut
            let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
            for (i, s) in n.segs.iter().enumerate().skip(n.cur) {
                for (q, c) in s.geo.pts.iter().zip(&s.geo.cum) {
                    if i == n.cur && *c < local {
                        continue;
                    }
                    let (x, y) = merc(q.0, q.1);
                    (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
                }
            }
            if x0 <= x1 {
                let q = crate::camera::unmerc((x0 + x1) / 2.0, (y0 + y1) / 2.0);
                p = q;
                let s = ((e.cam.w - 90.0) / (x1 - x0).max(1e-7)).min((vis - 90.0) / (y1 - y0).max(1e-7));
                z = (s / 512.0).log2().clamp(10.0, 17.5);
            }
            pitch = 0.0;
            br = 0.0;
            ay = top + vis * 0.5;
        }
        if !d3 {
            pitch = 0.0;
            br = 0.0;
        }
        let snap_now = calm || n.sim.as_ref().is_some_and(|s| !s.play) && n.focus.is_none();
        n.blend = (n.blend - dt / 1600.0).max(0.0);
        // après un changement de moment, la caméra vole ; sinon elle colle
        let slow = 1.0 + 3.2 * n.blend;
        let kk = |tau: f64| if snap_now { 1.0 } else { 1.0 - (-dt / (tau * slow)).exp() };
        let quick = if n.sim.is_some() { 0.6 } else { 1.0 };
        let target = merc(p.0, p.1);
        let f = n.focus.get_or_insert_with(|| {
            e.cam.unproject(e.cam.w / 2.0, ay).unwrap_or((e.cam.cx, e.cam.cy))
        });
        let kf = kk(260.0);
        f.0 += (target.0 - f.0) * kf;
        f.1 += (target.1 - f.1) * kf;
        let db = ang(e.cam.bearing, br);
        e.cam.bearing = (e.cam.bearing + db * kk(720.0 * quick) + 360.0) % 360.0;
        e.cam.pitch += (pitch - e.cam.pitch) * kk(620.0);
        e.cam.zoom += (z - e.cam.zoom) * kk(700.0);
        let (fx, fy) = *f;
        let before = (e.cam.cx, e.cam.cy);
        e.cam.pin(fx, fy, e.cam.w / 2.0, ay);
        let px = ((e.cam.cx - before.0).abs() + (e.cam.cy - before.1).abs()) * e.cam.world();
        if px > 0.15 || db.abs() > 0.15 || (z - e.cam.zoom).abs() > 0.003 || (pitch - e.cam.pitch).abs() > 0.08 {
            e.dirty = true;
        }
        busy
    })
}

/// Véhicule à garder sur la carte pendant le guidage : celui de la course en cours ou attendue.
pub fn keeps(o: &crate::live::Veh) -> bool {
    NAV.with(|n| {
        let n = n.borrow();
        let Some(n) = n.as_ref() else { return true };
        if n.sim.is_some() {
            return false;
        }
        // à bord, la flèche te représente déjà ; sans GPS, on montre le véhicule
        n.veh.as_deref() == Some(o.v.id.as_str()) || n.segs[n.cur..].iter().any(|s| matches!(&s.kind, Kind::Ride(r) if r.tk == o.v.tk))
    })
}

/// Pastilles du chemin à pied autour de la caméra : (position, couleur, éclat de la lueur, déjà parcouru).
pub fn dots(e: &Engine) -> Vec<((f64, f64), [u8; 3], f32, bool)> {
    NAV.with(|n| {
        let n = n.borrow();
        let Some(n) = n.as_ref() else { return vec![] };
        // un écart de 15 px environ, par paliers : les pastilles ne glissent pas quand on zoome
        let step = 4.0 * 2f64.powf((15.0 / e.px_per_m() / 4.0).log2().round().max(-1.0));
        let pulse = e.route.as_ref().map(|r| r.pulse).unwrap_or(-1e6);
        let mut v = vec![];
        for s in n.segs.iter().filter(|s| matches!(s.kind, Kind::Walk { .. })) {
            let k = (s.len() / step).ceil() as usize;
            // très long chemin : seulement ce qui entoure la position
            let near = |d: f64| k < 260 || (d - n.shown).abs() < 130.0 * step;
            for i in 0..k {
                let l = i as f64 * step + step * 0.5;
                let d = s.d0 + l;
                if l < s.len() && near(d) {
                    let g = if d < pulse { ((d - pulse) / 45.0).exp() } else { ((pulse - d) / 6.0).exp() };
                    v.push((s.geo.at(l), s.col, g as f32, d < n.shown + 3.0));
                }
            }
        }
        v
    })
}

pub struct Mark {
    pub lat: f64,
    pub lon: f64,
    pub name: Option<String>,
    pub col: [u8; 3],
    pub big: bool,
}

/// Ce que la carte montre pendant le guidage : ta flèche (ou ton véhicule) et les arrêts utiles.
pub fn marks(a: &App) -> Option<(Option<((f64, f64), f64, [u8; 3], Option<&'static str>)>, Vec<Mark>)> {
    NAV.with(|n| {
        let n = n.borrow();
        let n = n.as_ref()?;
        let seg = &n.segs[n.cur];
        let local = n.shown - seg.d0;
        let mut v = vec![];
        for (i, s) in n.segs.iter().enumerate().skip(n.cur) {
            let Kind::Ride(r) = &s.kind else { continue };
            let last = r.stops.len() - 1;
            for (k, q) in r.stops.iter().enumerate() {
                if i == n.cur && n.boarded && q.d < local - 10.0 {
                    continue;
                }
                let p = s.geo.at(q.d);
                let named = k == 0 && !(i == n.cur && n.boarded) || k == last || i == n.cur && n.boarded && q.d - local < 900.0;
                v.push(Mark { lat: p.0, lon: p.1, name: named.then(|| q.name.clone()), col: s.col, big: k == last || k == 0 });
            }
        }
        let g = &seg.geo;
        let hd = ahead(g, local, 18.0).unwrap_or(0.0);
        let p = g.at(local);
        let me = a.me.filter(|_| a.me_disp.ok && n.sim.is_none());
        let puck = match n.phase() {
            Ph::Done => None,
            Ph::Ride => {
                let r = n.ride()?;
                let k = match crate::data::kind(a.net.r.get(&r.rk)) {
                    crate::data::Kind::Metro => "metro",
                    crate::data::Kind::Teor => "teor",
                    crate::data::Kind::Boat => "boat",
                    _ => "bus",
                };
                let near = me.map(|_| (a.me_disp.lat, a.me_disp.lon)).filter(|m| dist(m.0, m.1, p.0, p.1) > 60.0);
                match near {
                    Some(m) => Some((m, hd, [0x2f, 0x6b, 0xff], None)),
                    None => Some((p, hd, hex(r.bg.trim_start_matches('#')), Some(k))),
                }
            }
            // à l'arrêt, le point de l'arrêt suffit
            Ph::Wait if me.is_none_or(|_| dist(a.me_disp.lat, a.me_disp.lon, p.0, p.1) < 30.0) => None,
            _ => match me {
                Some(m) => {
                    let q = (a.me_disp.lat, a.me_disp.lon);
                    let on = dist(q.0, q.1, p.0, p.1) < 25.0 && matches!(n.phase(), Ph::Walk | Ph::Pre);
                    Some((if on { p } else { q }, m.hd.unwrap_or(hd), [0x2f, 0x6b, 0xff], None))
                }
                None => Some((p, hd, [0x2f, 0x6b, 0xff], None)),
            },
        };
        Some((puck, v))
    })
}

// ---------- vue de l'interface ----------

#[derive(Clone, PartialEq, Debug)]
pub struct Line {
    pub name: String,
    pub bg: String,
    pub fg: String,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Bar {
    /// part de la durée totale
    pub w: f64,
    pub walk: bool,
    pub bg: String,
    /// part déjà faite (0 à 1)
    pub f: f64,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Row {
    pub line: Option<Line>,
    pub title: String,
    pub sub: String,
    pub time: String,
    /// 0 à venir, 1 en cours, 2 fait
    pub st: u8,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Recap {
    pub min: u32,
    pub walk: u32,
    pub stops: u32,
    pub km: f64,
    /// tracés pour le dessin du souvenir : (chemin SVG, couleur, à pied)
    pub art: Vec<(String, String, bool)>,
    pub fresh: Vec<Line>,
    pub known: usize,
    pub lines: usize,
}

#[derive(Clone, PartialEq, Debug)]
pub struct NavView {
    pub ph: Ph,
    /// change à chaque nouveau moment : relance les transitions
    pub key: String,
    pub icon: &'static str,
    pub big: String,
    pub unit: String,
    pub title: String,
    pub sub: String,
    pub then: Option<(&'static str, String)>,
    pub line: Option<Line>,
    pub live: bool,
    pub alert: bool,
    /// arrêts de la course en cours : (nom, distance relative 0-1), et place du véhicule 0-1
    pub stops: Vec<(String, f64)>,
    pub bead: f64,
    pub eta: String,
    pub left: String,
    pub pace: Option<(&'static str, String)>,
    pub bars: Vec<Bar>,
    pub rows: Vec<Row>,
    pub act: Option<&'static str>,
    pub free: bool,
    pub over: bool,
    pub voice: bool,
    /// aperçu : avancée 0-1 et lecture en cours
    pub sim: Option<(f64, bool)>,
    pub dest: String,
    pub recap: Option<Recap>,
}

fn metres(d: f64) -> (String, String) {
    if d >= 950.0 {
        (format!("{:.1}", d / 1000.0).replace('.', ","), "km".into())
    } else if d >= 100.0 {
        (format!("{}", (d / 10.0).round() * 10.0), "m".into())
    } else {
        (format!("{}", ((d / 5.0).round() * 5.0).max(5.0)), "m".into())
    }
}

fn wait_txt(ms: f64) -> (String, String) {
    let s = (ms / 1000.0).round();
    if s <= 25.0 {
        ("Maintenant".into(), String::new())
    } else if s < 300.0 {
        (format!("{}:{:02}", (s / 60.0).floor(), s % 60.0), String::new())
    } else {
        (format!("{}", (s / 60.0).floor()), "min".into())
    }
}

pub fn view() -> Option<NavView> {
    app::with(|a| NAV.with(|n| n.borrow().as_ref().map(|n| n.view(a)))).flatten()
}

impl Nav {
    fn view(&self, a: &App) -> NavView {
        let n = self;
        let sim = n.sim.is_some();
        let now = if sim { n.sim_now() } else { wall() };
        let spd = plan::prefs().0 / 3.6;
        let ph = n.phase();
        let seg = &n.segs[n.cur];
        let len = seg.len();
        // chronologie : chaque tronçon part quand le précédent est fini
        let mut t = now;
        let mut margin: Option<f64> = None;
        let mut rows = vec![];
        let mut spans: Vec<f64> = vec![];
        for (i, s) in n.segs.iter().enumerate() {
            let st = if n.done || i < n.cur { 2 } else if i == n.cur { 1 } else { 0 };
            match &s.kind {
                Kind::Walk { to, streets, .. } => {
                    let full = s.len() * if *streets { 1.0 } else { 1.3 } / spd * 1000.0;
                    spans.push(full);
                    let rest = if i == n.cur { full * (1.0 - n.prog / s.len().max(1.0)) } else { full };
                    if st < 2 {
                        t += rest;
                    }
                    rows.push(Row { line: None, title: format!("À pied jusqu'à {to}"), sub: format!("{} min, {} m", (full / 60_000.0).round().max(1.0), (s.len() / 10.0).round() * 10.0), time: if st < 2 { hm(t) } else { String::new() }, st });
                }
                Kind::Ride(r) => {
                    let (dep, arr, live) = if sim { (r.dep, r.arr, false) } else { times(a, r) };
                    spans.push(r.arr - r.dep);
                    if st < 2 {
                        if !(i == n.cur && n.boarded) && margin.is_none() {
                            margin = Some(dep - t);
                        }
                        t = arr.max(t);
                    }
                    let k = r.stops.len() - 1;
                    rows.push(Row {
                        line: Some(Line { name: r.name.clone(), bg: r.bg.clone(), fg: r.fg.clone() }),
                        title: format!("{} → {}", r.stops[0].name, r.stops[k].name),
                        sub: format!("Vers {}, {k} arrêt{}{}", r.head, if k > 1 { "s" } else { "" }, if live { ", en direct" } else { "" }),
                        time: format!("{} → {}", hm(dep), hm(arr)),
                        st,
                    });
                }
            }
        }
        let eta = if sim { n.journey.arr } else { t };
        let sum: f64 = spans.iter().sum::<f64>().max(1.0);
        let bars = n
            .segs
            .iter()
            .zip(&spans)
            .enumerate()
            .map(|(i, (s, d))| Bar {
                w: (d / sum).max(0.05),
                walk: matches!(s.kind, Kind::Walk { .. }),
                bg: match &s.kind {
                    Kind::Ride(r) => r.bg.clone(),
                    _ => String::new(),
                },
                f: if n.done || i < n.cur { 1.0 } else if i == n.cur { (n.prog / s.len().max(1.0) * 200.0).round() / 200.0 } else { 0.0 },
            })
            .collect();
        let pace = match (ph, margin) {
            (Ph::Walk, Some(m)) if !sim => Some(if m >= 100_000.0 { ("ok", format!("{} min d'avance", (m / 60_000.0).floor().max(1.0))) } else if m >= 0.0 { ("hurry", "Presse le pas".to_string()) } else if m + crate::rattrape::run_gain(n.segs[n.cur].len() - n.prog) >= 25_000.0 { ("hurry", "Cours, ça passe".to_string()) } else { ("late", "Trop juste, le bus passe avant toi".to_string()) }),
            _ => None,
        };
        let mut v = NavView {
            ph,
            key: format!("{ph:?}{}", n.cur),
            icon: "straight",
            big: String::new(),
            unit: String::new(),
            title: String::new(),
            sub: String::new(),
            then: None,
            line: None,
            live: false,
            alert: false,
            stops: vec![],
            bead: 0.0,
            eta: hm(eta),
            left: {
                let m = ((eta - now) / 60_000.0).round().max(0.0);
                if m >= 60.0 { format!("{} h {:02}", (m / 60.0).floor(), m % 60.0) } else { format!("{m} min") }
            },
            pace,
            bars,
            rows,
            act: None,
            free: n.free > 0.0,
            over: n.over,
            voice: crate::extras::cfg().voice,
            sim: n.sim.as_ref().map(|s| ((s.s / n.sim_len().max(0.1) * 1000.0).round() / 1000.0, s.play)),
            dest: n.dest.clone(),
            recap: None,
        };
        match (&seg.kind, ph) {
            (_, Ph::Done) => {
                v.icon = "flag";
                v.title = if sim { "C'est tout le trajet".into() } else { "Tu es arrivé".into() };
                v.sub = n.dest.clone();
                if !sim {
                    v.recap = Some(n.recap(a));
                }
            }
            (Kind::Walk { .. }, Ph::Pre) => {
                let w = n.leave - now;
                let (b, u) = wait_txt(w);
                (v.big, v.unit) = (b, u);
                v.icon = "clock";
                v.title = "avant de partir".into();
                v.sub = format!("Départ à {} pour ne pas attendre à l'arrêt", hm(n.leave));
                v.act = Some("Je pars maintenant");
            }
            (Kind::Walk { to, turns, .. }, _) => {
                let mut nx = turns.iter().filter(|t| t.0 > n.prog + 3.0);
                match nx.next() {
                    Some((d, k, s)) => {
                        (v.big, v.unit) = metres(d - n.prog);
                        v.icon = k;
                        v.title = turn_txt(k).into();
                        v.sub = if s.is_empty() { format!("vers {to}") } else { s.clone() };
                        v.then = nx.next().filter(|x| x.0 - d < 60.0).map(|x| (x.1, format!("puis {}", turn_txt(x.1).to_lowercase())));
                    }
                    None => {
                        (v.big, v.unit) = metres(len - n.prog);
                        v.icon = if n.cur + 1 == n.segs.len() { "flag" } else { "stop" };
                        v.title = if n.cur + 1 == n.segs.len() { format!("jusqu'à {to}") } else { format!("jusqu'à l'arrêt {to}") };
                        v.sub = match n.segs.get(n.cur + 1).map(|s| &s.kind) {
                            Some(Kind::Ride(r)) => format!("puis {} vers {}", r.name, r.head),
                            _ => "Dernière ligne droite".into(),
                        };
                    }
                }
            }
            (Kind::Ride(r), Ph::Wait) => {
                let (dep, _, live) = if sim { (r.dep, r.arr, false) } else { times(a, r) };
                v.line = Some(Line { name: r.name.clone(), bg: r.bg.clone(), fg: r.fg.clone() });
                v.live = live;
                let missed = !sim && now > dep + 75_000.0;
                if missed {
                    v.big = "Parti".into();
                    v.title = format!("{} vers {}", r.name, r.head);
                    v.sub = "Tu n'es pas dedans ? On prend le suivant.".into();
                    v.act = Some("Trouver le prochain");
                } else {
                    (v.big, v.unit) = if sim { (hm(dep), String::new()) } else { wait_txt(dep - now) };
                    v.title = format!("vers {}", r.head);
                    let stop = seg.geo.pts[0];
                    v.sub = match vehicle(a, r).filter(|_| !sim) {
                        Some(o) => {
                            let d = dist(stop.0, stop.1, o.disp.0, o.disp.1);
                            let term = a.rt.held.get(&r.tk).is_some_and(|h| h.term);
                            let before = a.rt.trips.get(&r.tk).map(|t| t.s.iter().take_while(|s| s.i != r.stops[0].i).filter(|s| s.a > now).count()).unwrap_or(0);
                            if d < 60.0 { format!("Il est là, n° {}", o.v.num) } else if term { "Pas encore parti de son terminus".to_string() } else { format!("À {}, {}", { let m = metres(d); format!("{} {}", m.0, m.1) }, if before > 1 { format!("encore {before} arrêts avant toi") } else { "il arrive chez toi".into() }) }
                        }
                        None => format!("Arrêt {}, prévu à {}", r.stops[0].name, hm(dep)),
                    };
                    v.act = (!sim).then_some("Je suis à bord");
                }
            }
            (Kind::Ride(r), _) => {
                let last = r.stops.last().unwrap();
                let left = r.stops.iter().filter(|s| s.d > n.prog + 30.0).count();
                v.line = Some(Line { name: r.name.clone(), bg: r.bg.clone(), fg: r.fg.clone() });
                v.alert = left <= 1;
                let here = len - n.prog < 140.0;
                if here {
                    v.big = "Descends ici".into();
                    v.title = last.name.clone();
                } else if left <= 1 {
                    v.big = "Prochain arrêt".into();
                    v.title = format!("Descends à {}", last.name);
                } else {
                    v.big = format!("{left}");
                    v.unit = "arrêts".into();
                    v.title = format!("puis descends à {}", last.name);
                }
                let nx = r.stops.iter().find(|s| s.d > n.prog + 30.0);
                v.sub = match nx {
                    Some(s) if left > 1 => format!("Prochain : {}", s.name),
                    _ => match n.segs.get(n.cur + 1).map(|s| &s.kind) {
                        Some(Kind::Walk { .. }) => "Ensuite, à pied".into(),
                        Some(Kind::Ride(q)) => format!("Ensuite, {} vers {}", q.name, q.head),
                        None => "Tu seras arrivé".into(),
                    },
                };
                v.stops = r.stops.iter().map(|s| (s.name.clone(), s.d / len.max(1.0))).collect();
                v.bead = (n.prog / len.max(1.0) * 500.0).round() / 500.0;
            }
        }
        v
    }

    fn recap(&self, a: &App) -> Recap {
        let c = carnet();
        // dessin du trajet, ramené à un cadre de 300 × 200
        let all: Vec<(f64, f64)> = self.segs.iter().flat_map(|s| s.geo.pts.iter().map(|p| merc(p.0, p.1))).collect();
        let (x0, x1) = all.iter().fold((f64::MAX, f64::MIN), |m, p| (m.0.min(p.0), m.1.max(p.0)));
        let (y0, y1) = all.iter().fold((f64::MAX, f64::MIN), |m, p| (m.0.min(p.1), m.1.max(p.1)));
        let k = (280.0 / (x1 - x0).max(1e-9)).min(180.0 / (y1 - y0).max(1e-9));
        let (ox, oy) = (150.0 - (x0 + x1) / 2.0 * k, 100.0 - (y0 + y1) / 2.0 * k);
        let art = self
            .segs
            .iter()
            .map(|s| {
                let d = s.geo.pts.iter().enumerate().map(|(i, p)| { let q = merc(p.0, p.1); format!("{}{:.1} {:.1}", if i == 0 { "M" } else { "L" }, q.0 * k + ox, q.1 * k + oy) }).collect::<String>();
                (d, css(s.col), matches!(s.kind, Kind::Walk { .. }))
            })
            .collect();
        let sum = |w: bool| self.segs.iter().filter(|s| matches!(s.kind, Kind::Walk { .. }) == w).map(|s| s.len()).sum::<f64>();
        Recap {
            min: ((self.phase_t - self.t0) / 60_000.0).round().max(1.0) as u32,
            walk: ((sum(true) / 10.0).round() * 10.0) as u32,
            stops: self.segs.iter().map(|s| if let Kind::Ride(r) = &s.kind { r.stops.len() as u32 - 1 } else { 0 }).sum(),
            km: ((sum(true) + sum(false)) / 100.0).round() / 10.0,
            art,
            fresh: self.fresh.iter().filter_map(|k| a.net.r.get(k)).map(|r| Line { name: r.n.clone(), bg: css(badge_bg(r)), fg: css(txt(r)) }).collect(),
            known: c.lines.keys().filter(|k| a.net.r.contains_key(*k)).count(),
            lines: a.net.r.values().filter(|r| collectible(r)).count(),
        }
    }
}

// ---------- carnet : lignes déjà empruntées (sur l'appareil seulement) ----------

#[derive(serde::Serialize, serde::Deserialize, Default, Clone, PartialEq, Debug)]
pub struct Carnet {
    #[serde(default)]
    pub trips: u32,
    /// ligne → nombre de trajets
    #[serde(default)]
    pub lines: BTreeMap<String, u32>,
    #[serde(default)]
    pub walk: f64,
    #[serde(default)]
    pub ride: f64,
}

/// Lignes du carnet : le réseau de tous les jours, sans les scolaires ni le transport à la demande.
pub fn collectible(r: &crate::data::Route) -> bool {
    use crate::data::Group;
    matches!(crate::data::group(r), Group::Metro | Group::Teor | Group::Fast) || r.n.len() <= 2
}

pub fn carnet() -> Carnet {
    web_sys::window().and_then(|w| w.local_storage().ok().flatten()).and_then(|s| s.get_item("rouen-carnet").ok().flatten()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

/// Ajoute le trajet fini au carnet ; renvoie les lignes prises pour la première fois.
fn log(n: &Nav) -> Vec<String> {
    let mut c = carnet();
    let mut fresh = vec![];
    c.trips += 1;
    for s in &n.segs {
        match &s.kind {
            Kind::Walk { .. } => c.walk += s.len(),
            Kind::Ride(r) => {
                c.ride += s.len();
                let k = c.lines.entry(r.rk.clone()).or_insert(0);
                if *k == 0 {
                    fresh.push(r.rk.clone());
                }
                *k += 1;
            }
        }
    }
    if let (Some(s), Ok(t)) = (web_sys::window().and_then(|w| w.local_storage().ok().flatten()), serde_json::to_string(&c)) {
        let _ = s.set_item("rouen-carnet", &t);
    }
    fresh
}

// ---------- téléphone : écran allumé, vibreur, voix ----------

fn nav_obj() -> Option<JsValue> {
    web_sys::window().map(|w| w.navigator().into())
}

fn call(o: &JsValue, f: &str, a: &JsValue) -> Option<JsValue> {
    let f: js_sys::Function = js_sys::Reflect::get(o, &f.into()).ok()?.dyn_into().ok()?;
    f.call1(o, a).ok()
}

pub fn buzz(p: &[u32]) {
    if let Some(o) = nav_obj() {
        let v = js_sys::Array::new();
        p.iter().for_each(|x| {
            v.push(&(*x).into());
        });
        let _ = call(&o, "vibrate", &v.into());
    }
}

/// Garde l'écran allumé pendant le guidage.
fn wake(on: bool) {
    if !on {
        if let Some(l) = LOCK.with(|l| l.borrow_mut().take()) {
            let _ = call(&l, "release", &JsValue::UNDEFINED);
        }
        return;
    }
    let Some(p) = nav_obj().and_then(|o| js_sys::Reflect::get(&o, &"wakeLock".into()).ok()).filter(|w| w.is_object()).and_then(|w| call(&w, "request", &"screen".into())).and_then(|p| p.dyn_into::<js_sys::Promise>().ok()) else { return };
    wasm_bindgen_futures::spawn_local(async move {
        if let Ok(l) = wasm_bindgen_futures::JsFuture::from(p).await {
            if on_real() {
                LOCK.with(|x| *x.borrow_mut() = Some(l));
            } else {
                let _ = call(&l, "release", &JsValue::UNDEFINED);
            }
        }
    });
}

fn on_real() -> bool {
    NAV.with(|n| n.borrow().as_ref().is_some_and(|n| n.sim.is_none() && !n.done))
}

/// Le navigateur rend le verrou d'écran dès que l'appli passe en arrière-plan : on le reprend au retour.
pub fn visible() {
    if on_real() {
        wake(true);
    }
}

pub fn speak(t: &str) {
    if !crate::extras::cfg().voice {
        return;
    }
    let Some(w) = web_sys::window() else { return };
    let (Ok(s), Ok(c)) = (js_sys::Reflect::get(&w, &"speechSynthesis".into()), js_sys::Reflect::get(&w, &"SpeechSynthesisUtterance".into())) else { return };
    let Ok(c) = c.dyn_into::<js_sys::Function>() else { return };
    let Ok(u) = js_sys::Reflect::construct(&c, &js_sys::Array::of1(&t.into())) else { return };
    let _ = js_sys::Reflect::set(&u, &"lang".into(), &"fr-FR".into());
    let _ = js_sys::Reflect::set(&u, &"rate".into(), &1.05.into());
    let _ = call(&s, "speak", &u);
}

pub fn toggle_voice() {
    crate::extras::set_cfg(|c| c.voice = !c.voice);
    if crate::extras::cfg().voice {
        speak("Voix activée");
    }
    edit(|_| {});
}

/// État du guidage (tests).
#[wasm_bindgen]
pub fn debug_nav() -> String {
    let v = view();
    NAV.with(|n| match (n.borrow().as_ref(), v) {
        (Some(n), Some(v)) => serde_json::json!({"ph": format!("{:?}", v.ph), "seg": n.cur, "segs": n.segs.len(), "prog": n.prog.round(), "len": n.segs[n.cur].len().round(), "big": v.big, "unit": v.unit, "title": v.title, "sub": v.sub, "eta": v.eta, "sim": v.sim, "free": v.free,
            "pts": n.segs.iter().map(|s| s.geo.pts.clone()).collect::<Vec<_>>(), "kinds": n.segs.iter().map(|s| matches!(s.kind, Kind::Ride(_))).collect::<Vec<_>>(), "turns": n.segs.iter().map(|s| if let Kind::Walk { turns, .. } = &s.kind { turns.len() } else { 0 }).collect::<Vec<_>>()}).to_string(),
        _ => "null".into(),
    })
}

/// Repère REF d'une position (lutins au sol).
pub fn rp(p: (f64, f64)) -> (f32, f32) {
    to_ref(p.0, p.1)
}

/// Itinéraire vers un point depuis la position courante (tests).
#[wasm_bindgen]
pub fn debug_go(lat: f64, lon: f64, label: String) {
    app::go_to(plan::Pt { label, lat, lon, me: false });
}
