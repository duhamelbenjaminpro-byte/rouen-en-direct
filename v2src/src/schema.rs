//! Plan schématique du réseau, façon plan de métro : lignes parallèles, angles à 45°, bus en direct dessus.
//!
//! `data/plan.json` est dessiné par tools/plan_schema.py. Ici : affichage (deux canevas, l'un pour le plan qui ne
//! bouge qu'avec le doigt, l'autre pour les véhicules), gestes, mise en avant d'une ligne, et passage entre la
//! carte et le schéma, chaque arrêt glissant de sa vraie place à sa place sur le plan.

use crate::data::{Net, KX, KY};
use crate::{app, map};
use serde::Deserialize;
use std::cell::RefCell;
use std::collections::HashMap;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{CanvasRenderingContext2d as Ctx, HtmlCanvasElement, Path2d};

type P2 = (f64, f64);

#[derive(Deserialize)]
struct RawB {
    p: Vec<f64>,
    s: Vec<(usize, usize)>,
}
#[derive(Deserialize)]
struct RawL {
    k: String,
    b: Vec<RawB>,
}
#[derive(Deserialize)]
struct Raw {
    h: f64,
    seine: Vec<f64>,
    nodes: Vec<(String, f64, f64, f64, f64, u8, [f64; 4], u32)>,
    lines: Vec<RawL>,
}

struct Node {
    name: String,
    p: P2,
    ll: P2,
    side: u8,
    /// extrémités de la capsule qui relie les lignes
    a: P2,
    b: P2,
    n: u32,
    /// largeur du nom à 12 px, mesurée au premier affichage
    w: std::cell::Cell<f64>,
}

struct Branch {
    pts: Vec<P2>,
    /// avancée le long du tracé, pour chaque point
    cum: Vec<f64>,
    /// arrêts : (indice du point, arrêt)
    st: Vec<(usize, usize)>,
    path: Path2d,
}

struct Line {
    k: String,
    name: String,
    col: String,
    fg: String,
    pill: String,
    br: Vec<Branch>,
}

#[derive(Clone, Copy, PartialEq, Default)]
struct View {
    x: f64,
    y: f64,
    s: f64,
}

/// Où passe un parcours réel sur le plan : (avancée réelle, branche, avancée sur le tracé du plan)
type Track = Vec<(f64, usize, f64)>;

struct Sch {
    h: f64,
    seine: Path2d,
    nodes: Vec<Node>,
    lines: Vec<Line>,
    base: Ctx,
    top: Ctx,
    w: f64,
    hh: f64,
    dpr: f64,
    v: View,
    /// vol en cours : départ, arrivée, début, durée
    fly: Option<(View, View, f64, f64)>,
    vel: P2,
    /// le doigt a déplacé ou zoomé le plan : on ne le recadre plus tout seul
    free: bool,
    dirty: bool,
    /// 0 : arrêts à leur place réelle sur la carte ; 1 : plan
    morph: f64,
    morph_to: f64,
    /// position écran réelle de chaque arrêt, relevée au départ de l'animation
    geo: Vec<P2>,
    sel: Option<String>,
    sel_t: f64,
    hover: Option<String>,
    stop: Option<usize>,
    pads: (f64, f64),
    last: f64,
    last_top: f64,
    fingers: Vec<(i32, P2)>,
    down: Option<(f64, P2, bool)>,
    tap: Option<(f64, P2)>,
    tracks: HashMap<usize, Option<(usize, Track)>>,
    near: Option<usize>,
    /// véhicules dessinés : place à l'écran et identifiant
    veh: Vec<(P2, String)>,
    dark: bool,
}

