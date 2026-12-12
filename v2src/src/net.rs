//! Requêtes réseau (fetch) avec délai maximal.

use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;
use web_sys::{AbortController, RequestCache, RequestInit, Response};

pub async fn fetch(url: &str, no_store: bool, timeout_ms: i32) -> Result<Response, String> {
    let w = web_sys::window().ok_or("fenêtre")?;
    let ac = AbortController::new().map_err(|_| "abort")?;
    let init = RequestInit::new();
    init.set_signal(Some(&ac.signal()));
    if no_store {
        init.set_cache(RequestCache::NoStore);
    }
    let ac2 = ac.clone();
    let cb = wasm_bindgen::closure::Closure::once(move || ac2.abort());
    let tid = w.set_timeout_with_callback_and_timeout_and_arguments_0(cb.as_ref().unchecked_ref(), timeout_ms).unwrap_or(0);
    let r = JsFuture::from(w.fetch_with_str_and_init(url, &init)).await;
    w.clear_timeout_with_handle(tid);
    drop(cb);
    let r: Response = r.map_err(|_| "réseau".to_string())?.dyn_into().map_err(|_| "réponse")?;
    if r.status() == 429 {
        return Err("trop de requêtes".into());
    }
    if !r.ok() {
        return Err(format!("erreur {}", r.status()));
    }
    Ok(r)
}

pub async fn fetch_bytes(url: &str) -> Result<Vec<u8>, String> {
    let r = fetch(url, false, 20000).await?;
    let b = JsFuture::from(r.array_buffer().map_err(|_| "corps")?).await.map_err(|_| "corps")?;
    Ok(js_sys::Uint8Array::new(&b).to_vec())
}

pub async fn fetch_text(url: &str, no_store: bool, timeout_ms: i32) -> Result<String, String> {
    let r = fetch(url, no_store, timeout_ms).await?;
    let t = JsFuture::from(r.text().map_err(|_| "corps")?).await.map_err(|_| "corps")?;
    t.as_string().ok_or_else(|| "texte".into())
}
