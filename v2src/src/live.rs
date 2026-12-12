//! Positions en direct des véhicules : lecture du flux, rapprochement avec les tracés, glissement fluide.

use crate::data::{dist, key, Net};
use crate::rt::Rt;
use serde_json::Value;
use std::collections::HashMap;

#[derive(Clone, Debug, Default)]
pub struct Info {
    pub id: String,
    pub num: String,
    pub rk: Option<String>,
    pub tk: String,
    pub head: String,
    pub shape: Option<usize>,
    pub stop: Option<usize>,
    pub status: String,
    pub occ: &'static str,
    pub acc: bool,
    pub ts: f64,
    pub bear: Option<f64>,
    pub lat: f64,
    pub lon: f64,
}

#[derive(Clone, Copy)]
struct Glide {
    p0: (f64, f64),
    d0: Option<f64>,
    sh: Option<usize>,
    t0: f64,
    dur: f64,
}

pub struct Veh {
    pub v: Info,
    pub disp: (f64, f64),
    tgt: (f64, f64),
    pub hd: Option<f64>,
    /// cap affiché, lissé
    pub hd_disp: Option<f64>,
    gl: Option<Glide>,
    g_d: Option<f64>,
    last_d: Option<f64>,
}

fn occ(s: &str) -> &'static str {
    match s {
        "EMPTY" => "Vide",
        "MANY_SEATS_AVAILABLE" => "Beaucoup de places",
        "FEW_SEATS_AVAILABLE" => "Peu de places",
        "STANDING_ROOM_ONLY" => "Places debout",
        "CRUSHED_STANDING_ROOM_ONLY" => "Très chargé",
        "FULL" => "Complet",
        "NOT_ACCEPTING_PASSENGERS" => "Ne prend pas de voyageurs",
        _ => "",
    }
}

