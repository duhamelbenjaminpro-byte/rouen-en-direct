//! Onglets du panneau : itinéraire, trajets et lieux, billets et réglages ; fiche Lovélo ; bandeau de guidage.

use crate::app;
use crate::extras::{self, Free};
use crate::plan::{self, Pt, When};
use crate::store::{self, Place, PtRef, Trip};
use crate::ui::{self, fold, Badge, Back, BikeView, Chip, JourneyView, NavView, Tab};
use leptos::prelude::*;

// ---------- onglets ----------

/// Barre d'onglets permanente : en bas sur mobile, en tête du panneau sur ordinateur.
#[component]
pub fn TabBar(tab: RwSignal<Tab>) -> impl IntoView {
    let item = move |t: Tab, label: &'static str, icon: &'static str| {
        view! {
            <button role="tab" class:on=move || tab.get() == t aria-selected=move || (tab.get() == t).to_string() on:click=move |_| app::open_section(t)>
                <svg viewBox="0 0 24 24" aria-hidden="true" inner_html=icon></svg>
                <span>{label}</span>
            </button>
        }
    };
    view! {
        <nav class="tabbar glass" role="tablist" aria-label="Sections">
            {item(Tab::Lines, "Accueil", r#"<circle cx="7" cy="7" r="2.4"/><circle cx="17" cy="17" r="2.4"/><path d="M9.4 7H14a3 3 0 0 1 0 6h-4a3 3 0 0 0 0 6h4.6"/>"#)}
            {item(Tab::Route, "Itinéraire", r#"<circle cx="6" cy="18" r="2.2"/><path d="M8 17c6-1 2-8 8-9"/><path d="M18 3.5a3.5 3.5 0 0 0-3.5 3.5c0 2.4 3.5 5.5 3.5 5.5s3.5-3.1 3.5-5.5A3.5 3.5 0 0 0 18 3.5z"/>"#)}
            {item(Tab::Trips, "Trajets", r#"<circle cx="12" cy="12" r="8.5"/><path d="M12 7.5V12l3 2"/>"#)}
            {item(Tab::More, "Billets", r#"<path d="M4 7.5A1.5 1.5 0 0 1 5.5 6h13A1.5 1.5 0 0 1 20 7.5V10a2 2 0 0 0 0 4v2.5a1.5 1.5 0 0 1-1.5 1.5h-13A1.5 1.5 0 0 1 4 16.5V14a2 2 0 0 0 0-4z"/><path d="M14 6v12" stroke-dasharray="1.6 2"/>"#)}
            {item(Tab::Settings, "Réglages", r#"<path d="M4 7h9M17 7h3M4 17h3M11 17h9"/><circle cx="15" cy="7" r="2.2"/><circle cx="9" cy="17" r="2.2"/>"#)}
        </nav>
    }
}

/// Bandeau de gratuité, sur l'accueil seulement.
#[component]
pub fn FreeBar(free: RwSignal<Free>) -> impl IntoView {
    view! {
        {move || {
            let f = free.get();
            (!f.today.is_empty()).then(|| {
                let sure = f.today.iter().any(|x| x.1);
                view! {
                    <button class="freebar" class:soft=!sure on:click=move |_| app::open_section(Tab::More)>
                        <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 7.5A1.5 1.5 0 0 1 5.5 6h13A1.5 1.5 0 0 1 20 7.5V10a2 2 0 0 0 0 4v2.5a1.5 1.5 0 0 1-1.5 1.5h-13A1.5 1.5 0 0 1 4 16.5V14a2 2 0 0 0 0-4z"/><path d="M9 12.2l2 2 4-4.4"/></svg>
                        <span>{if sure { "Réseau gratuit aujourd'hui" } else { "Réseau gratuit aujourd'hui, en principe" }}</span>
                    </button>
                }
            })
        }}
    }
}

// ---------- choix d'un point (position, lieu, arrêt, adresse) ----------

fn suggest(q: &str, no_me: bool) -> Vec<Pt> {
    let f = fold(q);
    let mut out: Vec<Pt> = vec![];
    if !no_me && (f.is_empty() || "ma position".contains(&f)) {
        out.push(Pt::me());
    }
    store::P.with(|p| {
        for pl in p.borrow().places.iter() {
            if f.is_empty() || fold(&pl.name).contains(&f) {
                out.push(Pt { label: pl.name.clone(), lat: pl.lat, lon: pl.lon, me: false });
            }
        }
    });
    if f.chars().count() >= 2 {
        app::with(|a| {
            let mut names: Vec<(&String, &Vec<usize>)> = a.net.by_name.iter().filter(|(n, _)| fold(n).contains(&f)).collect();
            names.sort_by_key(|(n, _)| (!fold(n).starts_with(&f), n.len()));
            for (n, ids) in names.into_iter().take(6) {
                let (la, lo) = ids.iter().fold((0.0, 0.0), |acc, &i| (acc.0 + a.net.s[i].1, acc.1 + a.net.s[i].2));
                let k = ids.len().max(1) as f64;
                out.push(Pt { label: n.clone(), lat: la / k, lon: lo / k, me: false });
            }
        });
    } else if f.is_empty() {
        app::with(|a| {
            for n in a.favs.iter().take(4) {
                if let Some(ids) = a.net.by_name.get(n) {
                    let i = ids[0];
                    out.push(Pt { label: n.clone(), lat: a.net.s[i].1, lon: a.net.s[i].2, me: false });
                }
            }
        });
    }
    out
}

/// Adresses (Géoplateforme IGN), autour de Rouen.
async fn geocode(q: String) -> Vec<Pt> {
    let url = format!("https://data.geopf.fr/geocodage/search?q={}&limit=5&lat=49.43&lon=1.09", js_sys::encode_uri_component(&q));
    let Ok(t) = crate::net::fetch_text(&url, false, 8000).await else { return vec![] };
    let j: serde_json::Value = serde_json::from_str(&t).unwrap_or_default();
    j["features"]
        .as_array()
        .map(|a| a.as_slice())
        .unwrap_or(&[])
        .iter()
        .filter_map(|f| {
            let c = f["geometry"]["coordinates"].as_array()?;
            let (lon, lat) = (c.first()?.as_f64()?, c.get(1)?.as_f64()?);
            let p = &f["properties"];
            let label = p["label"].as_str()?.chars().take(90).collect::<String>();
            // on reste dans la zone du réseau
            ((49.2..49.7).contains(&lat) && (0.7..1.5).contains(&lon)).then_some(Pt { label, lat, lon, me: false })
        })
        .collect()
}

#[component]
pub fn Field(label: &'static str, value: Signal<String>, #[prop(optional)] no_me: bool, on_pick: Callback<Pt>) -> impl IntoView {
    let q: RwSignal<Option<String>> = RwSignal::new(None);
    let addr: RwSignal<Vec<Pt>> = RwSignal::new(vec![]);
    let busy = RwSignal::new(false);
    let input = move |ev: leptos::ev::Event| {
        let v = event_target_value(&ev);
        q.set(Some(v.clone()));
        addr.set(vec![]);
        if v.trim().chars().count() >= 4 {
            wasm_bindgen_futures::spawn_local(async move {
                app::sleep(350).await;
                // le champ a pu disparaître entre-temps (onglet changé) : on vérifie sans paniquer
                if q.try_get_untracked().flatten().as_deref() != Some(v.as_str()) {
                    return;
                }
                busy.try_set(true);
                let r = geocode(v.clone()).await;
                busy.try_set(false);
                if q.try_get_untracked().flatten().as_deref() == Some(v.as_str()) {
                    addr.try_set(r);
                }
            });
        }
    };
    let pick = move |p: Pt| {
        q.set(None);
        addr.set(vec![]);
        on_pick.run(p);
    };
    view! {
        <div class="field">
            <label>
                <span class="fl">{label}</span>
                <input type="text" autocomplete="off" placeholder="Arrêt, lieu ou adresse"
                    prop:value=move || q.get().unwrap_or_else(|| value.get())
                    on:focus=move |_| q.set(Some(String::new()))
                    on:input=input
                    on:keydown=move |ev: leptos::ev::KeyboardEvent| if ev.key() == "Escape" { q.set(None) }/>
            </label>
            {move || q.get().map(|text| {
                let mut list = suggest(&text, no_me);
                list.extend(addr.get());
                view! {
                    <ul class="sugg" role="listbox">
                        {list.into_iter().map(|p| {
                            let p2 = p.clone();
                            view! { <li><button class="row" role="option" on:mousedown=move |ev| { ev.prevent_default(); pick(p2.clone()) }>
                                <span class=if p.me { "pin me" } else { "pin" } aria-hidden="true"></span><span class="lbl">{p.label.clone()}</span>
                            </button></li> }
                        }).collect_view()}
                        {move || busy.get().then(|| view! { <li class="row static"><crate::moments::Comet label="Recherche d'adresses"/></li> })}
                        <li><button class="row muted" on:mousedown=move |ev| { ev.prevent_default(); q.set(None) }>"Fermer"</button></li>
                    </ul>
                }
            })}
        </div>
    }
}

// ---------- itinéraire ----------

fn dt_local(ms: f64) -> String {
    let d = js_sys::Date::new(&ms.into());
    format!("{}-{:02}-{:02}T{:02}:{:02}", d.get_full_year(), d.get_month() + 1, d.get_date(), d.get_hours(), d.get_minutes())
}

fn parse_local(s: &str) -> Option<f64> {
    if s.len() < 16 {
        return None;
    }
    let n = |a: usize, b: usize| s.get(a..b)?.parse::<i32>().ok();
    let d = js_sys::Date::new_with_year_month_day_hr_min(n(0, 4)? as u32, n(5, 7)? - 1, n(8, 10)?, n(11, 13)?, n(14, 16)?);
    let t = d.get_time();
    t.is_finite().then_some(t)
}

#[component]
pub fn RoutePane() -> impl IntoView {
    let u = ui::ui().expect("ui");
    let p = u.plan;
    let from = Signal::derive(move || p.get().from);
    let to = Signal::derive(move || p.get().to);
    let mode = move || match p.get().when {
        When::Now => 0,
        When::Dep(_) => 1,
        When::Arr(_) => 2,
    };
    let when_t = move || match p.get().when {
        When::Dep(t) | When::Arr(t) => t,
        When::Now => app::wall() + 15.0 * 60000.0,
    };
    let set_mode = move |m: u8| {
        let t = when_t();
        plan::set_when(match m {
            1 => When::Dep(t),
            2 => When::Arr(t),
            _ => When::Now,
        })
    };
    view! {
        <div class="pane">
            <div class="od">
                <Field label="Départ" value=from on_pick=Callback::new(plan::set_from)/>
                <Field label="Arrivée" value=to on_pick=Callback::new(plan::set_dest)/>
                <button class="swap" aria-label="Inverser départ et arrivée" on:click=move |_| plan::swap()>
                    <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M8 4v15M8 4 4.5 7.5M8 4l3.5 3.5M16 20V5M16 20l-3.5-3.5M16 20l3.5-3.5" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/></svg>
                </button>
            </div>
            <div class="seg" role="group" aria-label="Quand">
                <button class:on=move || mode() == 0 on:click=move |_| set_mode(0)>"Maintenant"</button>
                <button class:on=move || mode() == 1 on:click=move |_| set_mode(1)>"Partir à"</button>
                <button class:on=move || mode() == 2 on:click=move |_| set_mode(2)>"Arriver à"</button>
            </div>
            <Show when=move || mode() != 0>
                <input class="dt" type="datetime-local" aria-label="Date et heure" prop:value=move || dt_local(when_t())
                    on:change=move |ev| if let Some(t) = parse_local(&event_target_value(&ev)) {
                        plan::set_when(if mode() == 2 { When::Arr(t) } else { When::Dep(t) })
                    }/>
            </Show>
            {move || {
                let v = p.get();
                if !v.has_to {
                    return view! { <crate::moments::Empty kind="route" text="Choisis une arrivée : un arrêt, un de tes lieux ou une adresse. Tu peux aussi toucher « Y aller » sur la fiche d'un arrêt.".to_string()/> }.into_any();
                }
                if v.computed && v.res.is_empty() {
                    return view! { <crate::moments::Empty kind="route" text="Aucun bus ne relie ces deux points dans les deux prochains jours. Essaie un arrêt voisin.".to_string()/> }.into_any();
                }
                view! {
                    <ul class="journeys">
                        {v.res.into_iter().map(|j| view! { <Journey j=j/> }).collect_view()}
                    </ul>
                }.into_any()
            }}
        </div>
    }
}

#[component]
fn Journey(j: JourneyView) -> impl IntoView {
    let i = j.i;
    let sel = j.sel;
    let steps = j.steps.clone();
    view! {
        <li class="jr" class:sel=sel class:glow=sel>
            <button class="jh" on:click=move |_| plan::select(i) aria-expanded=sel.to_string()>
                <span class="jtop">
                    <span class="jt">
                        <b>{j.leave.clone()}</b>
                        <small>{format!("{} → {} · {}", j.leave_hm, j.arr, j.dur)}</small>
                    </span>
                    {(j.leave_frac < 1.0).then(|| view! { <crate::moments::GoalRing frac=j.leave_frac><span class="gmin">{format!("{}", (j.leave_frac * 15.0).round())}</span></crate::moments::GoalRing> })}
                </span>
                <span class="chips">
                    {j.chips.into_iter().map(|c| match c {
                        Chip::Walk(m) => view! { <span class="walk">{format!("{m} min à pied")}</span> }.into_any(),
                        Chip::Line(n, bg, fg) => view! { <Badge name=n bg=bg fg=fg/> }.into_any(),
                    }).collect_view()}
                </span>
                {j.tight.then(|| view! { <span class="warn">"Départ serré : dépêche-toi"</span> })}
                {j.notes.into_iter().map(|n| view! { <span class="note">{n}</span> }).collect_view()}
            </button>
            {sel.then(|| view! {
                <ol class="steps">
                    {steps.into_iter().map(|s| view! {
                        <li class=s.kind>
                            {if s.kind == "xfer" { view! { <span class="dot cx"><crate::moments::Connect/></span> }.into_any() } else if s.badge.is_empty() { view! { <span class="dot" aria-hidden="true"></span> }.into_any() } else { view! { <Badge name=s.badge.clone() bg=s.bg.clone() fg=s.fg.clone()/> }.into_any() }}
                            <span><b>{s.title.clone()}</b><small>{s.sub.clone()}</small></span>
                            <time>{s.time.clone()}</time>
                        </li>
                    }).collect_view()}
                </ol>
                <div class="acts">
                    <button class="primary" on:click=move |_| { extras::nav_start(); ui::set_snap(0) }>"Démarrer le guidage"</button>
                </div>
            })}
        </li>
    }
}

// ---------- mes trajets et mes lieux ----------

const DAYS: [(u32, &str); 7] = [(1, "L"), (2, "M"), (3, "M"), (4, "J"), (5, "V"), (6, "S"), (0, "D")];
const DN: [&str; 7] = ["Dimanche", "Lundi", "Mardi", "Mercredi", "Jeudi", "Vendredi", "Samedi"];

fn pt_ref(p: &Pt) -> PtRef {
    if p.me {
        return PtRef { me: true, ..Default::default() };
    }
    let place = store::P.with(|s| s.borrow().places.iter().find(|x| x.name == p.label && (x.lat - p.lat).abs() < 1e-6).map(|x| x.id.clone()));
    match place {
        Some(id) => PtRef { place: Some(id), ..Default::default() },
        None => PtRef { lat: Some(p.lat), lon: Some(p.lon), label: Some(p.label.clone()), ..Default::default() },
    }
}

fn new_id(prefix: &str) -> String {
    let mut b = [0u8; 6];
    if let Some(c) = web_sys::window().and_then(|w| w.crypto().ok()) {
        let _ = c.get_random_values_with_u8_array(&mut b);
    }
    format!("{prefix}{}", b.iter().map(|x| format!("{x:02x}")).collect::<String>())
}

#[component]
pub fn TripsPane() -> impl IntoView {
    let u = ui::ui().expect("ui");
    let rev = u.rev;
    let editing: RwSignal<Option<Trip>> = RwSignal::new(None);
    let place_edit: RwSignal<Option<Place>> = RwSignal::new(None);
    // rafraîchit les heures de départ toutes les 30 s
    let tick = RwSignal::new(0u32);
    let h = set_interval_with_handle(move || { tick.try_update(|x| *x += 1); }, std::time::Duration::from_secs(30)).ok();
    on_cleanup(move || {
        if let Some(h) = h {
            h.clear()
        }
    });
    view! {
        <div class="pane">
            <section>
                <h2>"Mes trajets"</h2>
                {move || {
                    rev.get();
                    tick.get();
                    let ready = store::P.with(|p| p.borrow().ready);
                    let trips = store::P.with(|p| p.borrow().trips.clone());
                    if !ready {
                        return view! { <crate::moments::Comet label="Ouverture du coffre chiffré"/> }.into_any();
                    }
                    if trips.is_empty() {
                        return view! { <crate::moments::Empty kind="trips" text="Aucun trajet programmé. Par exemple : travail, arriver à 8 h 30 du lundi au vendredi. Tu seras prévenu·e quand il faut partir.".to_string()/> }.into_any();
                    }
                    view! {
                        <ul class="rows">
                            {trips.into_iter().map(|t| {
                                let p = extras::trip_plan(&t, false);
                                let now = app::wall();
                                let when = p.as_ref().map(|p| {
                                    let d = js_sys::Date::new(&p.occ.into());
                                    let day = crate::timetable::midnight(p.occ) - crate::timetable::midnight(now);
                                    let lbl = if day < 1.0 { "Aujourd'hui".to_string() } else if day < 86_400_001.0 { "Demain".into() } else { DN[d.get_day() as usize].into() };
                                    format!("{lbl} · arrivée voulue {}", t.time)
                                }).unwrap_or_default();
                                let line = p.as_ref().map(|p| match p.ready {
                                    Some(r) => format!("Pars à {}{} · {} · arrivée {}", app::hm(r), if p.exit > 0.0 { format!(" (dont {} min pour sortir)", p.exit) } else { String::new() }, if p.line == "à pied" { p.line.clone() } else { format!("ligne {}", p.line) }, p.arr.map(app::hm).unwrap_or_default()),
                                    None => p.err.clone(),
                                }).unwrap_or_default();
                                let big = p.as_ref().and_then(|p| p.ready).filter(|r| *r - now < 3.0 * 3_600_000.0).map(app::mins);
                                let (t2, t3, t4, t5) = (t.clone(), t.clone(), t.clone(), t.id.clone());
                                view! {
                                    <li class="trip">
                                        <div class="tr1">
                                            <span><b>{t.name.clone()}</b><small>{when}</small><small>{line}</small></span>
                                            {big.map(|m| view! { <span class="mn"><b>{m}</b><i>"min"</i></span> })}
                                        </div>
                                        <div class="acts">
                                            <button on:click=move |_| {
                                                if let (Some(a), Some(b)) = (extras::resolve(&t2.a), extras::resolve(&t2.b)) {
                                                    let occ = extras::next_occ(&t2, app::wall()).unwrap_or(app::wall());
                                                    plan::ST.with(|s| { let mut s = s.borrow_mut(); s.from = a; s.when = When::Arr(occ - t2.margin * 60000.0); });
                                                    ui::open_tab(Tab::Route);
                                                    plan::set_dest(b);
                                                }
                                            }>"Voir"</button>
                                            <button on:click=move |_| editing.set(Some(t3.clone()))>"Modifier"</button>
                                            <button on:click=move |_| extras::ics(&t4)>"Agenda"</button>
                                            <button on:click=move |_| {
                                                store::P.with(|p| p.borrow_mut().trips.retain(|x| x.id != t5));
                                                store::save_trips();
                                                ui::refresh_personal();
                                            }>"Supprimer"</button>
                                        </div>
                                    </li>
                                }
                            }).collect_view()}
                        </ul>
                    }.into_any()
                }}
                <Show when=move || editing.get().is_none()>
                    <button class="primary wide" on:click=move |_| {
                        let a = store::P.with(|p| p.borrow().places.iter().find(|x| store::is_home(x)).map(|x| PtRef { place: Some(x.id.clone()), ..Default::default() })).unwrap_or(PtRef { me: true, ..Default::default() });
                        editing.set(Some(Trip { id: String::new(), name: String::new(), a, b: PtRef::default(), time: "08:30".into(), days: vec![1, 2, 3, 4, 5], lead: extras::cfg().lead, margin: 3.0, on: true }));
                    }>"Programmer un trajet"</button>
                </Show>
                {move || editing.get().map(|t| view! { <TripForm t=t editing=editing/> })}
            </section>
            <section>
                <h2>"Mes lieux"</h2>
                {move || {
                    rev.get();
                    let places = store::P.with(|p| p.borrow().places.clone());
                    if places.is_empty() {
                        return view! { <crate::moments::Empty kind="place" text="Enregistre ton domicile ou ton travail pour y aller en un geste. Ces lieux restent chiffrés sur ton téléphone.".to_string()/> }.into_any();
                    }
                    view! {
                        <ul class="rows">
                            {places.into_iter().map(|pl| {
                                let (p1, p2, id) = (pl.clone(), pl.clone(), pl.id.clone());
                                view! {
                                    <li class="place">
                                        <button class="row" on:click=move |_| app::go_to(Pt { label: p1.name.clone(), lat: p1.lat, lon: p1.lon, me: false })>
                                            <span class="pico" aria-hidden="true">{if store::is_home(&pl) { "⌂".to_string() } else { pl.name.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default() }}</span>
                                            <span class="lbl">{pl.name.clone()}<small>{pl.addr.clone()}</small></span>
                                        </button>
                                        <button class="mini" on:click=move |_| place_edit.set(Some(p2.clone()))>"Modifier"</button>
                                        <button class="mini" on:click=move |_| {
                                            store::P.with(|p| p.borrow_mut().places.retain(|x| x.id != id));
                                            store::save_places();
                                            ui::refresh_personal();
                                        }>"Supprimer"</button>
                                    </li>
                                }
                            }).collect_view()}
                        </ul>
                    }.into_any()
                }}
                <Show when=move || place_edit.get().is_none()>
                    <button class="wide" on:click=move |_| place_edit.set(Some(Place { id: String::new(), name: String::new(), lat: f64::NAN, lon: f64::NAN, exit: 0.0, ico: None, addr: String::new() }))>"Ajouter un lieu"</button>
                </Show>
                {move || place_edit.get().map(|p| view! { <PlaceForm p=p edit=place_edit/> })}
            </section>
        </div>
    }
}

#[component]
fn TripForm(t: Trip, editing: RwSignal<Option<Trip>>) -> impl IntoView {
    let name = RwSignal::new(t.name.clone());
    let a = RwSignal::new(t.a.clone());
    let b = RwSignal::new(t.b.clone());
    let time = RwSignal::new(t.time.clone());
    let days = RwSignal::new(t.days.clone());
    let lead = RwSignal::new(t.lead);
    let margin = RwSignal::new(t.margin);
    let id = t.id.clone();
    let al = Signal::derive(move || if a.get() == PtRef::default() { String::new() } else { extras::pt_label(&a.get()) });
    let bl = Signal::derive(move || if b.get() == PtRef::default() { String::new() } else { extras::pt_label(&b.get()) });
    let save = move |_| {
        let (av, bv, tm, ds) = (a.get_untracked(), b.get_untracked(), time.get_untracked(), days.get_untracked());
        if bv == PtRef::default() || tm.len() != 5 || ds.is_empty() {
            ui::toast("Indique une arrivée, une heure et au moins un jour");
            return;
        }
        let nm = name.get_untracked().trim().chars().take(40).collect::<String>();
        let o = Trip { id: if id.is_empty() { new_id("t") } else { id.clone() }, name: if nm.is_empty() { extras::pt_label(&bv).chars().take(40).collect() } else { nm }, a: av, b: bv, time: tm, days: ds, lead: lead.get_untracked(), margin: margin.get_untracked(), on: true };
        store::P.with(|p| {
            let mut p = p.borrow_mut();
            match p.trips.iter_mut().find(|x| x.id == o.id) {
                Some(x) => *x = o,
                None => p.trips.push(o),
            }
        });
        store::save_trips();
        extras::ask_notif();
        editing.set(None);
        ui::refresh_personal();
        ui::toast_with("Trajet programmé", crate::moments::Mk::Check);
    };
    view! {
        <div class="form">
            <label><span class="fl">"Nom"</span><input type="text" maxlength="40" placeholder="Travail" prop:value=move || name.get() on:input=move |ev| name.set(event_target_value(&ev))/></label>
            <Field label="Départ" value=al on_pick=Callback::new(move |p: Pt| a.set(pt_ref(&p)))/>
            <Field label="Arrivée" value=bl no_me=true on_pick=Callback::new(move |p: Pt| b.set(pt_ref(&p)))/>
            <label><span class="fl">"Arriver à"</span><input type="time" prop:value=move || time.get() on:change=move |ev| time.set(event_target_value(&ev))/></label>
            <div class="days" role="group" aria-label="Jours">
                {DAYS.iter().map(|&(d, l)| view! {
                    <button class:on=move || days.get().contains(&d) aria-pressed=move || days.get().contains(&d).to_string()
                        on:click=move |_| days.update(|v| if let Some(k) = v.iter().position(|x| *x == d) { v.remove(k); } else { v.push(d); })>{l}</button>
                }).collect_view()}
            </div>
            <label><span class="fl">"Me prévenir"</span>
                <select on:change=move |ev| lead.set(event_target_value(&ev).parse().unwrap_or(10.0))>
                    {[5.0, 10.0, 15.0, 20.0, 30.0].into_iter().map(|v| view! { <option value=v.to_string() selected=move || lead.get() == v>{format!("{v} min avant de partir")}</option> }).collect_view()}
                </select>
            </label>
            <label><span class="fl">"Marge à l'arrivée"</span>
                <select on:change=move |ev| margin.set(event_target_value(&ev).parse().unwrap_or(3.0))>
                    {[0.0, 3.0, 5.0, 10.0].into_iter().map(|v| view! { <option value=v.to_string() selected=move || margin.get() == v>{if v == 0.0 { "Aucune".to_string() } else { format!("{v} min d'avance") }}</option> }).collect_view()}
                </select>
            </label>
            <div class="acts">
                <button class="primary" on:click=save>"Enregistrer"</button>
                <button on:click=move |_| editing.set(None)>"Annuler"</button>
            </div>
        </div>
    }
}

#[component]
fn PlaceForm(p: Place, edit: RwSignal<Option<Place>>) -> impl IntoView {
    let name = RwSignal::new(p.name.clone());
    let pt: RwSignal<Option<Pt>> = RwSignal::new(p.lat.is_finite().then(|| Pt { label: if p.addr.is_empty() { "Emplacement enregistré".into() } else { p.addr.clone() }, lat: p.lat, lon: p.lon, me: false }));
    let home = RwSignal::new(p.ico.as_deref() == Some("home"));
    let exit = RwSignal::new(p.exit);
    let id = p.id.clone();
    let pl = Signal::derive(move || pt.get().map(|x| x.label).unwrap_or_default());
    let save = move |_| {
        let Some(mut at) = pt.get_untracked() else {
            ui::toast("Choisis l'emplacement du lieu");
            return;
        };
        if at.me {
            match app::with(|a| a.me).flatten() {
                Some(m) => {
                    at.lat = m.lat;
                    at.lon = m.lon;
                    at.label = String::new();
                }
                None => {
                    ui::toast("Ta position n'est pas encore connue");
                    app::locate(false);
                    return;
                }
            }
        }
        let nm: String = name.get_untracked().trim().chars().take(60).collect();
        let nm = if nm.is_empty() { if home.get_untracked() { "Domicile".into() } else { at.label.chars().take(60).collect() } } else { nm };
        let o = Place { id: if id.is_empty() { new_id("p") } else { id.clone() }, name: nm, lat: at.lat, lon: at.lon, exit: exit.get_untracked().clamp(0.0, 30.0), ico: home.get_untracked().then(|| "home".into()), addr: at.label.chars().take(120).collect() };
        store::P.with(|p| {
            let mut p = p.borrow_mut();
            if o.ico.is_some() {
                for x in p.places.iter_mut() {
                    if x.id != o.id && x.ico.as_deref() == Some("home") {
                        x.ico = None;
                    }
                }
            }
            match p.places.iter_mut().find(|x| x.id == o.id) {
                Some(x) => *x = o,
                None => p.places.push(o),
            }
        });
        store::save_places();
        edit.set(None);
        ui::refresh_personal();
        ui::toast_with("Lieu enregistré, chiffré sur ton téléphone", crate::moments::Mk::Shield);
        crate::map::run(|e| e.dirty = true);
    };
    view! {
        <div class="form">
            <label><span class="fl">"Nom"</span><input type="text" maxlength="60" placeholder="Domicile, Travail…" prop:value=move || name.get() on:input=move |ev| name.set(event_target_value(&ev))/></label>
            <Field label="Emplacement" value=pl on_pick=Callback::new(move |p: Pt| pt.set(Some(p)))/>
            <label class="set switch"><span>"C'est mon domicile"</span><input type="checkbox" prop:checked=move || home.get() on:change=move |ev| home.set(event_target_checked(&ev))/><i aria-hidden="true"></i></label>
            <label><span class="fl">"Temps pour sortir (escaliers, ascenseur)"</span>
                <select on:change=move |ev| exit.set(event_target_value(&ev).parse().unwrap_or(0.0))>
                    {[0.0, 1.0, 2.0, 3.0, 5.0, 10.0].into_iter().map(|v| view! { <option value=v.to_string() selected=move || exit.get() == v>{if v == 0.0 { "Aucun".to_string() } else { format!("{v} min") }}</option> }).collect_view()}
                </select>
            </label>
            <div class="acts">
                <button class="primary" on:click=save>"Enregistrer"</button>
                <button on:click=move |_| edit.set(None)>"Annuler"</button>
            </div>
        </div>
    }
}

// ---------- billets, gratuité et réglages ----------

fn sms(code: &str) -> String {
    let ios = web_sys::window().and_then(|w| w.navigator().user_agent().ok()).map(|u| u.contains("iPhone") || u.contains("iPad")).unwrap_or(false);
    format!("sms:93000{}body={code}", if ios { "&" } else { "?" })
}

#[component]
pub fn TicketsPane() -> impl IntoView {
    let u = ui::ui().expect("ui");
    let free = u.free;
    view! {
        <div class="pane">
            {move || {
                let f = free.get();
                (!f.today.is_empty() || !f.tomorrow.is_empty()).then(|| view! {
                    <section class="free">
                        <h2>{if f.today.iter().any(|x| x.1) { "Transports gratuits aujourd'hui" } else if !f.today.is_empty() { "Gratuit aujourd'hui, en principe" } else { "Demain : gratuité prévue" }}</h2>
                        {f.today.into_iter().map(|x| view! { <p>{x.0}</p> }).collect_view()}
                        {f.tomorrow.into_iter().map(|x| view! { <p>{format!("Demain : {x}")}</p> }).collect_view()}
                        <p class="muted">"Vérifie sur reseau-astuce.fr avant de voyager sans titre."</p>
                    </section>
                })
            }}
            <section class="wl">
                <h2>"Billets"</h2>
                <p class="muted">"Touche un billet : le SMS est prêt à envoyer au 93000, le montant s'ajoute à ta facture de téléphone. Attends d'avoir reçu le ticket avant de monter."</p>
                <ul class="wl-cards">
                    {[("V1", "1 voyage", "valable 1 h", "#2f6bff"), ("J1", "Pass 24 heures", "voyages illimités", "#e4572e"), ("E1", "1 voyage Elbeuf", "valable 1 h", "#13a089")].into_iter().enumerate().map(|(k, (c, d, sub, col))| view! {
                        <li style=format!("--k:{k};--c:{col}")>
                            <a class="wl-card" href=sms(c)>
                                <span class="wl-code">{c}</span>
                                <span class="wl-name">{d}</span>
                                <span class="wl-sub">{sub}</span>
                                <span class="wl-act">{format!("Envoyer « {c} » au 93000")}</span>
                            </a>
                        </li>
                    }).collect_view()}
                </ul>
                <p class="muted wl-note">"Sans contact : pose ta carte bancaire, ton téléphone ou ta montre sur le valideur en montant. Le carnet de 10 voyages et les abonnements sont dans l'appli My Astuce."</p>
            </section>
        </div>
    }
}

#[component]
pub fn SettingsPane() -> impl IntoView {
    let u = ui::ui().expect("ui");
    let rev = u.rev;
    let c = move || {
        rev.get();
        extras::cfg()
    };
    let set = move |f: Box<dyn FnOnce(&mut extras::Cfg)>| {
        extras::set_cfg(f);
        ui::refresh_personal();
    };
    let (spd, mrg) = plan::prefs();
    let spd = RwSignal::new(spd);
    let mrg = RwSignal::new(mrg);
    let confirm = RwSignal::new(false);
    view! {
        <div class="pane">
            <section>
                <h2>"Réglages"</h2>
                <div class="set">
                    <span>"Thème"</span>
                    <div class="seg" role="group" aria-label="Thème">
                        {[("auto", "Auto"), ("light", "Clair"), ("dark", "Sombre")].into_iter().map(|(k, l)| view! {
                            <button class:on=move || c().theme == k on:click=move |_| set(Box::new(move |c| c.theme = k.into()))>{l}</button>
                        }).collect_view()}
                    </div>
                </div>
                <label class="set"><span>"Vitesse de marche"</span>
                    <select on:change=move |ev| { let v = event_target_value(&ev).parse().unwrap_or(4.5); spd.set(v); extras::set_pref(Some(v), None); }>
                        {[(3.5, "Tranquille"), (4.5, "Normale"), (6.0, "Rapide")].into_iter().map(|(v, l)| view! { <option value=v.to_string() selected=move || spd.get() == v>{l}</option> }).collect_view()}
                    </select>
                </label>
                <label class="set"><span>"Marge avant un départ"</span>
                    <select on:change=move |ev| { let v = event_target_value(&ev).parse().unwrap_or(2.0); mrg.set(v); extras::set_pref(None, Some(v)); }>
                        {[0.0, 1.0, 2.0, 3.0, 5.0].into_iter().map(|v| view! { <option value=v.to_string() selected=move || mrg.get() == v>{format!("{v} min")}</option> }).collect_view()}
                    </select>
                </label>
                <label class="set switch"><span>"Vélos Lovélo sur la carte"</span><input type="checkbox" prop:checked=move || c().bikes on:change=move |ev| { let on = event_target_checked(&ev); set(Box::new(move |c| c.bikes = on)); }/><i aria-hidden="true"></i></label>
                <label class="set switch"><span>"Guidage en 3D"</span><input type="checkbox" prop:checked=move || c().nav3d on:change=move |ev| { let on = event_target_checked(&ev); set(Box::new(move |c| c.nav3d = on)); }/><i aria-hidden="true"></i></label>
                <label class="set switch"><span>"Seulement mes lignes favorites"</span><input type="checkbox" prop:checked=move || c().only_fav on:change=move |ev| { let on = event_target_checked(&ev); set(Box::new(move |c| c.only_fav = on)); }/><i aria-hidden="true"></i></label>
                {move || {
                    let n = c().hide.len();
                    (n > 0).then(|| view! {
                        <div class="set">
                            <span>{format!("{n} ligne{} masquée{} sur la carte", if n > 1 { "s" } else { "" }, if n > 1 { "s" } else { "" })}</span>
                            <button class="mini" on:click=move |_| set(Box::new(|c| c.hide.clear()))>"Tout afficher"</button>
                        </div>
                    })
                }}
                <LearnSettings rev=rev/>
                <TrafficSettings/>
                <div class="set">
                    <span>"Visite guidée"</span>
                    <button class="mini" on:click=move |_| crate::more::tour_go(0)>"Revoir"</button>
                </div>
                <div class="set">
                    <span>"Données sur cet appareil"</span>
                    {move || if confirm.get() {
                        view! { <button class="danger" on:click=move |_| { store::wipe(); confirm.set(false); ui::refresh_personal(); ui::toast_with("Tout est effacé", crate::moments::Mk::Trash); }>"Confirmer l'effacement"</button> }.into_any()
                    } else {
                        view! { <button on:click=move |_| confirm.set(true)>"Tout effacer"</button> }.into_any()
                    }}
                </div>
                <p class="muted">"Tes lieux et trajets sont chiffrés (AES-GCM) avec une clé qui ne quitte jamais ce téléphone. Aucun compte, aucun envoi."</p>
            </section>
        </div>
    }
}

// ---------- fiche Lovélo ----------

#[component]
pub fn BikePane(b: BikeView) -> impl IntoView {
    let (name, lat, lon) = (b.name.clone(), b.lat, b.lon);
    view! {
        <div class="pane">
            <Back label="Carte"/>
            <img class="illu" src="img/station-cyclic.webp" alt="" width="512" height="340"/>
            <h1>{format!("Lovélo · {}", b.name)}</h1>
            {if b.ok {
                view! {
                    <div class="stat">
                        <span><b>{b.bikes}</b>{if b.bikes > 1 { " vélos disponibles" } else { " vélo disponible" }}</span>
                        <span><b>{b.docks}</b>{if b.docks > 1 { " places libres" } else { " place libre" }}</span>
                    </div>
                }.into_any()
            } else {
                view! { <p class="warn">"Station hors service pour le moment."</p> }.into_any()
            }}
            <p class="muted">"Les 30 premières minutes sont incluses avec l'abonnement Lovélo."</p>
            <div class="acts">
                <button class="primary" on:click=move |_| app::go_to(Pt { label: format!("Lovélo {name}"), lat, lon, me: false })>"Y aller"</button>
                {(!b.uri.is_empty()).then(|| view! { <a class="pill" href=b.uri.clone()>"Ouvrir Lovélo"</a> })}
            </div>
        </div>
    }
}

// ---------- bandeau de guidage ----------

#[component]
pub fn NavBanner(nav: RwSignal<Option<NavView>>) -> impl IntoView {
    view! {
        {move || nav.get().map(|n| view! {
            <div class="nav glass" class:arrived=n.arrived role="status" aria-live="polite">
                {n.arrived.then(|| view! { <crate::moments::Moment kind=crate::moments::Mk::Arrived/> })}
                <div class="nt">
                    <b>{n.text}</b>
                    <small>{format!("{} · étape {} sur {} · arrivée {}", n.dist, n.step, n.total, n.arr)}</small>
                </div>
                <button aria-label="Arrêter le guidage" on:click=move |_| extras::nav_stop()>
                    <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6 6l12 12M18 6 6 18" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"/></svg>
                </button>
            </div>
        })}
    }
}

// ---------- visite guidée ----------

#[component]
pub fn TourOverlay(tour: RwSignal<Option<usize>>) -> impl IntoView {
    use crate::more::{tour_done, tour_go, TOUR};
    use wasm_bindgen::JsCast;
    view! {
        {move || tour.get().map(|i| {
            let st = &TOUR[i];
            let (w, h) = web_sys::window().map(|w| (w.inner_width().ok().and_then(|v| v.as_f64()).unwrap_or(390.0), w.inner_height().ok().and_then(|v| v.as_f64()).unwrap_or(844.0))).unwrap_or((390.0, 844.0));
            let rect = (!st.sel.is_empty()).then(|| web_sys::window()?.document()?.query_selector(st.sel).ok()??.dyn_into::<web_sys::Element>().ok().map(|e| e.get_bounding_client_rect())).flatten().filter(|r| r.width() > 0.0 && r.height() > 0.0);
            let pad = 8.0;
            let spot = rect.as_ref().map(|r| format!("left:{}px;top:{}px;width:{}px;height:{}px;border-radius:{}px", r.left() - pad, r.top() - pad, r.width() + 2.0 * pad, r.height() + 2.0 * pad, (r.height() / 2.0 + pad).min(28.0)));
            let card = match &rect {
                Some(r) if r.top() < h / 2.0 => format!("top:{}px", (r.bottom() + pad + 12.0).min(h - 260.0)),
                Some(r) => format!("bottom:{}px", (h - r.top() + pad + 12.0).max(12.0)),
                None => "top:50%;transform:translateY(-50%)".to_string(),
            };
            let _ = w;
            let last = i + 1 == TOUR.len();
            let nospot = spot.is_none();
            view! {
                <div class="tour" class:nospot=nospot>
                    {spot.map(|s| view! { <div class="tspot" style=s></div> })}
                    <div class="tcard" role="dialog" aria-modal="true" aria-labelledby="tct" style=card>
                        <small class="muted">{format!("{} sur {}", i + 1, TOUR.len())}</small>
                        <h2 id="tct">{st.title}</h2>
                        <p>{st.text}</p>
                        <div class="acts">
                            <button on:click=move |_| tour_done()>{if last { "Fermer" } else { "Passer" }}</button>
                            {(i > 0).then(|| view! { <button on:click=move |_| tour_go(i - 1)>"Précédent"</button> })}
                            <button class="primary" on:click=move |_| tour_go(i + 1)>{if last { "C'est parti" } else { "Suivant" }}</button>
                        </div>
                    </div>
                </div>
            }
        })}
    }
}

// ---------- apprentissage des positions ----------

#[component]
fn LearnSettings(rev: RwSignal<u32>) -> impl IntoView {
    let tick = RwSignal::new(0u32);
    let h = set_interval_with_handle(move || { tick.try_update(|x| *x += 1); }, std::time::Duration::from_secs(5)).ok();
    on_cleanup(move || {
        if let Some(h) = h {
            h.clear()
        }
    });
    view! {
        <h2 class="sp">"Position des véhicules"</h2>
        <label class="set switch">
            <span>"Affiner par apprentissage"</span>
            <input type="checkbox" prop:checked=move || { rev.get(); crate::learn::enabled() } on:change=move |ev| { crate::learn::set_enabled(event_target_checked(&ev)); ui::refresh_personal(); }/>
            <i aria-hidden="true"></i>
        </label>
        <div class="set">
            <span>{move || {
                rev.get();
                tick.get();
                let (n, seg, _) = crate::learn::stats();
                if n == 0 { "Rien d'appris pour l'instant".to_string() } else { format!("{n} mesures, {seg} tronçons, {} portions de rue", crate::learn::stats().2) }
            }}</span>
            <button class="mini" on:click=move |_| { crate::learn::forget(); ui::refresh_personal(); ui::toast_with("Apprentissage oublié", crate::moments::Mk::Trash); }>"Oublier"</button>
        </div>
        <details class="how"><summary>"Comment c'est calculé"</summary><p>"Entre deux positions GPS publiées par le réseau (souvent vieilles de 30 à 60 s), l'appli place chaque bus d'après ses heures de passage prévues et la vitesse réelle apprise sur chaque tronçon, par type de jour et tranche horaire, corrigée par la circulation du moment mesurée sur les autres bus de la même rue et par la pluie. Sur les voies réservées aux bus et pour le métro, la circulation n'est pas prise en compte. Elle n'apprend que des positions GPS, jamais de ses propres estimations, ignore les lignes perturbées et les terminus, et oublie ce qui n'a pas été revu depuis 45 jours. Tout reste sur ton téléphone."</p></details>
    }
}

#[component]
fn TrafficSettings() -> impl IntoView {
    let has = RwSignal::new(crate::traffic::key().is_some());
    let draft = RwSignal::new(String::new());
    let tick = RwSignal::new(0u32);
    let h = set_interval_with_handle(move || { tick.try_update(|x| *x += 1); }, std::time::Duration::from_secs(5)).ok();
    on_cleanup(move || {
        if let Some(h) = h {
            h.clear()
        }
    });
    let save = move || {
        let k = draft.get_untracked();
        if crate::traffic::set_key(Some(&k)) {
            draft.set(String::new());
            has.set(true);
            ui::toast("Clé enregistrée sur ce téléphone");
        } else {
            ui::toast("Clé invalide : lettres et chiffres uniquement");
        }
    };
    view! {
        <h2 class="sp">"Circulation en direct"</h2>
        <Show when=move || has.get() fallback=move || view! {
            <form class="form plain" on:submit=move |ev| { ev.prevent_default(); save(); }>
                <label><span class="fl">"Clé TomTom"</span><input type="password" autocomplete="off" spellcheck="false" maxlength="64" placeholder="Coller ici" prop:value=move || draft.get() on:input=move |ev| draft.set(event_target_value(&ev))/></label>
                <button class="mini" type="submit" disabled=move || draft.get().trim().is_empty()>"Enregistrer"</button>
            </form>
        }>
            <div class="set">
                <span>{move || {
                    tick.get();
                    let (n, b, e) = crate::traffic::stats();
                    if !e.is_empty() { format!("Arrêtée : {e}") } else if n == 0 { "Clé enregistrée, première lecture en cours".to_string() } else { format!("{n} tuiles lues, {:.1} Mo depuis l'ouverture", b as f64 / 1_048_576.0) }
                }}</span>
                <button class="mini" on:click=move |_| { crate::traffic::set_key(None); has.set(false); ui::toast("Clé retirée"); }>"Retirer"</button>
            </div>
        </Show>
        <p class="muted">"Facultatif : une clé gratuite TomTom affine la vitesse des bus selon la circulation. Elle reste sur ce téléphone."</p><details class="how"><summary>"Comment ça marche"</summary><p>"Avec une clé gratuite créée sur developer.tomtom.com, l'appli lit la vitesse des voitures toutes les 5 minutes autour des bus en circulation et la compare à ce qu'elle observe d'habitude à la même heure. Les voies réservées et le métro ne sont jamais concernés. La clé n'est envoyée qu'à TomTom."</p></details>
    }
}
