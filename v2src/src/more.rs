//! Reprises de l'ancienne version : météo au départ, déviations détectées, « tu es à bord », visite guidée.

use crate::app::{self, hm, sleep, wall, App};
use crate::data::{badge_bg, css, dist, txt, Net};
use crate::map;
use crate::timetable::{self, Leg};
use crate::ui;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

// ---------- météo (point fixe au centre de Rouen : ta position n'est jamais envoyée) ----------

#[derive(Clone, Copy)]
struct Wx {
    t: f64,
    p: f64,
    c: f64,
    w: f64,
}

thread_local! {
    static WX: RefCell<Vec<Wx>> = const { RefCell::new(vec![]) };
}

fn ls() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok().flatten()
}

fn parse_wx(j: &serde_json::Value) -> Vec<Wx> {
    let h = &j["hourly"];
    let num = |k: &str, i: usize| h[k][i].as_f64();
    h["time"]
        .as_array()
        .map(|a| a.as_slice())
        .unwrap_or(&[])
        .iter()
        .enumerate()
        .filter_map(|(i, x)| {
            let t = js_sys::Date::parse(&format!("{}Z", x.as_str()?));
            t.is_finite().then(|| Wx { t, p: num("precipitation", i).unwrap_or(0.0), c: num("temperature_2m", i).unwrap_or(10.0), w: num("wind_speed_10m", i).unwrap_or(0.0) })
        })
        .collect()
}

pub async fn poll_weather() {
    // prévision gardée 30 min sur l'appareil (donnée publique, sans rien de personnel) : pas de requête à chaque ouverture
    if let Some((at, j)) = ls().and_then(|s| s.get_item("rouen-wx").ok().flatten()).and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()).and_then(|v| Some((v["at"].as_f64()?, v["j"].clone()))) {
        let age = wall() - at;
        if (0.0..30.0 * 60_000.0).contains(&age) {
            WX.with(|w| *w.borrow_mut() = parse_wx(&j));
            sleep((30.0 * 60_000.0 - age) as i32).await;
        }
    }
    loop {
        let url = "https://api.open-meteo.com/v1/forecast?latitude=49.44&longitude=1.10&hourly=precipitation,temperature_2m,wind_speed_10m&forecast_days=2&timezone=UTC";
        if let Ok(t) = crate::net::fetch_text(url, false, 15000).await {
            let j: serde_json::Value = serde_json::from_str(&t).unwrap_or_default();
            let v = parse_wx(&j);
            if !v.is_empty() {
                if let Some(s) = ls() {
                    let _ = s.set_item("rouen-wx", &serde_json::json!({"at": wall(), "j": {"hourly": j["hourly"]}}).to_string());
                }
                WX.with(|w| *w.borrow_mut() = v);
                crate::plan::publish();
            }
        }
        sleep(30 * 60_000).await;
    }
}

fn wx_at(t: f64) -> Option<Wx> {
    WX.with(|w| w.borrow().iter().find(|x| t >= x.t && t < x.t + 3_600_000.0).copied())
}

/// Il pleut à cet instant (prévision horaire, point fixe au centre de Rouen).
pub fn raining(t: f64) -> bool {
    wx_at(t).map(|w| w.p >= 0.3).unwrap_or(false)
}

/// Ralentissement de la marche : pluie, vent fort, risque de verglas.
pub fn wx_slow(t: f64) -> f64 {
    wx_at(t).map(|w| (if w.p >= 0.3 { 0.85 } else { 1.0 }) * (if w.w >= 40.0 { 0.9 } else { 1.0 }) * (if w.c <= 1.0 { 0.9 } else { 1.0 })).unwrap_or(1.0)
}

pub fn wx_note(t: f64) -> String {
    let Some(w) = wx_at(t) else { return String::new() };
    let mut out = vec![];
    if w.p >= 0.3 {
        out.push(format!("Pluie prévue ({} mm/h)", format!("{:.1}", w.p).replace('.', ",")));
    }
    if w.w >= 40.0 {
        out.push(format!("vent fort ({} km/h)", w.w.round()));
    }
    if w.c <= 1.0 {
        out.push(format!("{} °C, risque de verglas", w.c.round()));
    }
    if out.is_empty() {
        return String::new();
    }
    let mut s = out.join(" · ");
    if let Some(f) = s.get(0..1) {
        s = f.to_uppercase() + &s[1..];
    }
    if w.p >= 0.3 {
        s.push_str(" : marche comptée un peu plus lente");
    }
    s
}

