//! Écrans dédiés : chacun a sa mise en page, ses commandes et ses animations, sans passer par le panneau commun.
//!
//! - Véhicule : écran de suivi, bandeau en haut, frise des prochains arrêts en bas, la carte au milieu.
//! - Arrêt : tableau des départs façon écran en station, toujours sombre, horaires qui basculent quand ils changent.
//! - Lovélo : carte de station compacte.
//! Les données arrivent par `u.view` ; chaque écran garde son cadre tant que l'objet suivi ne change pas
//! (les animations d'entrée ne rejouent pas à chaque rafraîchissement).

use crate::app;
use crate::ui::{Alerts, BikeView, Star, StopView, VehView, View};
use leptos::prelude::*;

pub fn pad(bottom: f64, top: f64) {
    crate::map::run(move |e| {
        e.pad_bottom = bottom;
        e.pad_top = top;
        e.dirty = true;
    });
}

pub fn vh() -> f64 {
    web_sys::window().and_then(|w| w.inner_height().ok()).and_then(|v| v.as_f64()).unwrap_or(844.0)
}

fn wide() -> bool {
    web_sys::window().and_then(|w| w.inner_width().ok()).and_then(|v| v.as_f64()).unwrap_or(390.0) >= 900.0
}

/// Sortie animée : chaque écran joue sa propre animation de départ (feuille de style, `html.leaving`), puis on revient.
pub fn leave() {
    let reduce = web_sys::window().and_then(|w| w.match_media("(prefers-reduced-motion: reduce)").ok().flatten()).map(|m| m.matches()).unwrap_or(false);
    let html = web_sys::window().and_then(|w| w.document()).and_then(|d| d.document_element());
    if reduce || html.as_ref().map(|h| h.class_list().contains("leaving")).unwrap_or(false) {
        app::back();
        return;
    }
    if let Some(h) = &html {
        let _ = h.class_list().add_1("leaving");
    }
    let cb = wasm_bindgen::closure::Closure::once_into_js(move || {
        app::back();
        if let Some(h) = web_sys::window().and_then(|w| w.document()).and_then(|d| d.document_element()) {
            let _ = h.class_list().remove_1("leaving");
        }
    });
    if let Some(w) = web_sys::window() {
        let _ = w.set_timeout_with_callback_and_timeout_and_arguments_0(wasm_bindgen::JsCast::unchecked_ref(&cb), 210);
    }
}

fn back_btn(label: &'static str, cls: &'static str) -> impl IntoView {
    view! {
        <button class=cls aria-label=label on:click=move |_| leave()>
            <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M15 5l-7 7 7 7" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/></svg>
        </button>
    }
}

// ---------------------------------------------------------------- véhicule

#[component]
pub fn VehScreen(view: RwSignal<View>) -> impl IntoView {
    let vv = Memo::new(move |_| match view.get() {
        View::Veh(v) => Some(v),
        _ => None,
    });
    let id = Memo::new(move |_| vv.with(|v| v.as_ref().map(|v| v.id.clone())));
    Effect::new(move |_| {
        if id.get().is_some() {
            pad(if wide() { 24.0 } else { 236.0 }, 150.0);
        }
    });
    move || id.get().map(|_| view! { <VehBody vv=vv/> })
}

