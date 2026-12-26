//! État de l'appli : données du réseau, véhicules, sélection, position ; dessine ses calques sur la carte.

use crate::camera::{merc, meters_per_unit};
use crate::data::{self, badge_bg, css, dist, group, hex, kind, short_name, txt, Group, Kind, Net};
use crate::live::{self, Fleet};
use crate::map::{self, to_ref, Engine, SPR_STRIDE};
use crate::ribbons;
use crate::rt::Rt;
use crate::ui::{self, LineRow, StopView, VehView, View};
use std::cell::RefCell;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;

pub const BASE: &str = "https://gtfs.bus-tracker.fr/gtfs-rt/tcar/";

#[derive(Clone, Copy)]
pub struct Me {
    pub lat: f64,
    pub lon: f64,
    pub acc: f64,
    pub hd: Option<f64>,
    pub ts: f64,
    /// vitesse (m/s) vers l'est et le nord, d'après le GPS ou les deux derniers relevés
    pub v: (f64, f64),
}

/// Position affichée : glisse en continu entre les relevés GPS au lieu de sauter.
#[derive(Clone, Copy, Default)]
pub struct MeDisp {
    pub lat: f64,
    pub lon: f64,
    pub ok: bool,
}

pub struct App {
    pub net: Net,
    pub fleet: Fleet,
    pub merge: crate::live::Merge,
    pub rt: Rt,
    /// sens choisi à chaque arrêt (par nom d'arrêt)
    pub dir_sel: std::collections::HashMap<String, String>,
    pub favs: Vec<String>,
    pub fav_lines: Vec<String>,
    pub sel_line: Option<String>,
    pub line_dir: usize,
    pub sel_veh: Option<String>,
    pub sel_stop: Option<usize>,
    pub follow: bool,
    /// suivi de ta position (guidage)
    pub follow_me: bool,
    pub me_disp: MeDisp,
    pub me_pause: f64,
    pub sel_bike: Option<String>,
    pub me: Option<Me>,
    pub pos_ts: f64,
    pub bt_ts: f64,
    pub pos_ok: f64,
    pub fails: u32,
    rib_key: String,
    rib_hw: f32,
    /// arrêt d'où l'on a ouvert le véhicule suivi
    back_stop: Option<usize>,
    /// plan du réseau (toutes les lignes, toucher une ligne la met en avant)
    pub plan: bool,
    /// ligne mise en avant au calcul précédent et instant du changement (animations)
    focus_prev: Option<String>,
    focus_t: f64,
    last_t: f64,
    last_status: f64,
    stop_boxes: Vec<[f64; 4]>,
}

thread_local! {
    pub static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

pub fn with<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut b| b.as_mut().map(f)))
}

pub fn wall() -> f64 {
    js_sys::Date::now()
}

fn reduce_motion() -> bool {
    web_sys::window().and_then(|w| w.match_media("(prefers-reduced-motion: reduce)").ok().flatten()).map(|m| m.matches()).unwrap_or(false)
}

pub fn dark() -> bool {
    web_sys::window().and_then(|w| w.match_media("(prefers-color-scheme: dark)").ok().flatten()).map(|m| m.matches()).unwrap_or(false)
}

pub async fn sleep(ms: i32) {
    let p = js_sys::Promise::new(&mut |res, _| {
        if let Some(w) = web_sys::window() {
            let _ = w.set_timeout_with_callback_and_timeout_and_arguments_0(&res, ms);
        }
    });
    let _ = wasm_bindgen_futures::JsFuture::from(p).await;
}

fn hidden() -> bool {
    web_sys::window().and_then(|w| w.document()).map(|d| d.hidden()).unwrap_or(false)
}

/// Charge les données du réseau puis démarre les flux et les calques.
pub async fn boot() {
    let txt = match crate::net::fetch_text("data/d.json", false, 30000).await {
        Ok(t) => t,
        Err(e) => {
            ui::set_status("Données du réseau indisponibles", "err");
            web_sys::console::error_1(&e.into());
            return;
        }
    };
    let net = match Net::parse(&txt) {
        Ok(n) => n,
        Err(e) => {
            ui::set_status("Données du réseau illisibles", "err");
            web_sys::console::error_1(&e.into());
            return;
        }
    };
    ui::set_lines(line_rows(&net));
    APP.with(|a| {
        *a.borrow_mut() = Some(App {
            favs: load_list("rouen-favs").into_iter().filter(|n| net.by_name.contains_key(n)).take(8).collect(),
            fav_lines: load_list("rouen-flines").into_iter().filter(|k| net.r.contains_key(k)).take(12).collect(),
            net,
            fleet: Fleet::default(),
            merge: Default::default(),
            rt: Rt::default(),
            dir_sel: Default::default(),
            sel_line: None,
            line_dir: 0,
            sel_veh: None,
            sel_stop: None,
            follow: false,
            follow_me: false,
            me_disp: MeDisp::default(),
            me_pause: 0.0,
            sel_bike: None,
            me: None,
            pos_ts: 0.0,
            bt_ts: 0.0,
            pos_ok: 0.0,
            fails: 0,
            rib_key: String::new(),
            rib_hw: 0.0,
            back_stop: None,
            plan: false,
            focus_prev: None,
            focus_t: 0.0,
            last_t: 0.0,
            last_status: 0.0,
            stop_boxes: vec![],
        })
    });
    map::run(move |e| {
        e.on_frame = Some(Box::new(frame));
        e.on_tap = Some(Box::new(tap));
        e.dirty = true;
    });
    wasm_bindgen_futures::spawn_local(async {
        if let Ok(t) = crate::net::fetch_text("data/tt.json", false, 30000).await {
            let tt = with(|a| crate::timetable::Tt::parse(&t, &a.net)).and_then(|r| r.ok());
            if let Some(tt) = tt {
                crate::timetable::TT.with(|x| *x.borrow_mut() = Some(std::rc::Rc::new(tt)));
                with(refresh_sheet);
            }
        }
    });
    wasm_bindgen_futures::spawn_local(async {
        if let Ok(t) = crate::net::fetch_text("data/allure.json", false, 30000).await {
            crate::trajet::parse(&t);
        }
        if let Ok(t) = crate::net::fetch_text("data/plan.json", false, 30000).await {
            crate::schema::parse(&t);
        }
    });
    wasm_bindgen_futures::spawn_local(poll_positions());
    wasm_bindgen_futures::spawn_local(poll_trips());
    wasm_bindgen_futures::spawn_local(poll_alerts());
    wasm_bindgen_futures::spawn_local(async {
        crate::store::load().await;
        crate::ui::refresh_personal();
        map::run(|e| e.dirty = true);
        shortcut();
    });
    wasm_bindgen_futures::spawn_local(crate::extras::poll_free());
    wasm_bindgen_futures::spawn_local(crate::more::poll_weather());
    wasm_bindgen_futures::spawn_local(crate::detour::poll());
    // après la première apparition de l'accueil, ses animations d'entrée ne rejouent plus à chaque rafraîchissement
    wasm_bindgen_futures::spawn_local(async {
        sleep(2500).await;
        if let Some(h) = web_sys::window().and_then(|w| w.document()).and_then(|d| d.document_element()) {
            let _ = h.class_list().add_1("home-seen");
        }
    });
    wasm_bindgen_futures::spawn_local(poll_cityway());
    wasm_bindgen_futures::spawn_local(crate::traffic::poll());
    crate::learn::load();
    wasm_bindgen_futures::spawn_local(crate::learn::load_protected());
    wasm_bindgen_futures::spawn_local(async {
        loop {
            sleep(60_000).await;
            crate::learn::save();
        }
    });
    if !crate::more::tour_seen() {
        wasm_bindgen_futures::spawn_local(async {
            sleep(2500).await;
            if !crate::more::tour_seen() && ui::tour_idle() {
                crate::more::tour_go(0);
            }
        });
    }
    wasm_bindgen_futures::spawn_local(crate::extras::poll_bikes());
    wasm_bindgen_futures::spawn_local(crate::extras::check_trips_loop());
    with(refresh_sheet);
    // position déjà autorisée : la carte s'ouvre sur toi et te suit jusqu'au premier geste
    if web_sys::window().and_then(|w| w.local_storage().ok().flatten()).and_then(|s| s.get_item("rouen-geo").ok().flatten()).as_deref() == Some("precise") {
        locate(true);
    }
}

pub fn line_rows(net: &Net) -> Vec<LineRow> {
    let mut v: Vec<LineRow> = net
        .r
        .iter()
        .filter(|(_, r)| group(r) != Group::School)
        .map(|(k, r)| LineRow { key: k.clone(), name: r.n.clone(), label: r.l.replace(" <> ", " ↔ "), bg: css(badge_bg(r)), fg: css(txt(r)), group: group(r) })
        .collect();
    v.sort_by(|a, b| a.group.cmp(&b.group).then_with(|| natural(&a.name).cmp(&natural(&b.name))));
    v
}

fn natural(s: &str) -> (String, u32, String) {
    let p: String = s.chars().take_while(|c| !c.is_ascii_digit()).collect();
    let rest = &s[p.len()..];
    let n: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    (p, n.parse().unwrap_or(0), rest[n.len()..].to_string())
}

async fn poll_positions() {
    loop {
        let mut d = 1500;
        if !hidden() {
            match crate::net::fetch_text(&format!("{BASE}vehicle-positions.json"), true, 12000).await {
                Ok(t) => {
                    let j: serde_json::Value = serde_json::from_str(&t).unwrap_or_default();
                    with(|a| {
                        let (ts, list) = live::parse(&j, &a.net);
                        if ts != a.bt_ts {
                            a.bt_ts = ts;
                            a.pos_ts = a.pos_ts.max(ts);
                            let list = a.merge.set(0, list);
                            a.fleet.ingest(list, &a.net, wall());
                            ui::live_pulse();
                            crate::more::track_detours(a);
                            refresh_sheet(a);
                        }
                        a.pos_ok = wall();
                        a.fails = 0;
                        let w = a.bt_ts + 10000.0 - wall() - 1200.0;
                        d = if w > 1500.0 { w.min(10000.0) as i32 } else { 1500 };
                    });
                    map::run(move |e| e.dirty = true);
                }
                Err(_) => {
                    with(|a| {
                        a.fails += 1;
                        d = (1500.0 * 2f64.powi(a.fails as i32)).min(30000.0) as i32;
                    });
                }
            }
            status();
        }
        sleep(d).await;
    }
}

/// Flux officiel (fusionné avec bus-tracker) : lu au plus 3 s après chaque régénération.
async fn poll_cityway() {
    let mut fails = 0;
    let mut last = 0.0;
    loop {
        let mut d = 5000;
        if !hidden() {
            let r = async {
                let r = crate::net::fetch(crate::cityway::URL, true, 12000).await?;
                let b = wasm_bindgen_futures::JsFuture::from(r.array_buffer().map_err(|_| "corps")?).await.map_err(|_| "corps")?;
                Ok::<_, String>(js_sys::Uint8Array::new(&b).to_vec())
            }
            .await;
            match r {
                Ok(b) => {
                    fails = 0;
                    let j = crate::cityway::decode(&b);
                    with(|a| {
                        let (ts, list) = live::parse(&j, &a.net);
                        if ts != last && !list.is_empty() {
                            last = ts;
                            a.pos_ts = a.pos_ts.max(ts);
                            let list = a.merge.set(1, list);
                            a.fleet.ingest(list, &a.net, wall());
                            refresh_sheet(a);
                        }
                        a.pos_ok = wall();
                    });
                    // régénéré toutes les 25 à 35 s, sans rythme fixe : on revient 24 s après, puis toutes les 3 s
                    let w = last + 24_000.0 - wall();
                    d = if w > 3000.0 { w.min(30_000.0) as i32 } else { 3000 };
                    map::run(move |e| e.dirty = true);
                }
                Err(_) => {
                    fails += 1;
                    d = (15_000.0 * 2f64.powi(fails.min(3))) as i32;
                }
            }
        }
        sleep(d).await;
    }
}

