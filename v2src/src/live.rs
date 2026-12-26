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
    /// garé au dépôt : pas en service, même s'il a déjà un numéro de ligne
    pub depot: bool,
}

/// Enceintes des dépôts (lat min, max, lon min, max), repérées le 21/12/2026 d'après les véhicules immobiles en soirée : bus, puis métro.
const DEPOTS: [(f64, f64, f64, f64); 2] = [(49.4374, 49.4403, 1.1212, 1.1302), (49.4152, 49.4172, 1.0566, 1.0596)];

/// Dans l'enceinte d'un dépôt et à plus de 60 m du tracé de sa ligne (les lignes qui longent le dépôt ne comptent pas).
fn at_depot(net: &Net, rk: Option<&String>, lat: f64, lon: f64) -> bool {
    if !DEPOTS.iter().any(|d| lat > d.0 && lat < d.1 && lon > d.2 && lon < d.3) {
        return false;
    }
    let Some(r) = rk.and_then(|k| net.r.get(k)) else { return true };
    r.s.iter().filter_map(|&i| net.geo(i)).filter_map(|g| g.proj(lat, lon, 0.0)).all(|(_, off)| off > 60.0)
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
    /// sa course est aussi annoncée par un véhicule plus récent : pas d'horaires pour lui
    pub no_trip: bool,
    /// relevés récents, et avancée prévue : (instant du relevé, version des horaires, courbe)
    tr: crate::trajet::Track,
    plan: Option<(f64, f64, Option<[f64; crate::trajet::NH]>)>,
    pub disp: (f64, f64),
    tgt: (f64, f64),
    pub hd: Option<f64>,
    /// cap affiché, lissé
    pub hd_disp: Option<f64>,
    gl: Option<Glide>,
    g_d: Option<f64>,
    last_d: Option<f64>,
    /// vitesse observée le long du tracé entre deux relevés (m/s, lissée)
    vobs: Option<f64>,
    /// estimations récentes (instant, distance le long du tracé) pour mesurer la précision au relevé suivant
    hist: std::collections::VecDeque<(f64, [f64; NM])>,
    /// ligne perturbée ou déviée au dernier calcul : rien n'est appris dessus
    dis: bool,
    /// sur un tracé de déviation officiel : (relevé, distance le long du tracé), vitesse observée, dernière distance affichée
    dk: Option<(f64, f64)>,
    dsp: Option<f64>,
    dlast: Option<f64>,
    /// avant un nouveau relevé : (dernier modèle, dernier affiché), pour mesurer le saut
    jpre: Option<(f64, f64)>,
    /// modèle au calcul précédent et instant de ce calcul (rattrapage en douceur)
    mprev: Option<(f64, f64)>,
    /// avance en ce moment sur le tracé de déviation officiel
    pub on_det: bool,
}

/// modèles comparés : 0 retenu (affiché), 1 vitesse observée, 2 horaires + retard réel (brut), 3 vitesses apprises + croisement, 4 vitesses apprises de la ligne seule, 5 figé, 6 ancien calcul
pub const NM: usize = 7;

thread_local! {
    /// écarts mesurés (estimation, ancienne méthode « rester au dernier relevé ») en mètres
    pub static ACC: std::cell::RefCell<Vec<[f64; NM]>> = const { std::cell::RefCell::new(Vec::new()) };
    /// sauts visibles à l'arrivée d'un relevé : (ligne, saut du modèle, saut affiché, âge du relevé en s)
    pub static JUMPS: std::cell::RefCell<Vec<(String, f64, f64, f64)>> = const { std::cell::RefCell::new(Vec::new()) };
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
        let tk = crate::ids::canon(net, key(&s(&tr["tripId"])), rk.as_deref().unwrap_or(""), tr, &[]);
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
        let depot = at_depot(net, rk.as_ref(), lat, lon);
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
            depot,
        });
    }
    (ts_feed, out)
}