#[component]
fn VehBody(vv: Memo<Option<VehView>>) -> impl IntoView {
    let g = move |f: fn(&VehView) -> String| move || vv.with(|v| v.as_ref().map(f).unwrap_or_default());
    let follow = move || vv.with(|v| v.as_ref().map(|v| v.follow).unwrap_or(false));
    let first = vv.get_untracked().unwrap_or_else(|| unreachable_veh());
    let warn = move || {
        vv.with(|v| {
            let v = v.as_ref()?;
            Some(if v.stale {
                "Position ancienne : le véhicule ne transmet plus."
            } else if v.nogps {
                "Pas de signal GPS récent : montré là où il a été vu pour la dernière fois."
            } else if v.on_detour {
                "Course déviée : il suit le tracé de déviation publié par le réseau."
            } else if v.disrupted {
                "Ligne perturbée : position GPS réelle, sans estimation."
            } else if let Some(l) = v.late {
                l
            } else {
                return None;
            })
        })
    };
    let next = Memo::new(move |_| vv.with(|v| v.as_ref().map(|v| v.next.clone()).unwrap_or_default()));
    let bead = Memo::new(move |_| vv.with(|v| v.as_ref().and_then(|v| v.bead)));
    let has_next = Memo::new(move |_| next.with(|n| !n.is_empty()));
    let near = first.from.as_ref().map(|f| f.1).unwrap_or(false);
    let from = first.from.as_ref().map(|f| f.0.clone());
    let from2 = from.clone();
    // la frise défile jusqu'à l'arrêt d'où l'on vient, s'il est plus loin
    if from.is_some() {
        let cb = wasm_bindgen::closure::Closure::once_into_js(|| {
            let d = web_sys::window().and_then(|w| w.document());
            if let (Some(el), Some(fr)) = (d.as_ref().and_then(|d| d.get_element_by_id("vs-from")), d.as_ref().and_then(|d| d.query_selector(".vs-frise").ok().flatten())) {
                let off = el.get_bounding_client_rect().left() - fr.get_bounding_client_rect().left();
                // déjà visible : on ne touche à rien (sinon l'accroche colle la frise au bord)
                if off > fr.client_width() as f64 * 0.6 {
                    fr.set_scroll_left(fr.scroll_left() + off as i32 - 40);
                }
            }
        });
        if let Some(w) = web_sys::window() {
            let _ = w.set_timeout_with_callback_and_timeout_and_arguments_0(wasm_bindgen::JsCast::unchecked_ref(&cb), 700);
        }
    }
    view! {
        <div class="vs">
            <header class="vs-top glass">
                {back_btn("Retour", "vs-back")}
                <span class="vs-badge" style=format!("--bg:{};--fg:{}", first.bg, first.fg)>{first.badge.clone()}</span>
                <div class="vs-t">
                    <h1>{move || vv.with(|v| v.as_ref().map(|v| if v.head.is_empty() { v.line.clone() } else { format!("Vers {}", v.head) }).unwrap_or_default())}</h1>
                    <p>{g(|v| format!("N° {}{}", v.num, if v.seen.is_empty() { String::new() } else { format!(" · vu {}", v.seen) }))}</p>
                </div>
                <button class="vs-follow" class:on=follow aria-pressed=move || follow().to_string() aria-label="Suivre sur la carte" title="Suivre sur la carte" on:click=move |_| app::set_follow(!follow())>
                    <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 3v3M12 18v3M3 12h3M18 12h3" stroke="currentColor" stroke-width="2" stroke-linecap="round"/><circle cx="12" cy="12" r="4.5" fill="none" stroke="currentColor" stroke-width="2"/><circle class="dot" cx="12" cy="12" r="1.8" fill="currentColor"/></svg>
                </button>
            </header>
            {move || warn().map(|w| view! { <p class="vs-warn glass">{w}</p> })}
            <section class="vs-strip glass" aria-label="Prochains arrêts">
                <div class="vs-meta">
                    <span>{move || {
                        let f = from2.clone();
                        vv.with(|v| v.as_ref().map(|v| match f.as_deref().and_then(|f| v.next.iter().find(|n| n.name == f)) {
                            Some(n) if near => format!("Passe près de toi à {} {}", n.name, n.inmin),
                            Some(n) => format!("Arrive à ton arrêt {} {}", n.name, n.inmin),
                            None => v.at.clone(),
                        }).unwrap_or_default())
                    }}</span>
                    <span class="vs-facts">
                        {move || vv.with(|v| v.as_ref().filter(|v| v.catch).map(|v| v.tk.clone())).map(|tk| view! { <button class="vs-catch" on:click=move |_| crate::rattrape::open(&tk)>"Où l'attraper"</button> })}
                        {g(|v| v.occ.clone())}
                        {move || vv.with(|v| v.as_ref().map(|v| v.acc).unwrap_or(false)).then(|| view! { <span class="vs-acc" title="Accessible en fauteuil">"Accessible"</span> })}
                    </span>
                </div>
                {move || {
                    let from = from.clone();
                    if !has_next.get() {
                        let ready = vv.with(|v| v.as_ref().map(|v| v.rt_ready).unwrap_or(false));
                        return if ready { view! { <p class="vs-empty">"Pas d'horaires en direct pour cette course."</p> }.into_any() } else { view! { <crate::moments::Comet label="Horaires en direct en chargement"/> }.into_any() };
                    }
                    view! {
                        <ol class="vs-frise">
                            <li class="vs-here" aria-label="Position du véhicule">
                                {move || bead.get().map(|(p0, secs)| view! { <span class="vs-bead" style=format!("--p0:{:.3};--d:{:.0}s", p0, secs.max(1.0))></span> })}
                            </li>
                            <For each={move || next.get().into_iter().enumerate().collect::<Vec<_>>()} key={|(k, x): &(usize, crate::ui::NextStop)| (*k, x.i, x.hm.clone(), x.inmin.clone())} children={move |(k, x): (usize, crate::ui::NextStop)| {
                                let i = x.i;
                                let mine = from.as_deref() == Some(x.name.as_str());

                                view! {
                                    <li style=format!("--k:{k}") class:from=mine class:near={mine && near} id=if mine { "vs-from" } else { "" }>
                                        {mine.then(|| view! { <em class="vs-mine">{if near { "Près de toi" } else { "Ton arrêt" }}</em> })}
                                        <button on:click=move |_| app::select_stop(i)>
                                            <i aria-hidden="true"></i>
                                            <b>{x.inmin.clone()}</b>
                                            <span>{x.name.clone()}</span>
                                            <small>{x.hm.clone()}</small>
                                        </button>
                                    </li>
                                }
                            }}/>
                        </ol>
                    }.into_any()
                }}
                {move || vv.with(|v| v.as_ref().map(|v| v.alerts.clone()).unwrap_or_default()).into_iter().next().map(|a| {
                    let n = vv.with(|v| v.as_ref().map(|v| v.alerts.len()).unwrap_or(0));
                    let all = vv.with(|v| v.as_ref().map(|v| v.alerts.clone()).unwrap_or_default());
                    view! {
                        <details class="vs-alert">
                            <summary>{if n > 1 { format!("{} · et {}", a.head, if n == 2 { "1 autre info trafic".to_string() } else { format!("{} autres infos trafic", n - 1) }) } else { a.head.clone() }}</summary>
                            <Alerts list=all/>
                        </details>
                    }
                })}
            </section>
        </div>
    }
}