// ---------- déviations : bus d'une ligne qui passent hors de son tracé ----------

struct Trail {
    rk: String,
    pts: Vec<(f64, f64, f64)>,
    last_ts: f64,
}

thread_local! {
    static DTR: RefCell<HashMap<String, Trail>> = RefCell::new(HashMap::new());
    static DETOURS: RefCell<HashMap<String, Vec<Vec<(f64, f64)>>>> = RefCell::new(HashMap::new());
}

fn off_route(net: &Net, rk: &str, lat: f64, lon: f64) -> bool {
    let Some(r) = net.r.get(rk) else { return false };
    let mut min = f64::INFINITY;
    for &i in &r.s {
        let Some(g) = net.geo(i) else { continue };
        if let (Some(a), Some(b)) = (g.pts.first(), g.pts.last()) {
            // près d'un terminus, les bus manœuvrent : jamais compté
            if dist(a.0, a.1, lat, lon) < 400.0 || dist(b.0, b.1, lat, lon) < 400.0 {
                return false;
            }
        }
        if let Some((_, off)) = g.proj(lat, lon, 0.0) {
            min = min.min(off);
            if min < 150.0 {
                return false;
            }
        }
    }
    min.is_finite() && min >= 180.0
}

/// À chaque nouvelle série de positions.
pub fn track_detours(a: &App) {
    let now = wall();
    let changed = DTR.with(|d| {
        let mut d = d.borrow_mut();
        for o in a.fleet.v.values().filter(|o| !o.v.depot) {
            let v = &o.v;
            let Some(rk) = v.rk.as_ref() else { continue };
            if v.ts <= 0.0 || now - v.ts > 120_000.0 {
                continue;
            }
            if off_route(&a.net, rk, v.lat, v.lon) {
                let t = d.entry(v.id.clone()).or_insert(Trail { rk: rk.clone(), pts: vec![], last_ts: 0.0 });
                if &t.rk != rk {
                    t.rk = rk.clone();
                    t.pts.clear();
                }
                if t.last_ts != v.ts {
                    t.last_ts = v.ts;
                    t.pts.push((v.lat, v.lon, now));
                }
            }
        }
        for t in d.values_mut() {
            t.pts.retain(|p| now - p.2 < 20.0 * 60_000.0);
        }
        d.retain(|_, t| !t.pts.is_empty());
        // une ligne est déviée quand deux bus, ou un bus sur trois positions et 150 m, sortent du tracé
        let mut per: HashMap<String, Vec<Vec<(f64, f64)>>> = HashMap::new();
        let mut seen: HashMap<String, (usize, bool)> = HashMap::new();
        // un bus immobile hors tracé (garé au dépôt en gardant son numéro de ligne) ne prouve rien :
        // seuls comptent les bus qui roulent hors du tracé (150 m parcourus au moins)
        for t in d.values().filter(|t| t.pts.len() >= 2) {
            let (f, l) = (t.pts[0], t.pts[t.pts.len() - 1]);
            if dist(f.0, f.1, l.0, l.1) < 150.0 {
                continue;
            }
            per.entry(t.rk.clone()).or_default().push(t.pts.iter().map(|p| (p.0, p.1)).collect());
            let e = seen.entry(t.rk.clone()).or_insert((0, false));
            e.0 += 1;
            if t.pts.len() >= 3 {
                e.1 = true;
            }
        }
        // une déviation officielle a son propre tracé : pas de traces devinées en double
        per.retain(|rk, _| seen.get(rk).map(|s| s.0 >= 2 || s.1).unwrap_or(false) && !crate::detour::official(rk));
        DETOURS.with(|x| {
            let mut x = x.borrow_mut();
            let ch = x.len() != per.len() || x.iter().any(|(k, v)| per.get(k).map(|p| p.iter().map(|q| q.len()).sum::<usize>() != v.iter().map(|q| q.len()).sum::<usize>()).unwrap_or(true));
            *x = per;
            ch
        })
    });
    if changed {
        draw_detours();
    }
}

pub fn detoured(rk: &str) -> bool {
    crate::detour::official(rk) || DETOURS.with(|d| d.borrow().contains_key(rk))
}

/// Déviation devinée d'après les positions (pas de tracé officiel pour la ligne).
pub fn guessed(rk: &str) -> bool {
    DETOURS.with(|d| d.borrow().contains_key(rk))
}

