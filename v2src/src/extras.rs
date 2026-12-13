//! Réglages, gratuité du réseau, vélos Lovélo, alertes des trajets programmés, export agenda, guidage.

use crate::app::{self, hm, sleep, wall};
use crate::data::dist;
use crate::map;
use crate::plan::{self, Pt, When};
use crate::store::{self, PtRef, Trip};
use crate::timetable::{self, Leg};
use crate::ui;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::HashMap;
use wasm_bindgen::JsCast;

// ---------- réglages ----------

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Cfg {
    #[serde(default = "auto")]
    pub theme: String,
    #[serde(default)]
    pub bikes: bool,
    #[serde(default)]
    pub acc: bool,
    #[serde(default, rename = "onlyFav")]
    pub only_fav: bool,
    #[serde(default)]
    pub hide: Vec<String>,
    #[serde(default = "ten")]
    pub lead: f64,
    #[serde(default = "yes", rename = "nav3d")]
    pub nav3d: bool,
}
fn auto() -> String {
    "auto".into()
}
fn ten() -> f64 {
    10.0
}
fn yes() -> bool {
    true
}

impl Default for Cfg {
    fn default() -> Self {
        Cfg { theme: auto(), bikes: false, acc: false, only_fav: false, hide: vec![], lead: 10.0, nav3d: true }
    }
}

thread_local! {
    pub static CFG: RefCell<Cfg> = RefCell::new(load_cfg());
}

fn ls() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok().flatten()
}