thread_local! {
    static S: RefCell<Option<Sch>> = const { RefCell::new(None) };
    static RAW: RefCell<Option<Raw>> = const { RefCell::new(None) };
    static ON: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// véhicules affichés au dernier dessin (tests)
    static NV: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn now() -> f64 {
    web_sys::window().and_then(|w| w.performance()).map(|p| p.now()).unwrap_or(0.0)
}

fn reduce() -> bool {
    web_sys::window().and_then(|w| w.match_media("(prefers-reduced-motion: reduce)").ok().flatten()).map(|m| m.matches()).unwrap_or(false)
}

fn ease(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(4)
}

fn lerp(a: P2, b: P2, t: f64) -> P2 {
    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
}

fn d2(a: P2, b: P2) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

/// Tracé aux coudes arrondis.
fn path(pts: &[P2], r: f64) -> Path2d {
    let p = Path2d::new().unwrap_throw();
    for (i, q) in pts.iter().enumerate() {
        if i == 0 {
            p.move_to(q.0, q.1);
        } else if i + 1 < pts.len() && r > 0.0 {
            let (a, b) = (pts[i - 1], pts[i + 1]);
            let m = r.min(d2(a, *q) / 2.0).min(d2(*q, b) / 2.0);
            let _ = p.arc_to(q.0, q.1, b.0, b.1, m.max(0.01) * bend(a, *q, b));
        } else {
            p.line_to(q.0, q.1);
        }
    }
    p
}

/// arc_to demande un rayon ; on veut une distance au coude constante.
fn bend(a: P2, q: P2, b: P2) -> f64 {
    let (u, v) = ((a.0 - q.0, a.1 - q.1), (b.0 - q.0, b.1 - q.1));
    let l = (u.0.hypot(u.1) * v.0.hypot(v.1)).max(1e-6);
    let c = ((u.0 * v.0 + u.1 * v.1) / l).clamp(-1.0, 1.0);
    (c.acos() / 2.0).tan().clamp(0.05, 40.0)
}

pub fn parse(t: &str) {
    if let Ok(r) = serde_json::from_str::<Raw>(t) {
        let n = r.nodes.len();
        // fichier cohérent : chaque renvoi pointe sur un arrêt ou un point qui existe
        if r.lines.iter().all(|l| l.b.iter().all(|b| b.p.len() >= 4 && b.p.len() % 2 == 0 && b.s.iter().all(|s| s.0 < b.p.len() / 2 && s.1 < n))) {
            RAW.with(|x| *x.borrow_mut() = Some(r));
        }
    }
}

/// Le plan schématique est-il disponible pour cette ligne (ou pour l'ensemble) ?
pub fn has(k: Option<&str>) -> bool {
    let f = |mut it: Box<dyn Iterator<Item = &str> + '_>| k.is_none_or(|k| it.any(|x| x == k));
    S.with(|s| s.borrow().as_ref().map(|s| f(Box::new(s.lines.iter().map(|l| l.k.as_str())))))
        .or_else(|| RAW.with(|r| r.borrow().as_ref().map(|r| f(Box::new(r.lines.iter().map(|l| l.k.as_str()))))))
        .unwrap_or(false)
}

/// Le schéma est affiché (la carte dessous n'a pas besoin d'être redessinée quand il la couvre).
pub fn on() -> bool {
    ON.with(|o| o.get())
}

pub fn covers() -> bool {
    on() && S.with(|s| s.try_borrow().map(|s| s.as_ref().map(|s| s.morph >= 1.0 && s.morph_to >= 1.0).unwrap_or(false)).unwrap_or(false))
}

fn ctx(id: &str) -> Option<Ctx> {
    let c: HtmlCanvasElement = web_sys::window()?.document()?.get_element_by_id(id)?.dyn_into().ok()?;
    c.get_context("2d").ok()??.dyn_into().ok()
}

fn build(net: &Net) -> Option<Sch> {
    let r = RAW.with(|r| r.borrow_mut().take())?;
    let (Some(base), Some(top)) = (ctx("sch-base"), ctx("sch-top")) else {
        RAW.with(|x| *x.borrow_mut() = Some(r));
        return None;
    };
    let nodes = r
        .nodes
        .into_iter()
        .map(|n| Node { name: n.0, p: (n.1, n.2), ll: (n.3, n.4), side: n.5, a: (n.6[0], n.6[1]), b: (n.6[2], n.6[3]), n: n.7, w: std::cell::Cell::new(0.0) })
        .collect();
    let lines = r
        .lines
        .into_iter()
        .filter_map(|l| {
            let c = crate::netplan::chip(net, &l.k)?;
            let br = l
                .b
                .into_iter()
                .map(|b| {
                    let pts: Vec<P2> = b.p.chunks_exact(2).map(|q| (q[0], q[1])).collect();
                    let mut cum = vec![0.0];
                    for w in pts.windows(2) {
                        cum.push(cum[cum.len() - 1] + d2(w[0], w[1]));
                    }
                    Branch { path: path(&pts, 9.0), pts, cum, st: b.s }
                })
                .collect();
            Some(Line { k: l.k, name: c.name, col: c.bg, fg: c.fg, pill: c.pill, br })
        })
        .collect();
    let se: Vec<P2> = r.seine.chunks_exact(2).map(|q| (q[0], q[1])).collect();
    Some(Sch {
        h: r.h,
        seine: path(&se, 40.0),
        nodes,
        lines,
        base,
        top,
        w: 0.0,
        hh: 0.0,
        dpr: 1.0,
        v: View::default(),
        fly: None,
        vel: (0.0, 0.0),
        free: false,
        dirty: true,
        morph: 0.0,
        morph_to: 1.0,
        geo: vec![],
        sel: None,
        sel_t: 0.0,
        hover: None,
        stop: None,
        pads: (84.0, 214.0),
        last: 0.0,
        last_top: 0.0,
        fingers: vec![],
        down: None,
        tap: None,
        tracks: HashMap::new(),
        near: None,
        veh: vec![],
        dark: true,
    })
}

impl Branch {
    fn at(&self, d: f64) -> (P2, f64) {
        let i = self.cum.partition_point(|c| *c <= d).clamp(1, self.pts.len() - 1);
        let (a, b) = (self.pts[i - 1], self.pts[i]);
        let l = (self.cum[i] - self.cum[i - 1]).max(1e-6);
        (lerp(a, b, ((d - self.cum[i - 1]) / l).clamp(0.0, 1.0)), (b.1 - a.1).atan2(b.0 - a.0))
    }
}

impl Sch {
    fn resize(&mut self) -> bool {
        let Some(c) = self.base.canvas() else { return false };
        let (w, h) = (c.client_width() as f64, c.client_height() as f64);
        let dpr = web_sys::window().map(|w| w.device_pixel_ratio()).unwrap_or(1.0).clamp(1.0, 3.0);
        if w < 2.0 || (w, h, dpr) == (self.w, self.hh, self.dpr) {
            return false;
        }
        (self.w, self.hh, self.dpr) = (w, h, dpr);
        for x in [&self.base, &self.top] {
            if let Some(c) = x.canvas() {
                c.set_width((w * dpr) as u32);
                c.set_height((h * dpr) as u32);
            }
        }
        self.dirty = true;
        true
    }

    fn px(&self, p: P2) -> P2 {
        ((p.0 - self.v.x) * self.v.s + self.w / 2.0, (p.1 - self.v.y) * self.v.s + self.hh / 2.0)
    }

    fn un(&self, q: P2) -> P2 {
        ((q.0 - self.w / 2.0) / self.v.s + self.v.x, (q.1 - self.hh / 2.0) / self.v.s + self.v.y)
    }

    fn wide(&self) -> bool {
        self.w >= 900.0
    }

    /// Cadre un rectangle du plan dans la partie visible de l'écran.
    fn framed(&self, b: [f64; 4], side: f64, max: f64) -> View {
        let (l, bot) = if self.wide() { (404.0, 20.0) } else { (0.0, self.pads.1) };
        let (w, h) = (self.w - l - side * 2.0, self.hh - self.pads.0 - bot);
        let s = (w / (b[2] - b[0]).max(1.0)).min(h / (b[3] - b[1]).max(1.0)).clamp(0.05, max);
        // centre de la zone libre, en écran, ramené au plan
        let (cx, cy) = (l + (self.w - l) / 2.0, self.pads.0 + h / 2.0);
        View { x: (b[0] + b[2]) / 2.0 - (cx - self.w / 2.0) / s, y: (b[1] + b[3]) / 2.0 - (cy - self.hh / 2.0) / s, s }
    }

    fn home(&self) -> View {
        match self.sel.as_ref().and_then(|k| self.lines.iter().find(|l| &l.k == k)) {
            Some(l) => {
                let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
                for p in l.br.iter().flat_map(|b| &b.pts) {
                    b = [b[0].min(p.0), b[1].min(p.1), b[2].max(p.0), b[3].max(p.1)];
                }
                self.framed([b[0], b[1] - 30.0, b[2], b[3] + 36.0], 72.0, 2.2)
            }
            None => self.framed([0.0, -40.0, 1000.0, self.h + 40.0], 26.0, 2.0),
        }
    }

    fn go(&mut self, v: View, ms: f64) {
        self.vel = (0.0, 0.0);
        if reduce() || self.v.s == 0.0 || ms <= 0.0 {
            self.v = v;
            self.fly = None;
        } else {
            self.fly = Some((self.v, v, now(), ms));
        }
        self.dirty = true;
    }

    fn clamp(&mut self) {
        let min = self.framed([0.0, 0.0, 1000.0, self.h], 0.0, 9.0).s * 0.8;
        self.v.s = self.v.s.clamp(min, 5.0);
        self.v.x = self.v.x.clamp(-60.0, 1060.0);
        self.v.y = self.v.y.clamp(-60.0, self.h + 60.0);
    }

    /// Position d'un arrêt pendant le passage carte ↔ plan.
    fn node_px(&self, i: usize, m: f64) -> P2 {
        let p = self.px(self.nodes[i].p);
        match self.geo.get(i) {
            Some(g) if m < 1.0 => lerp(*g, p, m),
            _ => p,
        }
    }

    fn focus(&self) -> Option<&String> {
        self.hover.as_ref().or(self.sel.as_ref())
    }

    fn draw_base(&mut self, t: f64) {
        let c = &self.base;
        let (w, h, k) = (self.w, self.hh, self.dpr);
        let m = ease(self.morph);
        let _ = c.set_transform(k, 0.0, 0.0, k, 0.0, 0.0);
        c.clear_rect(0.0, 0.0, w, h);
        c.set_global_alpha(m);
        let (bg, river, ink, halo, dot, edge) = if self.dark { ("#0d0f13", "#15293f", "#e8ecf2", "#0d0f13", "#ffffff", "#0d0f13") } else { ("#f3f5f8", "#cfe1f2", "#1a1f27", "#f3f5f8", "#ffffff", "#20262e") };
        c.set_fill_style_str(bg);
        c.fill_rect(0.0, 0.0, w, h);
        c.set_line_join("round");
        c.set_line_cap("round");
        let s = self.v.s;
        let tf = |c: &Ctx| {
            let _ = c.set_transform(k * s, 0.0, 0.0, k * s, k * (w / 2.0 - self.v.x * s), k * (h / 2.0 - self.v.y * s));
        };
        let id = |c: &Ctx| {
            let _ = c.set_transform(k, 0.0, 0.0, k, 0.0, 0.0);
        };
        tf(c);
        c.set_stroke_style_str(river);
        c.set_line_width(24.0);
        c.stroke_with_path(&self.seine);
        id(c);
        // mise en avant : les autres lignes s'effacent, la ligne choisie se dessine d'un bout à l'autre
        let f = self.focus().cloned();
        let ft = if reduce() { 1.0 } else { ((t - self.sel_t) / 260.0).clamp(0.0, 1.0) };
        let grow = if reduce() || self.hover.is_some() { 1.0 } else { ease((t - self.sel_t) / 900.0) };
        let lw = (5.6 * s).max(1.7);
        let morphing = self.morph < 1.0 && !self.geo.is_empty();
        let dim = if self.dark { 0.13 } else { 0.16 };
        for pass in 0..2 {
            for l in &self.lines {
                let me = f.as_ref() == Some(&l.k);
                if me != (pass == 1) {
                    continue;
                }
                let al = if f.is_some() && !me { 1.0 - (1.0 - dim) * ft } else { 1.0 };
                c.set_global_alpha(al);
                c.set_stroke_style_str(&l.col);
                for b in &l.br {
                    if morphing {
                        c.set_line_width(lw.max(2.6));
                        c.begin_path();
                        // entre deux arrêts, les points du plan partent de la ligne droite réelle
                        for (j, q) in b.st.windows(2).enumerate() {
                            let (ga, gb) = (self.geo[q[0].1], self.geo[q[1].1]);
                            let (d0, d1) = (b.cum[q[0].0], b.cum[q[1].0]);
                            for i in q[0].0..=q[1].0 {
                                let e = if d1 > d0 { (b.cum[i] - d0) / (d1 - d0) } else { 0.0 };
                                let p = lerp(lerp(ga, gb, e), self.px(b.pts[i]), m);
                                if i == 0 && j == 0 { c.move_to(p.0, p.1) } else { c.line_to(p.0, p.1) }
                            }
                        }
                        c.stroke();
                        continue;
                    }
                    tf(c);
                    let bw = lw / s;
                    let len = *b.cum.last().unwrap_or(&1.0);
                    if me {
                        // ligne choisie : liseré sombre pour la détacher de celles qu'elle croise
                        c.set_line_width(bw * 1.45 + 5.0 / s);
                        c.set_stroke_style_str(bg);
                        c.stroke_with_path(&b.path);
                        c.set_stroke_style_str(&l.col);
                        c.set_line_width(bw * (1.0 + 0.45 * ft));
                        if grow < 1.0 {
                            let a = js_sys::Array::of2(&(len * grow).into(), &(len * 2.0).into());
                            let _ = c.set_line_dash(&a);
                        }
                        c.stroke_with_path(&b.path);
                        let _ = c.set_line_dash(&js_sys::Array::new());
                    } else {
                        c.set_line_width(bw);
                        c.stroke_with_path(&b.path);
                    }
                    id(c);
                }
            }
        }
        // arrêts
        let mine: Option<std::collections::HashMap<usize, P2>> = f.as_ref().and_then(|k| self.lines.iter().find(|l| &l.k == k)).map(|l| {
            let mut h = std::collections::HashMap::new();
            for b in &l.br {
                let len = b.cum.last().copied().unwrap_or(0.0);
                for s in &b.st {
                    if b.cum[s.0] <= len * grow + 0.5 {
                        h.insert(s.1, b.pts[s.0]);
                    }
                }
            }
            h
        });
        let r = (2.6 * s).clamp(0.0, 7.0);
        let show = !morphing;
        if show {
            for (i, n) in self.nodes.iter().enumerate() {
                let on = mine.as_ref().map(|m| m.get(&i));
                let (mut a, mut b) = (self.px(n.a), self.px(n.b));
                let mut rr = r;
                match on {
                    Some(None) => {
                        if s < 0.7 {
                            continue;
                        }
                        c.set_global_alpha(1.0 - (1.0 - dim) * ft);
                    }
                    Some(Some(p)) => {
                        a = self.px(*p);
                        b = a;
                        rr = (lw * 0.62).clamp(2.6, 7.0);
                        c.set_global_alpha(1.0);
                    }
                    None => {
                        // vue d'ensemble : seulement les correspondances, les petits arrêts viennent en zoomant
                        let v = if n.n > 2 { 1.0 } else { ((s - 0.55) / 0.25).clamp(0.0, 1.0) };
                        if v <= 0.0 {
                            continue;
                        }
                        rr = r.max(if n.n > 2 { 1.7 } else { 0.0 });
                        c.set_global_alpha(v);
                    }
                }
                if a.0.max(b.0) < -20.0 || a.1.max(b.1) < -20.0 || a.0.min(b.0) > w + 20.0 || a.1.min(b.1) > h + 20.0 {
                    continue;
                }
                for (x, col) in [(rr * 2.0 + (rr * 0.8).clamp(1.2, 4.0), edge), (rr * 2.0, dot)] {
                    c.set_stroke_style_str(col);
                    c.set_line_width(x);
                    c.begin_path();
                    c.move_to(a.0, a.1);
                    c.line_to(b.0 + 0.01, b.1);
                    c.stroke();
                }
            }
        }
        c.set_global_alpha(1.0);
        // numéros aux terminus, puis noms, sans jamais se chevaucher
        let mut boxes: Vec<[f64; 4]> = vec![];
        let free = |boxes: &[[f64; 4]], b: &[f64; 4]| !boxes.iter().any(|q| b[0] < q[2] && b[2] > q[0] && b[1] < q[3] && b[3] > q[1]);
        if show {
            c.set_text_align("center");
            c.set_text_baseline("middle");
            let small = f.is_none() && s < 0.55;
            c.set_font(if small { "800 11px 'Inter Tight',Inter,sans-serif" } else { "800 12px 'Inter Tight',Inter,sans-serif" });
            for l in self.lines.iter().rev() {
                let me = f.as_ref() == Some(&l.k);
                if f.is_some() && !me {
                    continue;
                }
                let mut done: Vec<P2> = vec![];
                for b in &l.br {
                    let n = b.pts.len();
                    let last = b.cum[n - 1];
                    let mut two = [(b.pts[0], b.at(14.0).0), (b.pts[n - 1], b.at(last - 14.0).0)];
                    // vue d'ensemble : un seul numéro par ligne, au terminus le plus éloigné du centre
                    let c0 = (500.0, 690.0);
                    two.sort_by(|a, b| d2(b.0, c0).total_cmp(&d2(a.0, c0)));
                    for (e, i) in two.into_iter().take(if small { 1 } else { 2 }) {
                        // deux branches partagent un terminus : un seul numéro
                        if done.iter().any(|d| d2(*d, e) < 20.0) {
                            continue;
                        }
                        done.push(e);
                        let (p, q) = (self.px(e), self.px(i));
                        let u = d2(p, q).max(1e-6);
                        let (dx, dy) = ((p.0 - q.0) / u, (p.1 - q.1) / u);
                        let (bw, bh) = match (small, l.name.len() > 3) { (true, true) => (36.0, 15.0), (true, false) => (22.0, 15.0), (_, true) => (44.0, 18.0), _ => (26.0, 18.0) };
                        for (off, sd) in [(15.0, 0.0), (15.0, 18.0), (15.0, -18.0), (30.0, 0.0), (46.0, 0.0), (0.0, 26.0), (0.0, -26.0)] {
                            let (x, y) = (p.0 + dx * (off + dx.abs() * (bw / 2.0 - 9.0)) - dy * sd, p.1 + dy * off + dx * sd);
                            let bx = [x - bw / 2.0 - 1.0, y - bh / 2.0 - 1.0, x + bw / 2.0 + 1.0, y + bh / 2.0 + 1.0];
                            if free(&boxes, &bx) && (!small || bx[0] > 1.0 && bx[2] < w - 1.0) {
                                boxes.push(bx);
                                c.set_fill_style_str(&l.pill);
                                c.begin_path();
                                let _ = c.round_rect_with_f64(x - bw / 2.0, y - bh / 2.0, bw, bh, bh / 2.0);
                                c.fill();
                                c.set_fill_style_str(&l.fg);
                                let _ = c.fill_text(&l.name, x, y + 0.8);
                                break;
                            }
                        }
                    }
                }
            }
            c.set_font("600 12px Inter,sans-serif");
            let mut o: Vec<usize> = match &mine {
                Some(m) => m.keys().copied().collect(),
                None => (0..self.nodes.len()).filter(|i| { let n = self.nodes[*i].n; s > 1.25 || n > 1 && s > 0.95 || n > 2 && s > 0.62 || n > 5 && s > 0.48 }).collect(),
            };
            let ends: Vec<usize> = match &mine {
                Some(_) => self.lines.iter().filter(|l| f.as_ref() == Some(&l.k)).flat_map(|l| l.br.iter().flat_map(|b| [b.st[0].1, b.st[b.st.len() - 1].1])).collect(),
                None => vec![],
            };
            o.sort_by_key(|i| (self.stop != Some(*i), !ends.contains(i), self.near != Some(*i), std::cmp::Reverse(self.nodes[*i].n), *i));
            for i in o {
                let n = &self.nodes[i];
                let p = match mine.as_ref().and_then(|m| m.get(&i)) {
                    Some(q) => self.px(*q),
                    None => match n.side {
                        0 => self.px(if n.a.0 > n.b.0 { n.a } else { n.b }),
                        1 => self.px(if n.a.0 < n.b.0 { n.a } else { n.b }),
                        2 => self.px(if n.a.1 < n.b.1 { n.a } else { n.b }),
                        _ => self.px(if n.a.1 > n.b.1 { n.a } else { n.b }),
                    },
                };
                if p.0 < -10.0 || p.1 < -10.0 || p.0 > w + 10.0 || p.1 > h + 10.0 {
                    continue;
                }
                if n.w.get() == 0.0 {
                    n.w.set(c.measure_text(&n.name).map(|m| m.width()).unwrap_or(60.0));
                }
                // place laissée aux bus qui passent sur la ligne choisie
                let (tw, g) = (n.w.get(), if mine.is_some() { 14.0 } else { r.max(3.0) + 6.0 });
                let hot = self.stop == Some(i);
                // côté prévu, puis l'autre s'il est pris
                for side in [n.side, [1u8, 0, 3, 2][n.side as usize % 4], 0, 1] {
                    let k = std::f64::consts::FRAC_1_SQRT_2;
                    let bxs: Vec<[f64; 4]> = match side {
                        0 => vec![[p.0 + g, p.1 - 6.5, p.0 + g + tw, p.1 + 6.5]],
                        1 => vec![[p.0 - g - tw, p.1 - 6.5, p.0 - g, p.1 + 6.5]],
                        // nom incliné : une suite de petits carrés le long du texte
                        d => (0..(tw / 9.0).ceil() as usize).map(|j| {
                            let l = (g + 4.0 + j as f64 * 9.0) * if d == 2 { 1.0 } else { -1.0 };
                            [p.0 + l * k - 5.5, p.1 - l * k - 5.5, p.0 + l * k + 5.5, p.1 - l * k + 5.5]
                        }).collect(),
                    };
                    if !hot && !bxs.iter().all(|b| free(&boxes, b)) || bxs.iter().any(|b| b[0] < 2.0 || b[2] > w - 2.0) {
                        continue;
                    }
                    boxes.extend(bxs);
                    c.save();
                    let _ = c.translate(p.0, p.1);
                    let (x, al) = match side {
                        0 => (g, "left"),
                        1 => (-g, "right"),
                        2 => (g, "left"),
                        _ => (-g, "right"),
                    };
                    if side > 1 {
                        let _ = c.rotate(-std::f64::consts::FRAC_PI_4);
                    }
                    c.set_text_align(al);
                    c.set_line_width(3.5);
                    c.set_stroke_style_str(halo);
                    let _ = c.stroke_text(&n.name, x, 0.5);
                    c.set_fill_style_str(ink);
                    let _ = c.fill_text(&n.name, x, 0.5);
                    c.restore();
                    break;
                }
            }
        }
        if let Some(i) = self.stop.filter(|_| show) {
            let p = mine.as_ref().and_then(|m| m.get(&i)).map(|q| self.px(*q)).unwrap_or(self.node_px(i, 1.0));
            c.set_stroke_style_str(if self.dark { "#6f9bff" } else { "#2459e0" });
            c.set_line_width(3.0);
            c.begin_path();
            let _ = c.arc(p.0, p.1, r.max(4.0) + 7.0, 0.0, std::f64::consts::TAU);
            c.stroke();
        }
    }

    /// Correspondance entre un parcours réel et le plan, calculée une fois par parcours.
    fn track(&mut self, net: &Net, sh: usize, k: &str) -> Option<&(usize, Track)> {
        if !self.tracks.contains_key(&sh) {
            // horaires pas encore chargés : on réessaiera
            let tt = crate::timetable::get()?;
            let r = (|| {
                let li = self.lines.iter().position(|l| l.k == k)?;
                let g = net.geo(sh)?;
                let pat = tt.pat.iter().filter(|p| p.sh == sh as i64).max_by_key(|p| p.st.len())?;
                let mut best: Option<Track> = None;
                for (bi, b) in self.lines[li].br.iter().enumerate() {
                    let mut f = 0.0;
                    let mut v: Track = vec![];
                    for &i in &pat.st {
                        let s = &net.s[i];
                        let Some((d, off)) = g.proj(s.1, s.2, f) else { continue };
                        if off > 200.0 {
                            continue;
                        }
                        f = d;
                        // passage du plan le plus proche du précédent (une boucle peut passer deux fois)
                        let prev = v.last().map(|x| x.2);
                        let c = b.st.iter().filter(|q| self.nodes[q.1].name == s.0).map(|q| b.cum[q.0]).min_by(|x, y| {
                            let z = |q: f64| prev.map(|p| (q - p).abs()).unwrap_or(0.0);
                            z(*x).total_cmp(&z(*y))
                        });
                        if let Some(c) = c {
                            v.push((d, bi, c));
                        }
                    }
                    if best.as_ref().is_none_or(|x| v.len() > x.len()) {
                        best = Some(v);
                    }
                }
                best.filter(|v| v.len() > 1).map(|v| (li, v))
            })();
            self.tracks.insert(sh, r);
        }
        self.tracks.get(&sh).and_then(|x| x.as_ref())
    }

    fn draw_top(&mut self, net: &Net, fleet: &crate::live::Fleet, me: Option<P2>, t: f64) {
        let _ = self.top.set_transform(self.dpr, 0.0, 0.0, self.dpr, 0.0, 0.0);
        self.top.clear_rect(0.0, 0.0, self.w, self.hh);
        if self.morph < 1.0 {
            return;
        }
        let f = self.focus().cloned();
        let mut out: Vec<(P2, f64, usize)> = vec![];
        self.veh.clear();
        for o in fleet.v.values() {
            let (Some(k), Some(sh), false) = (o.v.rk.as_deref(), o.v.shape, o.v.depot) else { continue };
            if f.as_deref().is_some_and(|f| f != k) {
                continue;
            }
            let Some(d) = o.along() else { continue };
            let Some((li, tr)) = self.track(net, sh, k) else { continue };
            let j = tr.partition_point(|x| x.0 <= d);
            if tr.len() < 2 {
                continue;
            }
            let (a, b) = (tr[j.clamp(1, tr.len() - 1) - 1], tr[j.clamp(1, tr.len() - 1)]);
            let e = ((d - a.0) / (b.0 - a.0).max(1.0)).clamp(0.0, 1.0);
            let (li, bi, q) = (*li, a.1, a.2 + (b.2 - a.2) * e);
            let (p, mut h) = self.lines[li].br[bi].at(q);
            if b.2 < a.2 {
                h += std::f64::consts::PI;
            }
            let p = self.px(p);
            out.push((p, h, li));
            self.veh.push((p, o.v.id.clone()));
        }
        NV.with(|n| n.set(out.len()));
        let c = &self.top;
        let big = f.is_some() || self.v.s > 1.1;
        for (p, h, li) in out {
            if p.0 < -20.0 || p.1 < -20.0 || p.0 > self.w + 20.0 || p.1 > self.hh + 20.0 {
                continue;
            }
            let l = &self.lines[li];
            if big {
                // pastille orientée dans le sens de la marche
                c.save();
                let _ = c.translate(p.0, p.1);
                let _ = c.rotate(h);
                c.begin_path();
                let _ = c.round_rect_with_f64(-11.0, -7.0, 22.0, 14.0, 7.0);
                c.set_fill_style_str("#ffffff");
                c.fill();
                c.begin_path();
                let _ = c.round_rect_with_f64(-9.0, -5.0, 18.0, 10.0, 5.0);
                c.set_fill_style_str(&l.col);
                c.fill();
                c.begin_path();
                c.move_to(1.0, -3.0);
                c.line_to(5.5, 0.0);
                c.line_to(1.0, 3.0);
                c.set_stroke_style_str(&l.fg);
                c.set_line_width(2.0);
                c.set_line_cap("round");
                c.set_line_join("round");
                c.stroke();
                c.restore();
            } else {
                // vue d'ensemble : de petites lumières qui avancent sur les lignes
                let k = (self.v.s / 0.8).clamp(0.45, 1.0);
                for (r, col) in [(4.6 * k, if self.dark { "#0d0f13" } else { "#20262e" }), (3.2 * k, "#ffffff")] {
                    c.begin_path();
                    let _ = c.arc(p.0, p.1, r, 0.0, std::f64::consts::TAU);
                    c.set_fill_style_str(col);
                    c.fill();
                }
            }
        }
        // l'arrêt le plus proche de toi
        self.near = me.and_then(|m| {
            self.nodes.iter().enumerate().map(|(i, n)| (((n.ll.0 - m.0) * KY).hypot((n.ll.1 - m.1) * KX), i)).min_by(|a, b| a.0.total_cmp(&b.0)).filter(|x| x.0 < 1500.0).map(|x| x.1)
        });
        if let Some(i) = self.near {
            let p = self.px(self.nodes[i].p);
            let k = if reduce() { 0.4 } else { (t % 2200.0) / 2200.0 };
            let c = &self.top;
            c.set_fill_style_str("#4a86ff");
            c.set_global_alpha(0.45 * (1.0 - k));
            c.begin_path();
            let _ = c.arc(p.0, p.1, 6.0 + 20.0 * k, 0.0, std::f64::consts::TAU);
            c.fill();
            c.set_global_alpha(1.0);
            for (r, col) in [(8.0, "#ffffff"), (5.5, "#2f6bff")] {
                c.begin_path();
                let _ = c.arc(p.0, p.1, r, 0.0, std::f64::consts::TAU);
                c.set_fill_style_str(col);
                c.fill();
            }
        }
    }

    fn step(&mut self, t: f64) -> bool {
        let dt = (t - self.last).clamp(0.0, 120.0);
        self.last = t;
        if self.resize() {
            self.v = self.home();
            self.fly = None;
        }
        if let Some((a, b, t0, ms)) = self.fly {
            let e = ease((t - t0) / ms);
            // l'échelle progresse en proportion : le zoom paraît régulier
            let s = a.s * (b.s / a.s).powf(e);
            self.v = View { x: a.x + (b.x - a.x) * e, y: a.y + (b.y - a.y) * e, s };
            if t - t0 >= ms {
                self.v = b;
                self.fly = None;
            }
            self.dirty = true;
        } else if self.fingers.is_empty() && self.vel.0.hypot(self.vel.1) > 0.02 {
            self.v.x -= self.vel.0 * dt / self.v.s;
            self.v.y -= self.vel.1 * dt / self.v.s;
            let k = (-dt / 260.0).exp();
            self.vel = (self.vel.0 * k, self.vel.1 * k);
            self.clamp();
            self.dirty = true;
        }
        if self.morph != self.morph_to {
            let d = dt / 850.0;
            self.morph = if reduce() { self.morph_to } else if self.morph < self.morph_to { (self.morph + d).min(1.0) } else { (self.morph - d * 1.3).max(0.0) };
            self.dirty = true;
        }
        if t - self.sel_t < 950.0 {
            self.dirty = true;
        }
        if std::mem::take(&mut self.dirty) {
            self.draw_base(t);
            self.last_top = 0.0;
        }
        // fini : la carte est revenue
        self.morph <= 0.0 && self.morph_to <= 0.0
    }

    /// Ce que désigne un toucher : un arrêt, une ligne, ou rien.
    fn hit(&self, q: P2) -> Hit {
        let s = self.v.s;
        let foc = self.sel.as_ref().and_then(|k| self.lines.iter().find(|l| &l.k == k));
        let seg = |p: P2, a: P2, b: P2| {
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let l = dx * dx + dy * dy;
            let t = if l > 0.0 { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / l).clamp(0.0, 1.0) } else { 0.0 };
            d2(p, (a.0 + dx * t, a.1 + dy * t))
        };
        let mut st: Option<(f64, usize)> = None;
        if let Some(l) = foc {
            for b in &l.br {
                for x in &b.st {
                    let d = d2(q, self.px(b.pts[x.0]));
                    if st.is_none_or(|b| d < b.0) {
                        st = Some((d, x.1));
                    }
                }
            }
            if let Some((d, i)) = st {
                if d < 30.0 {
                    return Hit::Stop(i);
                }
            }
        }
        for (i, n) in self.nodes.iter().enumerate() {
            if n.n < 4 && s < 0.8 {
                continue;
            }
            let d = seg(q, self.px(n.a), self.px(n.b));
            if st.is_none_or(|b| d < b.0) {
                st = Some((d, i));
            }
        }
        let ln = self.lines.iter().filter_map(|l| l.br.iter().flat_map(|b| b.pts.windows(2)).map(|w| seg(q, self.px(w[0]), self.px(w[1]))).min_by(|a, b| a.total_cmp(b)).map(|d| (d, l.k.clone()))).min_by(|a, b| a.0.total_cmp(&b.0));
        match (st, ln) {
            (Some((d, i)), _) if d < 15.0 && (s > 0.8 || foc.is_none()) => Hit::Stop(i),
            (_, Some((d, k))) if d < 20.0 => Hit::Line(k),
            (Some((d, i)), _) if d < 24.0 => Hit::Stop(i),
            _ => Hit::None,
        }
    }
}