/// Fusion de deux flux de positions (0 bus-tracker, 1 officiel Cityway) : pour chaque véhicule, le relevé le plus récent,
/// sauf s'il reprend une position déjà fournie plus tôt par l'autre flux (copie en retard : ignorée).
#[derive(Default)]
pub struct Merge {
    src: [Vec<Info>; 2],
    acc: HashMap<String, Info>,
    recent: HashMap<String, std::collections::VecDeque<(f64, f64, f64, u8)>>,
}

impl Merge {
    pub fn set(&mut self, k: usize, list: Vec<Info>) -> Vec<Info> {
        self.src[k] = list;
        let mut by: HashMap<String, Vec<(u8, Info)>> = HashMap::new();
        for (k, l) in self.src.iter().enumerate() {
            for v in l {
                by.entry(v.id.clone()).or_default().push((k as u8, v.clone()));
            }
        }
        self.acc.retain(|id, _| by.contains_key(id));
        self.recent.retain(|id, _| by.contains_key(id));
        let mut out = Vec::with_capacity(by.len());
        for (id, cands) in by {
            let cur_ts = self.acc.get(&id).map(|a| a.ts).unwrap_or(-1.0);
            let rec = self.recent.entry(id.clone()).or_default();
            let best = cands
                .iter()
                .filter(|(s, c)| {
                    c.ts > cur_ts && !rec.iter().any(|r| r.3 != *s && c.ts >= r.2 && dist(r.0, r.1, c.lat, c.lon) <= 15.0)
                })
                .max_by(|a, b| a.1.ts.partial_cmp(&b.1.ts).unwrap_or(std::cmp::Ordering::Equal));
            if let Some((s, c)) = best {
                rec.push_back((c.lat, c.lon, c.ts, *s));
                while rec.len() > 8 {
                    rec.pop_front();
                }
                self.acc.insert(id.clone(), c.clone());
            } else if !self.acc.contains_key(&id) {
                // premier passage : le plus récent des deux
                if let Some((_, c)) = cands.iter().max_by(|a, b| a.1.ts.partial_cmp(&b.1.ts).unwrap_or(std::cmp::Ordering::Equal)) {
                    self.acc.insert(id.clone(), c.clone());
                }
            }
            if let Some(a) = self.acc.get(&id) {
                out.push(a.clone());
            }
        }
        out
    }
}

#[derive(Default)]
pub struct Fleet {
    pub v: HashMap<String, Veh>,
    last_tgt: f64,
    /// distances des arrêts le long du tracé, par course (recalculées à chaque nouveau flux d'horaires)
    sd: HashMap<String, (f64, Vec<Option<f64>>)>,
}

/// Au-delà de 3 min sans relevé GPS, le véhicule est montré là où il a été vu (rien n'est inventé plus loin).
const GPS_HOLD: f64 = 180_000.0;
/// vitesse maximale crédible en ville (54 km/h), TEOR et métro compris
const VMAX: f64 = 15.0;

impl Veh {
    /// Avancée au dernier relevé, si le véhicule est sur son tracé (m).
    pub fn fix(&self) -> Option<f64> {
        self.g_d
    }

    /// Avancée affichée le long du tracé habituel (m).
    pub fn along(&self) -> Option<f64> {
        if self.on_det { None } else { self.last_d.or(self.g_d) }
    }
}

