//! Horaires temps réel (trip-updates) et infos trafic (service-alerts) du réseau.

use crate::data::{key, Net};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug)]
pub struct StopTime {
    /// indice d'arrêt
    pub i: usize,
    /// arrivée et départ (ms)
    pub a: f64,
    pub d: f64,
    /// retard annoncé (s)
    pub dl: Option<f64>,
}

#[derive(Clone, Debug)]
pub struct Trip {
    pub tk: String,
    pub rk: String,
    pub s: Vec<StopTime>,
    pub skipped: Vec<usize>,
    pub head: String,
}

#[derive(Clone, Debug)]
pub struct Alert {
    pub head: String,
    pub desc: String,
    pub eff: &'static str,
    pub per: Vec<(f64, f64)>,
    pub routes: HashSet<String>,
    pub stops: HashSet<usize>,
    pub url: String,
}

impl Alert {
    /// Perturbation qui rend les horaires inutilisables pour placer les bus : effet fort, ciblée (6 lignes au plus)
    /// et ponctuelle (moins de 3 jours, ou commencée depuis moins de 2 jours). Les avis vagues sur tout le réseau
    /// et les travaux de plusieurs mois (déjà intégrés aux horaires) n'en font pas partie.
    pub fn acute(&self, now: f64) -> bool {
        const DAY: f64 = 86_400_000.0;
        matches!(self.eff, "Déviation" | "Pas de service" | "Service réduit" | "Retards importants")
            && !self.routes.is_empty()
            && self.routes.len() <= 6
            && self.per.iter().any(|p| (p.0 == 0.0 || p.0 <= now) && (p.1 == 0.0 || now < p.1) && p.0 > 0.0 && (p.1 > 0.0 && p.1 - p.0 <= 3.0 * DAY || now - p.0 <= 2.0 * DAY))
    }
}

/// Coupe une chaîne à `n` octets au plus sans casser un caractère (un découpage brut planterait sur « é »).
pub fn cut(s: &mut String, n: usize) {
    if s.len() > n {
        let mut k = n;
        while !s.is_char_boundary(k) {
            k -= 1;
        }
        s.truncate(k);
    }
}

#[derive(Default)]
pub struct Rt {
    pub trips: HashMap<String, Trip>,
    /// arrêt → (course, rang dans la course)
    pub at: HashMap<usize, Vec<(String, usize)>>,
    pub cancelled: HashSet<String>,
    /// arrêts non desservis par ligne
    pub skp: HashMap<String, HashSet<usize>>,
    /// retards constatés d'après la position des véhicules (passage.rs)
    pub held: HashMap<String, crate::passage::Held>,
    pub ts: f64,
    pub ok: f64,
    pub alerts: Vec<Alert>,
}

fn num(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.parse().ok(),
        _ => None,
    }
}