async fn poll_trips() {
    let mut fails = 0;
    loop {
        let mut d = 2000;
        if !hidden() {
            match crate::net::fetch_text(&format!("{BASE}trip-updates.json"), true, 15000).await {
                Ok(t) => {
                    let j: serde_json::Value = serde_json::from_str(&t).unwrap_or_default();
                    let ts = j["header"]["timestamp"].as_f64().or_else(|| j["header"]["timestamp"].as_str().and_then(|x| x.parse().ok())).unwrap_or(0.0) * 1000.0;
                    with(|a| {
                        if ts != a.rt.ts {
                            a.rt.ts = ts;
                            a.rt.ingest_tu(&j, &a.net, wall());
                            refresh_sheet(a);
                        }
                        a.rt.ok = wall();
                        let w = a.rt.ts + 20000.0 - wall() - 1200.0;
                        d = if w > 1500.0 { w.min(20000.0) as i32 } else { 1500 };
                    });
                    fails = 0;
                }
                Err(_) => {
                    fails += 1;
                    d = (3000.0 * 2f64.powi(fails)).min(120000.0) as i32;
                }
            }
        }
        sleep(d).await;
    }
}

async fn poll_alerts() {
    loop {
        if let Ok(t) = crate::net::fetch_text(&format!("{BASE}service-alerts.json"), true, 15000).await {
            let j: serde_json::Value = serde_json::from_str(&t).unwrap_or_default();
            with(|a| {
                a.rt.ingest_alerts(&j, &a.net);
                refresh_sheet(a);
            });
        }
        sleep(120_000).await;
    }
}

pub fn load_list(k: &str) -> Vec<String> {
    web_sys::window()
        .and_then(|w| w.local_storage().ok().flatten())
        .and_then(|s| s.get_item(k).ok().flatten())
        .and_then(|t| serde_json::from_str::<Vec<String>>(&t).ok())
        .unwrap_or_default()
}

pub fn save_list(k: &str, v: &[String]) {
    if let Some(s) = web_sys::window().and_then(|w| w.local_storage().ok().flatten()) {
        let _ = s.set_item(k, &serde_json::to_string(v).unwrap_or_default());
    }
}

fn status() {
    let online = web_sys::window().map(|w| w.navigator().on_line()).unwrap_or(true);
    with(|a| {
        if !online {
            ui::set_status("Hors ligne", "err");
        } else if a.pos_ok > 0.0 && a.fails == 0 {
            let age = ((wall() - if a.pos_ts > 0.0 { a.pos_ts } else { a.pos_ok }) / 1000.0).max(0.0).round();
            if age > 90.0 {
                let t = if age < 3600.0 { format!("{} min", (age / 60.0).round()) } else { format!("{} h", (age / 3600.0).round()) };
                ui::set_status(&format!("Données d'il y a {t}"), "warn");
            } else {
                // calme : « En direct » tant que tout va bien, l'âge seulement quand il commence à compter
                if age <= 40.0 {
                    ui::set_status("En direct", "ok");
                } else {
                    ui::set_status(&format!("Il y a {age} s"), "ok");
                }
            }
        } else if a.pos_ok > 0.0 {
            ui::set_status("Reconnexion…", "err");
        } else if a.fails > 0 {
            ui::set_status("Hors ligne", "err");
        }
    });
}

// ---------- calques dessinés à chaque image ----------

fn frame(e: &mut Engine, t: f64) -> bool {
    let mut busy = false;
    let theme_dark = e.theme.dark;
    let st = with(|a| {
        let dt = if a.last_t > 0.0 { (t - a.last_t).min(200.0) } else { 16.0 };
        a.last_t = t;
        let moved = a.fleet.step(&a.net, &a.rt, wall(), dt, reduce_motion());
        // réseau : reconstruit quand le zoom ou la sélection change, une fois le geste fini
        let z = (e.cam.zoom * 2.0).round() / 2.0;
        let c = crate::extras::cfg();
        let key = format!("{z}|{:?}|{}|{}|{:?}|{}|{}", a.sel_line, theme_dark, c.only_fav, c.hide, a.fav_lines.len(), a.plan);
        if a.sel_line != a.focus_prev {
            a.focus_prev = a.sel_line.clone();
            a.focus_t = wall();
        }
        // la ligne mise en avant change dès le toucher (sans attendre la fin du cadrage) ; le zoom, une fois le geste fini
        let focus_changed = !a.rib_key.is_empty() && a.rib_key.split('|').nth(1) != key.split('|').nth(1);
        if key != a.rib_key && (!e.animating() || focus_changed) {
            a.rib_key = key;
            let stl = ribbons::Style { dim: a.sel_stop.is_some() && !a.plan, focus: a.sel_line.clone(), plan: a.plan };
            let (v, c, i, hw) = ribbons::build(&a.net, z, &|k| a.sel_line.as_deref() == Some(k) || crate::extras::line_shown(k, &a.fav_lines), &stl);
            let land = e.theme.land;
            a.rib_hw = hw;
            e.set_overlay_fade(0, &v, &c, &i, hw, Some([land[0] as f32 / 255.0, land[1] as f32 / 255.0, land[2] as f32 / 255.0, 1.0]), !reduce_motion());
        }
        // la ligne mise en avant s'épaissit en douceur (x1,6 en 320 ms)
        let kf = if reduce_motion() { 1.0 } else { ((wall() - a.focus_t) / 320.0).clamp(0.0, 1.0) };
        let ease = 1.0 - (1.0 - kf).powi(3);
        let grow = if a.sel_line.is_some() { 1.0 + 0.6 * ease } else { 1.0 };
        e.set_hw2(0, a.rib_hw * grow as f32);
        // traces de déviation : seulement celles de la ligne choisie ; aucune sur le plan sans ligne choisie
        crate::more::detours_for(a.plan, a.sel_line.as_deref());
        if kf < 1.0 || wall() - a.focus_t < 900.0 {
            e.dirty = true;
        }
        // suivi du véhicule choisi
        if a.follow {
            if let Some(o) = a.sel_veh.as_ref().and_then(|id| a.fleet.v.get(id)) {
                let (x, y) = merc(o.disp.0, o.disp.1);
                let target_y = e.cam.h / 2.0 - (e.pad_bottom - e.pad_top) / 2.0;
                if let Some((sx, sy)) = e.cam.project(x, y, 0.0) {
                    if (sx - e.cam.w / 2.0).abs() + (sy - target_y).abs() > 1.0 && !e.animating() {
                        e.cam.pin(x, y, e.cam.w / 2.0, target_y);
                        e.dirty = true;
                    }
                }
            }
        }
        // ta position glisse : extrapolée d'après ta vitesse (1,5 s au plus), puis lissée
        if let Some(m) = a.me {
            let el = ((wall() - m.ts) / 1000.0).clamp(0.0, 1.5);
            let (tl, tn) = (m.lat + m.v.1 * el / crate::data::KY, m.lon + m.v.0 * el / crate::data::KX);
            let d = &mut a.me_disp;
            if !d.ok || dist(d.lat, d.lon, tl, tn) > 250.0 || reduce_motion() {
                *d = MeDisp { lat: tl, lon: tn, ok: true };
            } else {
                let k = 1.0 - (-dt / 220.0).exp();
                d.lat += (tl - d.lat) * k;
                d.lon += (tn - d.lon) * k;
            }
            if dist(d.lat, d.lon, tl, tn) > 0.3 || (m.v.0 != 0.0 || m.v.1 != 0.0) && el < 1.5 {
                busy = true;
            }
        }
        // un geste sur la carte arrête le suivi (en guidage, il reprend tout seul)
        if e.touched && !crate::nav::on() {
            e.touched = false;
            if a.follow_me {
                a.follow_me = false;
                ui::set_following(false);
            }
        }
        // guidage : caméra, relief et tracé
        if crate::nav::on() {
            if crate::nav::frame(a, e, t, dt) {
                e.dirty = true;
            }
        } else if a.follow_me && !e.animating() && t > a.me_pause {
            if a.me.is_some() && a.me_disp.ok {
                let (x, y) = merc(a.me_disp.lat, a.me_disp.lon);
                let target_y = e.pad_top + (e.cam.h - e.pad_top - e.pad_bottom) / 2.0;
                if let Some((sx, sy)) = e.cam.project(x, y, 0.0) {
                    if (sx - e.cam.w / 2.0).abs() + (sy - target_y).abs() > 1.0 {
                        e.cam.pin(x, y, e.cam.w / 2.0, target_y);
                        e.dirty = true;
                    }
                }
            }
        }
        ui::set_rotated(e.cam.bearing.abs() > 2.0 && (360.0 - e.cam.bearing).abs() > 2.0 || e.cam.pitch > 2.0);
        if wall() - a.last_status > 1000.0 {
            a.last_status = wall();
            busy = true;
        }
        build_sprites(a, e);
        moved
    });
    if busy {
        status();
        with(refresh_sheet_light);
    }
    crate::nav::after_frame(t);
    st.unwrap_or(false)
}

fn premul(c: [u8; 3], a: f32) -> [f32; 4] {
    [c[0] as f32 / 255.0 * a, c[1] as f32 / 255.0 * a, c[2] as f32 / 255.0 * a, a]
}

fn push(v: &mut Vec<f32>, c: (f32, f32), s: (f32, f32), rot: f32, uv: [f32; 4], col: [f32; 4], mode: f32) {
    v.extend_from_slice(&[c.0, c.1, s.0, s.1, rot, uv[0], uv[1], uv[2], uv[3], col[0], col[1], col[2], col[3], mode]);
    debug_assert!(v.len() % SPR_STRIDE == 0);
}