/// Ce véhicule est-il dévié ? Une déviation officielle ne concerne que les courses listées par le réseau.
pub fn vehicle_detoured(rk: &str, tk: &str) -> bool {
    crate::detour::geo(tk).is_some() || guessed(rk)
}

pub fn redraw_detours() {
    draw_detours();
}

thread_local! {
    /// lignes dont on dessine les déviations : None = toutes (carte), Some(vide) = aucune (plan sans ligne choisie)
    static SHOW: RefCell<Option<Vec<String>>> = const { RefCell::new(None) };
}

/// Une ligne choisie ne montre que ses propres déviations ; le plan du réseau sans ligne choisie n'en montre aucune.
pub fn detours_for(plan: bool, line: Option<&str>) {
    let want = match (plan, line) {
        (_, Some(l)) => Some(vec![l.to_string()]),
        (true, None) => Some(vec![]),
        (false, None) => None,
    };
    if SHOW.with(|s| *s.borrow() != want) {
        SHOW.with(|s| *s.borrow_mut() = want);
        draw_detours();
    }
}

/// Traces des bus déviés : pointillés orange par-dessus le réseau.
fn draw_detours() {
    let show = SHOW.with(|s| s.borrow().clone());
    let keep = |rk: &str| show.as_ref().map(|v| v.iter().any(|x| x == rk)).unwrap_or(true);
    let mut trails: Vec<Vec<(f64, f64)>> = DETOURS.with(|d| d.borrow().iter().filter(|(k, _)| keep(k)).flat_map(|(_, v)| v.iter().cloned()).collect());
    trails.extend(crate::detour::portions_of(&keep));
    map::run(move |e| {
        let (mut v, mut c, mut idx) = (vec![], vec![], vec![]);
        let col = [0xe8, 0x7a, 0x00, 255];
        for t in &trails {
            let rp: Vec<(f32, f32)> = t.iter().map(|p| map::to_ref(p.0, p.1)).collect();
            for w in rp.windows(2) {
                let (dx, dy) = (w[1].0 - w[0].0, w[1].1 - w[0].1);
                let l = (dx * dx + dy * dy).sqrt();
                let n = (l / 9.0).floor().max(1.0) as usize;
                for k in (0..n).step_by(2) {
                    let (t0, t1) = (k as f32 / n as f32, ((k + 1) as f32 / n as f32).min(1.0));
                    crate::ribbons::push_seg(&mut v, &mut c, &mut idx, (w[0].0 + dx * t0, w[0].1 + dy * t0), (w[0].0 + dx * t1, w[0].1 + dy * t1), col);
                }
            }
        }
        let halo = if e.theme.dark { [0.06, 0.07, 0.08, 1.0] } else { [1.0, 1.0, 1.0, 1.0] };
        e.set_overlay(2, &v, &c, &idx, 2.6, Some(halo));
    });
}

// ---------- « tu es à bord » : ta position confondue avec un véhicule en mouvement ----------

#[derive(Default)]
struct Ob {
    veh: Option<String>,
    cand: Option<String>,
    hits: u32,
    from: (f64, f64),
    last: Option<((f64, f64), f64)>,
    far_since: f64,
    alerted: HashSet<String>,
}

thread_local! {
    static OB: RefCell<Ob> = RefCell::new(Ob::default());
}

pub fn on_board() -> Option<String> {
    OB.with(|o| o.borrow().veh.clone())
}

pub fn leave_board() {
    OB.with(|o| {
        let mut o = o.borrow_mut();
        o.veh = None;
        o.far_since = 0.0;
    });
    app::with(app::refresh_sheet);
}

