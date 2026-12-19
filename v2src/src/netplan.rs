//! Plan du réseau : un mode à part, plein écran, avec sa propre barre et son propre panneau.
//!
//! Vue d'ensemble : toutes les lignes sur la carte et une bande de lignes à choisir. Toucher un tracé ou une ligne
//! la met en avant (les autres s'estompent, le tracé s'épaissit, les arrêts apparaissent en cascade) et ouvre son
//! fil d'arrêts : chaque arrêt montre ses correspondances, qui ouvrent à leur tour leur ligne.

use crate::app;
use crate::data::{group, Group, Net};
use leptos::prelude::*;
use std::collections::{BTreeMap, HashMap};

#[derive(Clone, PartialEq, Debug)]
pub struct Chip {
    pub key: String,
    pub name: String,
    pub bg: String,
    pub fg: String,
}

#[derive(Clone, PartialEq, Debug)]
pub struct PStop {
    pub i: usize,
    pub name: String,
    pub corr: Vec<Chip>,
    /// véhicules de la ligne annoncés à cet arrêt
    pub veh: usize,
}

#[derive(Clone, PartialEq, Debug)]
pub struct PLine {
    pub chip: Chip,
    pub dirs: Vec<String>,
    pub dir: usize,
    pub stops: Vec<PStop>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct PAt {
    pub i: usize,
    pub name: String,
    pub lines: Vec<Chip>,
}

#[derive(Clone, Copy)]
pub struct Np {
    pub on: RwSignal<bool>,
    pub line: RwSignal<Option<PLine>>,
    pub stop: RwSignal<Option<usize>>,
    /// arrêt touché sur la vue d'ensemble (sans ligne mise en avant)
    pub at: RwSignal<Option<PAt>>,
    pub all: RwSignal<Vec<(Group, Vec<Chip>)>>,
}

thread_local! {
    static NP: std::cell::Cell<Option<Np>> = const { std::cell::Cell::new(None) };
}

pub fn np() -> Option<Np> {
    NP.with(|n| n.get())
}

pub fn chip(net: &Net, k: &str) -> Option<Chip> {
    let r = net.r.get(k)?;
    Some(Chip { key: k.to_string(), name: r.n.clone(), bg: format!("#{}", r.c), fg: { let t = crate::data::txt(r); format!("#{:02x}{:02x}{:02x}", t[0], t[1], t[2]) } })
}

/// Lignes (hors scolaires) qui desservent chaque nom d'arrêt.
fn by_name(net: &Net) -> HashMap<&str, Vec<&String>> {
    let mut m: HashMap<&str, Vec<&String>> = HashMap::new();
    for (k, r) in &net.r {
        if group(r) == Group::School {
            continue;
        }
        for &i in &r.st {
            let v = m.entry(net.s[i].0.as_str()).or_default();
            if !v.contains(&k) {
                v.push(k);
            }
        }
    }
    m
}

fn sorted(net: &Net, mut v: Vec<&String>) -> Vec<Chip> {
    v.sort_by_key(|k| (net.r.get(*k).map(group), net.r.get(*k).map(|r| r.n.len()), net.r.get(*k).map(|r| r.n.clone())));
    v.into_iter().filter_map(|k| chip(net, k)).collect()
}

/// Recalcule le panneau du plan d'après la sélection de l'appli.
pub fn refresh(net: &Net, sel_line: Option<&str>, sel_stop: Option<usize>, diagram: impl FnOnce() -> (Vec<String>, Vec<crate::ui::LineStop>), dir: usize) {
    let Some(n) = np() else { return };
    if n.all.with_untracked(|a| a.is_empty()) {
        let mut g: BTreeMap<Group, Vec<&String>> = BTreeMap::new();
        for (k, r) in &net.r {
            let gr = group(r);
            if gr != Group::School {
                g.entry(gr).or_default().push(k);
            }
        }
        n.all.set(g.into_iter().map(|(gr, v)| (gr, sorted(net, v))).collect());
    }
    let names = by_name(net);
    let line = sel_line.and_then(|k| {
        let ch = chip(net, k)?;
        let (dirs, st) = diagram();
        let stops = st
            .into_iter()
            .map(|s| {
                let corr = sorted(net, names.get(s.name.as_str()).cloned().unwrap_or_default().into_iter().filter(|x| x.as_str() != k).collect());
                PStop { i: s.i, name: s.name, corr, veh: s.veh.len() }
            })
            .collect();
        Some(PLine { chip: ch, dirs, dir, stops })
    });
    let at = match (sel_line, sel_stop) {
        (None, Some(i)) => net.s.get(i).map(|s| PAt { i, name: s.0.clone(), lines: sorted(net, names.get(s.0.as_str()).cloned().unwrap_or_default()) }),
        _ => None,
    };
    if n.line.get_untracked() != line {
        n.line.set(line);
    }
    if n.at.get_untracked() != at {
        n.at.set(at);
    }
    let st = sel_stop.map(|i| net.s[i].0.clone());
    // l'arrêt choisi est repéré par son nom (les deux quais d'un même arrêt)
    let idx = st.and_then(|nm| n.line.with_untracked(|l| l.as_ref().and_then(|l| l.stops.iter().find(|s| s.name == nm).map(|s| s.i))));
    if n.stop.get_untracked() != idx {
        n.stop.set(idx);
        if let Some(i) = idx {
            // fait défiler le fil jusqu'à l'arrêt touché sur la carte
            let _ = gloo_timers_like(move || {
                if let Some(el) = web_sys::window().and_then(|w| w.document()).and_then(|d| d.get_element_by_id(&format!("np-s-{i}"))) {
                    // centre l'arrêt dans le fil (défilement doux par la feuille de style)
                    if let Some(p) = el.parent_element() {
                        let top = (el.get_bounding_client_rect().top() - p.get_bounding_client_rect().top()) as i32 + p.scroll_top() - p.client_height() / 2;
                        p.set_scroll_top(top.max(0));
                    }
                }
            });
        }
    }
}

fn gloo_timers_like(f: impl FnOnce() + 'static) -> Option<i32> {
    let cb = wasm_bindgen::closure::Closure::once_into_js(f);
    web_sys::window()?.set_timeout_with_callback_and_timeout_and_arguments_0(wasm_bindgen::JsCast::unchecked_ref(&cb), 60).ok()
}

#[component]
fn LineChip(c: Chip, #[prop(optional)] big: bool) -> impl IntoView {
    let k = c.key.clone();
    let label = format!("Ligne {}", c.name);
    view! {
        <button class="np-chip" class:big=big style=format!("--bg:{};--fg:{}", c.bg, c.fg) aria-label=label on:click=move |_| app::select_line(&k)>{c.name}</button>
    }
}

#[component]
pub fn NetPlan() -> impl IntoView {
    let n = Np {
        on: RwSignal::new(false),
        line: RwSignal::new(None),
        stop: RwSignal::new(None),
        at: RwSignal::new(None),
        all: RwSignal::new(vec![]),
    };
    NP.with(|x| x.set(Some(n)));
    // marque le document : l'interface habituelle se retire, celle du plan entre
    Effect::new(move |_| {
        let on = n.on.get();
        if let Some(h) = web_sys::window().and_then(|w| w.document()).and_then(|d| d.document_element()) {
            let _ = if on { h.class_list().add_1("plan-on") } else { h.class_list().remove_1("plan-on") };
        }
    });
    let open = move || n.line.with(|l| l.is_some());
    // fiche de la ligne calculée par l'appli : favori, visibilité, déviation, infos trafic, véhicules aux arrêts
    let lv = Memo::new(move |_| match crate::ui::ui().map(|u| u.view.get()) {
        Some(crate::ui::View::Line(v)) => Some(v),
        _ => None,
    });
    view! {
        <div class="np" class:on=move || n.on.get() aria-hidden=move || (!n.on.get()).to_string()>
            <header class="np-top glass">
                <h1>"Plan du réseau"</h1>
                <button class="np-x" aria-label="Fermer le plan" on:click=move |_| app::toggle_plan()>
                    <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6 6l12 12M18 6L6 18" stroke="currentColor" stroke-width="2" stroke-linecap="round"/></svg>
                </button>
            </header>
            <section class="np-panel glass" class:open=open aria-label="Lignes du réseau">
                {move || match (n.line.get(), n.at.get()) {
                    (Some(l), _) => {
                        let color = l.chip.bg.clone();
                        let dirs = l.dirs.clone();
                        let dir = l.dir;
                        view! {
                            <div class="np-head">
                                <LineChip c=l.chip.clone() big=true/>
                                <div class="np-dirs">
                                    {if dirs.len() >= 2 {
                                        // un seul bouton : le terminus en entier, et le sens s'inverse d'un toucher
                                        let n_d = dirs.len();
                                        let h = dirs.get(dir).cloned().unwrap_or_default();
                                        let next = dirs.get((dir + 1) % n_d).cloned().unwrap_or_default();
                                        view! {
                                            <button class="np-dir" aria-label=format!("Sens vers {h}. Passer au sens vers {next}") on:click=move |_| app::set_line_dir((dir + 1) % n_d)>
                                                <span class="np-dir-t" style=format!("--k:{dir}")><small>"Vers"</small><strong>{h.clone()}</strong></span>
                                                <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M7 4v14m0 0l-3-3m3 3l3-3M17 20V6m0 0l-3 3m3-3l3 3" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/></svg>
                                            </button>
                                        }.into_any()
                                    } else {
                                        view! { <span class="np-dir-t solo"><small>"Vers"</small><strong>{dirs.first().cloned().unwrap_or_default()}</strong></span> }.into_any()
                                    }}
                                </div>
                                <button class="np-x" aria-label="Revenir à toutes les lignes" on:click=move |_| app::plan_unfocus()>
                                    <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6 6l12 12M18 6L6 18" stroke="currentColor" stroke-width="2" stroke-linecap="round"/></svg>
                                </button>
                            </div>
                            {move || lv.get().map(|v| {
                                let (k1, k2) = (v.key.clone(), v.key.clone());
                                let hidden = v.hidden;
                                let count = match v.count { 0 => "Aucun véhicule en service".to_string(), 1 => "1 véhicule en service".to_string(), c => format!("{c} véhicules en service") };
                                view! {
                                    <div class="np-acts">
                                        <span class="np-count">{count}</span>
                                        <crate::ui::Star icon=true on=v.fav label="Ajouter à mes lignes" f=Box::new(move || app::toggle_fav_line(&k1))/>
                                        <button class="np-eye" class:on=hidden aria-pressed=hidden.to_string() aria-label=if hidden { "Afficher sur la carte" } else { "Masquer sur la carte" } title=if hidden { "Afficher sur la carte" } else { "Masquer sur la carte" } on:click=move |_| {
                                            let k3 = k2.clone();
                                            crate::extras::set_cfg(move |c| if let Some(i) = c.hide.iter().position(|h| *h == k3) { c.hide.remove(i); } else { c.hide.push(k3); });
                                            app::with(app::refresh_sheet);
                                            crate::ui::refresh_personal();
                                        }>
                                            {if hidden {
                                                view! { <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M3 3l18 18M10.6 6.2A9.7 9.7 0 0 1 12 6c5 0 9 6 9 6a16 16 0 0 1-3.1 3.6M6.1 7.9A16 16 0 0 0 3 12s4 6 9 6a8.6 8.6 0 0 0 3.6-.8" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"/></svg> }.into_any()
                                            } else {
                                                view! { <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M3 12s4-6 9-6 9 6 9 6-4 6-9 6-9-6-9-6z" fill="none" stroke="currentColor" stroke-width="2"/><circle cx="12" cy="12" r="2.6" fill="currentColor"/></svg> }.into_any()
                                            }}
                                        </button>
                                    </div>
                                    {(v.detour == 2).then(|| view! { <p class="np-warn">"Déviation annoncée sur certaines courses : tracé en pointillés orange, arrêts provisoires."</p> })}
                                    {(v.detour == 1).then(|| view! { <p class="np-warn">"Déviation probable : des bus passent hors du tracé habituel."</p> })}
                                    {(!v.alerts.is_empty()).then(|| { let al = v.alerts.clone(); view! { <details class="np-alerts"><summary>{format!("{} info(s) trafic", al.len())}</summary><crate::ui::Alerts list=al/></details> } })}
                                }
                            })}
                            <ol class="np-rail" style=format!("--c:{color}")>
                                {l.stops.into_iter().enumerate().map(|(k, s)| {
                                    let i = s.i;
                                    let corr = s.corr.clone();
                                    let cls = if s.veh > 0 { "veh" } else { "" };
                                    view! {
                                        <li id=format!("np-s-{i}") class:on=move || n.stop.get() == Some(i) class=cls style=format!("--d:{}ms", (k * 22).min(500))>
                                            <button class="np-stop" on:click=move |_| app::plan_stop(i)>{s.name.clone()}</button>
                                            {move || lv.with(|v| v.as_ref().and_then(|v| v.stops.iter().find(|x| x.i == i).map(|x| x.veh.clone()))).filter(|v| !v.is_empty()).map(|vs| view! {
                                                <span class="np-vehs">{vs.into_iter().map(|(id, num)| {
                                                    let lbl = format!("Suivre le véhicule n° {num}");
                                                    view! { <button class="np-veh" aria-label=lbl.clone() title=lbl on:click=move |_| app::select_vehicle(&id, true)>{format!("Véhicule {num}")}</button> }
                                                }).collect_view()}</span>
                                            })}
                                            {(!corr.is_empty()).then(|| view! { <div class="np-corr">{corr.into_iter().map(|c| view! { <LineChip c=c/> }).collect_view()}</div> })}
                                        </li>
                                    }
                                }).collect_view()}
                            </ol>
                        }.into_any()
                    }
                    (None, Some(at)) => view! {
                        <div class="np-head">
                            <h2>{at.name.clone()}</h2>
                            <button class="np-x" aria-label="Revenir à toutes les lignes" on:click=move |_| app::plan_unfocus()>
                                <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6 6l12 12M18 6L6 18" stroke="currentColor" stroke-width="2" stroke-linecap="round"/></svg>
                            </button>
                        </div>
                        <p class="np-hint">"Lignes qui passent ici"</p>
                        <div class="np-chips">{at.lines.into_iter().map(|c| view! { <LineChip c=c/> }).collect_view()}</div>
                    }.into_any(),
                    (None, None) => view! {
                        <p class="np-hint">"Touchez un tracé ou choisissez une ligne"</p>
                        <div class="np-groups">
                            {n.all.get().into_iter().map(|(g, v)| view! {
                                <div class="np-group">
                                    <span class="np-gl">{g.label()}</span>
                                    <div class="np-chips scrollx">{v.into_iter().map(|c| view! { <LineChip c=c/> }).collect_view()}</div>
                                </div>
                            }).collect_view()}
                        </div>
                    }.into_any(),
                }}
            </section>
        </div>
    }
}
