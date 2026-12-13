//! Données personnelles (lieux, trajets programmés) chiffrées AES-GCM 256 bits.
//! Compatible avec la version précédente : même clé non exportable dans IndexedDB « rouen-sec »,
//! même format « enc1:iv:texte » dans localStorage. Rien n'est jamais écrit en clair.

use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
pub struct PtRef {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub me: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lat: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lon: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Place {
    pub id: String,
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    #[serde(default)]
    pub exit: f64,
    #[serde(default)]
    pub ico: Option<String>,
    #[serde(default)]
    pub addr: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Trip {
    pub id: String,
    pub name: String,
    pub a: PtRef,
    pub b: PtRef,
    pub time: String,
    pub days: Vec<u32>,
    #[serde(default = "ten")]
    pub lead: f64,
    #[serde(default = "three")]
    pub margin: f64,
    #[serde(default = "yes")]
    pub on: bool,
}
fn ten() -> f64 {
    10.0
}
fn three() -> f64 {
    3.0
}
fn yes() -> bool {
    true
}

#[derive(Default)]
pub struct Personal {
    pub places: Vec<Place>,
    pub trips: Vec<Trip>,
    pub ready: bool,
}

thread_local! {
    pub static P: RefCell<Personal> = RefCell::new(Personal::default());
    static KEY: RefCell<Option<web_sys::CryptoKey>> = const { RefCell::new(None) };
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn b64(d: &[u8]) -> String {
    let mut o = String::with_capacity(d.len().div_ceil(3) * 4);
    for c in d.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        o.push(B64[(n >> 18) as usize & 63] as char);
        o.push(B64[(n >> 12) as usize & 63] as char);
        o.push(if c.len() > 1 { B64[(n >> 6) as usize & 63] as char } else { '=' });
        o.push(if c.len() > 2 { B64[n as usize & 63] as char } else { '=' });
    }
    o
}

pub fn unb64(s: &str) -> Option<Vec<u8>> {
    let mut o = vec![];
    let mut buf = 0u32;
    let mut bits = 0;
    for ch in s.bytes() {
        if ch == b'=' {
            break;
        }
        let v = B64.iter().position(|&x| x == ch)? as u32;
        buf = buf << 6 | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            o.push((buf >> bits) as u8);
        }
    }
    Some(o)
}

fn req_promise(r: &web_sys::IdbRequest) -> js_sys::Promise {
    let r = r.clone();
    js_sys::Promise::new(&mut |res, rej| {
        let r2 = r.clone();
        let ok = Closure::once_into_js(move || {
            let _ = res.call1(&JsValue::NULL, &r2.result().unwrap_or(JsValue::UNDEFINED));
        });
        let ko = Closure::once_into_js(move || {
            let _ = rej.call0(&JsValue::NULL);
        });
        r.set_onsuccess(Some(ok.unchecked_ref()));
        r.set_onerror(Some(ko.unchecked_ref()));
    })
}

async fn db() -> Result<web_sys::IdbDatabase, JsValue> {
    let f = web_sys::window().ok_or("w")?.indexed_db()?.ok_or("idb")?;
    let r = f.open_with_u32("rouen-sec", 1)?;
    let up = Closure::<dyn FnMut(web_sys::Event)>::new(move |e: web_sys::Event| {
        if let Some(rq) = e.target().and_then(|t| t.dyn_into::<web_sys::IdbOpenDbRequest>().ok()) {
            if let Ok(d) = rq.result().and_then(|v| v.dyn_into::<web_sys::IdbDatabase>()) {
                let _ = d.create_object_store("k");
            }
        }
    });
    r.set_onupgradeneeded(Some(up.as_ref().unchecked_ref()));
    let v = JsFuture::from(req_promise(&r)).await?;
    drop(up);
    v.dyn_into()
}

fn subtle() -> Option<web_sys::SubtleCrypto> {
    Some(web_sys::window()?.crypto().ok()?.subtle())
}

async fn key() -> Result<web_sys::CryptoKey, JsValue> {
    if let Some(k) = KEY.with(|k| k.borrow().clone()) {
        return Ok(k);
    }
    let d = db().await?;
    let tx = d.transaction_with_str("k")?;
    let got = JsFuture::from(req_promise(&tx.object_store("k")?.get(&"main".into())?)).await?;
    let k: web_sys::CryptoKey = if got.is_undefined() || got.is_null() {
        let alg = js_sys::Object::new();
        js_sys::Reflect::set(&alg, &"name".into(), &"AES-GCM".into())?;
        js_sys::Reflect::set(&alg, &"length".into(), &256.into())?;
        let usages = js_sys::Array::of2(&"encrypt".into(), &"decrypt".into());
        let k: web_sys::CryptoKey = JsFuture::from(subtle().ok_or("crypto")?.generate_key_with_object(&alg, false, &usages)?).await?.dyn_into()?;
        let tx = d.transaction_with_str_and_mode("k", web_sys::IdbTransactionMode::Readwrite)?;
        JsFuture::from(req_promise(&tx.object_store("k")?.put_with_key(&k, &"main".into())?)).await?;
        k
    } else {
        got.dyn_into()?
    };
    KEY.with(|x| *x.borrow_mut() = Some(k.clone()));
    Ok(k)
}

fn ls() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok().flatten()
}