/// Appelé à chaque position GPS (hors de tout emprunt de l'appli).
pub fn board_check(lat: f64, lon: f64, acc: f64, speed: Option<f64>) {
    let boarded = OB.with(|o| o.borrow().veh.is_some());
    // un GPS imprécis peut décrocher (marge élargie), jamais accrocher
    if acc > if boarded { 300.0 } else { 80.0 } {
        return;
    }
    let now = wall();
    let Some((best, bd, stop_d, cur)) = app::with(|a| {
        let mut best: Option<(String, f64)> = None;
        for o in a.fleet.v.values() {
            if o.v.ts > 0.0 && now - o.v.ts > 300_000.0 {
                continue;
            }
            let d = dist(lat, lon, o.disp.0, o.disp.1);
            if best.as_ref().map_or(true, |b| d < b.1) {
                best = Some((o.v.id.clone(), d));
            }
        }
        let sd = a.net.s.iter().map(|s| dist(lat, lon, s.1, s.2)).fold(f64::INFINITY, f64::min);
        let cur = OB.with(|o| o.borrow().veh.clone()).and_then(|id| a.fleet.v.get(&id).map(|o| dist(lat, lon, o.disp.0, o.disp.1)));
        let (id, d) = best.unwrap_or_default();
        (id, d, sd, cur)
    }) else {
        return;
    };
    let mut msg: Option<String> = None;
    let mut refresh = false;
    OB.with(|o| {
        let mut o = o.borrow_mut();
        let sp = speed.filter(|s| s.is_finite()).unwrap_or_else(|| o.last.map(|(p, t)| dist(p.0, p.1, lat, lon) / ((now - t) / 1000.0).max(1.0)).unwrap_or(0.0));
        o.last = Some(((lat, lon), now));
        if o.veh.is_some() {
            // décrochage : nettement loin du véhicule pendant 45 s (2 min s'il a disparu du flux)
            let far = (2.0 * acc + 60.0).max(150.0);
            let d = cur.unwrap_or(f64::INFINITY);
            if d > far {
                if o.far_since == 0.0 {
                    o.far_since = now;
                }
                if now - o.far_since >= if cur.is_some() { 45_000.0 } else { 120_000.0 } {
                    o.veh = None;
                    o.far_since = 0.0;
                    refresh = true;
                }
            } else {
                o.far_since = 0.0;
            }
            return;
        }
        // à un arrêt, un bus est forcément tout près : on attend d'être reparti avec lui
        if stop_d < (acc + 30.0).max(70.0) {
            o.cand = None;
            o.hits = 0;
            return;
        }
        if !best.is_empty() && bd <= (acc + 25.0).max(45.0) && sp > 2.5 {
            if o.cand.as_deref() == Some(best.as_str()) {
                o.hits += 1;
            } else {
                o.cand = Some(best.clone());
                o.hits = 1;
                o.from = (lat, lon);
            }
            if o.hits >= 2 && dist(o.from.0, o.from.1, lat, lon) >= 100.0 {
                o.veh = Some(best.clone());
                o.hits = 0;
                o.far_since = 0.0;
                refresh = true;
                msg = Some(best.clone());
            }
        } else {
            o.cand = None;
            o.hits = 0;
        }
    });
    if let Some(id) = msg {
        let n = app::with(|a| a.fleet.v.get(&id).map(|o| (o.v.rk.as_ref().and_then(|k| a.net.r.get(k)).map(|r| r.n.clone()).unwrap_or_else(|| "véhicule".into()), o.v.num.clone()))).flatten();
        if let Some((l, num)) = n {
            ui::toast_with(&format!("Tu es à bord du {l} n° {num}"), crate::moments::Mk::Bus);
        }
    }
    if refresh {
        app::with(app::refresh_sheet);
        map::run(|e| e.dirty = true);
    }
}

/// Carte « À bord » de l'accueil, avec l'arrêt où descendre si un trajet est en cours.
pub fn board_view(a: &App) -> Option<ui::BoardView> {
    let id = on_board()?;
    let o = a.fleet.v.get(&id)?;
    let now = wall();
    let r = o.v.rk.as_ref().and_then(|k| a.net.r.get(k));
    let next = a.rt.trips.get(&o.v.tk).and_then(|t| t.s.iter().find(|x| x.a > now - 20_000.0).map(|x| (a.net.s[x.i].0.clone(), x.a)));
    // trajet en cours : trajet choisi dans l'itinéraire
    let alight = crate::plan::ST.with(|s| {
        let s = s.borrow();
        let j = s.res.get(s.sel?)?;
        if j.arr < now - 5.0 * 60_000.0 {
            return None;
        }
        let tt = timetable::get()?;
        j.legs.iter().find_map(|l| match l {
            Leg::Ride { pi, j: jj, arr, .. } if Some(&tt.pat[*pi].rk) == o.v.rk.as_ref() => Some((a.net.s[tt.pat[*pi].st[*jj]].0.clone(), *arr)),
            _ => None,
        })
    });
    let alight_now = matches!((&alight, &next), (Some(al), Some(nx)) if al.0 == nx.0);
    if alight_now {
        let k = format!("{}|{}", o.v.tk, alight.as_ref().map(|x| x.0.clone()).unwrap_or_default());
        let first = OB.with(|ob| ob.borrow_mut().alerted.insert(k));
        if first {
            let name = alight.as_ref().map(|x| x.0.clone()).unwrap_or_default();
            wasm_bindgen_futures::spawn_local(async move { crate::extras::notify("Descends au prochain arrêt", &name) });
        }
    }
    Some(ui::BoardView {
        id: id.clone(),
        badge: r.map(|r| r.n.clone()).unwrap_or_else(|| "?".into()),
        bg: r.map(|r| css(badge_bg(r))).unwrap_or_default(),
        fg: r.map(|r| css(txt(r))).unwrap_or_default(),
        title: format!("À bord · n° {}{}", o.v.num, if o.v.head.is_empty() { String::new() } else { format!(" vers {}", app::clean_head(&o.v.head)) }),
        next: next.map(|n| format!("Prochain arrêt : {} · {}", n.0, hm(n.1))).unwrap_or_else(|| "Prochain arrêt inconnu".into()),
        alight: alight.map(|x| format!("{}{} · {}", if alight_now { "Descends au prochain arrêt : " } else { "Descends à " }, x.0, hm(x.1))).unwrap_or_default(),
        alight_now,
    })
}

