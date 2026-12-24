//! Audit de cohérence sur les données réelles du moment (tests) : lignes, véhicules, horaires, passages, itinéraires.

use crate::app::{self, wall};
use crate::data::dist;
use crate::timetable::{self, Leg};
use serde_json::json;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub fn debug_audit(n_plans: usize, at: f64) -> String {
    let now = wall();
    let mut pb: Vec<String> = vec![];
    let mut stats = serde_json::Map::new();
    app::with(|a| {
        let net = &a.net;
        // lignes perturbées et pourquoi
        let mut disr = vec![];
        for (k, r) in &net.r {
            let skp = a.rt.skp.get(k).map(|s| s.len()).unwrap_or(0);
            let al: Vec<String> = a.rt.alerts_for(&[k.clone()], &[], now).iter().filter(|x| x.acute(now)).map(|x| x.head.chars().take(50).collect()).collect();
            let det = crate::more::detoured(k);
            if skp > 0 || !al.is_empty() || det {
                disr.push(json!({"ligne": r.n, "arrets_sautes": skp, "alertes": al, "deviation_detectee": det, "officielle": crate::detour::official(k)}));
            }
        }
        stats.insert("lignes".into(), json!(net.r.len()));
        stats.insert("lignes_perturbees".into(), json!(disr));
        if disr.len() * 3 > net.r.len() {
            pb.push(format!("{} lignes sur {} marquées perturbées", disr.len(), net.r.len()));
        }
        // véhicules
        let (mut no_rk, mut old, mut far, mut nan, mut no_head, mut est) = (0, 0, vec![], 0, 0, 0);
        for o in a.fleet.v.values() {
            let v = &o.v;
            if !o.disp.0.is_finite() || !o.disp.1.is_finite() || o.hd_disp.map(|h| !h.is_finite()).unwrap_or(false) {
                nan += 1;
            }
            if v.rk.is_none() {
                no_rk += 1;
            }
            if v.head.is_empty() {
                no_head += 1;
            }
            if v.ts > 0.0 && now - v.ts > 300_000.0 {
                old += 1;
            }
            let d = dist(o.disp.0, o.disp.1, v.lat, v.lon);
            if d > 25.0 {
                est += 1;
            }
            // position affichée loin de la dernière position GPS : glissement ou estimation partis trop loin
            let el = ((now - v.ts) / 1000.0).max(0.0);
            if v.ts > 0.0 && d > 150.0 + el * 20.0 {
                far.push(format!("{} ({}) à {:.0} m du GPS, relevé il y a {:.0} s [tracé {:?}, {}, course {}]", v.num, v.rk.as_ref().and_then(|k| net.r.get(k)).map(|r| r.n.as_str()).unwrap_or("?"), d, el, v.shape, v.status, v.tk));
            }
        }
        stats.insert("vehicules".into(), json!({"total": a.fleet.v.len(), "sans_ligne": no_rk, "sans_destination": no_head, "relevé_plus_5min": old, "estimés": est}));
        if nan > 0 {
            pb.push(format!("{nan} véhicules avec une position ou un cap invalide"));
        }
        if !far.is_empty() {
            pb.push(format!("{} véhicules affichés loin de leur position réelle : {}", far.len(), far.iter().take(5).cloned().collect::<Vec<_>>().join(" ; ")));
        }
        // temps réel : horaires dans l'ordre, pas d'heures absurdes
        let mut bad_order = 0;
        let mut absurd = 0;
        for t in a.rt.trips.values() {
            if t.s.windows(2).any(|w| w[1].a + 60_000.0 < w[0].d) {
                bad_order += 1;
            }
            if t.s.iter().any(|x| (x.a - now).abs() > 30.0 * 3_600_000.0) {
                absurd += 1;
            }
        }
        stats.insert("courses_temps_reel".into(), json!({"total": a.rt.trips.len(), "desordre": bad_order, "heures_absurdes": absurd, "annulees": a.rt.cancelled.len(), "alertes": a.rt.alerts.len()}));
        if bad_order > a.rt.trips.len() / 20 + 1 {
            pb.push(format!("{bad_order} courses avec des horaires dans le désordre"));
        }
        if absurd > 0 {
            pb.push(format!("{absurd} courses avec des heures à plus de 30 h"));
        }
        // tableaux de passages : triés, pas dans le passé
        let mut names: Vec<&String> = net.by_name.keys().collect();
        names.sort();
        let (mut boards, mut empty, mut past) = (0, 0, 0);
        for n in names.iter().step_by(7) {
            let gr = &net.by_name[*n];
            let b = a.rt.board(gr, now);
            boards += 1;
            if b.is_empty() {
                empty += 1;
            }
            if b.windows(2).any(|w| w[1].1.d < w[0].1.d) {
                pb.push(format!("passages non triés à {n}"));
            }
            past += b.iter().filter(|x| x.1.d < now - 60_000.0).count();
        }
        stats.insert("tableaux".into(), json!({"verifies": boards, "vides": empty, "passages_passes": past}));
        if past > 0 {
            pb.push(format!("{past} passages déjà partis affichés"));
        }
    });
    // horaires théoriques
    if let Some(tt) = timetable::get() {
        let rt_empty = crate::rt::Rt::default();
        let mut today = 0;
        let mut nonmono = 0;
        for (pi, p) in tt.pat.iter().enumerate() {
            let trs = tt.trips_on(pi, now);
            today += trs.len();
            if let Some(tr) = trs.first() {
                let ts: Vec<f64> = (0..p.st.len()).map(|j| tt.t_at(&rt_empty, p, tr, j, false)).collect();
                if ts.windows(2).any(|w| w[1] < w[0]) {
                    nonmono += 1;
                }
            }
        }
        stats.insert("horaires".into(), json!({"parcours": tt.pat.len(), "courses_du_jour": today, "non_croissants": nonmono}));
        if today == 0 {
            pb.push("aucune course théorique aujourd'hui".into());
        }
        if nonmono > 0 {
            pb.push(format!("{nonmono} parcours aux horaires théoriques non croissants"));
        }
        // itinéraires entre arrêts tirés au hasard (graine fixe pour rejouer)
        let pts: Vec<(String, f64, f64)> = app::with(|a| {
            let mut v: Vec<(String, f64, f64)> = a.net.by_name.iter().map(|(n, ids)| (n.clone(), a.net.s[ids[0]].1, a.net.s[ids[0]].2)).collect();
            v.sort_by(|x, y| x.0.cmp(&y.0));
            v
        })
        .unwrap_or_default();
        let mut seed: u64 = 12345;
        let mut rnd = |m: usize| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((seed >> 33) as usize) % m.max(1)
        };
        let (mut ok, mut none, mut walk_only, mut slow) = (0, vec![], 0, 0);
        let t0 = js_sys::Date::now();
        for _ in 0..n_plans {
            if pts.len() < 2 {
                break;
            }
            let (a, b) = (&pts[rnd(pts.len())], &pts[rnd(pts.len())]);
            let d = dist(a.1, a.2, b.1, b.2);
            if d < 800.0 {
                continue;
            }
            let p0 = js_sys::Date::now();
            let r = crate::plan::solve((a.1, a.2), (b.1, b.2), if at > 0.0 { crate::plan::When::Dep(at) } else { crate::plan::When::Now }, now);
            if js_sys::Date::now() - p0 > 1500.0 {
                slow += 1;
            }
            if r.is_empty() {
                none.push(format!("{} → {} ({:.1} km)", a.0, b.0, d / 1000.0));
                continue;
            }
            if r.iter().all(|j| j.rides == 0) {
                walk_only += 1;
            }
            ok += 1;
            for j in &r {
                let t_ref = if at > 0.0 { at } else { now };
                let mut cur = t_ref - 60_000.0;
                for l in &j.legs {
                    if let Leg::Ride { dep, arr, .. } = l {
                        if *arr < *dep {
                            pb.push(format!("{} → {} : arrivée {} avant départ {}", a.0, b.0, app::hm(*arr), app::hm(*dep)));
                        }
                        if *dep + 1000.0 < cur {
                            pb.push(format!("{} → {} : correspondance impossible (départ {} avant l'arrivée précédente)", a.0, b.0, app::hm(*dep)));
                        }
                        cur = *arr;
                    }
                }
                if j.arr < t_ref || j.arr - t_ref > 56.0 * 3_600_000.0 {
                    pb.push(format!("{} → {} : arrivée aberrante {}", a.0, b.0, app::hm(j.arr)));
                }
            }
        }
        stats.insert("itineraires".into(), json!({"calcules": ok, "sans_resultat": none.len(), "exemples_sans_resultat": none.iter().take(200).collect::<Vec<_>>(), "a_pied_seulement": walk_only, "lents": slow, "ms_total": js_sys::Date::now() - t0}));
        if none.len() * 5 > ok + none.len() && ok + none.len() > 0 {
            pb.push(format!("{} itinéraires sans résultat sur {}", none.len(), ok + none.len()));
        }
        if slow > 0 {
            pb.push(format!("{slow} itinéraires calculés en plus de 1,5 s"));
        }
    } else {
        pb.push("horaires théoriques non chargés".into());
    }
    json!({"problemes": pb, "stats": stats}).to_string()
}

