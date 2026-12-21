//! Toucher un tracé sur la carte : une bulle dit quelles lignes passent là, sans quitter la carte.
//! Chaque ligne de la bulle ouvre le plan du réseau sur elle. Disparaît au toucher suivant ou après 10 s.
//! La bulle est ancrée au point de la carte touché : elle suit la carte, et se ferme si ce point sort de l'écran.

use crate::app;
use crate::netplan::{chip, Chip};
use leptos::prelude::*;

#[derive(Clone, PartialEq, Debug)]
pub struct Peek {
    pub x: f64,
    pub y: f64,
    pub lines: Vec<(Chip, String)>,
    pub n: u32,
}

thread_local! {
    static P: std::cell::Cell<Option<RwSignal<Option<Peek>>>> = const { std::cell::Cell::new(None) };
    /// position écran courante de la pointe (suit la carte)
    static POS: std::cell::Cell<Option<RwSignal<(f64, f64)>>> = const { std::cell::Cell::new(None) };
    /// point de la carte touché (lat, lon), calculé à la première image après le toucher
    static LL: std::cell::Cell<Option<(f64, f64)>> = const { std::cell::Cell::new(None) };
}

fn vp() -> (f64, f64) {
    web_sys::window()
        .map(|w| (w.inner_width().ok().and_then(|v| v.as_f64()).unwrap_or(390.0), w.inner_height().ok().and_then(|v| v.as_f64()).unwrap_or(844.0)))
        .unwrap_or((390.0, 844.0))
}

/// À chaque image de la carte : recale la bulle sur son point, ou la ferme s'il quitte l'écran.
pub fn track(e: &crate::map::Engine) {
    if !is_open() {
        return;
    }
    let Some(pos) = POS.with(|p| p.get()) else { return };
    let ll = match LL.with(|l| l.get()) {
        Some(ll) => ll,
        None => {
            let (x, y) = pos.get_untracked();
            let Some((mx, my)) = e.cam.unproject(x, y) else { return };
            let ll = crate::camera::unmerc(mx, my);
            LL.with(|l| l.set(Some(ll)));
            ll
        }
    };
    let (w, h) = vp();
    match e.px(ll.0, ll.1) {
        Some((x, y)) if (0.0..=w).contains(&x) && (0.0..=h).contains(&y) => {
            let (ox, oy) = pos.get_untracked();
            if (x - ox).abs() > 0.4 || (y - oy).abs() > 0.4 {
                pos.set((x, y));
            }
        }
        _ => clear(),
    }
}

fn sig() -> Option<RwSignal<Option<Peek>>> {
    P.with(|p| p.get())
}

pub fn is_open() -> bool {
    sig().map(|s| s.with_untracked(|p| p.is_some())).unwrap_or(false)
}

pub fn clear() {
    if let Some(s) = sig() {
        if s.with_untracked(|p| p.is_some()) {
            s.set(None);
        }
    }
}

pub fn show(net: &crate::data::Net, keys: &[String], x: f64, y: f64) {
    let Some(s) = sig() else { return };
    let lines: Vec<(Chip, String)> = keys.iter().filter_map(|k| Some((chip(net, k)?, net.r.get(k)?.l.replace("<>", "↔")))).collect();
    if lines.is_empty() {
        return;
    }
    let n = s.with_untracked(|p| p.as_ref().map(|p| p.n + 1).unwrap_or(1));
    LL.with(|l| l.set(None));
    if let Some(p) = POS.with(|p| p.get()) {
        p.set((x, y));
    }
    s.set(Some(Peek { x, y, lines, n }));
    crate::map::run(|e| e.dirty = true);
    crate::backnav::sync(false);
    // disparaît seule si on ne la touche pas
    let cb = wasm_bindgen::closure::Closure::once_into_js(move || {
        if s.with_untracked(|p| p.as_ref().map(|p| p.n) == Some(n)) {
            s.set(None);
        }
    });
    if let Some(w) = web_sys::window() {
        let _ = w.set_timeout_with_callback_and_timeout_and_arguments_0(wasm_bindgen::JsCast::unchecked_ref(&cb), 10_000);
    }
}

#[component]
pub fn LinePeek() -> impl IntoView {
    let s = RwSignal::new(None::<Peek>);
    let pos = RwSignal::new((0.0f64, 0.0f64));
    P.with(|p| p.set(Some(s)));
    POS.with(|p| p.set(Some(pos)));
    // placement recalculé quand la carte bouge ; le contenu, lui, n'est pas reconstruit
    let place = move || {
        let (w, h) = vp();
        let (x, y) = pos.get();
        let bw = 290.0f64.min(w - 24.0);
        let left = (x - bw / 2.0).clamp(12.0, w - bw - 12.0);
        // au-dessus du doigt, ou dessous s'il n'y a pas la place
        let above = y > 220.0;
        let at = if above { format!("left:{left}px;bottom:{}px;width:{bw}px", h - y + 18.0) } else { format!("left:{left}px;top:{}px;width:{bw}px", y + 18.0) };
        let tip = (x - left).clamp(18.0, bw - 18.0);
        (format!("{at};--tip:{tip}px"), !above)
    };
    move || {
        s.get().map(|p| {
            view! {
                <span class="pk-ring" style=move || { let (x, y) = pos.get(); format!("left:{x}px;top:{y}px") } aria-hidden="true"></span>
                <div class="pk glass" class:below=move || place().1 style=move || place().0 role="dialog" aria-label="Lignes à cet endroit">
                    <ul>
                        {p.lines.into_iter().enumerate().map(|(k, (c, label))| {
                            let key = c.key.clone();
                            view! {
                                <li style=format!("--k:{k}")>
                                    <button on:click=move |_| { clear(); app::select_line(&key) }>
                                        <span class="pk-chip" style=format!("--bg:{};--fg:{}", c.bg, c.fg)>{c.name.clone()}</span>
                                        <span class="pk-l">{label}</span>
                                        <i class="chev" aria-hidden="true"></i>
                                    </button>
                                </li>
                            }
                        }).collect_view()}
                    </ul>
                </div>
            }
        })
    }
}