enum Hit {
    Veh(String),
    Stop(usize),
    Line(String),
    None,
}

fn run<R>(f: impl FnOnce(&mut Sch) -> R) -> Option<R> {
    S.with(|s| s.try_borrow_mut().ok().and_then(|mut s| s.as_mut().map(f)))
}

/// Relève la position écran réelle de chaque arrêt : point de départ ou d'arrivée de l'animation.
fn take_geo(done: impl FnOnce() + 'static) {
    let ll: Vec<P2> = run(|s| s.nodes.iter().map(|n| n.ll).collect()).unwrap_or_default();
    map::run(move |e| {
        let g = ll.iter().map(|p| e.px(p.0, p.1).unwrap_or((e.cam.w / 2.0, e.cam.h / 2.0))).collect();
        run(|s| s.geo = g);
        done();
    });
}

/// Le schéma est ouvert, ou en train de s'ouvrir (faux dès qu'il se referme).
pub fn wanted() -> bool {
    on() && S.with(|s| s.try_borrow().map(|s| s.as_ref().map(|s| s.morph_to >= 1.0).unwrap_or(false)).unwrap_or(false))
}

/// Ouvre le schéma ; `false` s'il n'est pas disponible (la carte reste).
pub fn open(net: &Net, line: Option<&str>) -> bool {
    if S.with(|s| s.borrow().is_none()) {
        let b = build(net);
        if b.is_none() {
            return false;
        }
        S.with(|s| *s.borrow_mut() = b);
    }
    let was = on();
    ON.with(|o| o.set(true));
    let dark = app::dark();
    run(|s| {
        s.dark = dark;
        s.morph_to = 1.0;
        s.sel = line.map(|l| l.to_string());
        s.sel_t = now();
        s.stop = None;
        s.hover = None;
        s.last = now();
        s.resize();
        if !was {
            s.v = s.home();
            s.free = false;
            s.fly = None;
        }
        s.dirty = true;
    });
    if !was {
        take_geo(|| ());
        tick();
    }
    true
}

