//! Circulation des voitures en temps réel (TomTom Traffic Flow, tuiles vectorielles), facultative.
//!
//! La clé TomTom est saisie dans les réglages et gardée sur l'appareil (localStorage) : elle n'est jamais dans le
//! code ni dans le dépôt, et n'est envoyée qu'à api.tomtom.com. Sans clé, rien n'est demandé.
//!
//! Biais prévus :
//! - TomTom donne la vitesse par rapport à la route vide (`relative_speed`), alors que les vitesses apprises des bus
//!   contiennent déjà les ralentissements habituels. Appliquer ce rapport tel quel compterait deux fois le bouchon
//!   de 8 h. On apprend donc, par portion de rue, par sens et par tranche horaire, ce que TomTom indique d'habitude,
//!   et on n'applique que l'écart « maintenant / d'habitude » (borné de 0,5 à 1,5, rétréci tant que peu de mesures).
//! - Voies réservées et métro : jamais corrigés (le filtre est fait par l'appelant, comme pour le croisement des bus).
//! - Rues voisines dans la même case : valeurs moyennées ; le sens de circulation départage les rues qui se croisent.
//! - Données mobiles : seules les tuiles où roule un bus sont demandées, toutes les 5 min, appli au premier plan.

use crate::mvt;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

const Z: u32 = 14;
const KEY_LS: &str = "rouen-tomtom-cle";
const MAX_TILES: usize = 60;

#[derive(Default)]
struct Tt {
    /// case de rue → (vitesse relative 0..1, instant de la mesure)
    now: HashMap<(i32, i32, u8), (f64, f64)>,
    tiles: u64,
    bytes: u64,
    /// "" ok, sinon raison de l'arrêt (clé refusée, quota…)
    err: String,
    legacy: bool,
}

thread_local! {
    static T: RefCell<Tt> = RefCell::new(Tt::default());
}

fn ls() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok().flatten()
}

pub fn key() -> Option<String> {
    ls().and_then(|s| s.get_item(KEY_LS).ok().flatten()).filter(|k| valid(k))
}

/// Une clé TomTom : lettres et chiffres uniquement (rien qui puisse modifier l'adresse demandée).
pub fn valid(k: &str) -> bool {
    (16..=64).contains(&k.len()) && k.bytes().all(|b| b.is_ascii_alphanumeric())
}

pub fn set_key(k: Option<&str>) -> bool {
    let Some(s) = ls() else { return false };
    match k.map(str::trim) {
        Some(k) if valid(k) => {
            let _ = s.set_item(KEY_LS, k);
            T.with(|t| t.borrow_mut().err.clear());
            true
        }
        Some(_) => false,
        None => {
            let _ = s.remove_item(KEY_LS);
            T.with(|t| *t.borrow_mut() = Tt::default());
            true
        }
    }
}

/// (tuiles lues, octets reçus, erreur éventuelle) depuis l'ouverture.
pub fn stats() -> (u64, u64, String) {
    T.with(|t| {
        let t = t.borrow();
        (t.tiles, t.bytes, t.err.clone())
    })
}

fn tile_of(lat: f64, lon: f64) -> (u32, u32) {
    let n = (1u32 << Z) as f64;
    let x = ((lon + 180.0) / 360.0 * n).floor();
    let r = lat.to_radians();
    let y = ((1.0 - (r.tan() + 1.0 / r.cos()).ln() / std::f64::consts::PI) / 2.0 * n).floor();
    (x as u32, y as u32)
}

fn to_ll(tx: u32, ty: u32, ext: f64, p: [i32; 2]) -> (f64, f64) {
    let n = (1u32 << Z) as f64;
    let x = (tx as f64 + p[0] as f64 / ext) / n;
    let y = (ty as f64 + p[1] as f64 / ext) / n;
    let lat = (std::f64::consts::PI * (1.0 - 2.0 * y)).sinh().atan().to_degrees();
    (lat, x * 360.0 - 180.0)
}

/// Lit une tuile : chaque ligne est découpée tous les ~20 m en cases de rue orientées dans son sens.
fn ingest_tile(b: &[u8], tx: u32, ty: u32, acc: &mut HashMap<(i32, i32, u8), (f64, f64)>) {
    for l in mvt::decode(b, &|n| n == "Traffic flow") {
        let ext = l.extent.max(1) as f64;
        for f in &l.features {
            if f.kind != mvt::Kind::Line {
                continue;
            }
            let rs = l.num(f, "relative_speed").or_else(|| l.num(f, "traffic_level"));
            let Some(rs) = rs.filter(|x| x.is_finite()) else { continue };
            let rs = if matches!(l.get(f, "road_closure"), Some(mvt::Val::B(true))) { 0.0 } else { rs.clamp(0.0, 1.2) };
            for line in &f.geom {
                let pts: Vec<(f64, f64)> = line.iter().map(|p| to_ll(tx, ty, ext, *p)).collect();
                for w in pts.windows(2) {
                    let dl = crate::data::dist(w[0].0, w[0].1, w[1].0, w[1].1);
                    if dl < 0.5 {
                        continue;
                    }
                    let hd = (((w[1].1 - w[0].1) * w[0].0.to_radians().cos()).atan2(w[1].0 - w[0].0).to_degrees() + 360.0) % 360.0;
                    let n = (dl / 20.0).ceil() as usize;
                    for k in 0..=n {
                        let fr = k as f64 / n as f64;
                        let c = crate::learn::cell(w[0].0 + (w[1].0 - w[0].0) * fr, w[0].1 + (w[1].1 - w[0].1) * fr, hd);
                        let e = acc.entry(c).or_insert((0.0, 0.0));
                        e.0 += rs;
                        e.1 += 1.0;
                    }
                }
            }
        }
    }
}