fn gcm(iv: &[u8]) -> Result<js_sys::Object, JsValue> {
    let o = js_sys::Object::new();
    js_sys::Reflect::set(&o, &"name".into(), &"AES-GCM".into())?;
    js_sys::Reflect::set(&o, &"iv".into(), &js_sys::Uint8Array::from(iv))?;
    Ok(o)
}

pub async fn set(name: &str, json: &str) -> bool {
    let r: Result<(), JsValue> = async {
        let k = key().await?;
        let mut iv = [0u8; 12];
        web_sys::window().ok_or("w")?.crypto()?.get_random_values_with_u8_array(&mut iv)?;
        let data = js_sys::Uint8Array::from(json.as_bytes());
        let ct = JsFuture::from(subtle().ok_or("crypto")?.encrypt_with_object_and_buffer_source(&gcm(&iv)?, &k, &data)?).await?;
        let ct = js_sys::Uint8Array::new(&ct).to_vec();
        ls().ok_or("ls")?.set_item(name, &format!("enc1:{}:{}", b64(&iv), b64(&ct)))?;
        Ok(())
    }
    .await;
    if r.is_err() {
        // jamais d'écriture en clair : sans chiffrement, les données restent en mémoire pour la session
        if let Some(s) = ls() {
            let _ = s.remove_item(name);
        }
        return false;
    }
    true
}

pub async fn get(name: &str) -> Option<String> {
    let raw = ls()?.get_item(name).ok().flatten()?;
    if !raw.starts_with("enc1:") {
        // ancienne donnée en clair : chiffrée au passage
        set(name, &raw).await;
        return Some(raw);
    }
    let mut it = raw.splitn(3, ':');
    it.next();
    let (iv, ct) = (unb64(it.next()?)?, unb64(it.next()?)?);
    let k = key().await.ok()?;
    let data = js_sys::Uint8Array::from(ct.as_slice());
    let pt = JsFuture::from(subtle()?.decrypt_with_object_and_buffer_source(&gcm(&iv).ok()?, &k, &data).ok()?).await.ok()?;
    String::from_utf8(js_sys::Uint8Array::new(&pt).to_vec()).ok()
}

pub async fn load() {
    let places: Vec<Place> = get("rouen-places").await.and_then(|t| serde_json::from_str::<Vec<serde_json::Value>>(&t).ok()).unwrap_or_default().into_iter().filter_map(|v| serde_json::from_value::<Place>(v).ok()).filter(|p| p.lat.is_finite() && p.lon.is_finite()).map(|mut p| {
        p.name = p.name.chars().take(60).collect();
        p.exit = p.exit.clamp(0.0, 30.0);
        p
    }).take(50).collect();
    let trips: Vec<Trip> = get("rouen-trips").await.and_then(|t| serde_json::from_str::<Vec<serde_json::Value>>(&t).ok()).unwrap_or_default().into_iter().filter_map(|v| serde_json::from_value::<Trip>(v).ok()).filter(|t| t.time.len() == 5 && t.time.as_bytes()[2] == b':').take(50).collect();
    P.with(|p| {
        let mut p = p.borrow_mut();
        p.places = places;
        p.trips = trips;
        p.ready = true;
    });
}

pub fn save_places() {
    let j = P.with(|p| serde_json::to_string(&p.borrow().places).unwrap_or_default());
    wasm_bindgen_futures::spawn_local(async move {
        if !set("rouen-places", &j).await {
            crate::ui::toast("Stockage sécurisé indisponible : tes lieux ne seront pas gardés après fermeture");
        }
    });
}

pub fn save_trips() {
    let j = P.with(|p| serde_json::to_string(&p.borrow().trips).unwrap_or_default());
    wasm_bindgen_futures::spawn_local(async move {
        if !set("rouen-trips", &j).await {
            crate::ui::toast("Stockage sécurisé indisponible : tes trajets ne seront pas gardés après fermeture");
        }
    });
}

/// Efface toutes les données de l'appli sur cet appareil.
pub fn wipe() {
    crate::learn::forget();
    if let Some(s) = ls() {
        let keys: Vec<String> = (0..s.length().unwrap_or(0)).filter_map(|i| s.key(i).ok().flatten()).filter(|k| k.starts_with("rouen-")).collect();
        for k in keys {
            let _ = s.remove_item(&k);
        }
    }
    if let Some(f) = web_sys::window().and_then(|w| w.indexed_db().ok().flatten()) {
        let _ = f.delete_database("rouen-sec");
    }
    KEY.with(|k| *k.borrow_mut() = None);
    P.with(|p| *p.borrow_mut() = Personal { ready: true, ..Default::default() });
}

pub fn is_home(p: &Place) -> bool {
    p.ico.as_deref() == Some("home") || p.ico.is_none() && {
        let n = crate::ui::fold(&p.name);
        n.contains("maison") || n.contains("domicile") || n == "chez moi"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn base64() {
        for s in ["", "a", "ab", "abc", "abcd", "€ éé"] {
            assert_eq!(unb64(&b64(s.as_bytes())).unwrap(), s.as_bytes());
        }
        assert_eq!(b64(b"Man"), "TWFu");
    }
}