/// Détail d'un itinéraire entre deux arrêts nommés (tests).
#[wasm_bindgen]
pub fn debug_route(a: String, b: String, at: f64) -> String {
    let p = app::with(|ap| {
        let g = |n: &str| ap.net.by_name.get(n).map(|ids| (ap.net.s[ids[0]].1, ap.net.s[ids[0]].2));
        Some((g(&a)?, g(&b)?))
    })
    .flatten();
    let Some((pa, pb)) = p else { return "{}".into() };
    let tt = timetable::get();
    let r = crate::plan::solve(pa, pb, if at > 0.0 { crate::plan::When::Dep(at) } else { crate::plan::When::Now }, wall());
    let js: Vec<serde_json::Value> = r
        .iter()
        .map(|j| {
            let legs: Vec<String> = j
                .legs
                .iter()
                .map(|l| match l {
                    Leg::WalkStart { to, m } => format!("marche {m:.0} m vers {to}"),
                    Leg::Walk { from, to, m } => format!("corresp {from}->{to} {m:.0} m"),
                    Leg::Ride { pi, tr, bj, j, dep, arr } => format!(
                        "{} tk={} b={} today={} rangs {}..{} dep {} arr {}",
                        tt.as_ref().map(|t| t.pat[*pi].rk.clone()).unwrap_or_default(),
                        tr.tk,
                        app::hm(tr.b),
                        tr.today,
                        bj,
                        j,
                        app::hm(*dep),
                        app::hm(*arr)
                    ),
                    Leg::WalkEnd { from, ms } => format!("fin depuis {from} {:.0} min", ms / 60000.0),
                })
                .collect();
            json!({"arr": app::hm(j.arr), "rides": j.rides, "legs": legs})
        })
        .collect();
    json!(js).to_string()
}