pub fn infos(n: usize) -> String {
    if n == 1 { "1 info trafic".into() } else { format!("{n} infos trafic") }
}

fn unreachable_veh() -> VehView {
    VehView {
        from: None,
        bead: None,
        late: None,
        tk: String::new(),
        catch: false,
        id: String::new(),
        line: String::new(),
        badge: String::new(),
        bg: "#777".into(),
        fg: "#fff".into(),
        head: String::new(),
        num: String::new(),
        at: String::new(),
        seen: String::new(),
        occ: String::new(),
        acc: false,
        img: "",
        follow: false,
        stale: false,
        nogps: false,
        disrupted: false,
        on_detour: false,
        next: vec![],
        rt_ready: false,
        alerts: vec![],
        lat: 0.0,
        lon: 0.0,
    }
}

// ---------------------------------------------------------------- arrêt

#[component]
pub fn StopScreen(view: RwSignal<View>) -> impl IntoView {
    let sv = Memo::new(move |_| match view.get() {
        View::Stop(v) => Some(v),
        _ => None,
    });
    let id = Memo::new(move |_| sv.with(|v| v.as_ref().map(|v| v.name.clone())));
    Effect::new(move |_| {
        if id.get().is_some() {
            pad(if wide() { 24.0 } else { (vh() * 0.6).round() }, 96.0);
        }
    });
    move || id.get().map(|_| view! { <StopBody sv=sv/> })
}