impl Fleet {
    pub fn ingest(&mut self, list: Vec<Info>, net: &Net, now: f64) {
        let mut seen = std::collections::HashSet::new();
        for v in list {
            seen.insert(v.id.clone());
            let o = self.v.entry(v.id.clone()).or_insert_with(|| Veh { no_trip: false, tr: Default::default(), plan: None, disp: (v.lat, v.lon), tgt: (v.lat, v.lon), hd: v.bear, hd_disp: v.bear, gl: None, g_d: None, last_d: None, vobs: None, hist: Default::default(), dis: false, dk: None, dsp: None, dlast: None, jpre: None, mprev: None, on_det: false, v: Info { ts: -1.0, ..v.clone() } });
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
            o.jpre = if new_fix && !new_trip { o.hist.back().map(|h| h.1[0]).zip(o.last_d) } else { None };
            if new_trip {
                o.g_d = None;
                o.last_d = None;
                o.mprev = None;
                o.dk = None;
                o.dsp = None;
                o.dlast = None;
            }
            if let Some(sh) = v.shape {
                if new_fix || o.g_d.is_none() {
                    let from = o.g_d.map(|d| d - 150.0).unwrap_or(0.0);
                    let old = (o.g_d, o.v.ts, o.v.shape);
                    o.g_d = net.geo(sh).and_then(|g| g.proj(v.lat, v.lon, from)).filter(|p| p.1 < 80.0).map(|p| p.0);
                    if new_trip || old.2 != v.shape {
                        o.tr.clear();
                    }
                    match o.g_d {
                        Some(gd) => o.tr.push(net, sh, v.ts / 1000.0, gd, !o.dis),
                        None => o.tr.clear(),
                    }
                    if let (Some(gd), (Some(od), ots, Some(osh))) = (o.g_d, old) {
                        if osh == sh && !new_trip && ots > 0.0 {
                            // vitesse réelle entre les deux relevés
                            let dt = (v.ts - ots) / 1000.0;
                            if (3.0..180.0).contains(&dt) && gd >= od - 15.0 {
                                let sp = ((gd - od) / dt).clamp(0.0, 22.0);
                                o.vobs = Some(o.vobs.map(|x| x * 0.5 + sp * 0.5).unwrap_or(sp));
                                // apprentissage : uniquement sur relevés GPS bruts, jamais sur une ligne perturbée
                                if !o.dis {
                                    if let Some(len) = net.geo(sh).and_then(|g| g.cum.last().copied()) {
                                        crate::learn::observe(sh, od, gd, dt, v.ts, len);
                                        // croisement : la vitesse de ce bus renseigne la rue pour toutes les lignes
                                        let rail = v.rk.as_ref().and_then(|k| net.r.get(k)).map(|r| r.t <= 2).unwrap_or(false);
                                        if let (Some(g), false) = (net.geo(sh), rail) {
                                            let raining = crate::more::raining(v.ts);
                                            let mut x = od.max(0.0);
                                            while x <= gd && x - od < 1500.0 {
                                                if crate::learn::protected(sh, x) {
                                                    x += 50.0;
                                                    continue;
                                                }
                                                if let Some(h) = g.heading(x) {
                                                    let p = g.at(x);
                                                    crate::learn::street_add(p.0, p.1, h, sp, v.ts, raining, crate::learn::speed(sh, x, v.ts));
                                                }
                                                x += 50.0;
                                            }
                                        }
                                    }
                                }
                            }
                            // précision : ce qu'on affichait au moment du relevé, comparé au relevé
                            if let Some(&(_, est)) = o.hist.iter().min_by(|a, b| (a.0 - v.ts).abs().partial_cmp(&(b.0 - v.ts).abs()).unwrap_or(std::cmp::Ordering::Equal)).filter(|h| (h.0 - v.ts).abs() < 1500.0) {
                                ACC.with(|a| {
                                    let mut a = a.borrow_mut();
                                    if a.len() > 4000 {
                                        a.drain(0..2000);
                                    }
                                    let mut e = [0.0; NM];
                                    for (k, x) in est.iter().enumerate() {
                                        e[k] = x - gd;
                                    }
                                    e[5] = od - gd;
                                    a.push(e);

                                    // écart systématique du modèle horaire brut (sans correction apprise : pas de boucle)
                                    if !o.dis && est[2] != est[1] {
                                        if let Some(rk) = v.rk.as_deref() {
                                            crate::learn::observe_bias(rk, est[2] - gd, o.vobs.unwrap_or(5.0), v.ts);
                                        }
                                    }
                                });
                            }
                        }
                    }
                    if new_trip {
                        o.vobs = None;
                        o.hist.clear();
                    }
                    // la position garde son avance tant que le nouveau relevé ne la contredit pas franchement
                    if let (Some(l), Some(gd)) = (o.last_d, o.g_d) {
                        if l < gd || l - gd > 250.0 || new_trip {
                            o.last_d = None;
                        }
                    }
                }
            }
            o.v = v;
        }
        self.v.retain(|k, _| seen.contains(k));
        self.last_tgt = 0.0;
    }