// ---------- visite guidée ----------

pub struct TourStep {
    pub sel: &'static str,
    pub title: &'static str,
    pub text: &'static str,
    pub open: bool,
}

pub const TOUR: [TourStep; 7] = [
    TourStep { sel: "", title: "Bienvenue", text: "Bus, TEOR et métro de Rouen en direct : les véhicules avancent sur la carte au fil des positions publiées par le réseau. Sept étapes, une minute.", open: false },
    TourStep { sel: "", title: "Les véhicules", text: "Chaque silhouette est un bus, un TEOR ou une rame de métro avec sa ligne. Touche-la pour voir ses prochains arrêts. Un toucher dans le vide de la carte revient en arrière.", open: false },
    TourStep { sel: ".search", title: "Rechercher", text: "Une ligne (T2, F1, 11…) ou un arrêt pour ses prochains passages. Les accents sont facultatifs.", open: false },
    TourStep { sel: ".tabbar", title: "Se déplacer", text: "Itinéraire porte à porte avec les horaires en direct, tes trajets habituels avec une alerte au moment de partir, et les billets.", open: false },
    TourStep { sel: ".live", title: "En direct", text: "Le point vert indique que les données arrivent, avec l'âge de la dernière mise à jour.", open: false },
    TourStep { sel: ".fab button", title: "Ta position", text: "Sert aux arrêts proches, au temps de marche et à savoir quand tu es dans un bus. Elle n'est demandée qu'avec ton accord et reste sur ton téléphone.", open: false },
    TourStep { sel: ".tabbar button:last-child", title: "Réglages", text: "Thème, vitesse de marche, lignes affichées sur la carte, vélos Lovélo. Tu peux y revoir cette visite.", open: false },
];

pub fn tour_seen() -> bool {
    web_sys::window().and_then(|w| w.local_storage().ok().flatten()).and_then(|s| s.get_item("rouen-tour").ok().flatten()).is_some()
}

pub fn tour_done() {
    if let Some(s) = web_sys::window().and_then(|w| w.local_storage().ok().flatten()) {
        let _ = s.set_item("rouen-tour", "1");
    }
    ui::set_tour(None);
}

pub fn tour_go(i: usize) {
    if i >= TOUR.len() {
        tour_done();
        return;
    }
    if TOUR[i].open {
        ui::open_tab(ui::current_tab());
    }
    ui::set_tour(None);
    // laisse le panneau finir de s'ouvrir avant de mesurer la cible
    wasm_bindgen_futures::spawn_local(async move {
        sleep(if TOUR[i].open { 320 } else { 30 }).await;
        ui::set_tour(Some(i));
    });
}

/// Tests : simule la détection « à bord » d'un véhicule.
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn debug_board(id: String) {
    OB.with(|o| o.borrow_mut().veh = (!id.is_empty()).then_some(id));
    app::with(app::refresh_sheet);
}

/// Diagnostic : traces des bus jugés hors tracé, par ligne.
pub fn guessed_dump() -> String {
    let k = DETOURS.with(|d| d.borrow().keys().cloned().collect::<Vec<_>>().join(","));
    k + "\n" + &DTR.with(|d| {
        d.borrow().iter().map(|(id, t)| format!("{id} {} n={} {:?}", t.rk, t.pts.len(), t.pts.iter().map(|p| ((p.0 * 1e4).round() / 1e4, (p.1 * 1e4).round() / 1e4)).collect::<Vec<_>>())).collect::<Vec<_>>().join("\n")
    })
}
