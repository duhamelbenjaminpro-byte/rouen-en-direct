//! Interface (Leptos) : barre de recherche, état du flux, feuille du bas, fiches.

use crate::app;
use crate::data::Group;
use crate::map;
use leptos::prelude::*;
use std::cell::RefCell;
use wasm_bindgen::JsCast;

#[derive(Clone, PartialEq, Debug)]
pub struct LineRow {
    pub key: String,
    pub name: String,
    pub label: String,
    pub bg: String,
    pub fg: String,
    pub group: Group,
}

#[derive(Clone, PartialEq, Debug)]
pub struct VehView {
    pub id: String,
    pub line: String,
    pub badge: String,
    pub bg: String,
    pub fg: String,
    pub head: String,
    pub num: String,
    pub at: String,
    pub seen: String,
    pub occ: String,
    pub acc: bool,
    pub img: &'static str,
    pub follow: bool,
    pub stale: bool,
}

#[derive(Clone, PartialEq, Debug)]
pub struct LineView {
    pub key: String,
    pub name: String,
    pub label: String,
    pub bg: String,
    pub fg: String,
    pub count: usize,
    pub vehicles: Vec<(String, String, String)>,
    pub kind_img: &'static str,
}

#[derive(Clone, PartialEq, Debug)]
pub struct StopView {
    pub name: String,
    pub lines: Vec<LineRow>,
    pub img: &'static str,
    pub access: bool,
    pub near: Vec<(String, String, String, String)>,
}

#[derive(Clone, PartialEq, Debug)]
pub enum View {
    Home,
    Line(LineView),
    Veh(VehView),
    Stop(StopView),
}

#[derive(Clone, Copy)]
struct Ui {
    status: RwSignal<(String, String)>,
    view: RwSignal<View>,
    lines: RwSignal<Vec<LineRow>>,
    toast: RwSignal<Option<String>>,
    /// position de la feuille : 0 repliée, 1 mi-hauteur, 2 haute
    snap: RwSignal<u8>,
    query: RwSignal<String>,
}

thread_local! {
    static UI: RefCell<Option<Ui>> = const { RefCell::new(None) };
}

fn ui() -> Option<Ui> {
    UI.with(|u| *u.borrow())
}

pub fn set_status(t: &str, k: &str) {
    if let Some(u) = ui() {
        let v = (t.to_string(), k.to_string());
        if u.status.get_untracked() != v {
            u.status.set(v);
        }
    }
}

pub fn set_view(v: View) {
    if let Some(u) = ui() {
        let was_home = matches!(u.view.get_untracked(), View::Home);
        if u.view.get_untracked() != v {
            let opening = was_home && !matches!(v, View::Home);
            u.view.set(v);
            if opening && u.snap.get_untracked() == 0 {
                u.snap.set(1);
            }
        }
    }
}

pub fn set_lines(l: Vec<LineRow>) {
    if let Some(u) = ui() {
        u.lines.set(l);
    }
}

pub fn toast(t: &str) {
    if let Some(u) = ui() {
        u.toast.set(Some(t.to_string()));
        let t2 = t.to_string();
        wasm_bindgen_futures::spawn_local(async move {
            app::sleep(3200).await;
            if u.toast.get_untracked().as_deref() == Some(t2.as_str()) {
                u.toast.set(None);
            }
        });
    }
}

/// « Théâtre » = « theatre », « St-Sever » = « saint sever »
pub fn fold(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        let c = match c {
            'à' | 'â' | 'ä' | 'á' | 'À' | 'Â' | 'Ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' | 'Ë' => 'e',
            'î' | 'ï' | 'Î' | 'Ï' => 'i',
            'ô' | 'ö' | 'Ô' | 'Ö' => 'o',
            'ù' | 'û' | 'ü' | 'Ù' | 'Û' | 'Ü' => 'u',
            'ç' | 'Ç' => 'c',
            '-' | '\'' | '’' | '.' | ',' | '/' | '(' | ')' => ' ',
            c => c.to_ascii_lowercase(),
        };
        o.push(c);
    }
    o.split_whitespace().map(|w| if w == "st" { "saint" } else if w == "ste" { "sainte" } else { w }).collect::<Vec<_>>().join(" ")
}

const SNAPS: [f64; 3] = [0.24, 0.5, 0.86];