/// Referme le schéma : les lignes repartent à leur place sur la carte.
pub fn close() {
    if on() {
        take_geo(|| {
            run(|s| s.morph_to = 0.0);
        });
        map::run(|e| e.dirty = true);
    }
}

/// Suit la sélection de l'appli (ligne, arrêt) et la place prise par le panneau.
pub fn sync(line: Option<&str>, stop: Option<&str>) {
    if !on() {
        return;
    }
    run(|s| {
        let i = stop.and_then(|n| s.nodes.iter().position(|x| x.name == n));
        if s.sel.as_deref() != line {
            s.sel = line.map(|l| l.to_string());
            s.sel_t = now();
            s.stop = i;
            s.hover = None;
            s.free = false;
            let v = s.home();
            s.go(v, 700.0);
        }
        if s.stop != i {
            s.stop = i;
            s.dirty = true;
        }
    });
}

/// Hauteur prise par le panneau du bas : le plan se recadre au-dessus.
pub fn pad(bottom: f64) {
    run(|s| {
        if (s.pads.1 - bottom).abs() > 4.0 {
            s.pads.1 = bottom;
            // un arrêt ouvert ne déplace pas le plan sous le doigt, sauf si la fiche le cache
            if let Some(i) = s.stop {
                let p = s.px(s.nodes[i].p);
                let lim = s.hh - bottom - 40.0;
                if p.1 > lim && !s.wide() {
                    let mut v = s.v;
                    v.y += (p.1 - lim + 40.0) / v.s;
                    s.go(v, 420.0);
                }
            } else if !s.free {
                let v = s.home();
                s.go(v, 420.0);
            }
        }
    });
}