fn build_sprites(a: &mut App, e: &mut Engine) {
    let mut ground = std::mem::take(&mut e.ground);
    let mut screen = std::mem::take(&mut e.screen);
    ground.clear();
    screen.clear();
    let z = e.cam.zoom;
    let (w, h) = (e.cam.w, e.cam.h);
    let inview = |p: (f64, f64), m: f64| p.0 > -m && p.1 > -m && p.0 < w + m && p.1 < h + m;
    let dark = e.theme.dark;
    let ring = if dark { "#0f1114" } else { "#ffffff" };
    let world = e.cam.world();
    // arrêts (au-dessous des véhicules)
    a.stop_boxes.clear();
    let plan_all = a.plan && a.sel_line.is_none();
    let guide = crate::nav::marks(a);
    let show_stops = guide.is_none() && (z >= 14.2 || a.sel_line.is_some() && z >= 12.5 || plan_all && z >= 12.8);
    // apparition des arrêts de la ligne mise en avant : en cascade le long du trajet
    let since = if reduce_motion() { 1e9 } else { wall() - a.focus_t };
    let order: std::collections::HashMap<usize, usize> = a.sel_line.as_ref().and_then(|k| a.net.r.get(k)).map(|r| r.st.iter().enumerate().map(|(n, &i)| (i, n)).collect()).unwrap_or_default();
    let nst = order.len().max(1) as f64;
    if show_stops {
        let line_stops: Option<std::collections::HashSet<usize>> = a.sel_line.as_ref().and_then(|k| a.net.r.get(k)).map(|r| r.st.iter().copied().collect());
        let rcol = a.sel_line.as_ref().and_then(|k| a.net.r.get(k)).map(|r| hex(&r.c)).unwrap_or(if dark { [0x8a, 0x94, 0xa3] } else { [0x6b, 0x75, 0x82] });
        let size = if plan_all && z < 14.2 { (3.5 + (z - 12.8).clamp(0.0, 1.4) * 1.8) as f32 } else { (7.0 + (z - 14.0).clamp(0.0, 3.0) * 1.6) as f32 };
        let mut named: Vec<(f64, f64, usize)> = vec![];
        let mut seen_names = std::collections::HashSet::new();
        for (i, s) in a.net.s.iter().enumerate() {
            if let Some(ls) = &line_stops {
                if !ls.contains(&i) {
                    continue;
                }
            }
            let Some(p) = e.px(s.1, s.2) else { continue };
            if !inview(p, 20.0) || p.1 > h - e.pad_bottom + 10.0 {
                continue;
            }
            let sel = a.sel_stop.map(|k| a.net.s[k].0 == s.0).unwrap_or(false);
            let mut sz = if sel { size * 1.6 } else { size };
            if line_stops.is_some() {
                // plus gros que le tracé épaissi de la ligne mise en avant
                sz = sz.max((crate::ribbons::lw(z) * if a.plan { 2.3 } else { 1.7 }) as f32);
                // 0 → 1 avec un léger rebond, décalé de 600 ms au plus entre le premier et le dernier arrêt
                let delay = order.get(&i).map(|&n| n as f64 / nst * 600.0).unwrap_or(0.0);
                let k = ((since - 120.0 - delay) / 260.0).clamp(0.0, 1.0);
                if k <= 0.0 {
                    continue;
                }
                let back = 1.0 + 2.2 * (k - 1.0).powi(3) + 1.2 * (k - 1.0).powi(2);
                sz *= back as f32;
                if since < 1200.0 {
                    e.dirty = true;
                }
            }
            push(&mut screen, (p.0 as f32, p.1 as f32), (sz, sz), 0.0, [0.0; 4], premul(rcol, 1.0), 5.0);
            if (z >= 16.0 || line_stops.is_some() && z >= if a.plan { 12.9 } else { 14.5 } || sel) && seen_names.insert(s.0.as_str()) {
                named.push((p.0, p.1, i));
            }
        }
        let lc = e.theme.label;
        let col = format!("rgb({},{},{})", lc[0], lc[1], lc[2]);
        let halo = if dark { "rgba(15,17,20,0.94)" } else { "rgba(255,255,255,0.94)" };
        let boxes: Vec<[f64; 4]> = e.label_boxes().to_vec();
        // noms : fondu après la cascade des arrêts
        let na = ((since - 500.0) / 300.0).clamp(0.0, 1.0) as f32;
        for (x, y, i) in named.into_iter().take(80) {
            if line_stops.is_some() && na <= 0.0 {
                break;
            }
            let Some(sl) = e.atlas.text(&a.net.s[i].0, 12.0, 600, &col, halo) else { continue };
            let (lx, ly) = (x + 8.0 + sl.w as f64 / 2.0, y);
            let b = [lx - sl.w as f64 / 2.0, ly - sl.h as f64 / 2.0, lx + sl.w as f64 / 2.0, ly + sl.h as f64 / 2.0];
            let hit = |o: &[f64; 4]| !(b[2] < o[0] || b[0] > o[2] || b[3] < o[1] || b[1] > o[3]);
            if a.stop_boxes.iter().any(hit) || boxes.iter().any(hit) {
                continue;
            }
            a.stop_boxes.push(b);
            let al = if line_stops.is_some() { na } else { 1.0 };
            push(&mut screen, (lx as f32, ly as f32), (sl.w, sl.h), 0.0, sl.uv, [al; 4], 0.0);
        }
    }
    // bulle des lignes : reste accrochée au point touché
    crate::peek::track(e);
    // suivi ouvert depuis un tableau de départs : l'arrêt de départ pulse sur la carte
    if let (Some(_), Some(i)) = (&a.sel_veh, a.back_stop) {
        if let Some(p) = e.px(a.net.s[i].1, a.net.s[i].2) {
            let acc = [0x2f as f32 / 255.0, 0x6b as f32 / 255.0, 1.0];
            let k = if reduce_motion() { 0.0 } else { ((wall() % 1600.0) / 1600.0) as f32 };
            let r = 16.0 + 30.0 * k;
            let al = 0.55 * (1.0 - k);
            push(&mut screen, (p.0 as f32, p.1 as f32), (r, r), 0.0, [0.0; 4], [acc[0] * al, acc[1] * al, acc[2] * al, al], 5.0);
            push(&mut screen, (p.0 as f32, p.1 as f32), (15.0, 15.0), 0.0, [0.0; 4], [acc[0], acc[1], acc[2], 1.0], 5.0);
            e.dirty = true;
        }
    }
    // plan du réseau : numéros de ligne posés sur les tracés (2 par ligne au plus, sans chevauchement)
    if a.plan {
        let mut boxes: Vec<[f64; 4]> = a.stop_boxes.clone();
        boxes.extend_from_slice(e.label_boxes());
        let la = if a.sel_line.is_some() { ((since - 300.0) / 300.0).clamp(0.0, 1.0) as f32 } else { 1.0 };
        let mut keys: Vec<&String> = a.net.r.keys().filter(|k| a.sel_line.as_ref().map(|f| f == *k).unwrap_or(true)).collect();
        keys.sort_by_key(|k| a.net.r.get(*k).map(crate::data::group));
        let per = if a.sel_line.is_some() { 4 } else { 2 };
        let mut count = 0;
        for k in keys {
            let Some(r) = a.net.r.get(k) else { continue };
            if crate::data::group(r) == crate::data::Group::School || !crate::extras::line_shown(k, &a.fav_lines) && a.sel_line.as_deref() != Some(k) {
                continue;
            }
            let (mut placed, mut last): (usize, Option<(f64, f64)>) = (0, None);
            for (rk, pts, _) in a.net.nb.iter().filter(|x| &x.0 == k) {
                let _ = rk;
                for q in pts.iter().step_by(6) {
                    if placed >= per || count >= 70 {
                        break;
                    }
                    let Some(p) = e.px(q.0, q.1) else { continue };
                    if !inview(p, -30.0) || p.1 > h - e.pad_bottom - 10.0 || p.1 < e.pad_top + 10.0 {
                        continue;
                    }
                    if last.map(|l| (l.0 - p.0).hypot(l.1 - p.1) < 220.0).unwrap_or(false) {
                        continue;
                    }
                    let c = hex(&r.c);
                    let bg = format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]);
                    let fg = { let t = crate::data::txt(r); format!("#{:02x}{:02x}{:02x}", t[0], t[1], t[2]) };
                    let Some(sl) = e.atlas.badge(&r.n, &bg, &fg, ring) else { continue };
                    let b = [p.0 - sl.w as f64 / 2.0 - 3.0, p.1 - sl.h as f64 / 2.0 - 3.0, p.0 + sl.w as f64 / 2.0 + 3.0, p.1 + sl.h as f64 / 2.0 + 3.0];
                    if boxes.iter().any(|o| !(b[2] < o[0] || b[0] > o[2] || b[3] < o[1] || b[1] > o[3])) {
                        continue;
                    }
                    boxes.push(b);
                    push(&mut screen, (p.0 as f32, p.1 as f32), (sl.w, sl.h), 0.0, sl.uv, [la; 4], 0.0);
                    placed += 1;
                    count += 1;
                    last = Some(p);
                }
            }
        }
    }
    // vélos Lovélo
    if crate::extras::cfg().bikes && z >= 13.0 {
        crate::extras::BK.with(|bk| {
            for b in bk.borrow().values() {
                let Some(n) = b.bikes else { continue };
                let Some(p) = e.px(b.lat, b.lon) else { continue };
                if !inview(p, 20.0) || p.1 > h - e.pad_bottom + 10.0 {
                    continue;
                }
                let empty = !b.ok || n == 0;
                let bg = if empty { "#8a94a3" } else { "#16884f" };
                let label = if b.ok { format!("🚲 {n}") } else { "🚲 ×".into() };
                if let Some(sl) = e.atlas.badge(&label, bg, "#ffffff", ring) {
                    push(&mut screen, (p.0 as f32, p.1 as f32), (sl.w, sl.h), 0.0, sl.uv, [1.0; 4], 0.0);
                }
            }
        });
    }
    // lieux enregistrés et destination de l'itinéraire
    crate::store::P.with(|pp| {
        for pl in pp.borrow().places.iter() {
            let Some(p) = e.px(pl.lat, pl.lon) else { continue };
            if !inview(p, 20.0) {
                continue;
            }
            let ic = if crate::store::is_home(pl) { "⌂".to_string() } else { pl.name.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default() };
            if let Some(sl) = e.atlas.badge(&ic, if dark { "#e9edf2" } else { "#1b2330" }, if dark { "#11151a" } else { "#ffffff" }, ring) {
                push(&mut screen, (p.0 as f32, p.1 as f32), (sl.w, sl.h), 0.0, sl.uv, [1.0; 4], 0.0);
            }
        }
    });
    if let Some(dst) = crate::plan::ST.with(|s| s.borrow().to.clone()).filter(|d| !d.me) {
        if let Some(p) = e.px(dst.lat, dst.lon) {
            push(&mut screen, (p.0 as f32, p.1 as f32), (22.0, 22.0), 0.0, [0.0; 4], premul([0xd9, 0x3a, 0x2f], 1.0), 2.0);
        }
    }
    // véhicules : silhouette vue du dessus (tourne avec le cap), pastille de ligne toujours droite
    let body_scale = ((z - 11.0) / 3.0).clamp(0.5, 1.0) * if z > 16.0 { 1.0 + ((z - 16.0) * 0.18).min(0.5) } else { 1.0 };
    let board = crate::more::on_board();
    let mut vs: Vec<&live::Veh> = a.fleet.v.values().filter(|o| crate::nav::keeps(o)).collect();
    // le véhicule choisi et la ligne choisie au-dessus
    vs.sort_by_key(|o| (a.sel_veh.as_deref() == Some(o.v.id.as_str()), o.v.rk.is_some() && o.v.rk == a.sel_line));
    let mut badges: Vec<[f64; 4]> = vec![];
    let mut badge_list: Vec<((f64, f64), crate::atlas::Slot, f64)> = vec![];
    for o in vs.into_iter().rev() {
        let Some(p) = e.px(o.disp.0, o.disp.1) else { continue };
        if !inview(p, 60.0) {
            continue;
        }
        // plan du réseau : pas de véhicules sur la vue d'ensemble, seulement ceux de la ligne mise en avant
        if a.plan && (a.sel_line.is_none() || o.v.rk != a.sel_line) {
            continue;
        }
        let r = o.v.rk.as_ref().and_then(|k| a.net.r.get(k));
        let is_sel = a.sel_veh.as_deref() == Some(o.v.id.as_str()) || board.as_deref() == Some(o.v.id.as_str());
        if !is_sel && o.v.rk.as_ref().map(|k| a.sel_line.as_ref() != Some(k) && !crate::extras::line_shown(k, &a.fav_lines)).unwrap_or(false) {
            continue;
        }
        // vue d'ensemble : seulement les véhicules des lignes structurantes
        if !is_sel && e.cam.zoom < 12.8 && r.map(|r| !matches!(group(r), Group::Metro | Group::Teor | Group::Fast)).unwrap_or(true) && a.sel_line.is_none() {
            continue;
        }
        let faded = a.sel_line.is_some() && o.v.rk != a.sel_line && !is_sel;
        // garés au dépôt : discrets, sans pastille, et seulement de près
        let depot = o.v.depot && !is_sel;
        if depot && (a.plan || z < 14.0) {
            continue;
        }
        let stale = o.v.ts > 0.0 && wall() - o.v.ts > 300_000.0;
        let alpha = if depot { 0.25 } else if faded { 0.28 } else if stale { 0.55 } else { 1.0 };
        let c = r.filter(|_| !depot).map(|r| hex(&r.c)).unwrap_or([0x77, 0x77, 0x77]);
        let rp = to_ref(o.disp.0, o.disp.1);
        if z < 11.6 && !is_sel {
            push(&mut screen, (p.0 as f32, p.1 as f32), (7.0, 7.0), 0.0, [0.0; 4], premul(c, alpha), 5.0);
            continue;
        }
        let k = match kind(r) {
            Kind::Metro => "metro",
            Kind::Teor => "teor",
            Kind::Boat => "boat",
            _ => "bus",
        };
        if is_sel {
            push(&mut ground, rp, (64.0, 64.0), 0.0, [0.0; 4], premul(c, 0.9), 3.0);
        }
        if let Some(sl) = e.atlas.vehicle(k) {
            let rot = o.hd_disp.unwrap_or(0.0).to_radians() as f32;
            let sc = body_scale as f32 * if is_sel { 1.15 } else { 1.0 };
            push(&mut ground, rp, (sl.w * sc, sl.h * sc), rot, sl.uv, premul(c, alpha).map(|x| x.max(0.0)), 1.0);
        }
        if (z >= 12.6 || is_sel) && !faded && !depot {
            if let Some(r) = r {
                if let Some(sl) = e.atlas.badge(&short_name(r), &css(badge_bg(r)), &css(txt(r)), ring) {
                    // pas de pastilles empilées : la première placée (choisie, puis au premier plan) gagne
                    // de près, la pastille se pose au-dessus du véhicule pour le laisser visible
                    let lift = if z >= 14.0 { 13.0 + 6.0 * body_scale } else { 0.0 };
                    let p = (p.0, p.1 - lift);
                    let b = [p.0 - sl.w as f64 / 2.0, p.1 - sl.h as f64 / 2.0, p.0 + sl.w as f64 / 2.0, p.1 + sl.h as f64 / 2.0];
                    if is_sel || !badges.iter().any(|o| !(b[2] < o[0] || b[0] > o[2] || b[3] < o[1] || b[1] > o[3])) {
                        badges.push(b);
                        badge_list.push((p, sl, alpha as f64));
                    }
                }
            }
        }
    }
    for (p, sl, alpha) in badge_list.into_iter().rev() {
        push(&mut screen, (p.0 as f32, p.1 as f32), (sl.w, sl.h), 0.0, sl.uv, [alpha as f32; 4], 0.0);
    }
    // rattraper un bus : chemin à pied vers l'arrêt choisi, et les autres arrêts proposés
    if let Some((dots, marks)) = crate::rattrape::show(e) {
        guide_sprites(e, &mut ground, &mut screen, dots, None, marks, body_scale as f32, dark);
    }
    // ta position
    if let Some((puck, marks)) = guide {
        guide_sprites(e, &mut ground, &mut screen, crate::nav::dots(e), puck, marks, body_scale as f32, dark);
    } else if let (Some(m0), true) = (a.me, a.me_disp.ok) {
        let m = Me { lat: a.me_disp.lat, lon: a.me_disp.lon, ..m0 };
        let rp = to_ref(m.lat, m.lon);
        let ppm = world / meters_per_unit(m.lat);
        let blue: [u8; 3] = if dark { [0x4c, 0x8d, 0xff] } else { [0x2f, 0x6b, 0xff] };
        let accpx = (m.acc * ppm * 2.0) as f32;
        if accpx > 30.0 {
            push(&mut ground, rp, (accpx, accpx), 0.0, [0.0; 4], premul(blue, 1.0), 3.0);
        }
        if let Some(hd) = m.hd {
            push(&mut ground, rp, (96.0, 96.0), hd.to_radians() as f32, [0.0; 4], premul(blue, 1.0), 4.0);
        }
        if let Some(p) = e.px(m.lat, m.lon) {
            let old = wall() - m.ts > 30_000.0;
            let c = if old { [0x8a, 0x94, 0xa3] } else { blue };
            push(&mut screen, (p.0 as f32, p.1 as f32), (30.0, 30.0), 0.0, [0.0; 4], premul(c, 1.0), 2.0);
        }
    }
    e.ground = ground;
    e.screen = screen;
}