/// Ouvre une fiche (tests) : « line », « veh », « stop » ou « home ».
#[wasm_bindgen]
pub fn debug_open(kind: String, id: String) {
    match kind.as_str() {
        "line" => app::select_line(&id),
        "veh" => app::select_vehicle(&id, false),
        "stop" => {
            if let Ok(i) = id.parse::<usize>() {
                app::select_stop(i)
            }
        }
        _ => app::back(),
    }
}

/// Clés des lignes et indices d'arrêts (un par nom), pour les tests.
#[wasm_bindgen]
pub fn debug_keys() -> String {
    app::with(|a| {
        let mut st: Vec<usize> = a.net.by_name.values().map(|v| v[0]).collect();
        st.sort();
        json!({"lines": a.net.r.keys().collect::<Vec<_>>(), "stops": st, "veh": a.fleet.v.keys().collect::<Vec<_>>()}).to_string()
    })
    .unwrap_or_default()
}

/// Précision de l'estimation des positions : écart (m) entre la position affichée au moment d'un relevé GPS
/// et ce relevé, comparé à l'ancienne méthode (rester au relevé précédent).
#[wasm_bindgen]
pub fn debug_accuracy() -> String {
    crate::live::ACC.with(|a| {
        let a = a.borrow();
        let q = |mut v: Vec<f64>, p: f64| -> f64 {
            if v.is_empty() {
                return f64::NAN;
            }
            v.sort_by(|x, y| x.partial_cmp(y).unwrap_or(std::cmp::Ordering::Equal));
            (v[((v.len() - 1) as f64 * p).round() as usize] * 10.0).round() / 10.0
        };
        let names = ["retenu", "vitesse_obs", "horaires_brut", "appris_croise", "appris_ligne", "fige", "ancien"];
        let mut out = serde_json::Map::new();
        out.insert("n".into(), json!(a.len()));
        let (n, seg, lines) = crate::learn::stats();
        out.insert("apprentissage".into(), json!({"mesures": n, "troncons": seg, "cases_rue": lines}));
        for (k, nm) in names.iter().enumerate() {
            let e: Vec<f64> = a.iter().map(|x| x[k].abs()).collect();
            let sg: Vec<f64> = a.iter().map(|x| x[k]).collect();
            out.insert(nm.to_string(), json!([q(e.clone(), 0.5), q(e, 0.9), q(sg, 0.5)]));
        }
        serde_json::Value::Object(out).to_string()
    })
}