#[component]
fn StopBody(sv: Memo<Option<StopView>>) -> impl IntoView {
    let first = sv.get_untracked();
    let Some(first) = first else { return ().into_any() };
    let name = first.name.clone();
    let i = first.i;
    // horloge de l'écran, à la seconde
    let clock = RwSignal::new(String::new());
    let tick = move || {
        let d = js_sys::Date::new_0();
        clock.set(format!("{:02}:{:02}:{:02}", d.get_hours(), d.get_minutes(), d.get_seconds()));
    };
    tick();
    let h = set_interval_with_handle(move || tick(), std::time::Duration::from_secs(1)).ok();
    on_cleanup(move || {
        if let Some(h) = h {
            h.clear();
        }
    });
    let fav = move || sv.with(|v| v.as_ref().map(|v| v.fav).unwrap_or(false));
    let deps = Memo::new(move |_| sv.with(|v| v.as_ref().map(|v| v.deps.clone()).unwrap_or_default()));
    let has_deps = Memo::new(move |_| deps.with(|d| !d.is_empty()));
    let dirs = Memo::new(move |_| sv.with(|v| v.as_ref().map(|v| (v.dirs.clone(), v.dir_sel.clone(), v.dir_lines.clone())).unwrap_or_default()));
    view! {
        <div class="sb">
            <header class="sb-top glass">
                {back_btn("Retour", "sb-back")}
                <h1>{first.name.clone()}</h1>
                {move || { let n = name.clone(); view! { <Star icon=true on=fav() label="Ajouter aux favoris" f=Box::new(move || app::toggle_fav_stop(&n))/> } }}
                <button class="sb-go" aria-label="Y aller" title="Y aller" on:click=move |_| app::route_to_stop(i)>
                    <svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="6" cy="18" r="2.2"/><path d="M8 17c6-1 2-8 8-9"/><path d="M18 3.5a3.5 3.5 0 0 0-3.5 3.5c0 2.4 3.5 5.5 3.5 5.5s3.5-3.1 3.5-5.5A3.5 3.5 0 0 0 18 3.5z"/></svg>
                </button>
            </header>
            <section class="sb-board" aria-label="Prochains départs">
                <div class="sb-bh">
                    <h2>"Départs"</h2>
                    <time class="sb-clock">{move || clock.get()}</time>
                </div>
                <div class="sb-lines">
                    {first.lines.into_iter().map(|r| {
                        let k = r.key.clone();
                        view! { <button class="sb-line" style=format!("--bg:{};--fg:{}", r.bg, r.fg) aria-label=format!("Ligne {}", r.name) on:click=move |_| app::select_line(&k)>{r.name.clone()}</button> }
                    }).collect_view()}
                    {first.access.then(|| view! { <span class="sb-acc">"Accessible en fauteuil"</span> })}
                </div>
                {move || sv.with(|v| v.as_ref().and_then(|v| v.reach)).map(|(w, mg)| view! {
                    <p class="sb-reach">
                        <span><b>{format!("{w} min")}</b>{format!(" à pied d'ici · marge {mg} min")}</span>
                        <span class="sb-leg"><i class="ok"></i>"le temps"<i class="hurry"></i>"presse-toi"<i class="late"></i>"trop tard"</span>
                    </p>
                })}
                {move || {
                    let (ds, sel, dl) = dirs.get();
                    (!ds.is_empty()).then(|| {
                        let all = sel.is_none();
                        let n0 = first.name.clone();
                        view! {
                            <div class="sb-dirs" role="group" aria-label="Sens">
                                <button class:on=all aria-pressed=all.to_string() on:click={ let n = n0.clone(); move |_| app::set_dir(&n, None) }>"Tous"</button>
                                {ds.into_iter().enumerate().map(|(k, d)| {
                                    let on = sel.as_deref() == Some(d.as_str());
                                    let (n, d2) = (n0.clone(), d.clone());
                                    let ls = dl.get(k).cloned().unwrap_or_default();
                                    let lbl = format!("{} vers {d}", ls.iter().map(|l| l.0.clone()).collect::<Vec<_>>().join(", "));
                                    view! {
                                        <button class:on=on aria-pressed=on.to_string() title=lbl on:click=move |_| app::set_dir(&n, Some(d2.clone()))>
                                            {ls.into_iter().map(|(nm, bg, fg)| view! { <span class="sb-dl" style=format!("--bg:{bg};--fg:{fg}")>{nm}</span> }).collect_view()}
                                            <span>{d.clone()}</span>
                                        </button>
                                    }
                                }).collect_view()}
                            </div>
                        }
                    })
                }}
                <div class="sb-rows" tabindex="0" aria-label="Liste des départs">
                    {move || {
                        if has_deps.get() {
                            return view! {
                                <ul>
                                    <For each={move || deps.get().into_iter().enumerate().collect::<Vec<_>>()} key={|(k, d): &(usize, crate::ui::Dep)| (*k, d.badge.clone(), d.head.clone(), d.mins.clone(), d.hm.clone(), d.wait, d.here, d.catch.clone(), d.tk.clone())} children={move |(k, d): (usize, crate::ui::Dep)| {
                                        let soon = d.mins == "0" || d.mins.starts_with('<');
                                        let vd = verdict(mins_of(&d.mins), sv.with_untracked(|v| v.as_ref().and_then(|v| v.reach)));
                                        let cls = vd.map(|x| x.0).unwrap_or("");
                                        view! {
                                            <li style=format!("--k:{k}") class=cls class:rt=d.live.is_some() class:save=d.catch.is_some()>
                                                {
                                                    let inner = view! {
                                                        <span class="sb-b" style=format!("--bg:{};--fg:{}", d.bg, d.fg)>{d.badge.clone()}</span>
                                                        <span class="sb-h">
                                                            <b>{d.head.clone()}</b>
                                                            <small>
                                                                {match (&d.live, d.wait) {
                                                                    (Some(n), Some(w)) => format!("En direct · n° {n} · {w}"),
                                                                    (Some(n), None) => format!("En direct · n° {n}{}", if d.acc { " · accessible" } else { "" }),
                                                                    _ => format!("Prévu à {}", d.hm),
                                                                }}
                                                                {d.delay.clone().map(|(t, k)| view! { <span class=format!("dl {k}")>{format!(" · {t}")}</span> })}
                                                            </small>
                                                            {match d.catch.clone() {
                                                                Some(c) => Some(view! { <em class="sb-vd">{c}</em> }.into_any()),
                                                                None => vd.map(|(_, t)| view! { <em class="sb-vd">{t}</em> }.into_any()),
                                                            }}
                                                        </span>
                                                        <span class="sb-m" class:soon=soon>{if soon { view! { <b>{if d.here { "À quai" } else { "Imminent" }}</b> }.into_any() } else { view! { <b>{d.mins.clone()}</b><i>"min"</i> }.into_any() }}</span>
                                                    };
                                                    // trop tard ici : le toucher montre où l'attraper. Sinon, suivi du véhicule en direct
                                                    let late = cls == "late";
                                                    match (d.vid.clone(), late) {
                                                        (_, true) => { let tk = d.tk.clone(); view! { <button class="sb-row" title="Où l'attraper" on:click=move |_| crate::rattrape::open(&tk)>{inner}<i class="sb-go-i chev" aria-hidden="true"></i></button> }.into_any() }
                                                        (Some(id), _) => view! { <button class="sb-row" title="Suivre ce véhicule" on:click=move |_| app::select_vehicle(&id, true)>{inner}<i class="sb-go-i chev" aria-hidden="true"></i></button> }.into_any(),
                                                        _ => view! { <div class="sb-row">{inner}</div> }.into_any(),
                                                    }
                                                }
                                            </li>
                                        }
                                    }}/>
                                </ul>
                            }.into_any();
                        }
                        let (sched, ready) = sv.with(|v| v.as_ref().map(|v| (v.sched.clone(), v.rt_ready)).unwrap_or_default());
                        if !sched.is_empty() {
                            view! {
                                <p class="sb-note">"Rien en direct pour l'instant. Départs prévus :"</p>
                                <ul>{sched.into_iter().enumerate().map(|(k, x)| {
                                    let vd = verdict(mins_until(&x.when), sv.with_untracked(|v| v.as_ref().and_then(|v| v.reach)));
                                    view! {
                                        <li style=format!("--k:{k}") class=vd.map(|x| x.0).unwrap_or("")><span class="sb-b" style=format!("--bg:{};--fg:{}", x.bg, x.fg)>{x.badge}</span><span class="sb-h"><b>{crate::app::clean_head(&x.head)}</b>{vd.map(|(_, t)| view! { <em class="sb-vd">{t}</em> })}</span><span class="sb-m"><b class="sm">{x.when}</b></span></li>
                                    }
                                }).collect_view()}</ul>
                            }.into_any()
                        } else if ready {
                            view! { <p class="sb-note">"Aucun départ prévu prochainement."</p> }.into_any()
                        } else {
                            view! { <crate::moments::Comet label="Départs en chargement"/> }.into_any()
                        }
                    }}
                    // infos trafic repliées sous les départs : les horaires d'abord
                    {move || {
                        let al = sv.with(|v| v.as_ref().map(|v| v.alerts.clone()).unwrap_or_default());
                        (!al.is_empty()).then(|| {
                            let n = al.len();
                            view! { <details class="sb-alerts"><summary>{if n > 1 { format!("{n} infos trafic") } else { "1 info trafic".to_string() }}</summary><Alerts list=al/></details> }
                        })
                    }}
                </div>

            </section>
        </div>
    }
    .into_any()
}