// ---------- interactions ----------

fn tap(e: &mut Engine, x: f64, y: f64) {
    if crate::nav::on() {
        return;
    }
    crate::peek::clear();
    let hit = with(|a| {
        // véhicule le plus proche du doigt
        let mut best: Option<(f64, String)> = None;
        for o in a.fleet.v.values() {
            if a.plan && o.v.rk != a.sel_line {
                continue;
            }
            if let Some(p) = e.px(o.disp.0, o.disp.1) {
                let d = (p.0 - x).hypot(p.1 - y);
                if d < 26.0 && best.as_ref().map_or(true, |b| d < b.0) {
                    best = Some((d, o.v.id.clone()));
                }
            }
        }
        if let Some((_, id)) = best {
            return Some(Pick::Veh(id));
        }
        if e.cam.zoom >= 14.2 || a.sel_line.is_some() {
            let mut bs: Option<(f64, usize)> = None;
            for (i, s) in a.net.s.iter().enumerate() {
                if let Some(p) = e.px(s.1, s.2) {
                    let d = (p.0 - x).hypot(p.1 - y);
                    if d < 18.0 && bs.map_or(true, |b| d < b.0) {
                        bs = Some((d, i));
                    }
                }
            }
            if let Some((_, i)) = bs {
                return Some(Pick::Stop(i));
            }
        }
        // carte habituelle : toucher un tracé dit quelles lignes passent là (bulle), après véhicules, arrêts, vélos et lieux
        if !a.plan {
            let mut hits: Vec<(f64, u8, String)> = vec![];
            for (k, pts, _) in &a.net.nb {
                let Some(r) = a.net.r.get(k) else { continue };
                let g = crate::data::group(r);
                let z = e.cam.zoom;
                let structuring = matches!(g, crate::data::Group::Metro | crate::data::Group::Teor | crate::data::Group::Fast);
                // mêmes règles que le dessin : ce qui n'est pas à l'écran ne se touche pas
                if !crate::extras::line_shown(k, &a.fav_lines) || !(structuring || (z >= 12.8 && g != crate::data::Group::School) || z >= 14.5) {
                    continue;
                }
                let sp: Vec<(f64, f64)> = pts.iter().filter_map(|q| e.px(q.0, q.1)).collect();
                for w in sp.windows(2) {
                    let (ax, ay, bx, by) = (w[0].0, w[0].1, w[1].0, w[1].1);
                    if (ax.min(bx) - x > 20.0) || (x - ax.max(bx) > 20.0) || (ay.min(by) - y > 20.0) || (y - ay.max(by) > 20.0) {
                        continue;
                    }
                    let (dx, dy) = (bx - ax, by - ay);
                    let l2 = (dx * dx + dy * dy).max(1e-9);
                    let t = (((x - ax) * dx + (y - ay) * dy) / l2).clamp(0.0, 1.0);
                    let d = (ax + t * dx - x).hypot(ay + t * dy - y);
                    if d < 18.0 {
                        match hits.iter_mut().find(|h| h.2 == *k) {
                            Some(h) => h.0 = h.0.min(d),
                            None => hits.push((d, g as u8, k.clone())),
                        }
                    }
                }
            }
            if !hits.is_empty() {
                hits.sort_by(|p, q| (p.1, p.0 as i64).cmp(&(q.1, q.0 as i64)));
                hits.truncate(5);
                return Some(Pick::Lines(hits.into_iter().map(|h| h.2).collect()));
            }
        }
        // plan du réseau : toucher un tracé met sa ligne en avant
        if a.plan {
            let mut bl: Option<(f64, u8, String)> = None;
            for (k, pts, _) in &a.net.nb {
                let Some(r) = a.net.r.get(k) else { continue };
                let g = crate::data::group(r);
                if g == crate::data::Group::School || a.sel_line.as_deref() == Some(k.as_str()) || !crate::extras::line_shown(k, &a.fav_lines) {
                    continue;
                }
                let sp: Vec<(f64, f64)> = pts.iter().filter_map(|q| e.px(q.0, q.1)).collect();
                for w in sp.windows(2) {
                    let (ax, ay, bx, by) = (w[0].0, w[0].1, w[1].0, w[1].1);
                    let (dx, dy) = (bx - ax, by - ay);
                    let l2 = (dx * dx + dy * dy).max(1e-9);
                    let t = (((x - ax) * dx + (y - ay) * dy) / l2).clamp(0.0, 1.0);
                    let d = (ax + t * dx - x).hypot(ay + t * dy - y);
                    // à égalité, la ligne la plus structurante l'emporte
                    let rank = g as u8;
                    if d < 14.0 && bl.as_ref().map_or(true, |b| d + rank as f64 * 0.5 < b.0 + b.1 as f64 * 0.5) {
                        bl = Some((d, rank, k.clone()));
                    }
                }
            }
            if let Some((_, _, k)) = bl {
                return Some(Pick::Line(k));
            }
        }
        let mut bp: Option<(f64, Pick)> = None;
        if crate::extras::cfg().bikes && e.cam.zoom >= 13.0 {
            crate::extras::BK.with(|bk| {
                for b in bk.borrow().values() {
                    if let Some(p) = e.px(b.lat, b.lon) {
                        let d = (p.0 - x).hypot(p.1 - y);
                        if d < 22.0 && bp.as_ref().map_or(true, |o| d < o.0) {
                            bp = Some((d, Pick::Bike(b.id.clone())));
                        }
                    }
                }
            });
        }
        crate::store::P.with(|pp| {
            for pl in pp.borrow().places.iter() {
                if let Some(p) = e.px(pl.lat, pl.lon) {
                    let d = (p.0 - x).hypot(p.1 - y);
                    if d < 20.0 && bp.as_ref().map_or(true, |o| d < o.0) {
                        bp = Some((d, Pick::Place(pl.name.clone(), pl.lat, pl.lon)));
                    }
                }
            }
        });
        Some(bp.map(|b| b.1).unwrap_or(Pick::None))
    })
    .flatten();
    match hit {
        Some(Pick::Veh(id)) => select_vehicle(&id, false),
        Some(Pick::Stop(i)) => select_stop(i),
        Some(Pick::Line(k)) => select_line(&k),
        Some(Pick::Lines(ks)) => {
            with(|a| crate::peek::show(&a.net, &ks, x, y));
        }
        Some(Pick::Bike(id)) => select_bike(&id),
        Some(Pick::Place(name, lat, lon)) => go_to(crate::plan::Pt { label: name, lat, lon, me: false }),
        _ => {
            if with(|a| a.sel_veh.is_some() || a.sel_stop.is_some() || a.sel_bike.is_some() || a.plan && a.sel_line.is_some()).unwrap_or(false) {
                back();
            }
        }
    }
    e.dirty = true;
}

enum Pick {
    Veh(String),
    Stop(usize),
    Line(String),
    Lines(Vec<String>),
    Bike(String),
    Place(String, f64, f64),
    None,
}

/// Plan du réseau : toutes les lignes, toucher un tracé met sa ligne en avant.
pub fn toggle_plan() {
    unfollow_me();
    let on = with(|a| {
        a.plan = !a.plan;
        a.sel_veh = None;
        a.sel_stop = None;
        a.follow = false;
        if !a.plan {
            a.sel_line = None;
        }
        refresh_sheet(a);
        a.plan
    })
    .unwrap_or(false);
    ui::set_netplan(on);
    if let Some(n) = crate::netplan::np() {
        leptos::prelude::Set::set(&n.on, on);
    }
    if !on {
        // retour à l'interface habituelle : le panneau reprend sa place
        ui::set_snap(0);
        ui::resync_pad();
    }
    if on && !crate::schema::wanted() {
        frame_all();
    }
    map::run(|e| e.dirty = true);
}