fn sheet_px(snap: u8) -> f64 {
    let h = web_sys::window().and_then(|w| w.inner_height().ok()).and_then(|v| v.as_f64()).unwrap_or(844.0);
    (h * SNAPS[snap as usize]).max(150.0)
}

fn sync_pad(snap: u8) {
    let px = sheet_px(snap.min(1));
    map::run(move |e| {
        e.pad_bottom = px;
        e.pad_top = 72.0;
        e.dirty = true;
    });
}

#[component]
fn Badge(name: String, bg: String, fg: String) -> impl IntoView {
    view! { <span class="badge" style=format!("--bg:{bg};--fg:{fg}")>{name}</span> }
}

#[component]
fn Home(lines: RwSignal<Vec<LineRow>>) -> impl IntoView {
    let groups = move || {
        let l = lines.get();
        let mut out: Vec<(Group, Vec<LineRow>)> = vec![];
        for r in l {
            match out.last_mut() {
                Some((g, v)) if *g == r.group => v.push(r),
                _ => out.push((r.group, vec![r])),
            }
        }
        out
    };
    view! {
        <div class="pane">
            <h2>"Lignes"</h2>
            {move || {
                groups()
                    .into_iter()
                    .map(|(g, rows)| {
                        view! {
                            <section class="grp">
                                <h3>{g.label()}</h3>
                                <ul class="rows">
                                    {rows
                                        .into_iter()
                                        .map(|r| {
                                            let k = r.key.clone();
                                            view! {
                                                <li>
                                                    <button class="row" on:click=move |_| app::select_line(&k)>
                                                        <Badge name=r.name.clone() bg=r.bg.clone() fg=r.fg.clone()/>
                                                        <span class="lbl">{r.label.clone()}</span>
                                                    </button>
                                                </li>
                                            }
                                        })
                                        .collect_view()}
                                </ul>
                            </section>
                        }
                    })
                    .collect_view()
            }}
        </div>
    }
}

#[component]
fn Back(label: &'static str) -> impl IntoView {
    view! {
        <button class="back" on:click=move |_| app::back()>
            <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M15 5l-7 7 7 7" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/></svg>
            {label}
        </button>
    }
}

#[component]
fn LinePane(v: LineView) -> impl IntoView {
    let count = match v.count {
        0 => "Aucun véhicule en service en ce moment".to_string(),
        1 => "1 véhicule en service".to_string(),
        n => format!("{n} véhicules en service"),
    };
    view! {
        <div class="pane">
            <Back label="Toutes les lignes"/>
            <div class="hero">
                <img class="illu" src=format!("img/{}.webp", v.kind_img) alt="" width="512" height="340"/>
            </div>
            <div class="title">
                <Badge name=v.name.clone() bg=v.bg.clone() fg=v.fg.clone()/>
                <h2>{v.label.clone()}</h2>
            </div>
            <p class="muted">{count}</p>
            <ul class="rows">
                {v.vehicles
                    .into_iter()
                    .map(|(id, head, stop)| {
                        let id2 = id.clone();
                        view! {
                            <li>
                                <button class="row" on:click=move |_| app::select_vehicle(&id2, true)>
                                    <span class="lbl">
                                        <b>{if head.is_empty() { "Destination inconnue".to_string() } else { format!("Vers {head}") }}</b>
                                        <small>{if stop.is_empty() { String::new() } else { format!("Près de {stop}") }}</small>
                                    </span>
                                </button>
                            </li>
                        }
                    })
                    .collect_view()}
            </ul>
        </div>
    }
}