/// Véhicules sur une déviation officielle : écart entre la position affichée et le dernier relevé (m).
#[wasm_bindgen]
pub fn debug_detours() -> String {
    app::with(|a| {
        let v: Vec<_> = a
            .fleet
            .v
            .values()
            .filter(|o| crate::detour::geo(&o.v.tk).is_some())
            .map(|o| {
                let ligne = o.v.rk.as_ref().and_then(|k| a.net.r.get(k)).map(|r| r.n.clone()).unwrap_or_default();
                json!({"id": o.v.id, "ligne": ligne, "age_s": ((wall() - o.v.ts) / 1000.0).round(), "avance_m": dist(o.v.lat, o.v.lon, o.disp.0, o.disp.1).round(), "sur_deviation": o.on_det})
            })
            .collect();
        json!({"portions": crate::detour::portions().iter().map(|p| p[p.len() / 2]).collect::<Vec<_>>(), "vehicules": v}).to_string()
    })
    .unwrap_or_default()
}

/// Sauts à l'arrivée d'un relevé, bruts : [[ligne, saut modèle, saut affiché, âge], ...]
#[wasm_bindgen]
pub fn debug_jumps() -> String {
    crate::live::JUMPS.with(|j| json!(*j.borrow()).to_string())
}


/// Point à l'écran (px CSS) d'un tracé de la ligne nommée, visible et hors des panneaux (essais du plan du réseau).
#[wasm_bindgen]
pub fn debug_line_px(name: &str) -> JsValue {
    let (pts, vehs): (Vec<(f64, f64)>, Vec<(f64, f64)>) = app::with(|a| {
        let k = a.net.r.iter().find(|(_, r)| r.n == name).map(|(k, _)| k.clone())?;
        Some((a.net.nb.iter().filter(|x| x.0 == k).flat_map(|x| x.1.clone()).collect::<Vec<_>>(), a.fleet.v.values().map(|o| o.disp).collect()))
    })
    .flatten()
    .unwrap_or_default();
    let out = std::rc::Rc::new(std::cell::Cell::new(None));
    let o2 = out.clone();
    crate::map::run(move |e| {
        let (w, h) = (e.cam.w, e.cam.h);
        let mut best: Option<(f64, (f64, f64))> = None;
        for q in &pts {
            if let Some(p) = e.px(q.0, q.1) {
                // loin des véhicules (ils passent avant les tracés au toucher)
                let clear = vehs.iter().filter_map(|v| e.px(v.0, v.1)).all(|q| (q.0 - p.0).hypot(q.1 - p.1) > 60.0);
                if clear && p.0 > 40.0 && p.0 < w - 90.0 && p.1 > e.pad_top + 40.0 && p.1 < h - e.pad_bottom - 40.0 {
                    let d = (p.0 - w / 2.0).hypot(p.1 - h / 2.0);
                    if best.map_or(true, |b| d < b.0) {
                        best = Some((d, p));
                    }
                }
            }
        }
        o2.set(best.map(|b| b.1));
    });
    match out.get() {
        Some(p) => serde_wasm_bindgen_like(p),
        None => JsValue::NULL,
    }
}

fn serde_wasm_bindgen_like(p: (f64, f64)) -> JsValue {
    let a = js_sys::Array::new();
    a.push(&JsValue::from_f64(p.0));
    a.push(&JsValue::from_f64(p.1));
    a.into()
}

/// Pourquoi un véhicule est marqué perturbé : arrêts sautés de sa course, alertes aiguës de sa ligne.
#[wasm_bindgen]
pub fn debug_disr(vid: &str) -> String {
    app::with(|a| {
        let now = js_sys::Date::now();
        let Some(o) = a.fleet.v.get(vid) else { return String::new() };
        let rk = o.v.rk.clone().unwrap_or_default();
        let sk = a.rt.trips.get(&o.v.tk).map(|t| t.skipped.len());
        let al: Vec<_> = a.rt.alerts_for(&[rk.clone()], &[], now).iter().filter(|x| x.acute(now)).map(|x| json!({"head": x.head, "eff": x.eff, "routes": x.routes.len(), "stops": x.stops.len()})).collect();
        json!({"rk": rk, "tk": o.v.tk, "skipped": sk, "acute": al, "line_skips": a.rt.skp.get(&rk).map(|s| s.len())}).to_string()
    })
    .unwrap_or_default()
}