/// Cadre la carte sur le réseau structurant.
fn frame_all() {
    // cadre l'ensemble du réseau structurant
    let bb = with(|a| {
        let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for r in a.net.r.values() {
            if !matches!(crate::data::group(r), crate::data::Group::Metro | crate::data::Group::Teor | crate::data::Group::Fast) {
                continue;
            }
            for &i in &r.st {
                let (x, y) = merc(a.net.s[i].1, a.net.s[i].2);
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
            }
        }
        (x0 < x1).then_some((x0, y0, x1, y1))
    })
    .flatten();
    if let Some(b) = bb {
        map::run(move |e| fit(e, b));
    }
}

/// Plan : marge basse de la carte selon le panneau (bande de lignes, ou fil d'arrêts ouvert).
fn plan_pad(open: bool) {
    map::run(move |e| {
        let h = e.cam.h;
        let wide = e.cam.w >= 900.0;
        e.pad_bottom = if wide { 0.0 } else if open { (h * 0.48).round() } else { 214.0 };
        e.pad_top = 76.0;
        e.dirty = true;
    });
}

/// Plan : revenir à toutes les lignes.
pub fn plan_unfocus() {
    with(|a| {
        a.sel_line = None;
        a.sel_stop = None;
        refresh_sheet(a);
    });
    map::run(|e| e.dirty = true);
}

/// Plan : un arrêt du fil, cadré sur la carte.
pub fn plan_stop(i: usize) {
    let p = with(|a| {
        a.sel_stop = Some(i);
        refresh_sheet(a);
        (a.net.s[i].1, a.net.s[i].2)
    });
    if let Some(p) = p {
        map::run(move |e| {
            let z = e.cam.zoom.max(15.2);
            e.fly(p.0, p.1, Some(z), 650.0)
        });
    }
}

/// Plan schématique : un arrêt touché.
pub fn plan_station(name: &str, ll: (f64, f64)) {
    with(|a| {
        a.sel_stop = a.net.by_name.get(name).and_then(|v| v.iter().copied().min_by(|x, y| {
            let d = |i: usize| dist(a.net.s[i].1, a.net.s[i].2, ll.0, ll.1);
            d(*x).total_cmp(&d(*y))
        }));
        refresh_sheet(a);
    });
}

/// Plan schématique : un toucher à côté referme la fiche d'arrêt, puis la ligne.
pub fn plan_unstop() {
    if with(|a| a.sel_stop.take().is_some()).unwrap_or(false) {
        with(refresh_sheet);
    } else {
        plan_unfocus();
    }
}

/// Passe du schéma à la carte réelle, et inversement.
pub fn plan_mode(schema: bool) {
    crate::netplan::set_schema_mode(schema);
    let line = with(|a| a.sel_line.clone()).flatten();
    if !schema {
        // la carte se place d'abord, sans vol : les lignes du plan partent vers leur vraie place
        match line {
            Some(k) => frame_line(&k),
            None => frame_all(),
        }
        map::run(|e| e.settle());
    }
    with(refresh_sheet);
    map::run(|e| e.dirty = true);
}

pub fn select_line(k: &str) {
    unfollow_me();
    // une ligne s'ouvre toujours dans le plan du réseau, son écran à elle
    let entering = with(|a| !a.plan).unwrap_or(false);
    if entering {
        with(|a| a.plan = true);
        ui::set_netplan(true);
        if let Some(n) = crate::netplan::np() {
            leptos::prelude::Set::set(&n.on, true);
        }
    }
    with(|a| {
        a.line_dir = 0;
        a.sel_line = Some(k.to_string());
        a.sel_veh = None;
        a.sel_stop = None;
        a.follow = false;
        refresh_sheet(a);
    });
    if crate::schema::wanted() {
        return;
    }
    frame_line(k);
}

/// Cadre la carte sur une ligne.
fn frame_line(k: &str) {
    let bb = with(|a| {
        let r = a.net.r.get(k)?;
        let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for &i in &r.st {
            let s = &a.net.s[i];
            let (x, y) = merc(s.1, s.2);
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x);
            y1 = y1.max(y);
        }
        (x0 < x1).then_some((x0, y0, x1, y1))
    })
    .flatten();
    if let Some(b) = bb {
        map::run(move |e| fit(e, b));
    }
}

pub fn fit(e: &mut Engine, b: (f64, f64, f64, f64)) {
    let (w, h) = ((e.cam.w - 48.0).max(100.0), (e.cam.h - e.pad_top - e.pad_bottom - 48.0).max(100.0));
    let (dx, dy) = ((b.2 - b.0).max(1e-7), (b.3 - b.1).max(1e-7));
    let z = (w / 512.0 / dx).log2().min((h / 512.0 / dy).log2()).clamp(9.0, 16.5);
    let mut to = e.cam;
    to.zoom = z;
    to.bearing = 0.0;
    to.pitch = 0.0;
    let (mx, my) = ((b.0 + b.2) / 2.0, (b.1 + b.3) / 2.0);
    to.cx = mx;
    to.cy = my;
    let vy = to.h / 2.0 - (e.pad_bottom - e.pad_top) / 2.0;
    to.pin(mx, my, to.w / 2.0, vy);
    e.anim_to(to, 650.0);
}

pub fn select_vehicle(id: &str, follow: bool) {
    unfollow_me();
    let pos = with(|a| {
        let p = a.fleet.v.get(id)?.disp;
        // ouvert depuis un tableau de départs : le retour y ramène
        a.back_stop = a.sel_stop.take();
        a.sel_veh = Some(id.to_string());
        a.follow = follow;
        refresh_sheet(a);
        Some(p)
    })
    .flatten();
    if let Some(p) = pos {
        map::run(move |e| {
            let z = e.cam.zoom.max(15.0);
            e.fly(p.0, p.1, Some(z), 600.0)
        });
    }
}

pub fn select_stop(i: usize) {
    unfollow_me();
    let p = with(|a| {
        a.sel_stop = Some(i);
        a.sel_veh = None;
        a.follow = false;
        refresh_sheet(a);
        (a.net.s[i].1, a.net.s[i].2)
    });
    if let Some(p) = p {
        map::run(move |e| {
            let z = e.cam.zoom.max(16.0);
            e.fly(p.0, p.1, Some(z), 600.0)
        });
    }
}

pub fn set_follow(on: bool) {
    with(|a| {
        a.follow = on;
        refresh_sheet(a);
    });
}

pub fn back() {
    if let Some(i) = with(|a| if a.sel_veh.is_some() { a.back_stop.take() } else { None }).flatten() {
        with(|a| {
            a.sel_veh = None;
            a.follow = false;
        });
        select_stop(i);
        return;
    }
    with(|a| {
        a.back_stop = None;
        if a.sel_veh.is_some() || a.sel_stop.is_some() || a.sel_bike.is_some() {
            a.sel_veh = None;
            a.sel_stop = None;
            a.sel_bike = None;
            a.follow = false;
        } else {
            a.sel_line = None;
        }
        refresh_sheet(a);
    });
    map::run(move |e| e.dirty = true);
}

fn ago(ts: f64) -> String {
    if ts <= 0.0 {
        return String::new();
    }
    let s = ((wall() - ts) / 1000.0).max(0.0).round() as i64;
    if s < 60 {
        format!("il y a {s} s")
    } else {
        format!("il y a {} min", s / 60)
    }
}

