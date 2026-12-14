//! Geste ou bouton « retour » du téléphone : il revient d'un cran dans l'appli au lieu de la fermer.
//!
//! Tant que l'appli n'est pas à sa racine (carte d'accueil, rien d'ouvert), une entrée d'historique « garde » existe.
//! Le retour du téléphone la consomme : on recule d'un cran (fiche, ligne du plan, plan, page d'onglet), puis on
//! remet une garde si l'on n'est toujours pas à la racine. Revenir à la racine par un bouton de l'appli retire la garde.

use std::cell::Cell;
use wasm_bindgen::prelude::*;

thread_local! {
    static GUARD: Cell<bool> = const { Cell::new(false) };
    static IGNORE: Cell<bool> = const { Cell::new(false) };
}

fn history() -> Option<web_sys::History> {
    web_sys::window()?.history().ok()
}

/// À appeler à chaque changement d'écran.
pub fn sync(root: bool) {
    let Some(h) = history() else { return };
    let g = GUARD.with(|g| g.get());
    if !root && !g {
        if h.push_state_with_url(&JsValue::from_str("rouen"), "", None).is_ok() {
            GUARD.with(|g| g.set(true));
        }
    } else if root && g {
        GUARD.with(|g| g.set(false));
        IGNORE.with(|i| i.set(true));
        let _ = h.back();
    }
}

pub fn install() {
    let f = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
        if IGNORE.with(|i| i.replace(false)) {
            return;
        }
        GUARD.with(|g| g.set(false));
        crate::app::nav_back();
    });
    if let Some(w) = web_sys::window() {
        let _ = w.add_event_listener_with_callback("popstate", f.as_ref().unchecked_ref());
    }
    f.forget();
}