/// Rapport circulation « maintenant / d'habitude à cette heure » dans la case (None si inconnu).
pub fn ratio(lat: f64, lon: f64, hd: f64, now: f64) -> Option<f64> {
    let k = crate::learn::cell(lat, lon, hd);
    let (rs, at) = T.with(|t| t.borrow().now.get(&k).copied())?;
    if now - at > 15.0 * 60_000.0 {
        return None;
    }
    crate::learn::traffic_ratio(k, rs, at)
}

async fn fetch_tile(k: &str, x: u32, y: u32, legacy: bool) -> Result<Vec<u8>, String> {
    let url = if legacy {
        format!("https://api.tomtom.com/traffic/map/4/tile/flow/relative/{Z}/{x}/{y}.pbf?key={k}")
    } else {
        format!("https://api.tomtom.com/maps/orbis/traffic/flow/vector/tile/{Z}/{x}/{y}?apiVersion=2&key={k}&attributes=tags%28relative_speed%2Croad_closure%29")
    };
    let r = crate::net::fetch(&url, true, 15000).await?;
    let b = wasm_bindgen_futures::JsFuture::from(r.array_buffer().map_err(|_| "corps")?).await.map_err(|_| "corps")?;
    Ok(js_sys::Uint8Array::new(&b).to_vec())
}

pub async fn poll() {
    loop {
        let vis = web_sys::window().and_then(|w| w.document()).map(|d| !d.hidden()).unwrap_or(true);
        let mut wait = 300_000;
        if let (true, Some(k)) = (vis, key()) {
            // tuiles où roule un bus en ce moment (ni métro ni ligne inconnue)
            let tiles: Vec<(u32, u32)> = crate::app::with(|a| {
                let now = js_sys::Date::now();
                let mut set = HashSet::new();
                for o in a.fleet.v.values() {
                    let v = &o.v;
                    let road = v.rk.as_ref().and_then(|r| a.net.r.get(r)).map(|r| r.t > 2).unwrap_or(false);
                    if road && v.ts > 0.0 && now - v.ts < 180_000.0 {
                        set.insert(tile_of(v.lat, v.lon));
                    }
                }
                let mut v: Vec<_> = set.into_iter().collect();
                v.sort();
                v.truncate(MAX_TILES);
                v
            })
            .unwrap_or_default();
            // positions pas encore chargées : on réessaie bientôt
            if tiles.is_empty() {
                crate::app::sleep(15_000).await;
                continue;
            }
            let mut acc: HashMap<(i32, i32, u8), (f64, f64)> = HashMap::new();
            let at = js_sys::Date::now();
            let mut legacy = T.with(|t| t.borrow().legacy);
            let mut stop = String::new();
            for (x, y) in tiles {
                let r = match fetch_tile(&k, x, y, legacy).await {
                    // une clé ancienne génération n'ouvre pas l'API Orbis : on essaie l'API historique une fois
                    Err(e) if e == "erreur 403" && !legacy => {
                        legacy = true;
                        fetch_tile(&k, x, y, true).await
                    }
                    r => r,
                };
                match r {
                    Ok(b) => {
                        T.with(|t| {
                            let mut t = t.borrow_mut();
                            t.tiles += 1;
                            t.bytes += b.len() as u64;
                        });
                        ingest_tile(&b, x, y, &mut acc);
                    }
                    Err(e) => {
                        stop = match e.as_str() {
                            "erreur 403" | "erreur 401" => "clé refusée par TomTom".into(),
                            "trop de requêtes" => "quota TomTom atteint, nouvel essai dans 1 h".into(),
                            _ => String::new(),
                        };
                        if !stop.is_empty() {
                            break;
                        }
                    }
                }
            }
            T.with(|t| {
                let mut t = t.borrow_mut();
                t.legacy = legacy;
                for (c, (s, n)) in acc {
                    t.now.insert(c, (s / n, at));
                }
                t.now.retain(|_, v| at - v.1 < 15.0 * 60_000.0);
                if !stop.is_empty() {
                    t.legacy = false;
                }
                t.err = stop.clone();
            });
            if stop.starts_with("clé") {
                // clé refusée : on attend qu'elle soit changée dans les réglages
                while key().as_deref() == Some(k.as_str()) && T.with(|t| !t.borrow().err.is_empty()) {
                    crate::app::sleep(10_000).await;
                }
                continue;
            }
            if stop.starts_with("quota") {
                wait = 3_600_000;
            }
        } else {
            wait = 20_000;
        }
        crate::app::sleep(wait).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tuile_et_retour() {
        let (x, y) = tile_of(49.4431, 1.0993);
        let (la, lo) = to_ll(x, y, 4096.0, [2048, 2048]);
        assert!((la - 49.4431).abs() < 0.02 && (lo - 1.0993).abs() < 0.02);
        assert!(valid("abcDEF0123456789xyz") && !valid("abc&x=1") && !valid("court"));
    }
}