#[wasm_bindgen]
pub fn debug_guessed() -> String {
    crate::more::guessed_dump()
}

/// Écart affiché/GPS par véhicule (m), les plus grands d'abord.
#[wasm_bindgen]
pub fn debug_gaps() -> String {
    app::with(|a| {
        let mut v: Vec<_> = a.fleet.v.values().filter(|o| o.v.rk.is_some() && wall() - o.v.ts < 90_000.0).map(|o| {
            let n = o.v.rk.as_ref().and_then(|k| a.net.r.get(k)).map(|r| r.n.clone()).unwrap_or_default();
            (dist(o.v.lat, o.v.lon, o.disp.0, o.disp.1).round(), o.v.id.clone(), n, a.rt.trips.get(&o.v.tk).map(|t| t.head.clone()).unwrap_or_default())
        }).collect();
        v.sort_by(|x, y| y.0.total_cmp(&x.0));
        let n = v.len();
        let med = if n > 0 { v[n / 2].0 } else { 0.0 };
        json!({"n": n, "mediane": med, "pires": v.into_iter().take(8).collect::<Vec<_>>()}).to_string()
    })
    .unwrap_or_default()
}

/// Suivi d'un véhicule : âge du relevé, relevé GPS, position affichée, écart.
#[wasm_bindgen]
pub fn debug_track(vid: &str) -> String {
    app::with(|a| {
        let Some(o) = a.fleet.v.get(vid) else { return String::new() };
        json!({"age": ((wall() - o.v.ts) / 1000.0).round(), "gps": [o.v.lat, o.v.lon], "disp": [o.disp.0, o.disp.1], "ecart": dist(o.v.lat, o.v.lon, o.disp.0, o.disp.1).round(), "tk": o.v.tk}).to_string()
    })
    .unwrap_or_default()
}

/// Déviations officielles dessinées : longueur de chaque portion, et part qui longe un tracé habituel de sa propre ligne.
#[wasm_bindgen]
pub fn debug_portions() -> String {
    app::with(|a| {
        let mut out = vec![];
        crate::detour::each_portion(&mut |rk, p| {
            let len: f64 = p.windows(2).map(|w| dist(w[0].0, w[0].1, w[1].0, w[1].1)).sum();
            let own = a.net.r.get(rk).map(|r| {
                let near = p.iter().filter(|q| r.s.iter().filter_map(|&s| a.net.geo(s)).any(|g| g.proj(q.0, q.1, 0.0).map(|x| x.1 < 40.0).unwrap_or(false))).count();
                near as f64 / p.len().max(1) as f64
            });
            let n = a.net.r.get(rk).map(|r| r.n.clone()).unwrap_or_default();
            out.push(json!({"ligne": n, "m": len.round(), "sur_sa_ligne": own.map(|x| (x * 100.0).round())}));
        });
        json!(out).to_string()
    })
    .unwrap_or_default()
}

#[wasm_bindgen]
pub fn debug_detour_check() -> String {
    crate::detour::REJ.with(|x| x.borrow().join("\n"))
}

/// Rattachement des courses : numéros justes / total, courses introuvables, incohérences ligne-tracé.
#[wasm_bindgen]
pub fn debug_ids() -> String {
    app::with(|a| {
        let (s, n) = crate::ids::health();
        let lost = a.rt.trips.keys().filter(|k| k.starts_with('x')).count();
        let bad = a.rt.trips.values().filter(|t| a.net.t.get(&t.tk).map(|x| !a.net.r[&t.rk].s.contains(&x.0)).unwrap_or(false)).count();
        let vl = a.fleet.v.values().filter(|o| o.v.tk.starts_with('x')).count();
        json!({"memes_numeros": s, "courses": n, "introuvables": lost, "incoherentes": bad, "bus_sans_course": vl, "bus": a.fleet.v.len(), "tt": crate::timetable::get().is_some()}).to_string()
    })
    .unwrap_or_default()
}

/// Relevés, avancée prévue de chaque véhicule (tests).
#[wasm_bindgen]
pub fn debug_plans() -> String {
    let (n, live) = crate::trajet::stats();
    app::with(|a| json!({"cases": n, "vues": live, "v": a.fleet.plans()}).to_string()).unwrap_or_default()
}