/// Le doigt survole une ligne dans la liste : elle s'allume tout de suite sur le plan.
pub fn hover(k: Option<&str>) {
    run(|s| {
        if s.hover.as_deref() != k {
            s.hover = k.map(|k| k.to_string());
            s.sel_t = now() - 260.0;
            s.dirty = true;
        }
    });
}

fn tick() {
    let cb: std::rc::Rc<RefCell<Option<Closure<dyn FnMut(f64)>>>> = Default::default();
    let c2 = cb.clone();
    let n2 = std::cell::Cell::new(0u32);
    let next = |c: &RefCell<Option<Closure<dyn FnMut(f64)>>>| {
        if let (Some(w), Some(f)) = (web_sys::window(), c.borrow().as_ref()) {
            let _ = w.request_animation_frame(f.as_ref().unchecked_ref());
        }
    };
    *cb.borrow_mut() = Some(Closure::new(move |t: f64| {
        let end = run(|s| s.step(t)).unwrap_or(false);
        let k = n2.get();
        n2.set(k + 1);
        if k % 8 == 0 {
            if let Some(h) = web_sys::window().and_then(|w| w.document()).and_then(|d| d.get_element_by_id("np-panel")).map(|e| e.client_height() as f64) {
                pad(h);
            }
        }
        // véhicules : 30 images par seconde suffisent
        app::with(|a| {
            let me = a.me.map(|m| (m.lat, m.lon));
            run(|s| {
                if t - s.last_top > 32.0 {
                    s.last_top = t;
                    s.draw_top(&a.net, &a.fleet, me, t);
                }
            });
        });
        if end {
            ON.with(|o| o.set(false));
            run(|s| {
                for c in [&s.base, &s.top] {
                    let _ = c.set_transform(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
                    c.clear_rect(0.0, 0.0, 1e5, 1e5);
                }
            });
            // la boucle s'arrête et libère sa fermeture après cette image
            let c3 = c2.clone();
            let _ = web_sys::window().map(|w| w.set_timeout_with_callback(Closure::once_into_js(move || { c3.borrow_mut().take(); }).unchecked_ref()));
            return;
        }
        next(&c2);
    }));
    next(&cb);
}

// ---------- gestes ----------

pub fn down(id: i32, x: f64, y: f64) {
    run(|s| {
        s.fly = None;
        s.vel = (0.0, 0.0);
        s.fingers.retain(|f| f.0 != id);
        s.fingers.push((id, (x, y)));
        s.down = if s.fingers.len() == 1 { Some((now(), (x, y), false)) } else { None };
    });
}

pub fn moved(id: i32, x: f64, y: f64) {
    run(|s| {
        let Some(i) = s.fingers.iter().position(|f| f.0 == id) else { return };
        let old = s.fingers[i].1;
        let n = s.fingers.len();
        if n == 1 {
            if let Some((_, p, m)) = s.down.as_mut() {
                if !*m && d2(*p, (x, y)) < 8.0 {
                    return;
                }
                *m = true;
            }
            let (dx, dy) = (x - old.0, y - old.1);
            s.v.x -= dx / s.v.s;
            s.v.y -= dy / s.v.s;
            // vitesse du doigt, pour l'élan
            let dt = 16.0;
            s.vel = (s.vel.0 * 0.6 + dx / dt * 0.4, s.vel.1 * 0.6 + dy / dt * 0.4);
        } else if n == 2 {
            let o = s.fingers[1 - i].1;
            let mid0 = lerp(old, o, 0.5);
            let mid1 = lerp((x, y), o, 0.5);
            let k = d2((x, y), o).max(10.0) / d2(old, o).max(10.0);
            let a = s.un(mid0);
            s.v.s *= k;
            let b = s.un(mid1);
            s.v.x += a.0 - b.0;
            s.v.y += a.1 - b.1;
        }
        s.fingers[i].1 = (x, y);
        s.free = true;
        s.clamp();
        s.dirty = true;
    });
}

fn zoom_at(s: &mut Sch, q: P2, k: f64, ms: f64) {
    let a = s.un(q);
    let old = s.v;
    s.v.s *= k;
    s.free = true;
    s.clamp();
    let b = s.un(q);
    s.v.x += a.0 - b.0;
    s.v.y += a.1 - b.1;
    s.clamp();
    let to = s.v;
    if ms > 0.0 {
        s.v = old;
        s.go(to, ms);
    }
    s.dirty = true;
}

pub fn wheel(x: f64, y: f64, dy: f64) {
    run(|s| zoom_at(s, (x, y), (-dy.clamp(-200.0, 200.0) * 0.002).exp(), 0.0));
}

pub fn up(id: i32, x: f64, y: f64, cancel: bool) {
    let hit = run(|s| {
        s.fingers.retain(|f| f.0 != id);
        let d = s.down.take()?;
        if cancel || d.2 || now() - d.0 > 500.0 {
            return None;
        }
        s.vel = (0.0, 0.0);
        // deux touchers rapprochés : zoom à cet endroit
        if let Some((t, p)) = s.tap {
            if now() - t < 320.0 && d2(p, (x, y)) < 30.0 {
                s.tap = None;
                zoom_at(s, (x, y), 2.2, 320.0);
                return None;
            }
        }
        s.tap = Some((now(), (x, y)));
        // les véhicules se touchent une fois une ligne choisie : ils sont alors assez gros
        if s.sel.is_some() {
            if let Some(v) = s.veh.iter().map(|v| (d2(v.0, (x, y)), &v.1)).min_by(|a, b| a.0.total_cmp(&b.0)).filter(|v| v.0 < 12.0) {
                return Some(Hit::Veh(v.1.clone()));
            }
        }
        Some(s.hit((x, y)))
    })
    .flatten();
    match hit {
        Some(Hit::Veh(id)) => app::select_vehicle(&id, true),
        Some(Hit::Stop(i)) => {
            if let Some((n, ll)) = run(|s| (s.nodes[i].name.clone(), s.nodes[i].ll)) {
                app::plan_station(&n, ll)
            }
        }
        Some(Hit::Line(k)) => app::select_line(&k),
        Some(Hit::None) => app::plan_unstop(),
        None => {}
    }
}

/// État du schéma (tests).
#[wasm_bindgen]
pub fn debug_schema() -> String {
    run(|s| {
        let pos = |n: &str| s.nodes.iter().find(|x| x.name == n).map(|x| s.px(x.p));
        serde_json::json!({"on": on(), "covers": s.morph >= 1.0, "sel": s.sel, "stop": s.stop.map(|i| s.nodes[i].name.clone()), "s": s.v.s, "vehicules": NV.with(|n| n.get()), "lignes": s.lines.len(),
            "theatre": pos("Théâtre des Arts"), "metro": s.lines.iter().find(|l| l.k == "90").map(|l| s.px(l.br[0].pts[1]))})
        .to_string()
    })
    .unwrap_or_default()
}
