pub mod app;
pub mod audit;
pub mod atlas;
pub mod camera;
pub mod cityway;
pub mod data;
pub mod detour;
pub mod gl;
pub mod ids;
pub mod nav;
pub mod nav_ui;
pub mod relief;
pub mod schema;
pub mod passage;
pub mod rattrape;
pub mod trajet;
mod learn;
pub mod live;
pub mod map;
pub mod moments;
pub mod more;
pub mod mvt;
pub mod extras;
pub mod net;
pub mod netplan;
pub mod screens;
pub mod peek;
pub mod backnav;
pub mod panes;
pub mod store;
pub mod plan;
pub mod ribbons;
pub mod rt;
pub mod style;
pub mod tess;
pub mod timetable;
pub mod traffic;
pub mod ui;

use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;

#[wasm_bindgen(start)]
pub fn start() {
    console_error_panic_hook::set_once();
    let Some(doc) = web_sys::window().and_then(|w| w.document()) else { return };
    if let Some(root) = doc.get_element_by_id("app").and_then(|e| e.dyn_into::<web_sys::HtmlElement>().ok()) {
        leptos::mount::mount_to(root, ui::App).forget();
    }
    let Some(canvas) = doc.get_element_by_id("map").and_then(|e| e.dyn_into::<web_sys::HtmlCanvasElement>().ok()) else { return };
    if let Err(e) = map::start(canvas, if extras::is_dark() { style::DARK } else { style::LIGHT }) {
        ui::set_status("Carte indisponible sur cet appareil", "err");
        web_sys::console::error_1(&e.into());
        return;
    }
    // thème clair / sombre suivi en direct
    if let Some(mq) = web_sys::window().and_then(|w| w.match_media("(prefers-color-scheme: dark)").ok().flatten()) {
        let f = Closure::<dyn FnMut()>::new(move || {
            extras::apply_theme();
        });
        mq.set_onchange(Some(f.as_ref().unchecked_ref()));
        f.forget();
    }
    wasm_bindgen_futures::spawn_local(async {
        if let Ok(t) = net::fetch_text("https://tiles.openfreemap.org/planet", false, 15000).await {
            if let Ok(j) = serde_json::from_str::<serde_json::Value>(&t) {
                if let Some(u) = j["tiles"][0].as_str().filter(|u| u.starts_with("https://tiles.openfreemap.org/")) {
                    let u = u.to_string();
                    map::run(move |e| e.tile_url = Some(u));
                }
            }
        }
    });
    extras::apply_theme();
    // hors connexion : l'interface et les données du réseau restent disponibles
    if let Some(w) = web_sys::window() {
        let secure = w.location().protocol().map(|p| p == "https:").unwrap_or(false) || w.location().hostname().map(|h| h == "localhost").unwrap_or(false);
        if secure {
            let o = web_sys::RegistrationOptions::new();
            o.set_update_via_cache(web_sys::ServiceWorkerUpdateViaCache::None);
            let _ = w.navigator().service_worker().register_with_options("sw.js", &o);
        }
    }
    wasm_bindgen_futures::spawn_local(app::boot());
}