    /// Relevés gardés et avancée prévue de chaque véhicule (tests).
    pub fn plans(&self) -> serde_json::Value {
        self.v.values().filter_map(|o| Some(serde_json::json!({"t": o.v.tk, "sh": o.v.shape?, "gd": o.g_d?, "dis": o.dis, "tr": o.tr.dump(), "plan": o.plan}))).collect()
    }

    /// Position estimée maintenant, le long du tracé.
    ///
    /// Le flux publie des positions vieilles de 30 à 60 s. On reconstruit la marche du véhicule d'après
    /// les heures de passage prévues en temps réel à ses prochains arrêts (vitesses entre arrêts, arrêts marqués),
    /// décalée du retard qu'il avait réellement au dernier relevé. Sans horaires, sa vitesse observée prend le relais.
    fn estimate(o: &mut Veh, net: &Net, rt: &Rt, sd: &mut HashMap<String, (f64, Vec<Option<f64>>)>, now: f64) -> Option<(f64, f64)> {
        o.dis = o.v.rk.as_deref().map(|r| rt.trip_disrupted(r, &o.v.tk, now) || crate::more::vehicle_detoured(r, &o.v.tk)).unwrap_or(true);
        // course déviée : tracé officiel à l'approche et dans la déviation (ou hors du tracé habituel) ; ailleurs, calcul normal
        o.on_det = false;
        if let Some((g, sp)) = crate::detour::trip(&o.v.tk) {
            let near = g.proj(o.v.lat, o.v.lon, 0.0).map(|(x, _)| sp.iter().any(|&(a, b)| x > a - 400.0 && x < b + 50.0)).unwrap_or(false);
            if near || o.g_d.is_none() {
                o.on_det = true;
                return Self::estimate_detour(o, &g, now);
            }
            o.dk = None;
            o.dlast = None;
        }
        let v = &o.v;
        let (sh, gd) = (v.shape?, o.g_d?);
        // pas d'estimation sur une ligne perturbée, sauf pour une course à déviation officielle hors de sa déviation
        // (là, le tracé habituel est sûr ; rien n'est appris pour autant)
        let blocked = o.dis && !(crate::detour::geo(&v.tk).is_some() && !v.rk.as_deref().map(|r| rt.trip_disrupted(r, &v.tk, now) || crate::more::guessed(r)).unwrap_or(false));
        if v.ts <= 0.0 || now - v.ts > GPS_HOLD || blocked {
            return None;
        }
        let g = net.geo(sh)?;
        let len = *g.cum.last()?;
        let el = ((now - v.ts) / 1000.0).max(0.0);
        // courbe distance/temps d'après les passages prévus : (instant, distance)
        let mut curve: Vec<(f64, f64)> = vec![];
        if let Some(tu) = rt.trips.get(&v.tk).filter(|_| !o.no_trip) {
            let k = format!("{}|{}", v.tk, sh);
            if sd.get(&k).map(|x| x.0 != rt.ts).unwrap_or(true) {
                let mut f = 0.0;
                let ds = tu
                    .s
                    .iter()
                    .map(|x| {
                        let st = &net.s[x.i];
                        g.proj(st.1, st.2, f).filter(|p| p.1 < 200.0).map(|p| {
                            f = p.0;
                            p.0
                        })
                    })
                    .collect();
                sd.insert(k.clone(), (rt.ts, ds));
            }
            let ds = &sd[&k].1;
            let mut smax = f64::NEG_INFINITY;
            for (x, dk) in tu.s.iter().zip(ds.iter()) {
                let Some(dk) = *dk else { continue };
                if dk < smax || !(x.a.is_finite() && x.d.is_finite()) {
                    continue;
                }
                if curve.last().map(|l| x.a < l.0).unwrap_or(false) {
                    continue;
                }
                smax = dk;
                curve.push((x.a, dk));
                curve.push((x.d.max(x.a), dk));
            }
        }
        let vfb = o.vobs.filter(|x| *x > 0.5).unwrap_or(0.0);
        let mut off_sched = false;
        let rail = v.rk.as_ref().and_then(|k| net.r.get(k)).map(|r| r.t <= 2).unwrap_or(false);
        let meth: u8 = if curve.len() >= 2 { 1 } else { 0 };
        let mut models = [gd; NM];
        let mut vcurve: Option<f64> = None;
        let mut d = if curve.len() >= 2 {
            // vitesse avant le premier arrêt connu : celle du premier tronçon roulé, ou la vitesse observée
            let v0 = curve
                .windows(2)
                .find(|w| w[1].1 > w[0].1 && w[1].0 > w[0].0)
                .map(|w| (w[1].1 - w[0].1) / ((w[1].0 - w[0].0) / 1000.0))
                .unwrap_or(if vfb > 0.0 { vfb } else { 7.0 })
                .clamp(2.5, 18.0);
            let at = |t: f64| -> f64 {
                if t <= curve[0].0 {
                    return curve[0].1 - v0 * (curve[0].0 - t) / 1000.0;
                }
                for w in curve.windows(2) {
                    if t <= w[1].0 {
                        let fr = if w[1].0 > w[0].0 { (t - w[0].0) / (w[1].0 - w[0].0) } else { 1.0 };
                        return w[0].1 + (w[1].1 - w[0].1) * fr;
                    }
                }
                curve[curve.len() - 1].1
            };
            // instant où la courbe passe à la position relevée (arrêt marqué : au plus près de l'heure du relevé)
            let tau = if gd <= curve[0].1 {
                curve[0].0 - (curve[0].1 - gd) / v0 * 1000.0
            } else {
                let mut t = curve[curve.len() - 1].0;
                for w in curve.windows(2) {
                    if gd <= w[1].1 + 0.5 {
                        t = if w[1].1 - w[0].1 < 1.0 { v.ts.clamp(w[0].0, w[1].0) } else { w[0].0 + (w[1].0 - w[0].0) * (gd - w[0].1) / (w[1].1 - w[0].1) };
                        break;
                    }
                }
                t
            };
            // retard réel du véhicule sur ses horaires prévus, appliqué jusqu'à maintenant
            // (au-delà de 3 min, le bus ne fait pas cette course-là : il finit la précédente ou il est mal rattaché)
            let lag = v.ts - tau;
            off_sched = lag.abs() > 180_000.0;
            let late = lag / 1000.0;
            let lag = lag.clamp(-180_000.0, 180_000.0);
            if o.plan.as_ref().is_none_or(|p| (p.0, p.1) != (v.ts, rt.ts)) {
                let sc = (!off_sched).then(|| std::array::from_fn(|i| at(v.ts + i as f64 * 10_000.0 - lag) - gd));
                o.plan = Some((v.ts, rt.ts, crate::trajet::plan(net, sh, &o.tr, rail, sc, Some(late))));
            }
            models[2] = at(now - lag);
            // correction apprise de l'écart systématique du modèle sur cette ligne
            let b = v.rk.as_deref().map(|r| crate::learn::bias_s(r, now)).unwrap_or(0.0);
            vcurve = curve.windows(2).find(|w| w[1].1 > gd && w[1].0 > w[0].0).map(|w| (w[1].1 - w[0].1) / ((w[1].0 - w[0].0) / 1000.0)).filter(|x| (0.5..20.0).contains(x));
            at(now - lag - b * 1000.0)
        } else {
            gd + vfb * el.min(90.0)
        };
        models[1] = gd + (if vfb > 0.0 { vfb } else { 5.0 }) * el.min(90.0);
        // vitesses apprises tronçon par tronçon depuis le dernier relevé (repli : vitesse observée, horaires, 5 m/s)
        let kinf = |use_street: bool| {
            let mut dd = gd;
            let mut rem = el.min(120.0);
            let fb = if vfb > 0.0 { vfb } else { vcurve.unwrap_or(5.0) };
            let rainf = crate::learn::rain_factor(crate::more::raining(now));
            let rail = v.rk.as_ref().and_then(|k| net.r.get(k)).map(|r| r.t <= 2).unwrap_or(false);
            let mut known = 0;
            for _ in 0..80 {
                if rem <= 0.0 {
                    break;
                }
                // vitesse apprise de la ligne × circulation du moment dans la rue × pluie ;
                // sinon vitesse du moment des autres lignes, mêlée à celle de ce bus
                let (pl, ph) = (g.at(dd), g.heading(dd).unwrap_or(0.0));
                // voie réservée ou métro : la circulation des voitures ne compte pas
                let use_street = use_street && !rail && !crate::learn::protected(sh, dd);
                let sp = match crate::learn::speed(sh, dd, now) {
                    Some(x) => {
                        known += 1;
                        if use_street {
                            // circulation du moment : bus des autres lignes et voitures (TomTom), chacun rapporté à son habitude
                            let r = match (crate::learn::street_ratio(pl.0, pl.1, ph, now), crate::traffic::ratio(pl.0, pl.1, ph, now)) {
                                (Some(a), Some(b)) => 0.5 * (a + b),
                                (Some(a), None) | (None, Some(a)) => a,
                                (None, None) => 1.0,
                            };
                            x * r * rainf
                        } else {
                            x
                        }
                    }
                    None => match if use_street { crate::learn::street_live(pl.0, pl.1, ph, now) } else { None } {
                        Some(x) => {
                            known += 1;
                            0.5 * x + 0.5 * fb
                        }
                        None => fb,
                    },
                };
                let to_edge = 100.0 - dd.rem_euclid(100.0) + 0.01;
                let t = to_edge / sp.max(0.3);
                if t >= rem {
                    dd += sp * rem;
                    rem = 0.0;
                } else {
                    dd += to_edge;
                    rem -= t;
                }
            }
            (dd, known)
        };
        let kin = kinf(true);
        let kin_seul = kinf(false);
        models[3] = kin.0;
        models[4] = kin_seul.0;
        if meth == 0 {
            models[2] = models[1];
        }
        // retenu : moitié horaires (corrigés), moitié marche réelle (apprise si connue, sinon observée)
        let real = if kin.1 > 0 { kin.0 } else { models[1] };
        d = if meth == 1 && !off_sched { 0.5 * d + 0.5 * real } else { real };
        if meth == 0 && o.plan.as_ref().is_none_or(|p| (p.0, p.1) != (v.ts, rt.ts)) {
            o.plan = Some((v.ts, rt.ts, crate::trajet::plan(net, sh, &o.tr, rail, None, None)));
        }
        // modèle appris sur les relevés du réseau quand il connaît le cas ; sinon le calcul ci-dessus
        models[6] = d;
        if let Some((_, _, Some(p))) = &o.plan {
            d = gd + crate::trajet::at(p, el);
        }
        models[0] = d;
        for m in models.iter_mut() {
            *m = m.max(gd).min(gd + VMAX * el).min(len);
        }
        // garde-fous : jamais en arrière du relevé, jamais plus vite que VMAX, pas au-delà du terminus
        d = d.max(gd).min(gd + VMAX * el).min(len);
        // la précision se mesure sur le modèle lui-même, pas sur l'affichage retenu
        o.hist.push_back((now, models));
        // affichage : jamais de recul visible ; si le modèle est revenu en arrière, le véhicule attend qu'il le rattrape
        // affichage : le véhicule suit le modèle ; un retard d'affichage se rattrape en douceur (~2,5 s) au lieu d'un bond,
        // et une avance se résorbe en attendant (jamais de recul visible)
        let model = d;
        if let Some(l) = o.last_d {
            if d <= l {
                d = l;
            } else {
                let (step, dt) = match o.mprev {
                    // avance propre du modèle (bornée : un saut dû au nouveau relevé n'en fait pas partie)
                    Some((m, t)) if now > t => ((model - m).clamp(0.0, 20.0 * (now - t) / 1000.0), (now - t) / 1000.0),
                    _ => (0.0, 0.2),
                };
                let k = 1.0 - (-dt.min(2.0) / 2.5).exp();
                d = (l + step.max((model - l) * k)).min(model);
            }
        }
        o.mprev = Some((model, now));
        if let Some((r, dp)) = o.jpre.take() {
            let nm = v.rk.as_ref().and_then(|k| net.r.get(k)).map(|r| r.n.clone()).unwrap_or_default();
            JUMPS.with(|j| {
                let mut j = j.borrow_mut();
                if j.len() > 3000 {
                    j.drain(0..1500);
                }
                j.push((nm, models[0] - r, d - dp, el));
            });
        }
        o.last_d = Some(d);
        while o.hist.front().map(|h| now - h.0 > 120_000.0).unwrap_or(false) {
            o.hist.pop_front();
        }
        if let Some(h) = g.heading(d) {
            o.hd = Some(h);
        }
        Some(g.at(d))
    }