fn s(v: &Value) -> String {
    match v {
        Value::String(x) => x.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

/// Début de course (ms) d'après startDate AAAAMMJJ et startTime HH:MM:SS (peut dépasser 24 h).
fn trip_start(tr: &Value) -> Option<f64> {
    let st = s(&tr["startTime"]);
    let (h, m) = (st.get(0..2)?.parse::<f64>().ok()?, st.get(3..5)?.parse::<f64>().ok()?);
    let sd = s(&tr["startDate"]);
    let d = if sd.len() == 8 {
        js_date(sd.get(0..4)?.parse().ok()?, sd.get(4..6)?.parse::<u32>().ok()?.checked_sub(1)?, sd.get(6..8)?.parse().ok()?)
    } else {
        let n = js_sys::Date::new_0();
        js_date(n.get_full_year() as i32, n.get_month(), n.get_date())
    };
    Some(d + (h * 60.0 + m) * 60000.0)
}

fn js_date(y: i32, mo: u32, d: u32) -> f64 {
    js_sys::Date::new_with_year_month_day(y as u32, mo as i32, d as i32).get_time()
}

pub fn effect(e: &str) -> &'static str {
    match e {
        "DETOUR" => "Déviation",
        "STOP_MOVED" => "Arrêt déplacé",
        "NO_SERVICE" => "Pas de service",
        "REDUCED_SERVICE" => "Service réduit",
        "SIGNIFICANT_DELAYS" => "Retards importants",
        "ADDITIONAL_SERVICE" => "Service renforcé",
        "MODIFIED_SERVICE" => "Service modifié",
        "ACCESSIBILITY_ISSUE" => "Accessibilité",
        _ => "Information",
    }
}

impl Rt {
    pub fn ingest_tu(&mut self, j: &Value, net: &Net, now: f64) {
        let mut trips = HashMap::new();
        let mut at: HashMap<usize, Vec<(String, usize)>> = HashMap::new();
        let mut cx = HashSet::new();
        let mut skc: HashMap<String, HashMap<usize, (u32, u32)>> = HashMap::new();
        let (mut same, mut seen) = (0u32, 0u32);
        for e in j["entity"].as_array().map(|v| v.as_slice()).unwrap_or(&[]) {
            let u = &e["tripUpdate"];
            if !u["trip"].is_object() {
                continue;
            }
            let raw = key(&s(&u["trip"]["tripId"])).to_string();
            let rk = key(&s(&u["trip"]["routeId"])).to_string();
            let seq: Vec<usize> = u["stopTimeUpdate"].as_array().into_iter().flatten().filter_map(|x| net.sid.get(key(&s(&x["stopId"]))).copied()).collect();
            let tk = crate::ids::canon(net, &raw, &rk, &u["trip"], &seq);
            if !raw.is_empty() {
                seen += 1;
                same += (tk == raw) as u32;
            }
            if !tk.is_empty() && s(&u["trip"]["scheduleRelationship"]) == "CANCELED" {
                cx.insert(tk);
                continue;
            }
            if tk.is_empty() || !net.r.contains_key(&rk) {
                continue;
            }
            let stu = u["stopTimeUpdate"].as_array().map(|v| v.as_slice()).unwrap_or(&[]);
            let all_sk = !stu.is_empty() && stu.iter().all(|x| s(&x["scheduleRelationship"]) == "SKIPPED");
            let tms: Vec<f64> = stu.iter().filter_map(|x| num(&x["arrival"]["time"]).or(num(&x["departure"]["time"])).map(|t| t * 1000.0)).filter(|t| *t > 0.0).collect();
            let live = if let (Some(lo), Some(hi)) = (tms.iter().cloned().reduce(f64::min), tms.iter().cloned().reduce(f64::max)) {
                hi > now - 5.0 * 60000.0 && lo < now + 90.0 * 60000.0
            } else {
                trip_start(&u["trip"]).map(|t| t > now - 90.0 * 60000.0 && t < now + 60.0 * 60000.0).unwrap_or(false)
            };
            let mut st = vec![];
            let mut skl = vec![];
            for x in stu {
                let rel = s(&x["scheduleRelationship"]);
                let i = net.sid.get(key(&s(&x["stopId"]))).copied();
                if rel == "SKIPPED" {
                    if all_sk || !live {
                        continue;
                    }
                    if let Some(i) = i {
                        skl.push(i);
                        skc.entry(rk.clone()).or_default().entry(i).or_default().0 += 1;
                    }
                    continue;
                }
                if rel == "NO_DATA" {
                    continue;
                }
                let Some(i) = i else { continue };
                let a = num(&x["arrival"]["time"]).or(num(&x["departure"]["time"])).unwrap_or(0.0) * 1000.0;
                let dp = num(&x["departure"]["time"]).or(num(&x["arrival"]["time"])).unwrap_or(0.0) * 1000.0;
                if a <= 0.0 {
                    continue;
                }
                let dl = num(&x["arrival"]["delay"]).or(num(&x["departure"]["delay"]));
                st.push(StopTime { i, a, d: a.max(dp), dl });
                if a > now - 60000.0 {
                    skc.entry(rk.clone()).or_default().entry(i).or_default().1 += 1;
                }
            }
            if st.is_empty() {
                continue;
            }
            let dir = num(&u["trip"]["directionId"]).map(|d| d as usize);
            let head = match net.t.get(&tk) {
                Some(ti) => net.hd.get(ti.1).cloned().unwrap_or_default(),
                None => dir.and_then(|d| net.r[&rk].h.get(d).cloned()).unwrap_or_default(),
            };
            for (n, x) in st.iter().enumerate() {
                if n + 1 < st.len() {
                    at.entry(x.i).or_default().push((tk.clone(), n));
                }
            }
            trips.insert(tk.clone(), Trip { tk, rk, s: st, skipped: skl, head });
        }
        // arrêt « non desservi » : au moins 2 courses le sautent et aucune ne le dessert
        let mut skp: HashMap<String, HashSet<usize>> = HashMap::new();
        for (rk, m) in skc {
            for (i, (n, ok)) in m {
                if ok == 0 && n >= 2 {
                    skp.entry(rk.clone()).or_default().insert(i);
                }
            }
        }
        crate::ids::set_health(same, seen);
        self.trips = trips;
        self.at = at;
        self.cancelled = cx;
        self.skp = skp;
    }

    pub fn ingest_alerts(&mut self, j: &Value, net: &Net) {
        let tr1 = |x: &Value| -> String {
            let l = x["translation"].as_array().map(|v| v.as_slice()).unwrap_or(&[]);
            l.iter().find(|y| s(&y["language"]) == "fr").or(l.first()).map(|y| s(&y["text"])).unwrap_or_default()
        };
        let mut out = vec![];
        for e in j["entity"].as_array().map(|v| v.as_slice()).unwrap_or(&[]) {
            let a = &e["alert"];
            if !a.is_object() {
                continue;
            }
            let per = a["activePeriod"].as_array().filter(|p| !p.is_empty()).map(|p| p.iter().map(|x| (num(&x["start"]).unwrap_or(0.0) * 1000.0, num(&x["end"]).unwrap_or(0.0) * 1000.0)).collect()).unwrap_or_else(|| vec![(0.0, 0.0)]);
            let ie = a["informedEntity"].as_array().map(|v| v.as_slice()).unwrap_or(&[]);
            let url = tr1(&a["url"]);
            let mut head = tr1(&a["headerText"]);
            cut(&mut head, 300);
            let mut desc = tr1(&a["descriptionText"]);
            cut(&mut desc, 3000);
            out.push(Alert {
                head,
                desc,
                eff: effect(&s(&a["effect"])),
                per,
                routes: ie.iter().map(|x| key(&s(&x["routeId"])).to_string()).filter(|k| net.r.contains_key(k)).collect(),
                stops: ie.iter().filter_map(|x| net.sid.get(key(&s(&x["stopId"]))).copied()).collect(),
                url: if url.starts_with("https://www.myastuce.fr/") { url } else { String::new() },
            });
        }
        self.alerts = out;
    }

    pub fn alerts_for(&self, rks: &[String], stops: &[usize], now: f64) -> Vec<&Alert> {
        let active = |a: &Alert| a.per.iter().any(|p| (p.0 == 0.0 || p.0 <= now) && (p.1 == 0.0 || now < p.1));
        let sr: HashSet<&str> = rks.iter().map(|k| k.as_str()).collect();
        let ss: HashSet<usize> = stops.iter().copied().collect();
        self.alerts
            .iter()
            .filter(|a| active(a))
            .filter(|a| {
                if !ss.is_empty() {
                    a.stops.iter().any(|i| ss.contains(i)) || a.stops.is_empty() && a.routes.iter().any(|k| sr.contains(k.as_str()))
                } else {
                    a.routes.iter().any(|k| sr.contains(k.as_str()))
                }
            })
            .collect()
    }

    /// Passage au rang `n`, recalé si le véhicule est visiblement plus en retard que ce que dit le réseau.
    pub fn fix(&self, t: &Trip, n: usize) -> StopTime {
        let mut x = t.s[n];
        if let Some(h) = self.held.get(&t.tk).filter(|h| n >= h.from) {
            x.a += h.shift;
            x.d += h.shift;
            x.dl = Some(x.dl.unwrap_or(0.0) + h.shift / 1000.0);
        }
        x
    }

    /// Prochains passages à un groupe d'arrêts (départ ≥ maintenant − 30 s), triés.
    pub fn board(&self, gr: &[usize], now: f64) -> Vec<(&Trip, StopTime, usize)> {
        let mut v = vec![];
        for &i in gr {
            for (tk, n) in self.at.get(&i).map(|x| x.as_slice()).unwrap_or(&[]) {
                if let Some(t) = self.trips.get(tk) {
                    let x = self.fix(t, *n);
                    if x.d >= now - 30000.0 {
                        v.push((t, x, i));
                    }
                }
            }
        }
        v.sort_by(|a, b| a.1.d.partial_cmp(&b.1.d).unwrap_or(std::cmp::Ordering::Equal));
        v
    }

    /// Ligne perturbée : les horaires ne sont plus fiables pour estimer les positions.
    /// Ce véhicule-ci est-il perturbé ? Des arrêts sautés par d'autres courses de la ligne (déviation partielle)
    /// ne le concernent pas : seuls ceux de sa propre course comptent, avec les alertes vives de la ligne.
    /// La course elle-même quitte son tracé (arrêts sautés, déviation ou suppression aiguë sur sa ligne).
    /// Un « service réduit » ou des retards (annonces de fin de service des fêtes, par ex.) ne changent pas
    /// le chemin suivi : l'estimation reste valable.
    pub fn trip_disrupted(&self, rk: &str, tk: &str, now: f64) -> bool {
        self.trips.get(tk).map(|t| !t.skipped.is_empty()).unwrap_or(false)
            || self.alerts_for(&[rk.to_string()], &[], now).iter().any(|a| matches!(a.eff, "Déviation" | "Pas de service") && a.acute(now))
    }

    pub fn disrupted(&self, rk: &str, now: f64) -> bool {
        self.skp.get(rk).map(|s| !s.is_empty()).unwrap_or(false) || self.alerts_for(&[rk.to_string()], &[], now).iter().any(|a| a.acute(now))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const DAY: f64 = 86_400_000.0;
    fn al(eff: &'static str, n: usize, start: f64, end: f64) -> Alert {
        Alert { head: String::new(), desc: String::new(), eff, per: vec![(start, end)], routes: (0..n).map(|i| i.to_string()).collect(), stops: HashSet::new(), url: String::new() }
    }

    #[test]
    fn service_reduit_ne_bloque_pas_l_estimation() {
        let now = 100.0 * DAY;
        let mut rt = Rt::default();
        rt.alerts.push(al("Service réduit", 1, now - 3_600_000.0, now + 10.0 * DAY));
        assert!(!rt.trip_disrupted("0", "x", now));
        rt.alerts.push(al("Déviation", 1, now - 3_600_000.0, now + DAY));
        assert!(rt.trip_disrupted("0", "x", now));
    }
    #[test]
    fn perturbation_ponctuelle_seulement() {
        let now = 100.0 * DAY;
        // avis vague sur 19 lignes pendant un mois : n'empêche pas d'estimer les positions
        assert!(!al("Service réduit", 19, now - 17.0 * DAY, now + 21.0 * DAY).acute(now));
        // travaux de plusieurs mois : déjà dans les horaires
        assert!(!al("Déviation", 1, now - 90.0 * DAY, now + 30.0 * DAY).acute(now));
        // déviation du jour sur une ligne
        assert!(al("Déviation", 1, now - 2.0 * 3_600_000.0, now + 6.0 * 3_600_000.0).acute(now));
        // déviation longue mais commencée hier
        assert!(al("Pas de service", 2, now - DAY, now + 10.0 * DAY).acute(now));
        // simple arrêt déplacé
        assert!(!al("Arrêt déplacé", 1, now - 3_600_000.0, now + 3_600_000.0).acute(now));
        // terminée
        assert!(!al("Déviation", 1, now - 5.0 * 3_600_000.0, now - 3_600_000.0).acute(now));
    }
    #[test]
    fn coupe_sans_casser_les_accents() {
        let mut s = "é".repeat(200);
        cut(&mut s, 301);
        assert!(s.len() <= 301 && s.chars().all(|c| c == 'é'));
        let mut t = "abc".to_string();
        cut(&mut t, 10);
        assert_eq!(t, "abc");
    }
}