fn s(v: &Value) -> String {
    match v {
        Value::String(x) => x.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

fn f(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(x) => x.parse().ok(),
        _ => None,
    }
}

/// Lit `vehicle-positions.json` (GTFS-RT en JSON).
pub fn parse(j: &Value, net: &Net) -> (f64, Vec<Info>) {
    let ts_feed = f(&j["header"]["timestamp"]).unwrap_or(0.0) * 1000.0;
    let mut out = vec![];
    let Some(ents) = j["entity"].as_array() else { return (ts_feed, out) };
    for e in ents {
        let ve = &e["vehicle"];
        let (Some(lat), Some(lon)) = (f(&ve["position"]["latitude"]), f(&ve["position"]["longitude"])) else { continue };
        if !(lat > 48.9 && lat < 50.0 && lon > 0.3 && lon < 1.9) {
            continue;
        }
        let tr = &ve["trip"];
        let mut id = s(&ve["vehicle"]["id"]);
        if id.is_empty() {
            id = s(&e["id"]);
        }
        if id.is_empty() {
            continue;
        }
        crate::rt::cut(&mut id, 40);
        let rk0 = key(&s(&tr["routeId"])).to_string();
        let rk = net.r.contains_key(&rk0).then_some(rk0);
        let tk = key(&s(&tr["tripId"])).to_string();
        let ti = net.t.get(&tk).copied();
        let dir = f(&tr["directionId"]).map(|d| d as usize);
        let shape = match (ti, rk.as_ref()) {
            (Some(ti), Some(rk)) if net.r[rk].s.contains(&ti.0) => Some(ti.0),
            _ => None,
        };
        let head = match (shape, ti, rk.as_ref(), dir) {
            (Some(_), Some(ti), _, _) => net.hd.get(ti.1).cloned().unwrap_or_default(),
            (_, _, Some(rk), Some(d)) if d < 2 => net.r[rk].h.get(d).cloned().unwrap_or_default(),
            _ => String::new(),
        };
        let b = f(&ve["position"]["bearing"]);
        out.push(Info {
            num: id.rsplit(':').next().unwrap_or(&id).to_string(),
            id,
            rk,
            tk,
            head,
            shape,
            stop: net.sid.get(key(&s(&ve["stopId"]))).copied(),
            status: s(&ve["currentStatus"]),
            occ: occ(&s(&ve["occupancyStatus"])),
            acc: s(&ve["vehicle"]["wheelchairAccessible"]) == "WHEELCHAIR_ACCESSIBLE",
            ts: f(&ve["timestamp"]).unwrap_or(0.0) * 1000.0,
            bear: b.map(|b| ((b / 10.0).round() * 10.0) % 360.0),
            lat,
            lon,
        });
    }
    (ts_feed, out)
}

#[derive(Default)]
pub struct Fleet {
    pub v: HashMap<String, Veh>,
    last_tgt: f64,
    /// distances des arrêts le long du tracé, par course (recalculées à chaque nouveau flux d'horaires)
    sd: HashMap<String, (f64, Vec<Option<f64>>)>,
}

/// Au-delà de 45 s sans relevé GPS, le véhicule est montré là où il a été vu (rien n'est inventé plus loin).
const GPS_HOLD: f64 = 45000.0;

impl Fleet {
    pub fn ingest(&mut self, list: Vec<Info>, net: &Net, now: f64) {
        let mut seen = std::collections::HashSet::new();
        for v in list {
            seen.insert(v.id.clone());
            let o = self.v.entry(v.id.clone()).or_insert_with(|| Veh { disp: (v.lat, v.lon), tgt: (v.lat, v.lon), hd: v.bear, hd_disp: v.bear, gl: None, g_d: None, last_d: None, v: Info { ts: -1.0, ..v.clone() } });
            let new_fix = v.ts > 0.0 && o.v.ts != v.ts;
            let new_trip = o.v.tk != v.tk;
            if o.v.ts > 0.0 && new_fix {
                let iv = (v.ts - o.v.ts).clamp(4000.0, 20000.0);
                // saut impossible en un relevé (dépôt, changement de véhicule) : on téléporte au lieu de glisser
                let far = dist(o.disp.0, o.disp.1, v.lat, v.lon) > 600.0;
                let mut d0 = None;
                if !far {
                    if let (Some(sh), true) = (v.shape, o.v.shape == v.shape) {
                        if let Some(g) = net.geo(sh) {
                            if let Some((d, off)) = g.proj(o.disp.0, o.disp.1, 0.0) {
                                if off < 80.0 {
                                    d0 = Some(d);
                                }
                            }
                        }
                    }
                }
                o.gl = if far { None } else { Some(Glide { p0: o.disp, d0, sh: v.shape, t0: now, dur: iv }) };
            }
            if new_trip {
                o.g_d = None;
                o.last_d = None;
            }
            if let Some(sh) = v.shape {
                if new_fix || o.g_d.is_none() {
                    let from = o.g_d.map(|d| d - 150.0).unwrap_or(0.0);
                    o.g_d = net.geo(sh).and_then(|g| g.proj(v.lat, v.lon, from)).filter(|p| p.1 < 80.0).map(|p| p.0);
                    o.last_d = None;
                }
            }
            o.v = v;
        }
        self.v.retain(|k, _| seen.contains(k));
        self.last_tgt = 0.0;
    }

    /// Avance l'affichage d'une image ; renvoie vrai si quelque chose a bougé.
    /// Position estimée entre deux relevés, d'après les horaires temps réel.
    fn estimate(o: &mut Veh, net: &Net, rt: &Rt, sd: &mut HashMap<String, (f64, Vec<Option<f64>>)>, now: f64) -> Option<(f64, f64)> {
        let v = &o.v;
        let (sh, gd) = (v.shape?, o.g_d?);
        if v.ts <= 0.0 || now - v.ts > GPS_HOLD || v.rk.as_deref().map(|r| rt.disrupted(r, now) || crate::more::detoured(r)).unwrap_or(true) {
            return None;
        }
        let g = net.geo(sh)?;
        let mut d: Option<f64> = None;
        if let Some(tu) = rt.trips.get(&v.tk) {
            if tu.s.len() > 1 {
                let k = format!("{}|{}", v.tk, sh);
                let fresh = sd.get(&k).map(|x| x.0 == rt.ts).unwrap_or(false);
                if !fresh {
                    let mut f = 0.0;
                    let ds = tu.s.iter().map(|x| {
                        let st = &net.s[x.i];
                        g.proj(st.1, st.2, f).filter(|p| p.1 < 200.0).map(|p| {
                            f = p.0;
                            p.0
                        })
                    }).collect();
                    sd.insert(k.clone(), (rt.ts, ds));
                }
                let ds = &sd[&k].1;
                let s = &tu.s;
                for kk in 0..s.len() {
                    let Some(dk) = ds[kk] else { continue };
                    if now < s[kk].a {
                        let mut p = kk as isize - 1;
                        while p >= 0 && ds[p as usize].is_none() {
                            p -= 1;
                        }
                        if p < 0 {
                            d = Some(dk);
                            break;
                        }
                        let (pp, dp) = (p as usize, ds[p as usize].unwrap_or(dk));
                        let fr = (now - s[pp].d) / (s[kk].a - s[pp].d).max(1.0);
                        d = Some(if fr <= 0.0 { dp } else { dp + (dk - dp) * fr.min(1.0) });
                        break;
                    }
                    d = Some(dk);
                    if now <= s[kk].d {
                        break;
                    }
                }
            }
        }
        let el = ((now - v.ts) / 1000.0).max(0.0);
        let cap = gd + if v.status == "STOPPED_AT" { 0.0 } else { (el * 6.0).max(20.0) };
        let mut d = d.filter(|x| *x >= gd).unwrap_or(gd).min(cap);
        if let Some(l) = o.last_d {
            d = d.max(l);
        }
        o.last_d = Some(d);
        if let Some(h) = g.heading(d) {
            o.hd = Some(h);
        }
        Some(g.at(d))
    }

    pub fn step(&mut self, net: &Net, rt: &Rt, now: f64, dt: f64, reduce: bool) -> bool {
        let recalc = now - self.last_tgt > 200.0;
        if recalc {
            self.last_tgt = now;
        }
        let k = if reduce { 1.0 } else { 1.0 - (-dt / 450.0).exp() };
        let mut moved = false;
        let sd = &mut self.sd;
        if sd.len() > 600 {
            sd.clear();
        }
        for o in self.v.values_mut() {
            if recalc {
                let mut on_shape = false;
                let mut t = (o.v.lat, o.v.lon);
                if let Some(e) = Self::estimate(o, net, rt, sd, now) {
                    t = e;
                    on_shape = true;
                } else if let Some(g) = o.gl {
                    let fr = ((now - g.t0) / g.dur).clamp(0.0, 1.0);
                    match (o.v.shape, g.sh, g.d0, o.g_d) {
                        (Some(sh), Some(gs), Some(d0), Some(gd)) if sh == gs && gd >= d0 - 40.0 => {
                            if let Some(geo) = net.geo(sh) {
                                let d = d0 + (gd - d0) * fr;
                                if let Some(h) = geo.heading(d) {
                                    o.hd = Some(h);
                                }
                                t = geo.at(d);
                                on_shape = true;
                            }
                        }
                        _ => t = (g.p0.0 + (o.v.lat - g.p0.0) * fr, g.p0.1 + (o.v.lon - g.p0.1) * fr),
                    }
                }
                if !on_shape {
                    if let Some(b) = o.v.bear {
                        o.hd = Some(b);
                    } else if let (Some(sh), Some(gd)) = (o.v.shape, o.g_d) {
                        if let Some(h) = net.geo(sh).and_then(|g| g.heading(gd)) {
                            o.hd = Some(h);
                        }
                    }
                }
                o.tgt = t;
            }
            let (nx, ny) = (o.disp.0 + (o.tgt.0 - o.disp.0) * k, o.disp.1 + (o.tgt.1 - o.disp.1) * k);
            if (nx - o.disp.0).abs() + (ny - o.disp.1).abs() > 1e-8 {
                o.disp = (nx, ny);
                moved = true;
            }
            // cap : rotation la plus courte, lissée
            if let Some(h) = o.hd {
                let cur = o.hd_disp.unwrap_or(h);
                let mut d = h - cur;
                if d > 180.0 {
                    d -= 360.0
                }
                if d < -180.0 {
                    d += 360.0
                }
                if d.abs() > 0.2 {
                    o.hd_disp = Some((cur + d * if reduce { 1.0 } else { 1.0 - (-dt / 260.0).exp() }).rem_euclid(360.0));
                    moved = true;
                } else {
                    o.hd_disp = Some(h);
                }
            }
        }
        moved
    }
}