    /// Course déviée avec tracé officiel : on avance sur ce tracé à la vitesse observée entre relevés
    /// (horaires et vitesses apprises ne valent plus ici). Prudent : 90 s au plus, jamais de recul visible.
    fn estimate_detour(o: &mut Veh, g: &crate::data::Geo, now: f64) -> Option<(f64, f64)> {
        let v = &o.v;
        if v.ts <= 0.0 || now - v.ts > GPS_HOLD {
            return None;
        }
        let len = *g.cum.last()?;
        let from = o.dk.map(|x| x.1 - 150.0).unwrap_or(0.0);
        let (gd, offm) = g.proj(v.lat, v.lon, from).or_else(|| g.proj(v.lat, v.lon, 0.0))?;
        if offm > 120.0 {
            o.dk = None;
            o.dlast = None;
            return None;
        }
        if o.dk.map(|x| x.0) != Some(v.ts) {
            if let Some((pts, pd)) = o.dk {
                let dt = (v.ts - pts) / 1000.0;
                if (3.0..180.0).contains(&dt) && gd >= pd - 15.0 {
                    let sp = ((gd - pd) / dt).clamp(0.0, 22.0);
                    o.dsp = Some(o.dsp.map(|x| x * 0.5 + sp * 0.5).unwrap_or(sp));
                }
            }
            o.dk = Some((v.ts, gd));
            if o.dlast.map(|l| l < gd || l - gd > 250.0).unwrap_or(false) {
                o.dlast = None;
            }
        }
        let el = ((now - v.ts) / 1000.0).clamp(0.0, 90.0);
        let sp = o.dsp.unwrap_or(5.0).max(2.0);
        let mut d = (gd + sp * el).min(len);
        if let Some(l) = o.dlast {
            d = d.max(l);
        }
        o.dlast = Some(d);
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
        // une course annoncée par deux véhicules à la fois (relevé périmé, prise de service anticipée) :
        // ses horaires ne valent que pour le relevé le plus récent, l'autre roule sur sa vitesse réelle
        let mut owner: HashMap<&str, (&str, f64)> = HashMap::new();
        if recalc {
            for o in self.v.values() {
                if o.v.tk.is_empty() {
                    continue;
                }
                let e = owner.entry(o.v.tk.as_str()).or_insert((o.v.id.as_str(), o.v.ts));
                if o.v.ts > e.1 {
                    *e = (o.v.id.as_str(), o.v.ts);
                }
            }
        }
        let shared: std::collections::HashSet<String> = self.v.values().filter(|o| owner.get(o.v.tk.as_str()).map(|w| w.0 != o.v.id).unwrap_or(false)).map(|o| o.v.id.clone()).collect();
        for o in self.v.values_mut() {
            if recalc {
                o.no_trip = shared.contains(&o.v.id);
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