#[component]
fn VehPane(v: VehView) -> impl IntoView {
    let follow = v.follow;
    view! {
        <div class="pane">
            <Back label="Retour"/>
            <div class="hero">
                <img class="illu" src=format!("img/{}.webp", v.img) alt="" width="512" height="340"/>
            </div>
            <div class="title">
                <Badge name=v.badge.clone() bg=v.bg.clone() fg=v.fg.clone()/>
                <h2>{if v.head.is_empty() { v.line.clone() } else { format!("Vers {}", v.head) }}</h2>
            </div>
            <p class="muted">{format!("Véhicule n° {}", v.num)}{if v.seen.is_empty() { String::new() } else { format!(" · position {}", v.seen) }}</p>
            {(!v.at.is_empty()).then(|| view! { <p class="line">{v.at.clone()}</p> })}
            {v.stale.then(|| view! { <p class="warn">"Position ancienne : le véhicule ne transmet plus."</p> })}
            <dl class="facts">
                {(!v.occ.is_empty()).then(|| view! { <div><dt>"Affluence"</dt><dd>{v.occ.clone()}</dd></div> })}
                <div><dt>"Accessible en fauteuil"</dt><dd>{if v.acc { "Oui" } else { "Non signalé" }}</dd></div>
            </dl>
            <label class="switch">
                <span>"Suivre sur la carte"</span>
                <input type="checkbox" role="switch" prop:checked=follow on:change=move |ev| {
                    let on = ev.target().and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok()).map(|i| i.checked()).unwrap_or(false);
                    app::set_follow(on);
                }/>
                <i aria-hidden="true"></i>
            </label>
        </div>
    }
}

#[component]
fn StopPane(v: StopView) -> impl IntoView {
    view! {
        <div class="pane">
            <Back label="Retour"/>
            <div class="hero">
                <img class="illu" src=format!("img/{}.webp", v.img) alt="" width="512" height="340"/>
            </div>
            <h2>{v.name.clone()}</h2>
            {v.access.then(|| view! { <p class="muted">"Arrêt accessible en fauteuil"</p> })}
            <div class="chips">
                {v.lines
                    .into_iter()
                    .map(|r| {
                        let k = r.key.clone();
                        view! { <button class="chipbtn" on:click=move |_| app::select_line(&k)><Badge name=r.name.clone() bg=r.bg.clone() fg=r.fg.clone()/></button> }
                    })
                    .collect_view()}
            </div>
            <h3>"En ce moment"</h3>
            {if v.near.is_empty() {
                view! { <p class="muted">"Aucun véhicule à quai ou en approche."</p> }.into_any()
            } else {
                view! {
                    <ul class="rows">
                        {v.near.into_iter().map(|(n, bg, fg, t)| view! { <li class="row static"><Badge name=n bg=bg fg=fg/><span class="lbl">{t}</span></li> }).collect_view()}
                    </ul>
                }
                    .into_any()
            }}
        </div>
    }
}

