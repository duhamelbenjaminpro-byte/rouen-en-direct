//! Itinéraires : points de départ et d'arrivée, calcul (RAPTOR sur les horaires + temps réel), tracé sur la carte.

use crate::app::{self, hm, wall};
use crate::data::{badge_bg, css, dist, hex, txt, Net};
use crate::map;
use crate::timetable::{self, Journey, Leg};
use crate::ui;
use std::cell::RefCell;
use std::collections::HashMap;

#[derive(Clone, PartialEq, Debug)]
pub struct Pt {
    pub label: String,
    pub lat: f64,
    pub lon: f64,
    pub me: bool,
}

impl Pt {
    pub fn me() -> Pt {
        Pt { label: "Ma position".into(), lat: 0.0, lon: 0.0, me: true }
    }
}

/// Chemin à pied par les rues : tracé et virages (point, sens, nom de la rue suivie ensuite).
#[derive(Clone, Default)]
pub struct Foot {
    pub pts: Vec<(f64, f64)>,
    pub turns: Vec<((f64, f64), &'static str, String)>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum When {
    Now,
    Dep(f64),
    Arr(f64),
}

pub struct State {
    pub from: Pt,
    pub to: Option<Pt>,
    pub when: When,
    pub res: Vec<Journey>,
    pub sel: Option<usize>,
    pub at: f64,
}

thread_local! {
    /// tracés à pied réels (OSRM), par segment
    static WALK: RefCell<HashMap<String, Option<Foot>>> = RefCell::new(HashMap::new());
    pub static ST: RefCell<State> = RefCell::new(State { from: Pt::me(), to: None, when: When::Now, res: vec![], sel: None, at: 0.0 });
}

/// Vitesse de marche (km/h) et marge avant un départ (min), réglables.
pub fn prefs() -> (f64, f64) {
    let store: serde_json::Value = web_sys::window()
        .and_then(|w| w.local_storage().ok().flatten())
        .and_then(|s| s.get_item("rouen-live").ok().flatten())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    let spd = store["spd"].as_f64().filter(|v| (2.0..=30.0).contains(v)).unwrap_or(4.5);
    let mrg = store["mrg"].as_f64().filter(|v| [0.0, 1.0, 2.0, 3.0, 5.0].contains(v)).unwrap_or(2.0);
    (spd, mrg)
}

/// Temps de marche pour une distance à vol d'oiseau (détours compris).
fn wms(m: f64, spd: f64) -> f64 {
    m * 1.3 / (spd / 3.6) * 1000.0
}

pub fn waiting_for_me() -> bool {
    ST.with(|s| {
        let s = s.borrow();
        s.to.is_some() && s.res.is_empty() && s.at == 0.0 && (s.from.me || s.to.as_ref().map(|t| t.me).unwrap_or(false))
    })
}

pub fn set_dest(p: Pt) {
    ST.with(|s| s.borrow_mut().to = Some(p));
    compute();
}

pub fn set_from(p: Pt) {
    ST.with(|s| s.borrow_mut().from = p);
    compute();
}

pub fn swap() {
    ST.with(|s| {
        let mut s = s.borrow_mut();
        if let Some(to) = s.to.take() {
            let f = std::mem::replace(&mut s.from, to);
            s.to = Some(f);
        }
    });
    compute();
}

pub fn set_when(w: When) {
    ST.with(|s| s.borrow_mut().when = w);
    compute();
}

pub fn clear() {
    ST.with(|s| {
        let mut s = s.borrow_mut();
        s.res.clear();
        s.sel = None;
    });
    map::run(|e| e.set_overlay(1, &[], &[], &[], 0.0, None));
    publish();
}

pub fn resolve(p: &Pt) -> Option<(f64, f64)> {
    if p.me {
        app::with(|a| a.me.map(|m| (m.lat, m.lon))).flatten()
    } else {
        Some((p.lat, p.lon))
    }
}

/// Arrêts accessibles à pied autour d'un point (un quai par arrêt et par direction), avec la distance.
fn access(net: &Net, lat: f64, lon: f64) -> Vec<(usize, f64)> {
    let mut c: Vec<(usize, f64)> = net.s.iter().enumerate().map(|(i, s)| (i, dist(lat, lon, s.1, s.2))).filter(|x| x.1 < 900.0).collect();
    c.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
    let mut names: Vec<String> = vec![];
    let mut out = vec![];
    for (i, d) in c {
        let n = &net.s[i].0;
        if !names.contains(n) {
            if names.len() >= 10 {
                continue;
            }
            names.push(n.clone());
        }
        out.push((i, d));
    }
    if out.is_empty() {
        // loin de tout : les 4 arrêts les plus proches
        let mut c: Vec<(usize, f64)> = net.s.iter().enumerate().map(|(i, s)| (i, dist(lat, lon, s.1, s.2))).collect();
        c.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
        c.truncate(4);
        return c;
    }
    out
}

fn plan_at(net: &Net, rt: &crate::rt::Rt, tt: &timetable::Tt, a: (f64, f64), b: (f64, f64), t: f64, spd: f64) -> Vec<Journey> {
    let sa = access(net, a.0, a.1);
    let da = access(net, b.0, b.1);
    let mut res: Vec<Journey> = vec![];
    let straight = dist(a.0, a.1, b.0, b.1);
    if straight < 2200.0 {
        let ms = wms(straight, spd);
        res.push(Journey { legs: vec![Leg::WalkEnd { from: usize::MAX, ms }], arr: t + ms, rides: 0 });
    }
    if sa.is_empty() || da.is_empty() {
        return res;
    }
    let dst: HashMap<usize, f64> = da.iter().map(|(s, m)| (*s, wms(*m, spd))).collect();
    let unserved = |rk: &str, name: &str| rt.skp.get(rk).map(|set| set.iter().any(|&i| net.s[i].0 == name)).unwrap_or(false);
    let wk = |m: f64| wms(m, spd);
    let mut tt0 = t;
    let mut seen = std::collections::HashSet::new();
    for _ in 0..3 {
        let src: Vec<(usize, f64, f64)> = sa.iter().map(|(s, m)| (*s, tt0 + wms(*m, spd), *m)).collect();
        let js: Vec<Journey> = timetable::raptor(tt, rt, net, &src, &dst, tt0, 4, &wk, &unserved).into_iter().filter(|j| j.rides > 0).collect();
        if js.is_empty() {
            break;
        }
        let mut next = None;
        for j in js {
            let r = j.legs.iter().find_map(|l| if let Leg::Ride { tr, bj, dep, .. } = l { Some((tr.tk.clone(), *bj, *dep)) } else { None });
            let w0 = j.legs.iter().find_map(|l| if let Leg::WalkStart { m, .. } = l { Some(wms(*m, spd)) } else { None }).unwrap_or(0.0);
            if let Some((tk, bj, dep)) = r {
                next = Some(dep - w0 + 60000.0);
                if seen.insert(format!("{tk}|{bj}")) {
                    res.push(j);
                }
            }
        }
        match next {
            Some(n) if n > tt0 => tt0 = n,
            _ => tt0 += 60000.0,
        }
    }
    res
}

pub fn leave_of(j: &Journey, t: f64, spd: f64) -> (f64, bool) {
    let w0 = j.legs.iter().find_map(|l| if let Leg::WalkStart { m, .. } = l { Some(wms(*m, spd)) } else { None }).unwrap_or(0.0);
    match j.legs.iter().find_map(|l| if let Leg::Ride { dep, .. } = l { Some(*dep) } else { None }) {
        Some(dep) => {
            let l = dep - w0 - 90_000.0;
            (l.max(t), l < t)
        }
        None => (j.arr - j.legs.iter().find_map(|l| if let Leg::WalkEnd { ms, .. } = l { Some(*ms) } else { None }).unwrap_or(0.0), false),
    }
}

/// Calcul pur : renvoie les meilleurs trajets entre deux points (aucun état global modifié).
pub fn solve(a: (f64, f64), b: (f64, f64), when: When, now: f64) -> Vec<Journey> {
    let Some(tt) = timetable::get() else { return vec![] };
    let t_dep = match when {
        When::Dep(t) => t,
        When::Arr(t) => t - 1_800_000.0,
        When::Now => now,
    };
    let spd = prefs().0 * crate::more::wx_slow(t_dep);
    app::with(|ap| {
        let (net, rt) = (&ap.net, &ap.rt);
        match when {
            When::Now | When::Dep(_) => {
                let t = if let When::Dep(t) = when { t } else { now };
                let mut r = plan_at(net, rt, &tt, a, b, t, spd);
                // rien dans les 3 heures (ligne peu fréquente, soirée, nuit) : on cherche plus tard, puis le lendemain matin
                if !r.iter().any(|j| j.rides > 0) && dist(a.0, a.1, b.0, b.1) > 1500.0 {
                    // créneaux de 3 h jusqu'à 21 h, puis le matin suivant (dimanche, lignes scolaires : jusqu'à 2 jours)
                    let mut tries = vec![];
                    let mut t2 = t;
                    while tries.len() < 10 && t2 < t + 50.0 * 3_600_000.0 {
                        let h = js_sys::Date::new(&t2.into()).get_hours();
                        t2 = if (5..18).contains(&h) {
                            t2 + 3.0 * 3_600_000.0
                        } else {
                            let m = timetable::midnight(t2) + 5.0 * 3_600_000.0;
                            if m > t2 { m } else { timetable::midnight(t2 + 86_400_000.0) + 5.0 * 3_600_000.0 }
                        };
                        tries.push(t2);
                    }
                    for t2 in tries {
                        let more: Vec<Journey> = plan_at(net, rt, &tt, a, b, t2, spd).into_iter().filter(|j| j.rides > 0).collect();
                        if !more.is_empty() {
                            r.extend(more);
                            break;
                        }
                    }
                }
                // on garde les trajets qu'aucun autre ne bat à la fois sur l'arrivée, les correspondances et le départ
                let lv: Vec<f64> = r.iter().map(|j| leave_of(j, t, spd).0).collect();
                let keep: Vec<bool> = (0..r.len())
                    .map(|i| {
                        !(0..r.len()).any(|x| {
                            x != i && r[x].arr <= r[i].arr && r[x].rides <= r[i].rides && lv[x] >= lv[i] && (r[x].arr < r[i].arr || r[x].rides < r[i].rides || lv[x] > lv[i])
                        })
                    })
                    .collect();
                let mut k = 0;
                r.retain(|_| {
                    k += 1;
                    keep[k - 1]
                });
                // un bus qui ne fait gagner que 3 minutes sur la marche n'a pas d'intérêt
                if let Some(w) = r.iter().find(|j| j.rides == 0).map(|j| j.arr) {
                    r.retain(|j| j.rides == 0 || j.arr < w - 180_000.0);
                }
                r.sort_by(|x, y| x.arr.partial_cmp(&y.arr).unwrap_or(std::cmp::Ordering::Equal));
                r.truncate(4);
                r
            }
            When::Arr(deadline) => {
                // dernier départ qui arrive à l'heure
                let mut t = deadline - 120.0 * 60000.0;
                let mut best: Option<(Journey, f64)> = None;
                for _ in 0..40 {
                    let r: Vec<Journey> = plan_at(net, rt, &tt, a, b, t, spd).into_iter().filter(|j| j.rides > 0).collect();
                    let ok = r
                        .into_iter()
                        .filter(|j| j.arr <= deadline)
                        .map(|j| {
                            let l = leave_of(&j, t, spd).0;
                            (j, l)
                        })
                        .max_by(|x, y| x.1.partial_cmp(&y.1).unwrap_or(std::cmp::Ordering::Equal));
                    match ok {
                        None => {
                            if best.is_some() {
                                break;
                            }
                            t += 10.0 * 60000.0;
                            if t > deadline {
                                break;
                            }
                        }
                        Some((j, l)) => {
                            if best.as_ref().map(|b| l <= b.1).unwrap_or(false) {
                                break;
                            }
                            t = l + 150_000.0;
                            best = Some((j, l));
                        }
                    }
                }
                best.map(|b| vec![b.0]).unwrap_or_default()
            }
        }
    })
    .unwrap_or_default()
}

pub fn compute() {
    let (from, to, when) = ST.with(|s| {
        let s = s.borrow();
        (s.from.clone(), s.to.clone(), s.when)
    });
    let Some(to) = to else {
        publish();
        return;
    };
    let (Some(a), Some(b)) = (resolve(&from), resolve(&to)) else {
        if from.me || to.me {
            ui::toast("Ta position n'est pas encore connue");
            app::locate(false);
        }
        publish();
        return;
    };
    if timetable::get().is_none() {
        ui::toast("Horaires en chargement, réessaie dans un instant");
        return;
    }
    let now = wall();
    let res = solve(a, b, when, now);
    ST.with(|s| {
        let mut s = s.borrow_mut();
        s.res = res;
        s.sel = if s.res.is_empty() { None } else { Some(0) };
        s.at = now;
    });
    draw();
    publish();
}

pub fn select(i: usize) {
    ST.with(|s| s.borrow_mut().sel = Some(i));
    draw();
    publish();
}

/// Tracé du trajet choisi : parcours en bus de la couleur de la ligne, marche en pointillés.
fn draw() {
    let (from, to) = ST.with(|s| {
        let s = s.borrow();
        (resolve(&s.from), s.to.as_ref().and_then(resolve))
    });
    let geo = app::with(|ap| {
        let net = &ap.net;
        let tt = timetable::get()?;
        ST.with(|s| {
            let s = s.borrow();
            let j = s.res.get(s.sel?)?;
            let (from, to) = (from?, to?);
            let mut parts: Vec<(Vec<(f64, f64)>, [u8; 3], bool)> = vec![];
            let mut cur = from;
            for l in &j.legs {
                match l {
                    Leg::WalkStart { to: st, .. } => {
                        let p = (net.s[*st].1, net.s[*st].2);
                        parts.push((walk_path(cur, p).pts, [0x8a, 0x94, 0xa3], true));
                        cur = p;
                    }
                    Leg::Walk { to: st, .. } => {
                        let p = (net.s[*st].1, net.s[*st].2);
                        parts.push((walk_path(cur, p).pts, [0x8a, 0x94, 0xa3], true));
                        cur = p;
                    }
                    Leg::Ride { pi, bj, j: jj, .. } => {
                        let p = &tt.pat[*pi];
                        let r = net.r.get(&p.rk)?;
                        let pts = ride_path(net, p, *bj, *jj);
                        cur = *pts.last().unwrap_or(&cur);
                        parts.push((pts, hex(&r.c), false));
                    }
                    Leg::WalkEnd { .. } => {
                        parts.push((walk_path(cur, to).pts, [0x8a, 0x94, 0xa3], true));
                    }
                }
            }
            Some(parts)
        })
    })
    .flatten();
    map::run(move |e| {
        let Some(parts) = geo else {
            e.set_overlay(1, &[], &[], &[], 0.0, None);
            return;
        };
        let (mut v, mut c, mut idx) = (vec![], vec![], vec![]);
        let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for (pts, col, dashed) in &parts {
            let rp: Vec<(f32, f32)> = pts.iter().map(|p| map::to_ref(p.0, p.1)).collect();
            for p in pts {
                let (x, y) = crate::camera::merc(p.0, p.1);
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
            }
            let cc = [col[0], col[1], col[2], 255];
            if *dashed {
                // pointillés : petits segments réguliers (~6 m)
                for w in rp.windows(2) {
                    let (dx, dy) = (w[1].0 - w[0].0, w[1].1 - w[0].1);
                    let l = (dx * dx + dy * dy).sqrt();
                    let step = 7.0f32;
                    let n = (l / step).floor() as usize;
                    for k in 0..n {
                        if k % 2 == 1 {
                            continue;
                        }
                        let (t0, t1) = (k as f32 / (l / step), ((k + 1) as f32 / (l / step)).min(1.0));
                        crate::ribbons::push_seg(&mut v, &mut c, &mut idx, (w[0].0 + dx * t0, w[0].1 + dy * t0), (w[0].0 + dx * t1, w[0].1 + dy * t1), cc);
                    }
                }
            } else {
                crate::ribbons::push_poly(&mut v, &mut c, &mut idx, &rp, cc);
            }
        }
        let halo = if e.theme.dark { [0.06, 0.07, 0.08, 1.0] } else { [1.0, 1.0, 1.0, 1.0] };
        e.set_overlay(1, &v, &c, &idx, 3.4, Some(halo));
        if x0 < x1 && !NOFIT.with(|n| n.replace(false)) && !crate::nav::on() {
            app::with(|a| a.follow_me = false);
            ui::set_following(false);
            app::fit(e, (x0, y0, x1, y1));
        }
    });
}

/// Tracé d'une course entre deux de ses arrêts.
pub fn ride_path(net: &Net, p: &timetable::Pattern, bj: usize, jj: usize) -> Vec<(f64, f64)> {
    let (a, b) = (p.st[bj], p.st[jj]);
    let mut pts = vec![];
    if p.sh >= 0 {
        if let Some(g) = net.geo(p.sh as usize) {
            let da = g.proj(net.s[a].1, net.s[a].2, 0.0).map(|x| x.0).unwrap_or(0.0);
            let db = g.proj(net.s[b].1, net.s[b].2, da).map(|x| x.0).unwrap_or(da);
            pts.push(g.at(da));
            pts.extend(g.pts.iter().enumerate().filter(|(k, _)| g.cum[*k] > da && g.cum[*k] < db).map(|(_, q)| *q));
            pts.push(g.at(db));
        }
    }
    if pts.len() < 2 {
        pts = p.st[bj..=jj].iter().map(|&s| (net.s[s].1, net.s[s].2)).collect();
    }
    pts
}

/// Chemin piéton par les rues ; en attendant la réponse (ou sans réseau), la ligne droite.
pub fn walk_path(a: (f64, f64), b: (f64, f64)) -> Foot {
    let direct = Foot { pts: vec![a, b], turns: vec![] };
    if dist(a.0, a.1, b.0, b.1) < 25.0 {
        return direct;
    }
    let k = format!("{:.5},{:.5};{:.5},{:.5}", a.1, a.0, b.1, b.0);
    if let Some(v) = WALK.with(|w| w.borrow().get(&k).cloned()) {
        return v.unwrap_or(direct);
    }
    WALK.with(|w| w.borrow_mut().insert(k.clone(), None));
    wasm_bindgen_futures::spawn_local(async move {
        let url = format!("https://routing.openstreetmap.de/routed-foot/route/v1/foot/{k}?overview=full&geometries=geojson&steps=true");
        let Ok(t) = crate::net::fetch_text(&url, false, 8000).await else { return };
        let j: serde_json::Value = serde_json::from_str(&t).unwrap_or_default();
        let pts: Vec<(f64, f64)> = j["routes"][0]["geometry"]["coordinates"]
            .as_array()
            .map(|c| c.iter().filter_map(|p| Some((p.get(1)?.as_f64()?, p.get(0)?.as_f64()?))).collect())
            .unwrap_or_default();
        // on garde le tracé seulement s'il part et arrive bien aux bons endroits
        if pts.len() >= 2 && dist(pts[0].0, pts[0].1, a.0, a.1) < 120.0 && dist(pts[pts.len() - 1].0, pts[pts.len() - 1].1, b.0, b.1) < 120.0 {
            let mut v = vec![a];
            v.extend(pts);
            v.push(b);
            let turns = j["routes"][0]["legs"][0]["steps"].as_array().into_iter().flatten().filter_map(turn).collect();
            WALK.with(|w| w.borrow_mut().insert(k, Some(Foot { pts: v, turns })));
            draw_keep_view();
            crate::nav::refresh_paths();
        }
    });
    direct
}

/// Étape OSRM → virage à annoncer (les « continue tout droit » sont ignorés).
fn turn(s: &serde_json::Value) -> Option<((f64, f64), &'static str, String)> {
    let m = &s["maneuver"];
    if matches!(m["type"].as_str(), Some("depart" | "arrive")) {
        return None;
    }
    let k = match m["modifier"].as_str()? {
        "left" | "sharp left" => "left",
        "right" | "sharp right" => "right",
        "slight left" => "sleft",
        "slight right" => "sright",
        "uturn" => "uturn",
        _ => return None,
    };
    let l = m["location"].as_array()?;
    Some(((l.get(1)?.as_f64()?, l.first()?.as_f64()?), k, s["name"].as_str().unwrap_or("").to_string()))
}

thread_local! {
    static NOFIT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Redessine le trajet sans recadrer la carte (arrivée d'un tracé piéton).
fn draw_keep_view() {
    NOFIT.with(|n| n.set(true));
    draw();
}

// ---------- présentation ----------

fn dur_txt(ms: f64) -> String {
    let m = (ms / 60000.0).round() as i64;
    if m < 60 {
        format!("{m} min")
    } else {
        format!("{} h {:02}", m / 60, m % 60)
    }
}

pub fn publish() {
    let views = app::with(|ap| {
        let net = &ap.net;
        let tt = timetable::get();
        let (spd, _) = prefs();
        ST.with(|s| {
            let s = s.borrow();
            let now = wall();
            let t = match s.when {
                When::Dep(t) => t,
                _ => now,
            };
            let to_label = s.to.as_ref().map(|p| p.label.clone()).unwrap_or_default();
            let js: Vec<ui::JourneyView> = s
                .res
                .iter()
                .enumerate()
                .map(|(i, j)| {
                    let (leave, tight) = leave_of(j, t, spd);
                    let left = ((leave - now) / 60000.0).floor();
                    let mut chips = vec![];
                    let mut steps = vec![];
                    for l in &j.legs {
                        match l {
                            Leg::WalkStart { to, m } => {
                                let mn = (wms(*m, spd) / 60000.0).round().max(1.0);
                                chips.push(ui::Chip::Walk(mn as u32));
                                steps.push(ui::Step { kind: "walk", title: format!("Marche jusqu'à {}", net.s[*to].0), sub: format!("{} min · {} m", mn, (m * 1.3).round()), time: String::new(), bg: String::new(), fg: String::new(), badge: String::new() });
                            }
                            Leg::Walk { to, m, .. } => {
                                let mn = (wms(*m, spd) / 60000.0).round().max(1.0);
                                steps.push(ui::Step { kind: "xfer", title: format!("Correspondance à pied vers {}", net.s[*to].0), sub: format!("{mn} min"), time: String::new(), bg: String::new(), fg: String::new(), badge: String::new() });
                            }
                            Leg::Ride { pi, bj, j: jj, dep, arr, tr } => {
                                if let (Some(tt), true) = (tt.as_ref(), true) {
                                    let p = &tt.pat[*pi];
                                    if let Some(r) = net.r.get(&p.rk) {
                                        chips.push(ui::Chip::Line(r.n.clone(), css(badge_bg(r)), css(txt(r))));
                                        let head = app::clean_head(&if p.h >= 0 { net.hd.get(p.h as usize).cloned().unwrap_or_default() } else { r.l.clone() });
                                        let live = ap.fleet.v.values().any(|o| o.v.tk == tr.tk);
                                        steps.push(ui::Step {
                                            kind: "ride",
                                            title: format!("{} vers {}", net.s[p.st[*bj]].0, head),
                                            sub: format!("Descendre à {} · {} arrêt{}{}", net.s[p.st[*jj]].0, jj - bj, if jj - bj > 1 { "s" } else { "" }, if live { " · en direct" } else { "" }),
                                            time: format!("{} → {}", hm(*dep), hm(*arr)),
                                            badge: r.n.clone(),
                                            bg: css(badge_bg(r)),
                                            fg: css(txt(r)),
                                        });
                                    }
                                }
                            }
                            Leg::WalkEnd { from, ms } => {
                                let mn = (ms / 60000.0).round().max(1.0) as u32;
                                if *from == usize::MAX {
                                    chips.push(ui::Chip::Walk(mn));
                                    steps.push(ui::Step { kind: "walk", title: format!("À pied jusqu'à {to_label}"), sub: format!("{mn} min"), time: String::new(), bg: String::new(), fg: String::new(), badge: String::new() });
                                } else {
                                    chips.push(ui::Chip::Walk(mn));
                                    steps.push(ui::Step { kind: "walk", title: format!("Marche jusqu'à {to_label}"), sub: format!("{mn} min"), time: String::new(), bg: String::new(), fg: String::new(), badge: String::new() });
                                }
                            }
                        }
                    }
                    let mut notes = vec![];
                    if i == 0 {
                        let w = crate::more::wx_note(leave);
                        if !w.is_empty() {
                            notes.push(w);
                        }
                    }
                    if let Some(tt) = tt.as_ref() {
                        for l in &j.legs {
                            if let Leg::Ride { pi, .. } = l {
                                let rk = &tt.pat[*pi].rk;
                                let n = net.r.get(rk).map(|r| r.n.as_str()).unwrap_or("?");
                                if crate::detour::official(rk) {
                                    notes.push(format!("Déviation annoncée sur certaines courses de la ligne {n}"));
                                } else if crate::more::detoured(rk) {
                                    notes.push(format!("Déviation probable sur la ligne {n}"));
                                }
                            }
                        }
                    }
                    ui::JourneyView {
                        leave_frac: if left > 0.0 && left <= 15.0 { left / 15.0 } else { 1.0 },
                        notes,
                        i,
                        walk_only: j.rides == 0,
                        leave: if left <= 0.0 {
                            "Pars maintenant".into()
                        } else if left <= 90.0 {
                            format!("Pars dans {left} min")
                        } else if timetable::midnight(leave) > timetable::midnight(now) {
                            format!("Départ demain à {}", hm(leave))
                        } else {
                            format!("Départ à {}", hm(leave))
                        },
                        leave_hm: hm(leave),
                        arr: hm(j.arr),
                        dur: dur_txt(j.arr - leave),
                        tight,
                        chips,
                        steps,
                        sel: s.sel == Some(i),
                    }
                })
                .collect();
            ui::PlanView { from: s.from.label.clone(), to: to_label, when: s.when, res: js, has_to: s.to.is_some(), computed: s.at > 0.0 }
        })
    });
    if let Some(v) = views {
        ui::set_plan(v);
    }
}


/// État du calcul d'itinéraire (tests).
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn debug_plan() -> String {
    ST.with(|s| {
        let s = s.borrow();
        serde_json::json!({"from": s.from.label, "to": s.to.as_ref().map(|p| p.label.clone()), "res": s.res.len(), "at": s.at, "tt": timetable::get().is_some(),
            "arr": s.res.iter().map(|j| (j.arr, j.rides, j.legs.len())).collect::<Vec<_>>()}).to_string()
    })
}
