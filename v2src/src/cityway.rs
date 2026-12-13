//! Flux officiel des positions (Cityway pour la Métropole, GTFS-RT protobuf, ~9 ko compressé, régénéré toutes les 30 s).
//!
//! Mesuré le 13/12/2026 : une même position y apparaît en médiane 18 s avant bus-tracker (qui l'agrège avec le site
//! myastuce.fr). Les deux flux sont fusionnés par `live::Merge` : le plus frais gagne, et une position déjà vue dans
//! l'autre flux n'est jamais reprise comme nouveau relevé (sinon le bus « recule » au rythme du flux le plus lent).

use serde_json::{json, Map, Value};

pub const URL: &str = "https://api.mrn.cityway.fr/dataflow/vehicle-tc-tr/download?provider=TCAR&dataFormat=gtfs-rt";

struct R<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> R<'a> {
    fn varint(&mut self) -> Option<u64> {
        let mut r = 0u64;
        for s in 0..10 {
            let c = *self.b.get(self.i)?;
            self.i += 1;
            r |= ((c & 0x7f) as u64) << (7 * s);
            if c < 0x80 {
                return Some(r);
            }
        }
        None
    }
    /// (numéro de champ, type, contenu) ; le contenu d'un champ de longueur est la tranche, sinon vide
    fn field(&mut self) -> Option<(u32, u8, u64, &'a [u8])> {
        let k = self.varint()?;
        let (n, t) = ((k >> 3) as u32, (k & 7) as u8);
        match t {
            0 => Some((n, t, self.varint()?, &[])),
            1 => {
                let s = self.b.get(self.i..self.i + 8)?;
                self.i += 8;
                Some((n, t, u64::from_le_bytes(s.try_into().ok()?), &[]))
            }
            2 => {
                let l = self.varint()? as usize;
                let s = self.b.get(self.i..self.i.checked_add(l)?)?;
                self.i += l;
                Some((n, t, 0, s))
            }
            5 => {
                let s = self.b.get(self.i..self.i + 4)?;
                self.i += 4;
                Some((n, t, u32::from_le_bytes(s.try_into().ok()?) as u64, &[]))
            }
            _ => None,
        }
    }
}

fn each<'a>(b: &'a [u8], mut f: impl FnMut(u32, u8, u64, &'a [u8])) {
    let mut r = R { b, i: 0 };
    while r.i < b.len() {
        match r.field() {
            Some((n, t, v, s)) => f(n, t, v, s),
            None => break,
        }
    }
}

fn st(s: &[u8]) -> Value {
    Value::String(String::from_utf8_lossy(s).chars().take(80).collect())
}

fn fl(v: u64) -> Value {
    json!(f32::from_bits(v as u32) as f64)
}

/// « TCAR:Vehicle::3148:LOC » → « TCAR:3148 », comme dans bus-tracker
fn vid(s: &str) -> String {
    let num = s.split(':').filter(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())).last();
    match num {
        Some(n) => format!("TCAR:{n}"),
        None => s.to_string(),
    }
}

/// Protobuf GTFS-RT → même forme JSON que bus-tracker, pour réutiliser `live::parse`.
pub fn decode(b: &[u8]) -> Value {
    let mut ts = 0u64;
    let mut ents = vec![];
    each(b, |n, _, _, s| match n {
        1 => each(s, |n, _, v, _| {
            if n == 3 {
                ts = v
            }
        }),
        2 => {
            let mut ve = Map::new();
            each(s, |n, _, _, s| {
                if n != 4 {
                    return;
                }
                each(s, |n, _, v, s| match n {
                    1 => {
                        let mut t = Map::new();
                        each(s, |n, _, v, s| match n {
                            1 => {
                                t.insert("tripId".into(), st(s));
                            }
                            5 => {
                                t.insert("routeId".into(), st(s));
                            }
                            6 => {
                                t.insert("directionId".into(), json!(v));
                            }
                            _ => {}
                        });
                        ve.insert("trip".into(), Value::Object(t));
                    }
                    2 => {
                        let mut p = Map::new();
                        each(s, |n, _, v, _| match n {
                            1 => {
                                p.insert("latitude".into(), fl(v));
                            }
                            2 => {
                                p.insert("longitude".into(), fl(v));
                            }
                            3 => {
                                p.insert("bearing".into(), fl(v));
                            }
                            _ => {}
                        });
                        ve.insert("position".into(), Value::Object(p));
                    }
                    4 => {
                        let s = ["INCOMING_AT", "STOPPED_AT", "IN_TRANSIT_TO"].get(v as usize).copied().unwrap_or("");
                        ve.insert("currentStatus".into(), json!(s));
                    }
                    5 => {
                        ve.insert("timestamp".into(), json!(v));
                    }
                    7 => {
                        ve.insert("stopId".into(), st(s));
                    }
                    8 => {
                        let mut d = Map::new();
                        each(s, |n, _, _, s| {
                            if n == 1 {
                                d.insert("id".into(), json!(vid(&String::from_utf8_lossy(s))));
                            }
                        });
                        ve.insert("vehicle".into(), Value::Object(d));
                    }
                    _ => {}
                });
            });
            if !ve.is_empty() {
                ents.push(json!({ "vehicle": ve }));
            }
        }
        _ => {}
    });
    json!({"header": {"timestamp": ts}, "entity": ents})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn identifiant() {
        assert_eq!(vid("TCAR:Vehicle::3148:LOC"), "TCAR:3148");
        assert_eq!(vid("TCAR:833"), "TCAR:833");
    }
    #[test]
    fn protobuf() {
        // entité : vehicle{ trip{trip_id "TCAR:1", route_id "TCAR:90"}, position{49.44, 1.09}, timestamp 1000, vehicle{id "TCAR:Vehicle::7:LOC"} }
        fn ld(n: u8, b: &[u8]) -> Vec<u8> {
            let mut v = vec![(n << 3) | 2, b.len() as u8];
            v.extend_from_slice(b);
            v
        }
        let trip = [ld(1, b"TCAR:1"), ld(5, b"TCAR:90")].concat();
        let mut pos = vec![(1 << 3) | 5];
        pos.extend_from_slice(&49.44f32.to_le_bytes());
        pos.push((2 << 3) | 5);
        pos.extend_from_slice(&1.09f32.to_le_bytes());
        let veh = [ld(1, &trip), ld(2, &pos), vec![5 << 3, 0xe8, 0x07], ld(8, &ld(1, b"TCAR:Vehicle::7:LOC"))].concat();
        let feed = [ld(1, &[3 << 3, 0x2a]), ld(2, &ld(4, &veh))].concat();
        let j = decode(&feed);
        assert_eq!(j["header"]["timestamp"], 42);
        let v = &j["entity"][0]["vehicle"];
        assert_eq!(v["trip"]["routeId"], "TCAR:90");
        assert_eq!(v["timestamp"], 1000);
        assert_eq!(v["vehicle"]["id"], "TCAR:7");
        assert!((v["position"]["latitude"].as_f64().unwrap() - 49.44).abs() < 1e-4);
    }
}