#[component]
fn Search(q: RwSignal<String>, lines: RwSignal<Vec<LineRow>>) -> impl IntoView {
    let results = move || {
        let s = fold(&q.get());
        if s.len() < 1 {
            return (vec![], vec![]);
        }
        let ls: Vec<LineRow> = lines.get().into_iter().filter(|r| fold(&r.name).starts_with(&s) || fold(&r.label).contains(&s)).take(6).collect();
        let st = app::with(|a| {
            let mut seen = std::collections::HashSet::new();
            a.net
                .s
                .iter()
                .enumerate()
                .filter(|(_, x)| fold(&x.0).contains(&s))
                .filter(|(_, x)| seen.insert(x.0.clone()))
                .take(8)
                .map(|(i, x)| (i, x.0.clone()))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
        (ls, st)
    };
    view! {
        <Show when=move || !q.get().trim().is_empty()>
            <div class="results glass" role="listbox">
                {move || {
                    let (ls, st) = results();
                    if ls.is_empty() && st.is_empty() {
                        return view! { <p class="muted pad">"Aucune ligne ni aucun arrêt ne correspond."</p> }.into_any();
                    }
                    view! {
                        <ul class="rows">
                            {ls
                                .into_iter()
                                .map(|r| {
                                    let k = r.key.clone();
                                    view! {
                                        <li><button class="row" on:click=move |_| { q.set(String::new()); app::select_line(&k) }>
                                            <Badge name=r.name.clone() bg=r.bg.clone() fg=r.fg.clone()/><span class="lbl">{r.label.clone()}</span>
                                        </button></li>
                                    }
                                })
                                .collect_view()}
                            {st
                                .into_iter()
                                .map(|(i, n)| {
                                    view! {
                                        <li><button class="row" on:click=move |_| { q.set(String::new()); app::select_stop(i) }>
                                            <span class="pin" aria-hidden="true"></span><span class="lbl">{n}</span>
                                        </button></li>
                                    }
                                })
                                .collect_view()}
                        </ul>
                    }
                        .into_any()
                }}
            </div>
        </Show>
    }
}

#[component]
pub fn App() -> impl IntoView {
    let u = Ui {
        status: RwSignal::new(("Connexion…".to_string(), "".to_string())),
        view: RwSignal::new(View::Home),
        lines: RwSignal::new(vec![]),
        toast: RwSignal::new(None),
        snap: RwSignal::new(0),
        query: RwSignal::new(String::new()),
    };
    UI.with(|x| *x.borrow_mut() = Some(u));
    Effect::new(move |_| sync_pad(u.snap.get()));
    // glisser la poignée de la feuille
    let drag: RwSignal<Option<(f64, f64)>> = RwSignal::new(None);
    let offset = RwSignal::new(0.0f64);
    let down = move |ev: web_sys::PointerEvent| {
        if let Some(t) = ev.current_target().and_then(|t| t.dyn_into::<web_sys::Element>().ok()) {
            let _ = t.set_pointer_capture(ev.pointer_id());
        }
        drag.set(Some((ev.client_y() as f64, sheet_px(u.snap.get_untracked()))));
    };
    let mv = move |ev: web_sys::PointerEvent| {
        if let Some((y0, _)) = drag.get_untracked() {
            offset.set(y0 - ev.client_y() as f64);
        }
    };
    let up = move |_ev: web_sys::PointerEvent| {
        if let Some((_, h0)) = drag.get_untracked() {
            let off = offset.get_untracked();
            let h = h0 + off;
            if off.abs() < 6.0 {
                // tape sur la poignée : on alterne
                u.snap.update(|s| *s = if *s == 0 { 1 } else if *s == 1 { 2 } else { 0 });
            } else {
                let best = (0..3u8).min_by(|a, b| (sheet_px(*a) - h).abs().partial_cmp(&(sheet_px(*b) - h).abs()).unwrap()).unwrap_or(0);
                u.snap.set(best);
            }
        }
        drag.set(None);
        offset.set(0.0);
    };
    let sheet_style = move || {
        let h = sheet_px(u.snap.get()) + offset.get();
        format!("height:{}px;{}", h.max(120.0), if drag.get().is_some() { "transition:none" } else { "" })
    };
    view! {
        <header class="bar">
            <div class="search glass">
                <svg class="ico" viewBox="0 0 24 24" aria-hidden="true"><circle cx="11" cy="11" r="7" fill="none" stroke="currentColor" stroke-width="2"/><path d="M20 20l-3.6-3.6" stroke="currentColor" stroke-width="2" stroke-linecap="round"/></svg>
                <input type="search" placeholder="Ligne ou arrêt" aria-label="Rechercher une ligne ou un arrêt" autocomplete="off"
                    prop:value=move || u.query.get() on:input=move |ev| u.query.set(event_target_value(&ev))/>
                <span class=move || format!("live {}", u.status.get().1) title="État du flux en direct">
                    <i aria-hidden="true"></i>{move || u.status.get().0}
                </span>
            </div>
            <Search q=u.query lines=u.lines/>
        </header>
        <div class="fab" style=move || format!("bottom:{}px", sheet_px(u.snap.get().min(1)) + 14.0)>
            <button class="glass round" aria-label="Me localiser" on:click=move |_| app::locate(true)>
                <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 3v3M12 18v3M3 12h3M18 12h3" stroke="currentColor" stroke-width="2" stroke-linecap="round"/><circle cx="12" cy="12" r="5" fill="none" stroke="currentColor" stroke-width="2"/></svg>
            </button>
        </div>
        <section class="sheet glass" style=sheet_style aria-label="Panneau">
            <div class="handle" on:pointerdown=down on:pointermove=mv on:pointerup=up on:pointercancel=up role="button" aria-label="Agrandir ou réduire le panneau"><i></i></div>
            <div class="scroll">
                {move || match u.view.get() {
                    View::Home => view! { <Home lines=u.lines/> }.into_any(),
                    View::Line(v) => view! { <LinePane v=v/> }.into_any(),
                    View::Veh(v) => view! { <VehPane v=v/> }.into_any(),
                    View::Stop(v) => view! { <StopPane v=v/> }.into_any(),
                }}
            </div>
        </section>
        <Show when=move || u.toast.get().is_some()>
            <div class="toast glass" role="status">{move || u.toast.get().unwrap_or_default()}</div>
        </Show>
    }
}