/// Arrêts du trajet guidé (avec leur nom quand il compte) et flèche ou véhicule qui te représente.
fn guide_sprites(e: &mut Engine, ground: &mut Vec<f32>, screen: &mut Vec<f32>, dots: Vec<((f64, f64), [u8; 3], f32, bool)>, puck: Option<((f64, f64), f64, [u8; 3], Option<&'static str>)>, marks: Vec<crate::nav::Mark>, scale: f32, dark: bool) {
    let alpha = e.route.as_ref().map(|r| r.alpha).unwrap_or(1.0);
    let sz = (15.0 + (e.cam.zoom - 15.0).clamp(-2.0, 3.0) * 3.4) as f32;
    for (p, c, g, past) in dots {
        let g = if past { 0.0 } else { g };
        let c = if past { if dark { [0x4c, 0x56, 0x64] } else { [0xb4, 0xbd, 0xc9] } } else { c.map(|x| (x as f32 + (255.0 - x as f32) * g * 0.8) as u8) };
        push(ground, to_ref(p.0, p.1), (sz * (1.0 + g * 0.5), sz * (1.0 + g * 0.5)), 0.0, [0.0; 4], premul(c, alpha), 7.0);
    }
    let mut boxes: Vec<[f64; 4]> = vec![];
    let (ink, halo) = if dark { ("#eef1f5", "rgba(15,17,20,0.94)") } else { ("#14181f", "rgba(255,255,255,0.95)") };
    for m in &marks {
        let Some(p) = e.px(m.lat, m.lon) else { continue };
        if p.0 < -60.0 || p.1 < e.pad_top - 20.0 || p.0 > e.cam.w + 60.0 || p.1 > e.cam.h {
            continue;
        }
        let s = if m.big { 19.0 } else { 11.0 };
        push(screen, (p.0 as f32, p.1 as f32), (s, s), 0.0, [0.0; 4], premul(m.col, 1.0), 5.0);
    }
    for m in marks.iter().filter(|m| m.big).chain(marks.iter().filter(|m| !m.big)) {
        let (Some(n), Some(p)) = (&m.name, e.px(m.lat, m.lon)) else { continue };
        if p.1 < e.pad_top - 4.0 || p.1 > e.cam.h - e.pad_bottom + 20.0 || p.0 < 0.0 || p.0 > e.cam.w {
            continue;
        }
        let Some(sl) = e.atlas.text(n, if m.big { 15.0 } else { 13.0 }, if m.big { 700 } else { 600 }, ink, halo) else { continue };
        let w = sl.w as f64;
        // à droite du point, ou à gauche s'il sortirait de l'écran
        let x = if p.0 + 14.0 + w > e.cam.w - 70.0 && p.0 - 14.0 - w > 6.0 { p.0 - 14.0 - w / 2.0 } else { p.0 + 14.0 + w / 2.0 };
        let b = [x - w / 2.0, p.1 - 10.0, x + w / 2.0, p.1 + 10.0];
        if boxes.iter().any(|o| !(b[2] < o[0] || b[0] > o[2] || b[3] < o[1] || b[1] > o[3])) {
            continue;
        }
        boxes.push(b);
        push(screen, (x as f32, p.1 as f32), (sl.w, sl.h), 0.0, sl.uv, [1.0; 4], 0.0);
    }
    if let Some((at, hd, col, kind)) = puck {
        let r = to_ref(at.0, at.1);
        let rot = hd.to_radians() as f32;
        match kind.and_then(|k| e.atlas.vehicle(k)) {
            Some(sl) => {
                push(ground, r, (92.0, 92.0), 0.0, [0.0; 4], premul(col, 1.0), 3.0);
                push(ground, r, (sl.w * scale * 1.5, sl.h * scale * 1.5), rot, sl.uv, premul(col, 1.0), 1.0);
            }
            None => push(ground, r, (74.0, 74.0), rot, [0.0; 4], premul(col, 1.0), 6.0),
        }
    }
}

pub fn clean_head(h: &str) -> String {
    // retire la commune en capitales à la fin (« Stade Diochon PETIT-QUEVILLY » → « Stade Diochon »)
    let words: Vec<&str> = h.split(' ').collect();
    let mut end = words.len();
    while end > 1 {
        let w = words[end - 1];
        if w.chars().count() >= 2 && w.chars().all(|c| c.is_uppercase() || c == '-' || c == '.' || c == '\'' || c == '’') {
            end -= 1;
        } else {
            break;
        }
    }
    words[..end].join(" ")
}

fn refresh_sheet_light(a: &mut App) {
    if a.plan && a.sel_line.is_some() {
        refresh_sheet(a);
        return;
    }
    if a.sel_veh.is_some() || a.sel_stop.is_some() || a.sel_bike.is_some() || a.me.is_some() || !a.favs.is_empty() || crate::more::on_board().is_some() {
        refresh_sheet(a);
    }
}

/// Heure locale « HH:MM »
pub fn hm(t: f64) -> String {
    let d = js_sys::Date::new(&t.into());
    format!("{:02}:{:02}", d.get_hours(), d.get_minutes())
}

/// Minutes avant un passage (« <1 » dans la minute)
pub fn mins(t: f64) -> String {
    let d = t - wall();
    let m = (d / 60000.0).round();
    if m < 1.0 {
        if d > -60000.0 { "<1".into() } else { "0".into() }
    } else {
        format!("{m}")
    }
}

fn in_min(t: f64) -> String {
    let m = ((t - wall()) / 60000.0).round();
    if m <= 0.0 {
        if t - wall() > -60000.0 { "maintenant".into() } else { "passé".into() }
    } else {
        format!("dans {m} min")
    }
}

fn delay_txt(d: Option<f64>) -> Option<(String, &'static str)> {
    let m = (d? / 60.0).round();
    Some(if m >= 1.0 {
        (format!("+{m} min"), "late")
    } else if m <= -1.0 {
        (format!("{} min d'avance", -m), "early")
    } else {
        ("à l'heure".into(), "ok")
    })
}

fn badge_of(r: &data::Route) -> (String, String, String) {
    (r.n.clone(), css(badge_bg(r)), css(txt(r)))
}

fn alert_views(a: &App, rks: &[String], stops: &[usize]) -> Vec<ui::AlertView> {
    a.rt.alerts_for(rks, stops, wall())
        .into_iter()
        .take(8)
        .map(|x| ui::AlertView {
            eff: x.eff.to_string(),
            head: x.head.clone(),
            desc: x.desc.clone(),
            url: x.url.clone(),
            until: x.per.first().filter(|p| p.1 > 0.0).map(|p| {
                let d = js_sys::Date::new(&p.1.into());
                format!("Jusqu'au {:02}/{:02}", d.get_date(), d.get_month() + 1)
            }).unwrap_or_default(),
        })
        .collect()
}

/// Prochains départs à un arrêt, un par ligne et direction.
fn next_deps(a: &App, i: usize, n: usize) -> Vec<ui::MiniDep> {
    let gr = a.net.stop_group(i);
    let mut seen = std::collections::HashSet::new();
    let mut out = vec![];
    for (t, x, _) in a.rt.board(&gr, wall()) {
        if !seen.insert(format!("{}|{}", t.rk, t.head)) {
            continue;
        }
        let Some(r) = a.net.r.get(&t.rk) else { continue };
        let (n0, bg, fg) = badge_of(r);
        out.push(ui::MiniDep { badge: n0, bg, fg, head: clean_head(&t.head), mins: mins(x.d), at: false });
        if out.len() >= n {
            break;
        }
    }
    out
}

pub fn refresh_sheet(a: &mut App) {
    let now = wall();
    crate::passage::update(&a.net, &a.fleet, &mut a.rt, now);
    crate::rattrape::refresh(a, now);
    // plan schématique : affiché tant que le plan est ouvert, sauf en mode carte, ligne absente du schéma ou véhicule suivi
    let sch = a.plan && crate::netplan::schema_mode() && a.sel_veh.is_none() && crate::schema::has(a.sel_line.as_deref());
    if sch != crate::schema::wanted() {
        if sch {
            crate::schema::open(&a.net, a.sel_line.as_deref());
        } else {
            crate::schema::close();
        }
    }
    if a.plan {
        let k = a.sel_line.clone();
        let dir = a.line_dir;
        crate::schema::sync(k.as_deref(), a.sel_stop.map(|i| a.net.s[i].0.as_str()));
        let deps = a.sel_stop.map(|i| next_deps(a, i, 5)).unwrap_or_default();
        crate::netplan::refresh(&a.net, k.as_deref(), a.sel_stop, deps, || k.as_deref().map(|k| line_diagram(a, k, now)).unwrap_or_default(), dir);
        plan_pad(a.sel_line.is_some() || a.sel_stop.is_some());
    }
    if let Some(id) = a.sel_bike.clone() {
        let b = crate::extras::BK.with(|bk| bk.borrow().get(&id).cloned());
        if let Some(b) = b {
            ui::set_view(ui::View::Bike(ui::BikeView { name: b.name, bikes: b.bikes.unwrap_or(0), docks: b.docks, ok: b.ok, uri: b.uri, lat: b.lat, lon: b.lon }));
            return;
        }
        a.sel_bike = None;
    }
    let net = &a.net;
    let view = if let Some(o) = a.sel_veh.as_ref().and_then(|id| a.fleet.v.get(id)) {
        let r = o.v.rk.as_ref().and_then(|k| net.r.get(k));
        let k = kind(r);
        let stop = o.v.stop.map(|i| net.s[i].0.clone());
        let at = if o.v.depot { "Au dépôt".to_string() } else { match (o.v.status.as_str(), stop) {
            ("STOPPED_AT", Some(s)) => format!("À l'arrêt {s}"),
            (_, Some(s)) => format!("Prochain arrêt : {s}"),
            _ => String::new(),
        } };
        let next: Vec<ui::NextStop> = a.rt.trips.get(&o.v.tk).filter(|_| !o.no_trip).map(|t| {
            (0..t.s.len()).map(|n| a.rt.fix(t, n)).filter(|x| x.a > now - 30000.0).take(10).map(|x| ui::NextStop { i: x.i, name: net.s[x.i].0.clone(), hm: hm(x.a), inmin: in_min(x.a) }).collect()
        }).unwrap_or_default();
        // course déviée avec tracé officiel : elle avance sur ce tracé (ce n'est pas « sans estimation »)
        let on_detour = o.on_det;
        let disr = !on_detour && !o.v.depot && crate::detour::geo(&o.v.tk).is_none() && o.v.rk.as_deref().map(|rk| a.rt.trip_disrupted(rk, &o.v.tk, now) || crate::more::guessed(rk)).unwrap_or(false);
        // perle entre l'arrêt quitté et le prochain (arrondie pour ne pas reconstruire la fiche à chaque image)
        let held = a.rt.held.get(&o.v.tk).copied();
        let bead = a.rt.trips.get(&o.v.tk).filter(|_| !o.no_trip && held.is_none()).and_then(|t| {
            let k = t.s.iter().position(|x| x.a > now - 30000.0)?;
            let nx = t.s[k].a;
            let pv = if k > 0 { t.s[k - 1].d } else { nx - 120_000.0 };
            (nx > pv && now < nx).then(|| ((((now - pv) / (nx - pv)).clamp(0.0, 1.0) * 20.0).round() / 20.0, ((nx - now) / 5000.0).round() * 5.0))
        });
        View::Veh(VehView {
            // ouvert depuis un tableau : cet arrêt. Sinon, si on est localisé, l'arrêt à venir le plus proche de soi (800 m max)
            from: a.back_stop.map(|i| (net.s[i].0.clone(), false)).or_else(|| {
                let m = a.me?;
                next.iter()
                    .map(|n| (dist(m.lat, m.lon, net.s[n.i].1, net.s[n.i].2), n))
                    .filter(|(d, _)| *d <= 800.0)
                    .min_by(|x, y| x.0.total_cmp(&y.0))
                    .map(|(_, n)| (n.name.clone(), true))
            }),
            bead,
            late: held.map(|h| if h.term { "Pas encore parti de son terminus : horaires recalés sur sa vraie position." } else { "En retard sur l'heure annoncée : horaires recalés sur sa vraie position." }),
            tk: o.v.tk.clone(),
            catch: a.me.is_some() && a.rt.trips.get(&o.v.tk).is_some_and(|t| crate::rattrape::near(a, t, now)),
            id: o.v.id.clone(),
            line: r.map(|r| r.n.clone()).unwrap_or_else(|| "Hors service".into()),
            badge: r.map(short_name).unwrap_or_else(|| "?".into()),
            bg: r.map(|r| css(badge_bg(r))).unwrap_or_else(|| "#777777".into()),
            fg: r.map(|r| css(txt(r))).unwrap_or_else(|| "#ffffff".into()),
            head: if o.v.head.is_empty() { String::new() } else { clean_head(&o.v.head) },
            num: o.v.num.clone(),
            at,
            seen: ago(o.v.ts),
            occ: o.v.occ.to_string(),
            acc: o.v.acc,
            img: match k {
                Kind::Metro => "tram",
                Kind::Teor => "teor",
                _ => "bus",
            },
            follow: a.follow,
            stale: o.v.ts > 0.0 && now - o.v.ts > 300_000.0,
            nogps: o.v.ts > 0.0 && now - o.v.ts > 180_000.0,
            disrupted: disr,
            on_detour,
            next,
            rt_ready: a.rt.ok > 0.0,
            alerts: o.v.rk.as_ref().map(|rk| alert_views(a, &[rk.clone()], &[])).unwrap_or_default(),
            lat: o.disp.0,
            lon: o.disp.1,
        })
    } else if let Some(i) = a.sel_stop.filter(|_| !a.plan) {
        let gr = net.stop_group(i);
        let set: std::collections::HashSet<usize> = gr.iter().copied().collect();
        let lines: Vec<LineRow> = line_rows(net).into_iter().filter(|l| net.r[&l.key].st.iter().any(|s| set.contains(s))).collect();
        let kinds: Vec<Kind> = lines.iter().map(|l| kind(net.r.get(&l.key))).collect();
        let img = if kinds.iter().any(|k| matches!(k, Kind::Metro | Kind::Teor)) { "station-tram" } else { "abribus" };
        let name = net.s[i].0.clone();
        let board = a.rt.board(&gr, now);
        let mut dirs: Vec<String> = vec![];
        // pour chaque destination, les lignes qui y vont (pastilles dans le choix du sens)
        let mut dir_lines: Vec<Vec<(String, String, String)>> = vec![];
        for (t, _, _) in &board {
            let h = clean_head(&t.head);
            if h.is_empty() {
                continue;
            }
            let pos = match dirs.iter().position(|d| *d == h) {
                Some(p) => p,
                None => {
                    dirs.push(h);
                    dir_lines.push(vec![]);
                    dirs.len() - 1
                }
            };
            if let Some(r) = net.r.get(&t.rk) {
                if !dir_lines[pos].iter().any(|x| x.0 == r.n) {
                    let c = crate::data::hex(&r.c);
                    let f = crate::data::txt(r);
                    dir_lines[pos].push((r.n.clone(), format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]), format!("#{:02x}{:02x}{:02x}", f[0], f[1], f[2])));
                }
            }
        }
        // rangées par ligne : les destinations d'une même ligne côte à côte
        let mut order: Vec<usize> = (0..dirs.len()).collect();
        order.sort_by(|&x, &y| dir_lines[x].first().map(|l| l.0.clone()).cmp(&dir_lines[y].first().map(|l| l.0.clone())));
        let dirs: Vec<String> = order.iter().map(|&k| dirs[k].clone()).collect();
        let dir_lines: Vec<Vec<(String, String, String)>> = order.iter().map(|&k| dir_lines[k].clone()).collect();
        let dsel = a.dir_sel.get(&name).filter(|d| dirs.contains(d)).cloned();
        let reach = a.me.and_then(|m| {
            let (spd, mrg) = crate::plan::prefs();
            let s0 = &net.s[i];
            let w = (dist(m.lat, m.lon, s0.1, s0.2) * 1.3 / (spd / 3.6) / 60.0).ceil();
            (w <= 45.0).then_some((w.max(1.0) as u32, mrg as u32))
        });
        let deps: Vec<ui::Dep> = board
            .into_iter()
            .filter(|(t, _, _)| dsel.as_ref().map(|d| &clean_head(&t.head) == d).unwrap_or(true))
            .take(14)
            .filter_map(|(t, x, q)| {
                let r = net.r.get(&t.rk)?;
                let (n0, bg, fg) = badge_of(r);
                let veh = a.fleet.v.values().find(|o| o.v.tk == t.tk);
                let held = a.rt.held.get(&t.tk);
                let s = &net.s[q];
                Some(ui::Dep {
                    tk: t.tk.clone(),
                    wait: held.filter(|h| h.term).map(|_| "encore au terminus"),
                    here: veh.is_some_and(|o| crate::passage::at_quay(o, s.1, s.2)),
                    catch: reach.filter(|r| ((x.d - now) / 60_000.0).round() < r.0 as f64).and_then(|_| crate::rattrape::hint(a, t, q, now)),
                    frac: if x.d - now < 15.0 * 60_000.0 { ((x.d - now) / (15.0 * 60_000.0)).max(0.0) } else { 1.0 },
                    badge: n0,
                    bg,
                    fg,
                    head: if t.head.is_empty() { r.l.clone() } else { clean_head(&t.head) },
                    mins: mins(x.d),
                    hm: hm(x.d),
                    delay: if held.is_some_and(|h| h.term) { None } else { delay_txt(x.dl) },
                    live: veh.map(|o| o.v.num.clone()),
                    vid: veh.map(|o| o.v.id.clone()),
                    acc: veh.map(|o| o.v.acc).unwrap_or(false),
                    quay: q,
                })
            })
            .collect();
        let rks: Vec<String> = lines.iter().map(|l| l.key.clone()).collect();
        View::Stop(StopView {
            i,
            fav: a.favs.contains(&name),
            name,
            lines,
            img,
            access: gr.iter().any(|g| net.wa.contains(g)),
            dir_lines: if dirs.len() >= 2 { dir_lines } else { vec![] },
            dirs: if dirs.len() >= 2 { dirs } else { vec![] },
            dir_sel: dsel,
            deps,
            rt_ready: a.rt.ok > 0.0,
            alerts: alert_views(a, &rks, &gr),
            sched: crate::timetable::next_sched(net, &gr, now, 4),
            reach,
        })
    } else if let Some(k) = a.sel_line.as_ref() {
        let r = &net.r[k];
        let mut vs: Vec<(String, String, String)> = a.fleet.v.values().filter(|o| !o.v.depot && o.v.rk.as_deref() == Some(k.as_str())).map(|o| (o.v.id.clone(), clean_head(&o.v.head), o.v.stop.map(|i| net.s[i].0.clone()).unwrap_or_default())).collect();
        vs.sort_by(|x, y| x.1.cmp(&y.1).then(x.2.cmp(&y.2)));
        // schéma de la ligne : le parcours le plus complet de chaque destination principale
        let (dirs, stops) = line_diagram(a, k, now);
        View::Line(ui::LineView {
            dir: a.line_dir.min(dirs.len().saturating_sub(1)),
            dirs,
            stops,
            hidden: crate::extras::cfg().hide.iter().any(|h| h == k),
            detour: if crate::detour::official(k) { 2 } else if crate::more::detoured(k) { 1 } else { 0 },
            key: k.clone(),
            name: r.n.clone(),
            label: r.l.replace(" <> ", " ↔ "),
            bg: css(badge_bg(r)),
            fg: css(txt(r)),
            count: vs.len(),
            vehicles: vs,
            kind_img: match kind(Some(r)) {
                Kind::Metro => "tram",
                Kind::Teor => "teor",
                _ => "bus",
            },
            fav: a.fav_lines.contains(k),
            alerts: alert_views(a, &[k.clone()], &[]),
        })
    } else {
        // accueil : arrêt le plus proche avec des passages, favoris
        // jusqu'à 3 arrêts à moins de ~10 min à pied, avec leurs départs en direct, sinon prévus
        let near: Vec<ui::NearView> = a
            .me
            .map(|m| {
                let mut c: Vec<(f64, usize)> = net.s.iter().enumerate().map(|(i, s)| (dist(m.lat, m.lon, s.1, s.2), i)).filter(|x| x.0 < 800.0).collect();
                c.sort_by(|x, y| x.0.partial_cmp(&y.0).unwrap_or(std::cmp::Ordering::Equal));
                let mut seen = std::collections::HashSet::new();
                let mut out = vec![];
                for (d, i) in c {
                    if !seen.insert(net.s[i].0.clone()) {
                        continue;
                    }
                    let mut dp = next_deps(a, i, 3);
                    if dp.is_empty() {
                        dp = crate::timetable::next_sched(net, &net.stop_group(i), now, 3)
                            .into_iter()
                            .map(|x| ui::MiniDep { badge: x.badge, bg: x.bg, fg: x.fg, head: clean_head(&x.head), mins: x.when, at: true })
                            .collect();
                    }
                    out.push(ui::NearView { i, name: net.s[i].0.clone(), walk: ((d * 1.3 / 1.25) / 60.0).round().max(1.0) as u32, deps: dp });
                    if out.len() >= 3 {
                        break;
                    }
                }
                out
            })
            .unwrap_or_default();
        let favs: Vec<ui::FavStop> = a.favs.iter().filter_map(|n| {
            let i = *net.by_name.get(n)?.first()?;
            Some(ui::FavStop { i, name: n.clone(), deps: next_deps(a, i, 3) })
        }).collect();
        let counts = |k: &str| a.fleet.v.values().filter(|o| !o.v.depot && o.v.rk.as_deref() == Some(k)).count();
        let fav_lines: Vec<(LineRow, usize)> = line_rows(net).into_iter().filter(|l| a.fav_lines.contains(&l.key)).map(|l| { let c = counts(&l.key); (l, c) }).collect();
        View::Home(ui::HomeView { board: crate::more::board_view(a), located: a.me.is_some(), near, favs, fav_lines, rt_ready: a.rt.ok > 0.0 })
    };
    ui::set_view(view);
}

