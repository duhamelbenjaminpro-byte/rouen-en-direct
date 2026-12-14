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
pub struct AlertView {
    pub eff: String,
    pub head: String,
    pub desc: String,
    pub url: String,
    pub until: String,
}

#[derive(Clone, PartialEq, Debug)]
pub struct NextStop {
    pub i: usize,
    pub name: String,
    pub hm: String,
    pub inmin: String,
}

#[derive(Clone, PartialEq, Debug)]
pub struct VehView {
    /// avancée vers le prochain arrêt (0 à 1) et secondes restantes
    pub bead: Option<(f64, f64)>,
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
    pub nogps: bool,
    pub disrupted: bool,
    pub on_detour: bool,
    pub next: Vec<NextStop>,
    pub rt_ready: bool,
    pub alerts: Vec<AlertView>,
    pub lat: f64,
    pub lon: f64,
}

#[derive(Clone, PartialEq, Debug)]
pub struct LineView {
    pub hidden: bool,
    /// 0 aucune, 1 devinée d'après les positions, 2 officielle (tracé publié par le réseau)
    pub detour: u8,
    pub key: String,
    pub name: String,
    pub label: String,
    pub bg: String,
    pub fg: String,
    pub count: usize,
    pub vehicles: Vec<(String, String, String)>,
    /// schéma de ligne : destinations, sens choisi, arrêts dans l'ordre avec les véhicules qui s'y trouvent
    pub dirs: Vec<String>,
    pub dir: usize,
    pub stops: Vec<LineStop>,
    pub kind_img: &'static str,
    pub fav: bool,
    pub alerts: Vec<AlertView>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct LineStop {
    pub i: usize,
    pub name: String,
    pub veh: Vec<(String, String)>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Dep {
    /// part restante d'une fenêtre de 15 min (1 = plus loin)
    pub frac: f64,
    pub badge: String,
    pub bg: String,
    pub fg: String,
    pub head: String,
    pub mins: String,
    pub hm: String,
    pub delay: Option<(String, &'static str)>,
    pub live: Option<String>,
    pub acc: bool,
    pub quay: usize,
}

#[derive(Clone, PartialEq, Debug)]
pub struct StopView {
    pub i: usize,
    pub name: String,
    pub lines: Vec<LineRow>,
    pub img: &'static str,
    pub access: bool,
    pub fav: bool,
    pub dirs: Vec<String>,
    pub dir_sel: Option<String>,
    pub deps: Vec<Dep>,
    pub rt_ready: bool,
    pub alerts: Vec<AlertView>,
    pub sched: Vec<crate::timetable::Sched>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct MiniDep {
    pub badge: String,
    pub bg: String,
    pub fg: String,
    pub head: String,
    pub mins: String,
}

#[derive(Clone, PartialEq, Debug)]
pub struct NearView {
    pub i: usize,
    pub name: String,
    pub walk: u32,
    pub deps: Vec<MiniDep>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct FavStop {
    pub i: usize,
    pub name: String,
    pub deps: Vec<MiniDep>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct BoardView {
    pub id: String,
    pub badge: String,
    pub bg: String,
    pub fg: String,
    pub title: String,
    pub next: String,
    pub alight: String,
    pub alight_now: bool,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct HomeView {
    pub board: Option<BoardView>,
    pub near: Option<NearView>,
    pub favs: Vec<FavStop>,
    pub fav_lines: Vec<(LineRow, usize)>,
    pub rt_ready: bool,
}

#[derive(Clone, PartialEq, Debug)]
pub struct BikeView {
    pub name: String,
    pub bikes: u32,
    pub docks: u32,
    pub ok: bool,
    pub uri: String,
    pub lat: f64,
    pub lon: f64,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Chip {
    Walk(u32),
    Line(String, String, String),
}

#[derive(Clone, PartialEq, Debug)]
pub struct Step {
    pub kind: &'static str,
    pub title: String,
    pub sub: String,
    pub time: String,
    pub badge: String,
    pub bg: String,
    pub fg: String,
}

#[derive(Clone, PartialEq, Debug)]
pub struct JourneyView {
    pub leave_frac: f64,
    pub notes: Vec<String>,
    pub i: usize,
    pub walk_only: bool,
    pub leave: String,
    pub leave_hm: String,
    pub arr: String,
    pub dur: String,
    pub tight: bool,
    pub chips: Vec<Chip>,
    pub steps: Vec<Step>,
    pub sel: bool,
}

#[derive(Clone, PartialEq, Debug)]
pub struct PlanView {
    pub from: String,
    pub to: String,
    pub when: crate::plan::When,
    pub res: Vec<JourneyView>,
    pub has_to: bool,
    pub computed: bool,
}

impl Default for PlanView {
    fn default() -> Self {
        PlanView { from: "Ma position".into(), to: String::new(), when: crate::plan::When::Now, res: vec![], has_to: false, computed: false }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct NavView {
    pub arrived: bool,
    pub text: String,
    pub dist: String,
    pub arr: String,
    pub step: usize,
    pub total: usize,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tab {
    Lines,
    Route,
    Trips,
    More,
    Settings,
}

#[derive(Clone, PartialEq, Debug)]
pub enum View {
    Bike(BikeView),
    Home(HomeView),
    Line(LineView),
    Veh(VehView),
    Stop(StopView),
}

#[derive(Clone, Copy)]
pub(crate) struct Ui {
    status: RwSignal<(String, String)>,
    view: RwSignal<View>,
    lines: RwSignal<Vec<LineRow>>,
    toast: RwSignal<Option<(String, crate::moments::Mk)>>,
    pulse: RwSignal<u32>,
    /// position de la feuille : 0 repliée, 1 mi-hauteur, 2 haute
    snap: RwSignal<u8>,
    query: RwSignal<String>,
    pub tab: RwSignal<Tab>,
    pub plan: RwSignal<PlanView>,
    pub free: RwSignal<crate::extras::Free>,
    pub nav: RwSignal<Option<NavView>>,
    /// incrémenté quand lieux, trajets ou réglages changent
    pub rev: RwSignal<u32>,
    pub tour: RwSignal<Option<usize>>,
    pub following: RwSignal<bool>,
    /// carte tournée ou inclinée : affiche la boussole
    pub rotated: RwSignal<bool>,
    /// plan du réseau affiché
    pub netplan: RwSignal<bool>,
}

thread_local! {
    static UI: RefCell<Option<Ui>> = const { RefCell::new(None) };
}

pub(crate) fn ui() -> Option<Ui> {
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
        let was_home = matches!(u.view.get_untracked(), View::Home(_));
        if u.view.get_untracked() != v {
            let opening = was_home && !matches!(v, View::Home(_));
            u.view.set(v);
            if opening && u.snap.get_untracked() == 0 {
                u.snap.set(1);
            }
        }
    }
}

pub fn open_tab(t: Tab) {
    if let Some(u) = ui() {
        u.tab.set(t);
        if u.snap.get_untracked() == 0 {
            u.snap.set(1);
        }
    }
}

pub fn set_plan(p: PlanView) {
    if let Some(u) = ui() {
        if u.plan.get_untracked() != p {
            u.plan.set(p);
        }
    }
}

pub fn set_free(f: crate::extras::Free) {
    if let Some(u) = ui() {
        if u.free.get_untracked() != f {
            u.free.set(f);
        }
    }
}

pub fn set_nav(n: Option<NavView>) {
    if let Some(u) = ui() {
        if u.nav.get_untracked() != n {
            u.nav.set(n);
        }
    }
}

pub fn set_rotated(on: bool) {
    if let Some(u) = ui() {
        if u.rotated.get_untracked() != on {
            u.rotated.set(on);
        }
    }
}

pub fn set_netplan(on: bool) {
    if let Some(u) = ui() {
        u.netplan.set(on);
    }
}

pub fn set_following(on: bool) {
    if let Some(u) = ui() {
        if u.following.get_untracked() != on {
            u.following.set(on);
        }
    }
}

pub fn set_tour(i: Option<usize>) {
    if let Some(u) = ui() {
        u.tour.set(i);
    }
}

pub fn tour_idle() -> bool {
    ui().map(|u| u.tour.get_untracked().is_none()).unwrap_or(false)
}

pub fn current_tab() -> Tab {
    ui().map(|u| u.tab.get_untracked()).unwrap_or(Tab::Lines)
}

pub fn refresh_personal() {
    if let Some(u) = ui() {
        u.rev.update(|x| *x += 1);
    }
}

pub fn set_snap(n: u8) {
    if let Some(u) = ui() {
        u.snap.set(n.min(2));
    }
}

pub fn set_lines(l: Vec<LineRow>) {
    if let Some(u) = ui() {
        u.lines.set(l);
    }
}

pub fn toast(t: &str) {
    toast_with(t, crate::moments::Mk::Info);
}

/// Message bref avec son petit moment animé (coche, bouclier…).
pub fn toast_with(t: &str, mk: crate::moments::Mk) {
    if let Some(u) = ui() {
        // nouvel élément à chaque message : l'animation repart
        u.toast.set(None);
        u.toast.set(Some((t.to_string(), mk)));
        let t2 = t.to_string();
        wasm_bindgen_futures::spawn_local(async move {
            app::sleep(3400).await;
            if u.toast.try_get_untracked().flatten().map(|x| x.0) == Some(t2) {
                u.toast.try_set(None);
            }
        });
    }
}

/// Nouvelles positions reçues : onde sur le point « En direct ».
pub fn live_pulse() {
    if let Some(u) = ui() {
        u.pulse.update(|x| *x = x.wrapping_add(1));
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

/// Hauteur de la barre d'onglets du bas (mobile) ; 0 sur ordinateur.
pub fn tabbar_px() -> f64 {
    let w = web_sys::window();
    let wide = w.as_ref().and_then(|w| w.inner_width().ok()).and_then(|v| v.as_f64()).unwrap_or(390.0) >= 900.0;
    if wide {
        0.0
    } else {
        64.0
    }
}

fn sheet_px(snap: u8) -> f64 {
    let h = web_sys::window().and_then(|w| w.inner_height().ok()).and_then(|v| v.as_f64()).unwrap_or(844.0) - tabbar_px();
    (h * SNAPS[snap as usize]).max(132.0)
}

pub fn resync_pad() {
    if let Some(u) = ui() {
        sync_pad(u.snap.get_untracked());
    }
}

fn sync_pad(snap: u8) {
    let wide = web_sys::window().and_then(|w| w.inner_width().ok()).and_then(|v| v.as_f64()).unwrap_or(390.0) >= 900.0;
    let px = if wide { 0.0 } else { sheet_px(snap.min(1)) + tabbar_px() };
    map::run(move |e| {
        e.pad_bottom = px;
        e.pad_top = 72.0;
        e.dirty = true;
    });
}

#[component]
pub fn Badge(name: String, bg: String, fg: String) -> impl IntoView {
    view! { <span class="badge" style=format!("--bg:{bg};--fg:{fg}")>{name}</span> }
}

#[component]
fn Alerts(list: Vec<AlertView>) -> impl IntoView {
    (!list.is_empty()).then(|| {
        let n = list.len();
        view! {
            <section class="alerts">
                <h3>{format!("Infos trafic · {n}")}</h3>
                {list
                    .into_iter()
                    .map(|a| {
                        view! {
                            <details class="al">
                                <summary>
                                    <span class="eff">{a.eff.clone()}</span>
                                    <span class="ah">{a.head.clone()}</span>
                                    {(!a.until.is_empty()).then(|| view! { <small>{a.until.clone()}</small> })}
                                </summary>
                                {(!a.desc.is_empty()).then(|| view! { <p>{a.desc.clone()}</p> })}
                                {(!a.url.is_empty()).then(|| view! { <a href=a.url.clone() target="_blank" rel="noopener">"Voir sur myastuce.fr"</a> })}
                            </details>
                        }
                    })
                    .collect_view()}
            </section>
        }
    })
}

#[component]
fn Mini(d: MiniDep) -> impl IntoView {
    view! {
        <span class="md">
            <Badge name=d.badge bg=d.bg fg=d.fg/>
            <span class="mh">{d.head}</span>
            <b class="mm">{d.mins}<i>" min"</i></b>
        </span>
    }
}

#[component]
fn Home(lines: RwSignal<Vec<LineRow>>, h: HomeView) -> impl IntoView {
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
    let near = h.near.clone();
    let board = h.board.clone();
    let favs = h.favs.clone();
    let fl = h.fav_lines.clone();
    view! {
        <div class="pane">
            {board.map(|b| {
                let id = b.id.clone();
                view! {
                    <section class="board" class:now=b.alight_now>
                        <div class="bt"><Badge name=b.badge.clone() bg=b.bg.clone() fg=b.fg.clone()/><span><b>{b.title.clone()}</b><small>{b.next.clone()}</small></span></div>
                        {(!b.alight.is_empty()).then(|| view! { <p class="off">{b.alight.clone()}</p> })}
                        <div class="acts">
                            <button class="primary" on:click=move |_| app::select_vehicle(&id, true)>"Voir mon bus"</button>
                            <button on:click=move |_| crate::more::leave_board()>"Je ne suis pas à bord"</button>
                        </div>
                    </section>
                }
            })}
            {near.map(|n| {
                let i = n.i;
                view! {
                    <section>
                        <h2>"Autour de toi"</h2>
                        <button class="card" on:click=move |_| app::select_stop(i)>
                            <span class="ct">{n.name.clone()}<small>{format!(" · {} min à pied", n.walk)}</small></span>
                            {n.deps.into_iter().map(|d| view! { <Mini d=d/> }).collect_view()}
                        </button>
                    </section>
                }
            })}
            {(!fl.is_empty()).then(|| view! {
                <section>
                    <h3>"Mes lignes"</h3>
                    <div class="chips">
                        {fl.into_iter().map(|(r, c)| {
                            let k = r.key.clone();
                            view! { <button class="chipbtn" class:off=c == 0 on:click=move |_| app::select_line(&k)><Badge name=r.name.clone() bg=r.bg.clone() fg=r.fg.clone()/>{(c > 0).then(|| view! { <small>{c}</small> })}</button> }
                        }).collect_view()}
                    </div>
                </section>
            })}
            {(!favs.is_empty()).then(|| view! {
                <section>
                    <h3>"Mes arrêts"</h3>
                    {favs.into_iter().map(|f| {
                        let i = f.i;
                        let empty = f.deps.is_empty();
                        view! {
                            <button class="card" on:click=move |_| app::select_stop(i)>
                                <span class="ct">{f.name.clone()}</span>
                                {f.deps.into_iter().map(|d| view! { <Mini d=d/> }).collect_view()}
                                {empty.then(|| view! { <span class="muted">"Aucun passage prévu prochainement"</span> })}
                            </button>
                        }
                    }).collect_view()}
                </section>
            })}
            <h2 class="sp">"Lignes"</h2>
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
pub fn Back(label: &'static str) -> impl IntoView {
    view! {
        <button class="back" on:click=move |_| app::back()>
            <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M15 5l-7 7 7 7" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/></svg>
            {label}
        </button>
    }
}

#[component]
fn Star(on: bool, label: &'static str, f: Box<dyn Fn() + 'static>, #[prop(optional)] icon: bool) -> impl IntoView {
    view! {
        <button class="star" class:icon=icon class:on=on class:pop=on && app::just_toggled() aria-pressed=on.to_string() aria-label=if icon { Some(if on { "Retirer des favoris" } else { label }) } else { None } on:click=move |_| f()>
            <svg viewBox="0 0 24 24" aria-hidden="true"><path class="rays" d="M12 .8v1.6M12 21.6v1.6M.8 12h1.6M21.6 12h1.6M3.6 3.6l1.1 1.1M19.3 19.3l1.1 1.1M20.4 3.6l-1.1 1.1M4.7 19.3l-1.1 1.1" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/><path d="M12 3.5l2.6 5.3 5.9.9-4.3 4.1 1 5.8L12 16.9l-5.2 2.7 1-5.8-4.3-4.1 5.9-.9z" fill=if on { "currentColor" } else { "none" } stroke="currentColor" stroke-width="1.8" stroke-linejoin="round"/></svg>
            {(!icon).then(|| if on { "Favori" } else { label })}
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
    let k = v.key.clone();
    let k2 = v.key.clone();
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
            <div class="acts">
                <Star on=v.fav label="Ajouter à mes lignes" f=Box::new(move || app::toggle_fav_line(&k))/>
                <button class="eye" class:on=v.hidden aria-pressed=v.hidden.to_string() on:click=move |_| {
                    let k3 = k2.clone();
                    crate::extras::set_cfg(move |c| if let Some(i) = c.hide.iter().position(|h| *h == k3) { c.hide.remove(i); } else { c.hide.push(k3); });
                    app::with(app::refresh_sheet);
                    refresh_personal();
                }>{if v.hidden { "Afficher sur la carte" } else { "Masquer sur la carte" }}</button>
            </div>
            {(v.detour == 2).then(|| view! { <p class="warn">"Déviation annoncée par le réseau sur certaines courses : le tracé suivi est en pointillés orange sur la carte, et des arrêts sont remplacés par des arrêts provisoires."</p> })}
            {(v.detour == 1).then(|| view! { <p class="warn">"Déviation probable : des bus de cette ligne passent hors de leur tracé habituel (pointillés orange sur la carte). Certains arrêts peuvent ne pas être desservis."</p> })}
            <Alerts list=v.alerts.clone()/>
            <h3>{count}</h3>
            {(v.dirs.len() >= 2).then(|| {
                let dir = v.dir;
                view! {
                    <div class="seg scrollx" role="group" aria-label="Sens">
                        {v.dirs.iter().enumerate().map(|(i, d)| view! {
                            <button class:on=i == dir aria-pressed=(i == dir).to_string() on:click=move |_| app::set_line_dir(i)>{format!("Vers {d}")}</button>
                        }).collect_view()}
                    </div>
                }
            })}
            <ol class="diagram" style=format!("--lc:{};--lf:{}", v.bg, v.fg)>
                {v.stops.into_iter().map(|st| {
                    let i = st.i;
                    let has = !st.veh.is_empty();
                    view! {
                        <li class:has=has>
                            <button class="stopname" on:click=move |_| app::select_stop(i)>{st.name.clone()}</button>
                            {st.veh.into_iter().map(|(id, num)| {
                                let id2 = id.clone();
                                let lbl = format!("Véhicule n° {num}");
                                view! { <button class="vbub" aria-label=lbl on:click=move |_| app::select_vehicle(&id2, true)>
                                    <svg viewBox="0 0 24 24" aria-hidden="true"><rect x="5" y="3.5" width="14" height="15" rx="3"/><path d="M5 11h14M8 18.5V21M16 18.5V21"/><circle cx="8.5" cy="14.8" r=".9"/><circle cx="15.5" cy="14.8" r=".9"/></svg>
                                    {num}
                                </button> }
                            }).collect_view()}
                        </li>
                    }
                }).collect_view()}
            </ol>
        </div>
    }
}

#[component]
fn VehPane(v: VehView) -> impl IntoView {
    let follow = v.follow;
    let gm = format!("https://www.google.com/maps/search/?api=1&query={:.5},{:.5}", v.lat, v.lon);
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
            {if v.stale {
                Some(view! { <p class="warn">"Position ancienne : le véhicule ne transmet plus."</p> }.into_any())
            } else if v.nogps {
                Some(view! { <p class="warn">"Pas de signal GPS récent : le véhicule est montré là où il a été vu pour la dernière fois."</p> }.into_any())
            } else if v.on_detour {
                Some(view! { <p class="warn">"Course déviée : le véhicule suit le tracé de déviation publié par le réseau, en pointillés orange."</p> }.into_any())
            } else if v.disrupted {
                Some(view! { <p class="warn">"Ligne perturbée : position GPS réelle, sans estimation d'après les horaires."</p> }.into_any())
            } else {
                None
            }}
            <label class="switch">
                <span>"Suivre sur la carte"</span>
                <input type="checkbox" role="switch" prop:checked=follow on:change=move |ev| {
                    let on = ev.target().and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok()).map(|i| i.checked()).unwrap_or(false);
                    app::set_follow(on);
                }/>
                <i aria-hidden="true"></i>
            </label>
            <dl class="facts">
                {(!v.occ.is_empty()).then(|| view! { <div><dt>"Affluence"</dt><dd>{v.occ.clone()}</dd></div> })}
                <div><dt>"Accessible en fauteuil"</dt><dd>{if v.acc { "Oui" } else { "Non signalé" }}</dd></div>
            </dl>
            <h3>"Prochains arrêts"</h3>
            {if v.next.is_empty() {
                if v.rt_ready { view! { <p class="muted">"Pas d'horaires temps réel pour cette course."</p> }.into_any() } else { view! { <crate::moments::Comet label="Horaires temps réel en chargement"/> }.into_any() }
            } else {
                view! {
                    <ol class="tl">
                        {v.bead.map(|(p0, secs)| view! {
                            <li class="here" aria-label="Position du véhicule"><span class="bead" style=format!("--p0:{:.3};--d:{:.0}s", p0, secs.max(1.0))></span></li>
                        })}
                        {v.next.into_iter().map(|x| {
                            let i = x.i;
                            view! { <li><button class="eta" on:click=move |_| app::select_stop(i)><span class="en">{x.name}</span><span class="et">{x.hm}<small>{x.inmin}</small></span></button></li> }
                        }).collect_view()}
                    </ol>
                }.into_any()
            }}
            <Alerts list=v.alerts.clone()/>
            <a class="link" href=gm target="_blank" rel="noopener">"Ouvrir dans Google Maps"</a>
        </div>
    }
}

#[component]
fn StopPane(v: StopView) -> impl IntoView {
    let name = v.name.clone();
    let n2 = v.name.clone();
    let dsel = v.dir_sel.clone();
    let dirs = v.dirs.clone();
    view! {
        <div class="pane">
            <Back label="Retour"/>
            <div class="hero">
                <img class="illu" src=format!("img/{}.webp", v.img) alt="" width="512" height="340"/>
            </div>
            <div class="titlerow">
                <h2>{v.name.clone()}</h2>
                <Star icon=true on=v.fav label="Ajouter aux favoris" f=Box::new(move || app::toggle_fav_stop(&name))/>
            </div>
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
            <button class="primary wide go" on:click=move |_| app::route_to_stop(v.i)>
                <svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="6" cy="18" r="2.2"/><path d="M8 17c6-1 2-8 8-9"/><path d="M18 3.5a3.5 3.5 0 0 0-3.5 3.5c0 2.4 3.5 5.5 3.5 5.5s3.5-3.1 3.5-5.5A3.5 3.5 0 0 0 18 3.5z"/></svg>
                "Y aller"
            </button>
            <h3>"Prochains passages"</h3>
            {(!dirs.is_empty()).then(|| {
                let all = dsel.is_none();
                let n3 = n2.clone();
                view! {
                    <div class="seg scrollx" role="group" aria-label="Sens">
                        <button class:on=all aria-pressed=all.to_string() on:click=move |_| app::set_dir(&n3, None)>"Tous"</button>
                        {dirs.into_iter().map(|d| {
                            let on = dsel.as_deref() == Some(d.as_str());
                            let (n4, d2) = (n2.clone(), d.clone());
                            view! { <button class:on=on aria-pressed=on.to_string() on:click=move |_| app::set_dir(&n4, Some(d2.clone()))>{format!("→ {d}")}</button> }
                        }).collect_view()}
                    </div>
                }
            })}
            {if !v.deps.is_empty() {
                view! {
                    <ul class="rows deps">
                        {v.deps.into_iter().map(|d| view! {
                            <li class="row static">
                                <Badge name=d.badge bg=d.bg fg=d.fg/>
                                <span class="lbl">
                                    <b>{d.head}</b>
                                    <small>
                                        {match d.live { Some(n) => format!("n° {n} en direct{}", if d.acc { " · accessible" } else { "" }), None => "horaire prévu".to_string() }}
                                        {d.delay.map(|(t, k)| view! { <span class=format!("dl {k}")>{format!(" · {t}")}</span> })}
                                    </small>
                                </span>
                                {if d.frac < 1.0 {
                                    view! { <span class="mn"><crate::moments::GoalRing frac=d.frac><b>{d.mins.clone()}</b></crate::moments::GoalRing><small>{format!("min · {}", d.hm)}</small></span> }.into_any()
                                } else {
                                    view! { <span class="mn"><b>{d.mins.clone()}</b><i>"min"</i><small>{d.hm.clone()}</small></span> }.into_any()
                                }}
                            </li>
                        }).collect_view()}
                    </ul>
                }.into_any()
            } else if !v.sched.is_empty() {
                view! {
                    <p class="muted">"Pas de passage en temps réel pour l'instant. Prochains départs prévus :"</p>
                    <ul class="rows">
                        {v.sched.into_iter().map(|x| view! { <li class="row static"><Badge name=x.badge bg=x.bg fg=x.fg/><span class="lbl">{x.head}</span><b>{x.when}</b></li> }).collect_view()}
                    </ul>
                }.into_any()
            } else {
                if v.rt_ready { view! { <p class="muted">"Aucun passage prévu prochainement."</p> }.into_any() } else { view! { <crate::moments::Comet label="Horaires temps réel en chargement"/> }.into_any() }
            }}
            <Alerts list=v.alerts.clone()/>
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
        view: RwSignal::new(View::Home(HomeView::default())),
        lines: RwSignal::new(vec![]),
        toast: RwSignal::new(None),
        pulse: RwSignal::new(0),
        snap: RwSignal::new(0),
        query: RwSignal::new(String::new()),
        tab: RwSignal::new(Tab::Lines),
        plan: RwSignal::new(PlanView::default()),
        free: RwSignal::new(crate::extras::free()),
        nav: RwSignal::new(None),
        rev: RwSignal::new(0),
        tour: RwSignal::new(None),
        following: RwSignal::new(false),
        rotated: RwSignal::new(false),
        netplan: RwSignal::new(false),
    };
    UI.with(|x| *x.borrow_mut() = Some(u));
    Effect::new(move |_| sync_pad(u.snap.get()));
    let kind = Memo::new(move |_| match u.view.get() {
        View::Home(_) => 0u8,
        View::Line(_) => 1,
        View::Veh(_) => 2,
        View::Stop(_) => 3,
        View::Bike(_) => 4,
    });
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
                let best = (0..3u8).min_by(|a, b| (sheet_px(*a) - h).abs().partial_cmp(&(sheet_px(*b) - h).abs()).unwrap_or(std::cmp::Ordering::Equal)).unwrap_or(0);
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
                    <i aria-hidden="true">{move || { let n = u.pulse.get(); (n > 0).then(|| view! { <b class="wave" data-n=n.to_string()></b> }) }}</i>{move || u.status.get().0}
                </span>
            </div>
            <Search q=u.query lines=u.lines/>
        </header>
        <div class="fab" style=move || format!("bottom:calc({}px + env(safe-area-inset-bottom))", sheet_px(u.snap.get().min(1)) + tabbar_px() + 14.0)>
            <Show when=move || u.rotated.get()>
                <button class="glass round compass" aria-label="Remettre le nord en haut" on:click=move |_| app::north_up()>
                    <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 3l4 9h-8z" fill="var(--err)"/><path d="M12 21l-4-9h8z" fill="currentColor" opacity=".45"/></svg>
                </button>
            </Show>
            <div class="zoombtns glass">
                <button aria-label="Zoomer" on:click=move |_| app::zoom_by(1.0)><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 6v12M6 12h12" stroke="currentColor" stroke-width="2" stroke-linecap="round"/></svg></button>
                <button aria-label="Dézoomer" on:click=move |_| app::zoom_by(-1.0)><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6 12h12" stroke="currentColor" stroke-width="2" stroke-linecap="round"/></svg></button>
            </div>
            <button class="glass round plan" class:on=move || u.netplan.get() aria-pressed=move || u.netplan.get().to_string() aria-label="Plan du réseau" title="Plan du réseau" on:click=move |_| app::toggle_plan()>
                <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 7h6l4 10h6" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/><path d="M4 17h5l3-6h8" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" opacity=".55"/><circle cx="4" cy="7" r="1.8" fill="currentColor"/><circle cx="20" cy="17" r="1.8" fill="currentColor"/><circle cx="4" cy="17" r="1.8" fill="currentColor" opacity=".55"/><circle cx="20" cy="11" r="1.8" fill="currentColor" opacity=".55"/></svg>
            </button>
            <button class="glass round" class:on=move || u.following.get() aria-pressed=move || u.following.get().to_string() aria-label="Me localiser" on:click=move |_| app::locate(true)>
                <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 3v3M12 18v3M3 12h3M18 12h3" stroke="currentColor" stroke-width="2" stroke-linecap="round"/><circle cx="12" cy="12" r="5" fill="none" stroke="currentColor" stroke-width="2"/></svg>
            </button>
        </div>
        <section class="sheet glass" style=sheet_style aria-label="Panneau">
            <div class="handle" on:pointerdown=down on:pointermove=mv on:pointerup=up on:pointercancel=up role="button" aria-label="Agrandir ou réduire le panneau"><i></i></div>
            <div class="scroll">
                {move || match kind.get() {
                    // l'accueil et ses onglets ne sont pas reconstruits à chaque rafraîchissement :
                    // un champ en cours de saisie garde son texte et le focus
                    0 => view! {
                        {move || match u.tab.get() {
                            Tab::Lines => view! { <crate::panes::FreeBar free=u.free/> {move || match u.view.get() { View::Home(h) => view! { <Home lines=u.lines h=h/> }.into_any(), _ => ().into_any() }} }.into_any(),
                            Tab::Route => view! { <crate::panes::RoutePane/> }.into_any(),
                            Tab::Trips => view! { <crate::panes::TripsPane/> }.into_any(),
                            Tab::More => view! { <crate::panes::TicketsPane/> }.into_any(),
                            Tab::Settings => view! { <crate::panes::SettingsPane/> }.into_any(),
                        }}
                    }.into_any(),
                    _ => view! { {move || match u.view.get() {
                        View::Bike(b) => view! { <crate::panes::BikePane b=b/> }.into_any(),
                        View::Line(v) => view! { <LinePane v=v/> }.into_any(),
                        View::Veh(v) => view! { <VehPane v=v/> }.into_any(),
                        View::Stop(v) => view! { <StopPane v=v/> }.into_any(),
                        View::Home(_) => ().into_any(),
                    }} }.into_any(),
                }}
            </div>
        </section>
        <crate::panes::TabBar tab=u.tab/>
        <crate::netplan::NetPlan/>
        <crate::panes::NavBanner nav=u.nav/>
        <crate::panes::TourOverlay tour=u.tour/>
        <Show when=move || u.toast.get().is_some()>
            {move || u.toast.get().map(|(t, mk)| view! {
                <div class="toast glass" role="status"><crate::moments::Moment kind=mk/><span>{t}</span></div>
            })}
        </Show>
    }
}