fn load_cfg() -> Cfg {
    ls().and_then(|s| s.get_item("rouen-cfg").ok().flatten()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

pub fn cfg() -> Cfg {
    CFG.with(|c| c.borrow().clone())
}

pub fn set_cfg(f: impl FnOnce(&mut Cfg)) {
    let c = CFG.with(|c| {
        let mut c = c.borrow_mut();
        f(&mut c);
        c.clone()
    });
    if let Some(s) = ls() {
        // on garde les champs inconnus de l'ancienne version
        let mut v: serde_json::Value = s.get_item("rouen-cfg").ok().flatten().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_else(|| serde_json::json!({}));
        if let (Some(o), Ok(serde_json::Value::Object(n))) = (v.as_object_mut(), serde_json::to_value(&c)) {
            for (k, x) in n {
                o.insert(k, x);
            }
        }
        let _ = s.set_item("rouen-cfg", &v.to_string());
    }
    apply_theme();
    map::run(|e| e.dirty = true);
}

pub fn set_pref(spd: Option<f64>, mrg: Option<f64>) {
    if let Some(s) = ls() {
        let mut v: serde_json::Value = s.get_item("rouen-live").ok().flatten().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_else(|| serde_json::json!({}));
        if let Some(o) = v.as_object_mut() {
            if let Some(x) = spd {
                o.insert("spd".into(), x.into());
            }
            if let Some(x) = mrg {
                o.insert("mrg".into(), x.into());
            }
        }
        let _ = s.set_item("rouen-live", &v.to_string());
    }
}

pub fn is_dark() -> bool {
    match cfg().theme.as_str() {
        "dark" => true,
        "light" => false,
        _ => app::dark(),
    }
}

pub fn apply_theme() {
    let d = is_dark();
    if let Some(el) = web_sys::window().and_then(|w| w.document()).and_then(|d| d.document_element()) {
        let _ = el.set_attribute("data-theme", if d { "dark" } else { "light" });
    }
    map::run(move |e| e.set_theme(if d { crate::style::DARK } else { crate::style::LIGHT }));
}

pub fn line_shown(k: &str, favs: &[String]) -> bool {
    let c = cfg();
    if c.only_fav && !favs.is_empty() {
        return favs.iter().any(|f| f == k);
    }
    !c.hide.iter().any(|h| h == k)
}

// ---------- gratuité ----------

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Free {
    pub today: Vec<(String, bool)>,
    pub tomorrow: Vec<String>,
}

thread_local! {
    static AIR: RefCell<(Vec<String>, Vec<String>)> = const { RefCell::new((vec![], vec![])) };
}

fn iso(t: f64) -> String {
    let d = js_sys::Date::new(&t.into());
    format!("{}-{:02}-{:02}", d.get_full_year(), d.get_month() + 1, d.get_date())
}

pub async fn poll_free() {
    loop {
        let url = format!(
            "https://data.atmo-france.org/geoserver/alrt/ows?service=WFS&version=2.0.0&request=GetFeature&typeName=alrt:alrt3j&outputFormat=application/json&propertyName=etat,lib_pol,date_ech,code_zone&CQL_FILTER={}",
            "code_zone%3D%2776%27"
        );
        if let Ok(t) = crate::net::fetch_text(&url, true, 15000).await {
            let j: serde_json::Value = serde_json::from_str(&t).unwrap_or_default();
            let (td, tm) = (iso(wall()), iso(wall() + 86_400_000.0));
            let (mut a, mut b) = (vec![], vec![]);
            for f in j["features"].as_array().map(|v| v.as_slice()).unwrap_or(&[]) {
                let p = &f["properties"];
                let etat = p["etat"].as_str().unwrap_or("");
                if p["code_zone"].to_string().trim_matches('"') != "76" || etat.is_empty() || etat == "PAS DE DEPASSEMENT" {
                    continue;
                }
                let pol = match p["lib_pol"].as_str().unwrap_or("") {
                    "PM10" | "PM25" | "PM2.5" => "particules fines",
                    "O3" => "ozone",
                    "NO2" => "dioxyde d'azote",
                    "SO2" => "dioxyde de soufre",
                    x => x,
                };
                let txt = format!("Pic de pollution déclaré ({pol}) : la Métropole rend alors le réseau gratuit");
                let d = p["date_ech"].as_str().unwrap_or("");
                if d == td && a.is_empty() {
                    a.push(txt);
                } else if d == tm && b.is_empty() {
                    b.push(txt);
                }
            }
            AIR.with(|x| *x.borrow_mut() = (a, b));
            ui::set_free(free());
        }
        sleep(30 * 60_000).await;
    }
}

const FREEDAYS: &[(&str, &str)] = &[
    ("2026-11-29", "Week-end avant Noël : réseau gratuit (Métropole)"),
    ("2026-12-06", "Dimanche de décembre : réseau gratuit (Métropole)"),
    ("2026-12-13", "Dimanche de décembre : réseau gratuit (Métropole)"),
    ("2026-12-20", "Dimanche de décembre : réseau gratuit (Métropole)"),
];

/// (texte, sûr) pour aujourd'hui ; textes pour demain.
pub fn free() -> Free {
    let mut f = Free::default();
    AIR.with(|x| {
        let x = x.borrow();
        f.today.extend(x.0.iter().map(|t| (t.clone(), true)));
        f.tomorrow.extend(x.1.iter().cloned());
    });
    let now = js_sys::Date::new_0();
    if now.get_day() == 6 {
        f.today.push(("Samedi : le réseau est habituellement gratuit".into(), false));
    }
    for (t, today) in [(wall(), true), (wall() + 86_400_000.0, false)] {
        let d = js_sys::Date::new(&t.into());
        let k = iso(t);
        if let Some((_, txt)) = FREEDAYS.iter().find(|x| x.0 == k) {
            if today {
                f.today.push((txt.to_string(), true));
            } else {
                f.tomorrow.push(txt.to_string());
            }
        } else if d.get_day() == 0 && d.get_month() == 11 && d.get_date() <= 24 {
            let txt = "Dimanche de décembre : le réseau est habituellement gratuit avant Noël".to_string();
            if today {
                f.today.push((txt, false));
            } else {
                f.tomorrow.push(txt);
            }
        }
    }
    // annonces du réseau qui parlent de gratuité
    app::with(|a| {
        for al in &a.rt.alerts {
            let t = crate::ui::fold(&format!("{} {}", al.head, al.desc));
            if t.contains("gratuit") && al.per.iter().any(|p| (p.0 == 0.0 || p.0 <= wall()) && (p.1 == 0.0 || wall() < p.1)) {
                f.today.push((al.head.clone(), true));
            }
        }
    });
    f
}

// ---------- vélos Lovélo ----------

#[derive(Clone, Debug, Default)]
pub struct Bike {
    pub id: String,
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    pub bikes: Option<u32>,
    pub docks: u32,
    pub ok: bool,
    pub uri: String,
}

thread_local! {
    pub static BK: RefCell<HashMap<String, Bike>> = RefCell::new(HashMap::new());
    static BK_AT: RefCell<f64> = const { RefCell::new(0.0) };
}

const GBFS: &str = "https://gbfs.urbansharing.com/lovelolibreservice.fr/";

fn tcase(s: &str) -> String {
    let low = s.to_lowercase();
    let mut o = String::new();
    let mut up = true;
    for c in low.chars() {
        if up {
            o.extend(c.to_uppercase());
        } else {
            o.push(c);
        }
        up = matches!(c, ' ' | '\'' | '’' | '(' | '-');
    }
    o.replace(" De ", " de ").replace(" Du ", " du ").replace(" Des ", " des ").replace(" La ", " la ").replace(" Le ", " le ").replace(" Les ", " les ").replace(" Et ", " et ")
}

pub async fn poll_bikes() {
    loop {
        if cfg().bikes && !web_sys::window().and_then(|w| w.document()).map(|d| d.hidden()).unwrap_or(false) {
            let need_info = BK_AT.with(|t| wall() - *t.borrow() > 6.0 * 3_600_000.0);
            if need_info {
                if let Ok(t) = crate::net::fetch_text(&format!("{GBFS}station_information.json"), false, 15000).await {
                    let j: serde_json::Value = serde_json::from_str(&t).unwrap_or_default();
                    BK.with(|b| {
                        let mut b = b.borrow_mut();
                        for s in j["data"]["stations"].as_array().map(|v| v.as_slice()).unwrap_or(&[]) {
                            let (Some(lat), Some(lon)) = (s["lat"].as_f64(), s["lon"].as_f64()) else { continue };
                            let id = s["station_id"].to_string().trim_matches('"').to_string();
                            let name = s["name"].as_str().unwrap_or("");
                            let name = name.split_once(" - ").filter(|x| x.0.chars().all(|c| c.is_ascii_digit())).map(|x| x.1).unwrap_or(name);
                            let uri = s["rental_uris"]["android"].as_str().filter(|u| u.starts_with("lovelolibreservice://")).unwrap_or("").to_string();
                            let o = b.entry(id.clone()).or_default();
                            o.id = id;
                            o.name = tcase(name);
                            o.lat = lat;
                            o.lon = lon;
                            o.uri = uri;
                        }
                    });
                    BK_AT.with(|t| *t.borrow_mut() = wall());
                }
            }
            if let Ok(t) = crate::net::fetch_text(&format!("{GBFS}station_status.json"), true, 15000).await {
                let j: serde_json::Value = serde_json::from_str(&t).unwrap_or_default();
                BK.with(|b| {
                    let mut b = b.borrow_mut();
                    for s in j["data"]["stations"].as_array().map(|v| v.as_slice()).unwrap_or(&[]) {
                        let id = s["station_id"].to_string().trim_matches('"').to_string();
                        if let Some(o) = b.get_mut(&id) {
                            o.bikes = s["num_bikes_available"].as_u64().map(|x| x as u32);
                            o.docks = s["num_docks_available"].as_u64().unwrap_or(0) as u32;
                            o.ok = s["is_installed"].as_bool().unwrap_or(s["is_installed"].as_u64() == Some(1)) && s["is_renting"].as_bool().unwrap_or(s["is_renting"].as_u64() == Some(1));
                        }
                    }
                });
                map::run(|e| e.dirty = true);
            }
        }
        sleep(60_000).await;
    }
}

// ---------- trajets programmés ----------

pub fn resolve(p: &PtRef) -> Option<Pt> {
    if p.me {
        let m = app::with(|a| a.me).flatten()?;
        return Some(Pt { label: "Ma position".into(), lat: m.lat, lon: m.lon, me: true });
    }
    if let Some(id) = &p.place {
        return store::P.with(|s| s.borrow().places.iter().find(|x| &x.id == id).map(|x| Pt { label: x.name.clone(), lat: x.lat, lon: x.lon, me: false }));
    }
    Some(Pt { label: p.label.clone().unwrap_or_else(|| "Point choisi".into()), lat: p.lat?, lon: p.lon?, me: false })
}

pub fn pt_label(p: &PtRef) -> String {
    resolve(p).map(|x| x.label).unwrap_or_else(|| if p.me { "Ma position".into() } else { "Lieu introuvable".into() })
}

/// Prochaine occurrence d'un trajet (ms).
pub fn next_occ(t: &Trip, now: f64) -> Option<f64> {
    let (h, m) = (t.time[0..2].parse::<f64>().ok()?, t.time[3..5].parse::<f64>().ok()?);
    for k in 0..8 {
        let d = js_sys::Date::new(&(now + k as f64 * 86_400_000.0).into());
        d.set_hours(h as u32);
        d.set_minutes(m as u32);
        d.set_seconds(0);
        d.set_milliseconds(0);
        if t.days.contains(&d.get_day()) && d.get_time() > now - 5.0 * 60000.0 {
            return Some(d.get_time());
        }
    }
    None
}

#[derive(Clone)]
pub struct TripPlan {
    pub occ: f64,
    pub ready: Option<f64>,
    pub arr: Option<f64>,
    pub line: String,
    pub dep: Option<f64>,
    pub exit: f64,
    pub err: String,
}

thread_local! {
    static PCACHE: RefCell<HashMap<String, (f64, TripPlan)>> = RefCell::new(HashMap::new());
    static SENT: RefCell<HashMap<String, (bool, f64)>> = RefCell::new(HashMap::new());
}

/// Dernier départ pour arriver à l'heure voulue (moins la marge), mis en cache.
pub fn trip_plan(t: &Trip, force: bool) -> Option<TripPlan> {
    let now = wall();
    let occ = next_occ(t, now)?;
    let k = format!("{}|{}", t.id, occ);
    let near = occ - now < 4.0 * 3_600_000.0;
    if !force {
        if let Some((at, p)) = PCACHE.with(|c| c.borrow().get(&k).cloned()) {
            if now - at < if near { 20000.0 } else { 900_000.0 } {
                return Some(p);
            }
        }
    }
    let (Some(a), Some(b)) = (resolve(&t.a), resolve(&t.b)) else {
        return Some(TripPlan { occ, ready: None, arr: None, line: String::new(), dep: None, exit: 0.0, err: if t.a.me { "En attente de ta position".into() } else { "Lieu introuvable".into() } });
    };
    let exit = t.a.place.as_ref().and_then(|id| store::P.with(|s| s.borrow().places.iter().find(|x| &x.id == id).map(|x| x.exit))).unwrap_or(0.0);
    let res = plan::solve((a.lat, a.lon), (b.lat, b.lon), When::Arr(occ - t.margin * 60000.0), now);
    let p = match res.first() {
        Some(j) => {
            let (spd, _) = plan::prefs();
            let (leave, _) = plan::leave_of(j, occ - 3.0 * 3_600_000.0, spd);
            let tt = timetable::get();
            let first = j.legs.iter().find_map(|l| if let Leg::Ride { pi, dep, .. } = l { Some((*pi, *dep)) } else { None });
            let line = first.and_then(|(pi, _)| tt.as_ref().and_then(|tt| app::with(|a| a.net.r.get(&tt.pat[pi].rk).map(|r| r.n.clone())).flatten())).unwrap_or_else(|| "à pied".into());
            TripPlan { occ, ready: Some(leave - exit * 60000.0), arr: Some(j.arr), line, dep: first.map(|f| f.1), exit, err: String::new() }
        }
        None => TripPlan { occ, ready: None, arr: None, line: String::new(), dep: None, exit, err: "Aucun trajet trouvé".into() },
    };
    PCACHE.with(|c| c.borrow_mut().insert(k, (now, p.clone())));
    Some(p)
}

pub fn notify(title: &str, body: &str) {
    if web_sys::Notification::permission() == web_sys::NotificationPermission::Granted {
        let o = web_sys::NotificationOptions::new();
        o.set_body(body);
        o.set_tag(&format!("rouen-{title}"));
        let _ = web_sys::Notification::new_with_options(title, &o);
    }
    ui::toast(&format!("{title} · {body}"));
    if let Some(w) = web_sys::window() {
        let _ = w.navigator().vibrate_with_pattern(&js_sys::Array::of3(&250.into(), &120.into(), &250.into()));
    }
}

pub fn ask_notif() {
    if web_sys::Notification::permission() == web_sys::NotificationPermission::Default {
        let _ = web_sys::Notification::request_permission();
    }
}

pub async fn check_trips_loop() {
    loop {
        sleep(30_000).await;
        let trips = store::P.with(|p| p.borrow().trips.clone());
        let now = wall();
        for t in trips.iter().filter(|t| t.on) {
            let Some(p) = trip_plan(t, false) else { continue };
            let Some(ready) = p.ready else { continue };
            let k = format!("{}|{}", t.id, p.occ);
            let s = SENT.with(|s| s.borrow().get(&k).copied());
            match s {
                None if now >= ready - t.lead * 60000.0 && now < ready => {
                    let mins = ((ready - now) / 60000.0).round().max(1.0);
                    notify(
                        &format!("{} : départ dans {mins} min", t.name),
                        &format!("Sois prêt·e à {}{}. {} à {}, arrivée {}.", hm(ready), if p.exit > 0.0 { format!(" ({} min pour sortir)", p.exit) } else { String::new() }, p.line, p.dep.map(hm).unwrap_or_default(), p.arr.map(hm).unwrap_or_default()),
                    );
                    SENT.with(|s| s.borrow_mut().insert(k, (true, ready)));
                }
                Some((true, r0)) if (ready - r0).abs() >= 120_000.0 && now < ready => {
                    notify(&format!("{} : horaire modifié", t.name), &format!("Nouveau départ : {} ({}).", hm(ready), if ready > r0 { "tu as un peu plus de temps" } else { "avance ton départ" }));
                    SENT.with(|s| s.borrow_mut().insert(k, (true, ready)));
                }
                _ => {}
            }
        }
    }
}

/// Fichier agenda (.ics) répété les jours choisis.
pub fn ics(t: &Trip) {
    let days = ["SU", "MO", "TU", "WE", "TH", "FR", "SA"];
    let by: Vec<&str> = t.days.iter().filter_map(|d| days.get(*d as usize).copied()).collect();
    let Some(occ) = next_occ(t, wall()) else { return };
    let p = trip_plan(t, true);
    let start = p.as_ref().and_then(|p| p.ready).unwrap_or(occ - 30.0 * 60000.0);
    let f = |ms: f64| {
        let d = js_sys::Date::new(&ms.into());
        format!("{}{:02}{:02}T{:02}{:02}00", d.get_full_year(), d.get_month() + 1, d.get_date(), d.get_hours(), d.get_minutes())
    };
    let esc = |s: &str| s.replace('\\', "\\\\").replace(',', "\\,").replace(';', "\\;").replace('\n', " ");
    let body = format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Rouen en direct//FR\r\nBEGIN:VEVENT\r\nUID:{}@rouen-en-direct\r\nDTSTAMP:{}\r\nDTSTART:{}\r\nDTEND:{}\r\nRRULE:FREQ=WEEKLY;BYDAY={}\r\nSUMMARY:{}\r\nDESCRIPTION:{}\r\nBEGIN:VALARM\r\nTRIGGER:-PT{}M\r\nACTION:DISPLAY\r\nDESCRIPTION:{}\r\nEND:VALARM\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
        esc(&t.id),
        f(wall()),
        f(start),
        f(occ),
        by.join(","),
        esc(&format!("Trajet : {}", t.name)),
        esc(&format!("{} → {} · arrivée voulue {}", pt_label(&t.a), pt_label(&t.b), t.time)),
        t.lead as i64,
        esc(&t.name)
    );
    let parts = js_sys::Array::of1(&body.into());
    let o = web_sys::BlobPropertyBag::new();
    o.set_type("text/calendar");
    let Ok(blob) = web_sys::Blob::new_with_str_sequence_and_options(&parts, &o) else { return };
    let Ok(url) = web_sys::Url::create_object_url_with_blob(&blob) else { return };
    if let Some(a) = web_sys::window().and_then(|w| w.document()).and_then(|d| d.create_element("a").ok()).and_then(|e| e.dyn_into::<web_sys::HtmlAnchorElement>().ok()) {
        a.set_href(&url);
        a.set_download(&format!("{}.ics", t.name.chars().filter(|c| c.is_alphanumeric() || *c == ' ').collect::<String>()));
        a.click();
    }
    let _ = web_sys::Url::revoke_object_url(&url);
}

// ---------- guidage pas à pas ----------

thread_local! {
    pub static NAV: RefCell<Option<Nav>> = const { RefCell::new(None) };
}

#[derive(Clone)]
pub struct Nav {
    /// étapes : (texte, point visé lat/lon, heure prévue)
    pub steps: Vec<(String, (f64, f64), Option<f64>)>,
    pub cur: usize,
    pub arr: f64,
}

thread_local! {
    static NAV_DONE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub fn nav_start() {
    NAV_DONE.with(|d| d.set(false));
    let steps = plan::ST.with(|s| {
        let s = s.borrow();
        let j = s.res.get(s.sel?)?.clone();
        let to = s.to.clone()?;
        let tt = timetable::get()?;
        app::with(|a| {
            let net = &a.net;
            let mut v = vec![];
            for l in &j.legs {
                match l {
                    Leg::WalkStart { to: st, .. } => v.push((format!("Marche jusqu'à l'arrêt {}", net.s[*st].0), (net.s[*st].1, net.s[*st].2), None)),
                    Leg::Walk { to: st, .. } => v.push((format!("Rejoins à pied l'arrêt {}", net.s[*st].0), (net.s[*st].1, net.s[*st].2), None)),
                    Leg::Ride { pi, j: jj, dep, arr, .. } => {
                        let p = &tt.pat[*pi];
                        let n = net.r.get(&p.rk).map(|r| r.n.clone()).unwrap_or_default();
                        let head = app::clean_head(&if p.h >= 0 { net.hd.get(p.h as usize).cloned().unwrap_or_default() } else { String::new() });
                        let s2 = p.st[*jj];
                        v.push((format!("Prends {n} vers {head} à {}", hm(*dep)), (net.s[s2].1, net.s[s2].2), Some(*arr)));
                        v.push((format!("Descends à {}", net.s[s2].0), (net.s[s2].1, net.s[s2].2), Some(*arr)));
                    }
                    Leg::WalkEnd { .. } => v.push((format!("Marche jusqu'à {}", to.label), (to.lat, to.lon), Some(j.arr))),
                }
            }
            Some((v, j.arr))
        })
        .flatten()
    });
    let Some((steps, arr)) = steps else { return };
    NAV.with(|n| *n.borrow_mut() = Some(Nav { steps, cur: 0, arr }));
    app::locate(false);
    app::set_follow_me(true);
    ui::set_nav(nav_view());
}

pub fn nav_stop() {
    NAV.with(|n| *n.borrow_mut() = None);
    app::set_follow_me(false);
    map::run(|e| {
        let mut to = e.cam;
        to.pitch = 0.0;
        to.bearing = 0.0;
        e.anim_to(to, 500.0);
    });
    ui::set_nav(None);
}

/// Avance d'étape quand on approche du point visé ; renvoie la vue du bandeau.
pub fn nav_tick() -> Option<ui::NavView> {
    // arrivée : le moment reste affiché 6 s puis le guidage s'arrête
    if let Some(v) = nav_view().filter(|v| v.arrived) {
        let first = NAV_DONE.with(|d| d.replace(true)) == false;
        if first {
            wasm_bindgen_futures::spawn_local(async {
                sleep(6000).await;
                nav_stop();
            });
        }
        return Some(v);
    }
    let me = app::with(|a| a.me).flatten();
    NAV.with(|n| {
        let mut n = n.borrow_mut();
        let nav = n.as_mut()?;
        // détecté à bord : l'étape « Prends … » est faite
        if crate::more::on_board().is_some() && nav.steps.get(nav.cur).map(|s| s.0.starts_with("Prends")).unwrap_or(false) {
            nav.cur += 1;
        }
        if let Some(m) = me {
            while nav.cur + 1 < nav.steps.len() {
                let (_, p, _) = nav.steps[nav.cur];
                if dist(m.lat, m.lon, p.0, p.1) < 35.0 {
                    nav.cur += 1;
                } else {
                    break;
                }
            }
        }
        None::<()>
    });
    nav_view()
}

pub fn nav_view() -> Option<ui::NavView> {
    let me = app::with(|a| a.me).flatten();
    NAV.with(|n| {
        let n = n.borrow();
        let nav = n.as_ref()?;
        let (t, p, _) = nav.steps.get(nav.cur)?.clone();
        let d = me.map(|m| dist(m.lat, m.lon, p.0, p.1));
        let last = nav.cur + 1 == nav.steps.len();
        let arrived = last && d.map(|d| d < 30.0).unwrap_or(false);
        if arrived {
            return Some(ui::NavView { arrived: true, text: "Tu es arrivé·e".into(), dist: String::new(), arr: hm(nav.arr), step: nav.steps.len(), total: nav.steps.len() });
        }
        Some(ui::NavView { arrived: false, text: t, dist: d.map(|d| if d > 950.0 { format!("{:.1} km", d / 1000.0) } else { format!("{} m", (d / 10.0).round() * 10.0) }).unwrap_or_default(), arr: hm(nav.arr), step: nav.cur + 1, total: nav.steps.len() })
    })
}

pub fn nav_on() -> bool {
    NAV.with(|n| n.borrow().is_some())
}