pub fn set_dir(name: &str, dir: Option<String>) {
    with(|a| {
        match dir {
            Some(d) => {
                a.dir_sel.insert(name.to_string(), d);
            }
            None => {
                a.dir_sel.remove(name);
            }
        }
        refresh_sheet(a);
    });
}

thread_local! {
    static TOGGLED: std::cell::Cell<f64> = const { std::cell::Cell::new(0.0) };
}

/// Favori ajouté à l'instant : l'étoile éclate une fois.
pub fn just_toggled() -> bool {
    TOGGLED.with(|t| wall() - t.get() < 600.0)
}

pub fn toggle_fav_stop(name: &str) {
    TOGGLED.with(|t| t.set(wall()));
    with(|a| {
        if let Some(p) = a.favs.iter().position(|x| x == name) {
            a.favs.remove(p);
        } else if a.favs.len() < 8 {
            a.favs.push(name.to_string());
        } else {
            ui::toast("8 arrêts favoris au maximum");
        }
        save_list("rouen-favs", &a.favs);
        refresh_sheet(a);
    });
}

pub fn toggle_fav_line(k: &str) {
    TOGGLED.with(|t| t.set(wall()));
    with(|a| {
        if let Some(p) = a.fav_lines.iter().position(|x| x == k) {
            a.fav_lines.remove(p);
        } else if a.fav_lines.len() < 12 {
            a.fav_lines.push(k.to_string());
        }
        save_list("rouen-flines", &a.fav_lines);
        refresh_sheet(a);
    });
}

// ---------- position ----------

pub fn locate(fly: bool) {
    let Some(w) = web_sys::window() else { return };
    let Ok(geo) = w.navigator().geolocation() else {
        ui::toast("La localisation n'est pas disponible sur cet appareil");
        return;
    };
    if fly {
        // bouton : centre sur toi puis suit tes déplacements jusqu'au prochain geste sur la carte
        with(|a| {
            a.follow_me = true;
            a.follow = false;
            a.me_pause = 0.0;
        });
        ui::set_following(true);
    }
    if let Some(m) = with(|a| a.me).flatten() {
        if fly {
            map::run(move |e| e.fly(m.lat, m.lon, Some(e.cam.zoom.max(16.0)), 650.0));
        }
    }
    thread_local! { static WATCH: RefCell<Option<i32>> = const { RefCell::new(None) }; }
    if WATCH.with(|x| x.borrow().is_some()) {
        return;
    }
    let first = std::rc::Rc::new(std::cell::Cell::new(fly));
    let ok = Closure::<dyn FnMut(web_sys::Position)>::new(move |p: web_sys::Position| {
        let c = p.coords();
        let mut me = Me { lat: c.latitude(), lon: c.longitude(), acc: c.accuracy(), hd: c.heading().filter(|h| !h.is_nan() && c.speed().unwrap_or(0.0) > 0.8), ts: wall(), v: (0.0, 0.0) };
        with(|a| {
            // vitesse : celle du GPS avec son cap, sinon déduite du relevé précédent
            let sp = c.speed().filter(|s| s.is_finite() && *s >= 0.0);
            me.v = match (sp, me.hd) {
                (Some(s), Some(h)) if s > 0.8 => (s * h.to_radians().sin(), s * h.to_radians().cos()),
                _ => a.me.map(|p| {
                    let dt = ((me.ts - p.ts) / 1000.0).max(0.3);
                    let (dx, dy) = ((me.lon - p.lon) * crate::data::KX, (me.lat - p.lat) * crate::data::KY);
                    let s = (dx * dx + dy * dy).sqrt() / dt;
                    // immobile ou saut aberrant (> 40 m/s) : pas d'extrapolation
                    if dt < 6.0 && (1.0..40.0).contains(&s) && me.acc < 60.0 { (dx / dt, dy / dt) } else { (0.0, 0.0) }
                }).unwrap_or((0.0, 0.0)),
            };
            let hd = me.hd.or(a.me.and_then(|m| m.hd));
            a.me = Some(Me { hd, ..me });
        });
        crate::more::board_check(me.lat, me.lon, me.acc, c.speed());
        if let Some(s) = web_sys::window().and_then(|w| w.local_storage().ok().flatten()) {
            let _ = s.set_item("rouen-geo", "precise");
        }
        // un itinéraire attendait ta position
        if crate::plan::waiting_for_me() {
            crate::plan::compute();
        }
        if first.get() {
            first.set(false);
            // pas de recentrage si, entre-temps, tu as bougé la carte ou ouvert un arrêt, un bus, une ligne
            if with(|a| a.follow_me).unwrap_or(false) {
                map::run(move |e| e.fly(me.lat, me.lon, Some(e.cam.zoom.max(15.5)), 650.0));
            }
        }
        map::run(move |e| e.dirty = true);
    });
    let err = Closure::<dyn FnMut(JsValue)>::new(move |_e: JsValue| {
        ui::toast("Position indisponible : active la localisation du téléphone");
    });
    let o = web_sys::PositionOptions::new();
    o.set_enable_high_accuracy(true);
    o.set_maximum_age(1000);
    if let Ok(id) = geo.watch_position_with_error_callback_and_options(ok.as_ref().unchecked_ref(), Some(err.as_ref().unchecked_ref()), &o) {
        WATCH.with(|x| *x.borrow_mut() = Some(id));
    }
    ok.forget();
    err.forget();
    // boussole : cap quand on est à l'arrêt
    let ori = Closure::<dyn FnMut(web_sys::DeviceOrientationEvent)>::new(move |ev: web_sys::DeviceOrientationEvent| {
        let abs = js_sys::Reflect::get(&ev, &"webkitCompassHeading".into()).ok().and_then(|v| v.as_f64());
        let hd = abs.or_else(|| if ev.absolute() { ev.alpha().map(|a| (360.0 - a) % 360.0) } else { None });
        if let Some(h) = hd {
            with(|a| {
                if let Some(m) = a.me.as_mut() {
                    m.hd = Some(h);
                }
            });
            map::run(move |e| e.dirty = true);
        }
    });
    let _ = w.add_event_listener_with_callback("deviceorientationabsolute", ori.as_ref().unchecked_ref());
    let _ = w.add_event_listener_with_callback("deviceorientation", ori.as_ref().unchecked_ref());
    ori.forget();
}

