//! État de l'appli : données du réseau, véhicules, sélection, position ; dessine ses calques sur la carte.

use crate::camera::{merc, meters_per_unit};
use crate::data::{badge_bg, css, dist, group, hex, kind, short_name, txt, Group, Kind, Net};
use crate::live::{self, Fleet};
use crate::map::{self, to_ref, Engine, SPR_STRIDE};
use crate::ribbons;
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
}

pub struct App {
    pub net: Net,
    pub fleet: Fleet,
    pub sel_line: Option<String>,
    pub sel_veh: Option<String>,
    pub sel_stop: Option<usize>,
    pub follow: bool,
    pub me: Option<Me>,
    pub pos_ts: f64,
    pub pos_ok: f64,
    pub fails: u32,
    rib_key: String,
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
            net,
            fleet: Fleet::default(),
            sel_line: None,
            sel_veh: None,
            sel_stop: None,
            follow: false,
            me: None,
            pos_ts: 0.0,
            pos_ok: 0.0,
            fails: 0,
            rib_key: String::new(),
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
    wasm_bindgen_futures::spawn_local(poll_positions());
    if web_sys::window().and_then(|w| w.local_storage().ok().flatten()).and_then(|s| s.get_item("rouen-geo").ok().flatten()).as_deref() == Some("precise") {
        locate(false);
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
                        if ts != a.pos_ts {
                            a.pos_ts = ts;
                            a.fleet.ingest(list, &a.net, wall());
                            refresh_sheet(a);
                        }
                        a.pos_ok = wall();
                        a.fails = 0;
                        let w = a.pos_ts + 10000.0 - wall() - 1200.0;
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
                ui::set_status(&format!("En direct · {age} s"), "ok");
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
        let moved = a.fleet.step(&a.net, wall(), dt, reduce_motion());
        // réseau : reconstruit quand le zoom ou la sélection change, une fois le geste fini
        let z = (e.cam.zoom * 2.0).round() / 2.0;
        let key = format!("{z}|{:?}|{}", a.sel_line, theme_dark);
        if key != a.rib_key && !e.animating() {
            a.rib_key = key;
            let stl = ribbons::Style { dim: a.sel_stop.is_some(), focus: a.sel_line.clone() };
            let (v, c, i, hw) = ribbons::build(&a.net, z, &|_| true, &stl);
            let land = e.theme.land;
            e.set_overlay(0, &v, &c, &i, hw, Some([land[0] as f32 / 255.0, land[1] as f32 / 255.0, land[2] as f32 / 255.0, 1.0]));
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
    let show_stops = z >= 14.2 || a.sel_line.is_some() && z >= 12.5;
    if show_stops {
        let line_stops: Option<std::collections::HashSet<usize>> = a.sel_line.as_ref().and_then(|k| a.net.r.get(k)).map(|r| r.st.iter().copied().collect());
        let rcol = a.sel_line.as_ref().and_then(|k| a.net.r.get(k)).map(|r| hex(&r.c)).unwrap_or(if dark { [0x8a, 0x94, 0xa3] } else { [0x6b, 0x75, 0x82] });
        let size = (7.0 + (z - 14.0).clamp(0.0, 3.0) * 1.6) as f32;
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
            let sz = if sel { size * 1.6 } else { size };
            push(&mut screen, (p.0 as f32, p.1 as f32), (sz, sz), 0.0, [0.0; 4], premul(rcol, 1.0), 5.0);
            if (z >= 16.0 || line_stops.is_some() && z >= 14.5 || sel) && seen_names.insert(s.0.as_str()) {
                named.push((p.0, p.1, i));
            }
        }
        let lc = e.theme.label;
        let col = format!("rgb({},{},{})", lc[0], lc[1], lc[2]);
        let halo = if dark { "rgba(15,17,20,0.94)" } else { "rgba(255,255,255,0.94)" };
        let boxes: Vec<[f64; 4]> = e.label_boxes().to_vec();
        for (x, y, i) in named.into_iter().take(80) {
            let Some(sl) = e.atlas.text(&a.net.s[i].0, 12.0, 600, &col, halo) else { continue };
            let (lx, ly) = (x + 8.0 + sl.w as f64 / 2.0, y);
            let b = [lx - sl.w as f64 / 2.0, ly - sl.h as f64 / 2.0, lx + sl.w as f64 / 2.0, ly + sl.h as f64 / 2.0];
            let hit = |o: &[f64; 4]| !(b[2] < o[0] || b[0] > o[2] || b[3] < o[1] || b[1] > o[3]);
            if a.stop_boxes.iter().any(hit) || boxes.iter().any(hit) {
                continue;
            }
            a.stop_boxes.push(b);
            push(&mut screen, (lx as f32, ly as f32), (sl.w, sl.h), 0.0, sl.uv, [1.0; 4], 0.0);
        }
    }
    // véhicules : silhouette vue du dessus (tourne avec le cap), pastille de ligne toujours droite
    let body_scale = ((z - 11.0) / 3.0).clamp(0.5, 1.0) * if z > 16.0 { 1.0 + ((z - 16.0) * 0.18).min(0.5) } else { 1.0 };
    let mut vs: Vec<&live::Veh> = a.fleet.v.values().collect();
    // le véhicule choisi et la ligne choisie au-dessus
    vs.sort_by_key(|o| (a.sel_veh.as_deref() == Some(o.v.id.as_str()), o.v.rk.is_some() && o.v.rk == a.sel_line));
    let mut badges: Vec<[f64; 4]> = vec![];
    let mut badge_list: Vec<((f64, f64), crate::atlas::Slot, f64)> = vec![];
    for o in vs.into_iter().rev() {
        let Some(p) = e.px(o.disp.0, o.disp.1) else { continue };
        if !inview(p, 60.0) {
            continue;
        }
        let r = o.v.rk.as_ref().and_then(|k| a.net.r.get(k));
        let is_sel = a.sel_veh.as_deref() == Some(o.v.id.as_str());
        let faded = a.sel_line.is_some() && o.v.rk != a.sel_line && !is_sel;
        let stale = o.v.ts > 0.0 && wall() - o.v.ts > 300_000.0;
        let alpha = if faded { 0.28 } else if stale { 0.55 } else { 1.0 };
        let c = r.map(|r| hex(&r.c)).unwrap_or([0x77, 0x77, 0x77]);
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
        if (z >= 12.6 || is_sel) && !faded {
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
    // ta position
    if let Some(m) = a.me {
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
    let hit = with(|a| {
        // véhicule le plus proche du doigt
        let mut best: Option<(f64, String)> = None;
        for o in a.fleet.v.values() {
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
        Some(Pick::None)
    })
    .flatten();
    match hit {
        Some(Pick::Veh(id)) => select_vehicle(&id, false),
        Some(Pick::Stop(i)) => select_stop(i),
        _ => {
            if with(|a| a.sel_veh.is_some() || a.sel_stop.is_some()).unwrap_or(false) {
                back();
            }
        }
    }
    e.dirty = true;
}

enum Pick {
    Veh(String),
    Stop(usize),
    None,
}

pub fn select_line(k: &str) {
    with(|a| {
        a.sel_line = Some(k.to_string());
        a.sel_veh = None;
        a.sel_stop = None;
        a.follow = false;
        refresh_sheet(a);
    });
    // cadrer la ligne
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
    let pos = with(|a| {
        let p = a.fleet.v.get(id)?.disp;
        a.sel_veh = Some(id.to_string());
        a.sel_stop = None;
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
    with(|a| {
        if a.sel_veh.is_some() || a.sel_stop.is_some() {
            a.sel_veh = None;
            a.sel_stop = None;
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

fn clean_head(h: &str) -> String {
    // retire la commune en capitales à la fin (« Stade Diochon PETIT-QUEVILLY » → « Stade Diochon »)
    let words: Vec<&str> = h.split(' ').collect();
    let mut end = words.len();
    while end > 1 {
        let w = words[end - 1];
        if w.chars().count() >= 2 && w.chars().all(|c| c.is_uppercase() || c == '-' || c == '\'' || c == '’') {
            end -= 1;
        } else {
            break;
        }
    }
    words[..end].join(" ")
}

fn refresh_sheet_light(a: &mut App) {
    if a.sel_veh.is_some() {
        refresh_sheet(a);
    }
}

pub fn refresh_sheet(a: &mut App) {
    let net = &a.net;
    let view = if let Some(o) = a.sel_veh.as_ref().and_then(|id| a.fleet.v.get(id)) {
        let r = o.v.rk.as_ref().and_then(|k| net.r.get(k));
        let k = kind(r);
        let stop = o.v.stop.map(|i| net.s[i].0.clone());
        let at = match (o.v.status.as_str(), stop) {
            ("STOPPED_AT", Some(s)) => format!("À l'arrêt {s}"),
            (_, Some(s)) => format!("Prochain arrêt : {s}"),
            _ => String::new(),
        };
        View::Veh(VehView {
            id: o.v.id.clone(),
            line: r.map(|r| r.n.clone()).unwrap_or_else(|| "Ligne inconnue".into()),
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
            stale: o.v.ts > 0.0 && wall() - o.v.ts > 300_000.0,
        })
    } else if let Some(i) = a.sel_stop {
        let gr = net.stop_group(i);
        let set: std::collections::HashSet<usize> = gr.iter().copied().collect();
        let mut lines: Vec<LineRow> = line_rows(net).into_iter().filter(|l| net.r[&l.key].st.iter().any(|s| set.contains(s))).collect();
        lines.dedup_by(|x, y| x.key == y.key);
        let kinds: Vec<Kind> = lines.iter().map(|l| kind(net.r.get(&l.key))).collect();
        let img = if kinds.iter().any(|k| matches!(k, Kind::Metro | Kind::Teor)) { "station-tram" } else { "abribus" };
        let near: Vec<(String, String, String, String)> = a
            .fleet
            .v
            .values()
            .filter(|o| o.v.stop.map(|s| set.contains(&s)).unwrap_or(false))
            .filter_map(|o| {
                let r = net.r.get(o.v.rk.as_ref()?)?;
                Some((short_name(r), css(badge_bg(r)), css(txt(r)), if o.v.status == "STOPPED_AT" { format!("À quai · {}", clean_head(&o.v.head)) } else { format!("En approche · {}", clean_head(&o.v.head)) }))
            })
            .collect();
        View::Stop(StopView { name: net.s[i].0.clone(), lines, img, access: gr.iter().any(|g| net.wa.contains(g)), near })
    } else if let Some(k) = a.sel_line.as_ref() {
        let r = &net.r[k];
        let n = a.fleet.v.values().filter(|o| o.v.rk.as_deref() == Some(k.as_str())).count();
        let mut vs: Vec<(String, String, String)> = a.fleet.v.values().filter(|o| o.v.rk.as_deref() == Some(k.as_str())).map(|o| (o.v.id.clone(), clean_head(&o.v.head), o.v.stop.map(|i| net.s[i].0.clone()).unwrap_or_default())).collect();
        vs.sort();
        View::Line(ui::LineView { key: k.clone(), name: r.n.clone(), label: r.l.replace(" <> ", " ↔ "), bg: css(badge_bg(r)), fg: css(txt(r)), count: n, vehicles: vs, kind_img: match kind(Some(r)) {
            Kind::Metro => "tram",
            Kind::Teor => "teor",
            _ => "bus",
        } })
    } else {
        View::Home
    };
    ui::set_view(view);
}

// ---------- position ----------

pub fn locate(fly: bool) {
    let Some(w) = web_sys::window() else { return };
    let Ok(geo) = w.navigator().geolocation() else {
        ui::toast("La localisation n'est pas disponible sur cet appareil");
        return;
    };
    if let Some(m) = with(|a| a.me).flatten() {
        if fly {
            map::run(move |e| e.fly(m.lat, m.lon, Some(e.cam.zoom.max(15.5)), 650.0));
        }
    }
    thread_local! { static WATCH: RefCell<Option<i32>> = const { RefCell::new(None) }; }
    if WATCH.with(|x| x.borrow().is_some()) {
        return;
    }
    let first = std::rc::Rc::new(std::cell::Cell::new(fly));
    let ok = Closure::<dyn FnMut(web_sys::Position)>::new(move |p: web_sys::Position| {
        let c = p.coords();
        let me = Me { lat: c.latitude(), lon: c.longitude(), acc: c.accuracy(), hd: c.heading().filter(|h| !h.is_nan() && c.speed().unwrap_or(0.0) > 0.8), ts: wall() };
        with(|a| {
            let hd = me.hd.or(a.me.and_then(|m| m.hd));
            a.me = Some(Me { hd, ..me });
        });
        if let Some(s) = web_sys::window().and_then(|w| w.local_storage().ok().flatten()) {
            let _ = s.set_item("rouen-geo", "precise");
        }
        if first.get() {
            first.set(false);
            map::run(move |e| e.fly(me.lat, me.lon, Some(e.cam.zoom.max(15.5)), 650.0));
        }
        map::run(move |e| e.dirty = true);
    });
    let err = Closure::<dyn FnMut(JsValue)>::new(move |_e: JsValue| {
        ui::toast("Position indisponible : active la localisation du téléphone");
    });
    let o = web_sys::PositionOptions::new();
    o.set_enable_high_accuracy(true);
    o.set_maximum_age(5000);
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
                Some(serde_json::json!({"id": o.v.id, "x": p.0, "y": p.1, "rk": o.v.rk, "hd": o.hd_disp}))
            }).collect();
            serde_json::json!({"zoom": e.cam.zoom, "bearing": e.cam.bearing, "veh": vs, "sel": a.sel_veh, "line": a.sel_line, "stop": a.sel_stop, "me": a.me.map(|m| (m.lat, m.lon))})
        })
    }).flatten();
    v.map(|x| x.to_string()).unwrap_or_default()
}

/// Place la caméra (tests).
#[wasm_bindgen]
pub fn debug_view(lat: f64, lon: f64, zoom: f64, bearing: f64, pitch: f64) {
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