/// Peut-on l'avoir d'ici ? (classe, mot) selon minutes avant départ, marche et marge.
fn verdict(mins: Option<i64>, reach: Option<(u32, u32)>) -> Option<(&'static str, &'static str)> {
    let (m, (w, mg)) = (mins?, reach?);
    let (w, mg) = (w as i64, mg as i64);
    Some(if m < w {
        ("late", "Trop tard d'ici")
    } else if m < w + mg {
        ("hurry", "Presse-toi")
    } else {
        ("ok", "Tu as le temps")
    })
}

fn mins_of(s: &str) -> Option<i64> {
    if s.starts_with('<') {
        return Some(0);
    }
    s.parse().ok()
}

/// « 18:10 » aujourd'hui → minutes d'ici là (les horaires de demain ne sont pas jugés).
fn mins_until(hm: &str) -> Option<i64> {
    let (h, m) = hm.split_once(':')?;
    let (h, m): (i64, i64) = (h.trim().parse().ok()?, m.trim().parse().ok()?);
    let d = js_sys::Date::new_0();
    let now = d.get_hours() as i64 * 60 + d.get_minutes() as i64;
    let t = h * 60 + m;
    (t >= now).then_some(t - now)
}

// ---------------------------------------------------------------- Lovélo

#[component]
pub fn BikeScreen(view: RwSignal<View>) -> impl IntoView {
    let bv = Memo::new(move |_| match view.get() {
        View::Bike(b) => Some(b),
        _ => None,
    });
    let id = Memo::new(move |_| bv.with(|b| b.as_ref().map(|b| b.name.clone())));
    Effect::new(move |_| {
        if id.get().is_some() {
            pad(if wide() { 24.0 } else { 230.0 }, 20.0);
        }
    });
    move || {
        id.get().map(|_| {
            let b: BikeView = bv.get_untracked().unwrap();
            let total = (b.bikes + b.docks).max(1);
            view! {
                <section class="bk glass" aria-label="Station Lovélo">
                    <div class="bk-h">
                        {back_btn("Retour", "bk-back")}
                        <h1>{b.name.clone()}</h1>
                    </div>
                    {if b.ok {
                        view! {
                            <div class="bk-gauge" style=format!("--f:{:.3}", b.bikes as f64 / total as f64)>
                                <div><b>{move || bv.with(|b| b.as_ref().map(|b| b.bikes).unwrap_or(0))}</b><span>"vélos"</span></div>
                                <div><b>{move || bv.with(|b| b.as_ref().map(|b| b.docks).unwrap_or(0))}</b><span>"places libres"</span></div>
                                <i aria-hidden="true"></i>
                            </div>
                        }.into_any()
                    } else {
                        view! { <p class="bk-off">"Station hors service pour le moment."</p> }.into_any()
                    }}
                    <a class="bk-go" href=b.uri.clone() target="_blank" rel="noopener">"Itinéraire à pied"</a>
                </section>
            }
        })
    }
}