pub fn near_me_text() -> Option<String> {
    with(|a| {
        let m = a.me?;
        let (mut best, mut bd) = (None, 1e9);
        for (i, s) in a.net.s.iter().enumerate() {
            let d = dist(m.lat, m.lon, s.1, s.2);
            if d < bd {
                bd = d;
                best = Some(i);
            }
        }
        best.map(|i| format!("{} · {} m", a.net.s[i].0, bd.round()))
    })
    .flatten()
}


// ---------- accès pour les tests automatiques ----------

/// État lisible par les tests : véhicules à l'écran, zoom, vue de la feuille.
#[wasm_bindgen]
pub fn debug_state() -> String {
    let v = map::with(|e| {
        with(|a| {
            let vs: Vec<serde_json::Value> = a.fleet.v.values().filter_map(|o| {
                let p = e.px(o.disp.0, o.disp.1)?;
                Some(serde_json::json!({"id": o.v.id, "x": p.0, "y": p.1, "rk": o.v.rk, "hd": o.hd_disp, "lat": o.disp.0, "lon": o.disp.1}))
            }).collect();
            serde_json::json!({"ft": map::FT.with(|f| f.get()), "zoom": e.cam.zoom, "bearing": e.cam.bearing, "veh": vs, "sel": a.sel_veh, "line": a.sel_line, "stop": a.sel_stop, "me": a.me.map(|m| (m.lat, m.lon)), "me_px": if a.me_disp.ok { e.px(a.me_disp.lat, a.me_disp.lon) } else { None }, "following": a.follow_me})
        })
    }).flatten();
    v.map(|x| x.to_string()).unwrap_or_default()
}

/// Place la caméra (tests).
#[wasm_bindgen]
pub fn debug_view(lat: f64, lon: f64, zoom: f64, bearing: f64, pitch: f64) {
    unfollow_me();
    map::run(move |e| {
        let (x, y) = merc(lat, lon);
        e.cam.cx = x;
        e.cam.cy = y;
        e.cam.zoom = zoom;
        e.cam.bearing = bearing;
        e.cam.pitch = pitch;
        e.dirty = true;
    });
}

/// « Y aller » depuis une fiche d'arrêt : ouvre l'itinéraire vers cet arrêt.
pub fn route_to_stop(i: usize) {
    let p = with(|a| (a.net.s[i].0.clone(), a.net.s[i].1, a.net.s[i].2));
    if with(|a| a.plan).unwrap_or(false) {
        toggle_plan();
    }
    if let Some((name, lat, lon)) = p {
        go_to(crate::plan::Pt { label: name, lat, lon, me: false });
    }
}

/// Ouvre l'onglet Itinéraire vers un point, depuis ta position.
pub fn go_to(p: crate::plan::Pt) {
    with(|a| {
        a.sel_veh = None;
        a.sel_stop = None;
        a.sel_bike = None;
        a.sel_line = None;
        a.follow = false;
        refresh_sheet(a);
    });
    crate::plan::ST.with(|s| s.borrow_mut().from = crate::plan::Pt::me());
    ui::open_tab(ui::Tab::Route);
    crate::plan::set_dest(p);
    map::run(|e| e.dirty = true);
}

pub fn select_bike(id: &str) {
    unfollow_me();
    with(|a| {
        a.sel_veh = None;
        a.sel_stop = None;
        a.sel_bike = Some(id.to_string());
        refresh_sheet(a);
    });
}

/// Raccourcis de l'icône (?go=home, ?go=route, ?go=favs).
fn shortcut() {
    let Some(w) = web_sys::window() else { return };
    let go = w.location().search().ok().and_then(|q| web_sys::UrlSearchParams::new_with_str(&q).ok()).and_then(|p| p.get("go"));
    let Some(go) = go else { return };
    if let (Ok(h), Ok(path)) = (w.history(), w.location().pathname()) {
        let _ = h.replace_state_with_url(&JsValue::NULL, "", Some(&path));
    }
    match go.as_str() {
        "home" => {
            let h = crate::store::P.with(|p| p.borrow().places.iter().find(|x| crate::store::is_home(x)).cloned());
            match h {
                Some(h) => go_to(crate::plan::Pt { label: h.name, lat: h.lat, lon: h.lon, me: false }),
                None => {
                    ui::open_tab(ui::Tab::Trips);
                    ui::toast("Enregistre d'abord ton domicile dans Mes lieux");
                }
            }
        }
        "route" => ui::open_tab(ui::Tab::Route),
        "favs" => ui::open_tab(ui::Tab::Lines),
        _ => {}
    }
}

/// Une fiche ou un cadrage prend la main : la carte cesse de suivre ta position (sauf en guidage).
fn unfollow_me() {
    if crate::nav::on() {
        return;
    }
    let was = with(|a| std::mem::replace(&mut a.follow_me, false)).unwrap_or(false);
    if was {
        ui::set_following(false);
    }
}

/// Onglet choisi dans la barre : referme la fiche ouverte et ouvre le panneau.
/// Racine de l'appli : carte d'accueil, rien d'ouvert.
pub fn is_root() -> bool {
    let tab_home = ui::ui().map(|u| leptos::prelude::GetUntracked::get_untracked(&u.tab) == ui::Tab::Lines).unwrap_or(true);
    !crate::nav::on() && tab_home && !crate::peek::is_open() && with(|a| a.sel_veh.is_none() && a.sel_bike.is_none() && a.sel_stop.is_none() && !a.plan).unwrap_or(true)
}

/// Un cran en arrière (geste retour du téléphone).
pub fn nav_back() {
    // après le pas en arrière (et la fin d'une sortie animée), garde remise si l'on n'est pas à la racine
    let resync = wasm_bindgen::closure::Closure::once_into_js(|| crate::backnav::sync(is_root()));
    if let Some(w) = web_sys::window() {
        let _ = w.set_timeout_with_callback_and_timeout_and_arguments_0(wasm_bindgen::JsCast::unchecked_ref(&resync), 320);
    }
    if crate::nav::on() {
        // un geste retour ne coupe pas un guidage en cours par accident : il en faut deux
        thread_local! { static LAST: std::cell::Cell<f64> = const { std::cell::Cell::new(0.0) }; }
        let sim = ui::ui().map(|u| leptos::prelude::WithUntracked::with_untracked(&u.nav, |n| n.as_ref().is_some_and(|n| n.sim.is_some() || n.recap.is_some()))).unwrap_or(true);
        if sim || wall() - LAST.with(|l| l.replace(wall())) < 3000.0 {
            crate::nav::stop();
        } else {
            ui::toast("Encore un retour pour quitter le guidage");
        }
        return;
    }
    if crate::peek::is_open() {
        crate::peek::clear();
        return;
    }
    if crate::rattrape::is_open() {
        crate::rattrape::close();
        return;
    }
    let (sel, plan, focus, tab_home) = with(|a| {
        (a.sel_veh.is_some() || a.sel_bike.is_some() || (a.sel_stop.is_some() && !a.plan), a.plan, a.sel_line.is_some() || a.sel_stop.is_some(), ui::ui().map(|u| leptos::prelude::GetUntracked::get_untracked(&u.tab) == ui::Tab::Lines).unwrap_or(true))
    })
    .unwrap_or((false, false, false, true));
    if sel {
        crate::screens::leave();
    } else if plan && focus {
        plan_unstop();
    } else if plan {
        toggle_plan();
    } else if !tab_home {
        open_section(ui::Tab::Lines);
    }
}

pub fn open_section(t: ui::Tab) {
    let open = with(|a| a.sel_veh.is_some() || a.sel_stop.is_some() || a.sel_bike.is_some() || a.sel_line.is_some()).unwrap_or(false);
    if open {
        with(|a| {
            a.sel_veh = None;
            a.sel_stop = None;
            a.sel_bike = None;
            a.sel_line = None;
            a.follow = false;
            refresh_sheet(a);
        });
        map::run(|e| e.dirty = true);
    }
    ui::open_tab(t);
}

pub fn north_up() {
    map::run(|e| {
        let mut to = e.cam;
        to.bearing = 0.0;
        to.pitch = 0.0;
        e.anim_to(to, 450.0);
    });
}

pub fn zoom_by(dz: f64) {
    map::run(move |e| {
        let mut to = e.cam;
        to.zoom = (to.zoom + dz).clamp(3.0, 19.5);
        e.anim_to(to, 300.0);
    });
}

pub fn set_line_dir(i: usize) {
    with(|a| {
        a.line_dir = i;
        refresh_sheet(a);
    });
}

fn line_diagram(a: &App, k: &str, _now: f64) -> (Vec<String>, Vec<ui::LineStop>) {
    let Some(tt) = crate::timetable::get() else { return (vec![], vec![]) };
    let net = &a.net;
    // destinations classées par nombre de courses ; pour chacune, le parcours le plus long
    let mut by_head: std::collections::HashMap<i64, (usize, usize)> = std::collections::HashMap::new();
    for (pi, p) in tt.pat.iter().enumerate() {
        if p.rk != k {
            continue;
        }
        let e = by_head.entry(p.h).or_insert((pi, 0));
        e.1 += p.trips.len();
        if p.st.len() > tt.pat[e.0].st.len() {
            e.0 = pi;
        }
    }
    let mut heads: Vec<(i64, usize, usize)> = by_head.into_iter().map(|(h, (pi, n))| (h, pi, n)).collect();
    heads.sort_by(|x, y| y.2.cmp(&x.2));
    heads.truncate(4);
    let dirs: Vec<String> = heads.iter().map(|(h, _, _)| clean_head(&if *h >= 0 { net.hd.get(*h as usize).cloned().unwrap_or_default() } else { String::new() })).collect();
    let d = a.line_dir.min(heads.len().saturating_sub(1));
    let Some(&(_, pi, _)) = heads.get(d) else { return (dirs, vec![]) };
    let head = dirs.get(d).cloned().unwrap_or_default();
    let p = &tt.pat[pi];
    let mut stops: Vec<ui::LineStop> = p.st.iter().map(|&i| ui::LineStop { i, name: net.s[i].0.clone(), veh: vec![] }).collect();
    for o in a.fleet.v.values().filter(|o| o.v.rk.as_deref() == Some(k)) {
        if clean_head(&o.v.head) != head {
            continue;
        }
        if let Some(si) = o.v.stop {
            let nm = &net.s[si].0;
            if let Some(ls) = stops.iter_mut().find(|x| &x.name == nm) {
                ls.veh.push((o.v.id.clone(), o.v.num.clone()));
            }
        }
    }
    (dirs, stops)
}

pub fn set_follow_me(on: bool) {
    with(|a| a.follow_me = on);
    ui::set_following(on);
    map::run(|e| e.dirty = true);
}
