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
    /// arrêt mis en avant sur la frise : celui du tableau d'où l'on vient (false),
    /// ou à défaut l'arrêt à venir le plus proche de sa position (true)
    pub from: Option<(String, bool)>,
    /// avancée vers le prochain arrêt (0 à 1) et secondes restantes
    pub bead: Option<(f64, f64)>,
    /// horaires recalés : pourquoi
    pub late: Option<&'static str>,
    pub tk: String,
    /// des arrêts à venir sont à portée de marche
    pub catch: bool,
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
    pub tk: String,
    /// le GPS montre qu'il est plus en retard que l'heure annoncée
    pub wait: Option<&'static str>,
    /// véhicule vraiment devant l'arrêt
    pub here: bool,
    /// trop tard ici, mais jouable : où et comment
    pub catch: Option<String>,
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
    /// identifiant du véhicule en direct (toucher la rangée ouvre son suivi)
    pub vid: Option<String>,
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
    /// lignes allant vers chaque destination de `dirs` : (numéro, fond, texte)
    pub dir_lines: Vec<Vec<(String, String, String)>>,
    pub dir_sel: Option<String>,
    pub deps: Vec<Dep>,
    pub rt_ready: bool,
    pub alerts: Vec<AlertView>,
    pub sched: Vec<crate::timetable::Sched>,
    /// d'ici : minutes de marche jusqu'à l'arrêt et marge réglée (si ta position est connue et l'arrêt à moins de 45 min)
    pub reach: Option<(u32, u32)>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct MiniDep {
    pub badge: String,
    pub bg: String,
    pub fg: String,
    pub head: String,
    pub mins: String,
    /// horaire prévu (heure affichée telle quelle), pas un passage en direct
    pub at: bool,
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
    /// position connue : la carte « autour de toi » remplace l'invitation
    pub located: bool,
    pub near: Vec<NearView>,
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
    pub view: RwSignal<View>,
    lines: RwSignal<Vec<LineRow>>,
    toast: RwSignal<Option<(String, crate::moments::Mk)>>,
    pulse: RwSignal<u32>,
    /// position de la feuille : 0 repliée, 1 mi-hauteur, 2 haute
    snap: RwSignal<u8>,
    query: RwSignal<String>,
    pub tab: RwSignal<Tab>,
    pub plan: RwSignal<PlanView>,
    pub free: RwSignal<crate::extras::Free>,
    pub nav: RwSignal<Option<crate::nav::NavView>>,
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

pub fn set_nav(n: Option<crate::nav::NavView>) {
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
pub(crate) fn Alerts(list: Vec<AlertView>) -> impl IntoView {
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
pub fn Mini(d: MiniDep) -> impl IntoView {
    view! {
        <span class="md">
            <Badge name=d.badge bg=d.bg fg=d.fg/>
            <span class="mh">{d.head}</span>
            {if d.at { view! { <b class="mm at">{d.mins}</b> }.into_any() } else { view! { <b class="mm">{d.mins}<i>" min"</i></b> }.into_any() }}
        </span>
    }
}

#[component]
fn Home(lines: RwSignal<Vec<LineRow>>, h: HomeView) -> impl IntoView {
    let near = h.near.clone();
    let near_missing = !h.located;
    let located = h.located;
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
            {located.then(|| view! {
                <section class="nr">
                    <h2>"Autour de toi"</h2>
                    {if near.is_empty() {
                        view! { <p class="muted">"Aucun arrêt à moins de 10 minutes à pied."</p> }.into_any()
                    } else {
                        view! {
                            <ul class="nr-list">
                                {near.into_iter().enumerate().map(|(k, n)| {
                                    let i = n.i;
                                    view! {
                                        <li style=format!("--k:{k}")>
                                            <button class="nr-stop" on:click=move |_| app::select_stop(i)>
                                                <span class="nr-walk" aria-label=format!("{} min à pied", n.walk)><b>{n.walk}</b><small>"min"</small></span>
                                                <span class="nr-body">
                                                    <span class="nr-name">{n.name.clone()}</span>
                                                    {if n.deps.is_empty() {
                                                        view! { <span class="muted nr-none">"Aucun passage prévu prochainement"</span> }.into_any()
                                                    } else {
                                                        n.deps.into_iter().map(|d| view! { <Mini d=d/> }).collect_view().into_any()
                                                    }}
                                                </span>
                                            </button>
                                        </li>
                                    }
                                }).collect_view()}
                            </ul>
                        }.into_any()
                    }}
                </section>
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
            {near_missing.then(|| view! {
                <button class="hm-near" on:click=move |_| app::locate(true)>
                    <span class="hm-radar" aria-hidden="true"><i></i><i></i><b></b></span>
                    <span><b>"Ce qui part autour de toi"</b><small>"Touche pour partager ta position : arrêts à pied et prochains départs."</small></span>
                </button>
            })}
            // toutes les lignes vivent dans le plan du réseau : une seule porte d'entrée, à elle
            <button class="hm-plan" on:click=move |_| app::toggle_plan()>
                <svg viewBox="0 0 120 64" aria-hidden="true">
                    <path d="M6 50 C30 50 34 14 60 14 S96 30 114 10" stroke="#e3051b" />
                    <path d="M6 14 C26 14 40 40 62 40 S100 52 114 52" stroke="#00965e" />
                    <path d="M60 4 C58 22 64 40 58 60" stroke="#1d3e8a" />
                    <path d="M10 32 H110" stroke="#f39200" />
                    <circle cx="60" cy="14" r="4"/><circle cx="62" cy="40" r="4"/><circle cx="60" cy="32" r="4"/>
                </svg>
                <span><b>"Plan du réseau"</b><small>{move || format!("{} lignes, tous leurs arrêts et correspondances", lines.with(|l| l.len()))}</small></span>
                <i class="chev" aria-hidden="true"></i>
            </button>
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
pub(crate) fn Star(on: bool, label: &'static str, f: Box<dyn Fn() + 'static>, #[prop(optional)] icon: bool) -> impl IntoView {
    view! {
        <button class="star" class:icon=icon class:on=on class:pop=on && app::just_toggled() aria-pressed=on.to_string() aria-label=if icon { Some(if on { "Retirer des favoris" } else { label }) } else { None } on:click=move |_| f()>
            <svg viewBox="0 0 24 24" aria-hidden="true"><path class="rays" d="M12 .8v1.6M12 21.6v1.6M.8 12h1.6M21.6 12h1.6M3.6 3.6l1.1 1.1M19.3 19.3l1.1 1.1M20.4 3.6l-1.1 1.1M4.7 19.3l-1.1 1.1" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/><path d="M12 3.5l2.6 5.3 5.9.9-4.3 4.1 1 5.8L12 16.9l-5.2 2.7 1-5.8-4.3-4.1 5.9-.9z" fill=if on { "currentColor" } else { "none" } stroke="currentColor" stroke-width="1.8" stroke-linejoin="round"/></svg>
            {(!icon).then(|| if on { "Favori" } else { label })}
        </button>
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
    // écran courant : la feuille de style montre ou retire barre, boutons, panneau et onglets
    Effect::new(move |prev: Option<&'static str>| {
        let sc = match (kind.get(), u.tab.get()) {
            (2, _) => "veh",
            (3, _) => "stop",
            (4, _) => "bike",
            (_, Tab::Lines) => "home",
            (_, Tab::Route) => "route",
            (_, Tab::Trips) => "trips",
            (_, Tab::More) => "wallet",
            (_, Tab::Settings) => "settings",
        };
        if let Some(h) = web_sys::window().and_then(|w| w.document()).and_then(|d| d.document_element()) {
            let _ = h.set_attribute("data-screen", sc);
        }
        if prev != Some(sc) {
            match sc {
                "home" => sync_pad(u.snap.get_untracked()),
                "route" => crate::screens::pad(if tabbar_px() == 0.0 { 24.0 } else { (crate::screens::vh() * 0.62).round() + tabbar_px() }, 20.0),
                _ => {}
            }
        }
        sc
    });
    // geste retour du téléphone : une entrée d'historique tant qu'on n'est pas à la racine
    crate::backnav::install();
    crate::nav_ui::install();
    let guiding = Memo::new(move |_| u.nav.with(|n| n.is_some()));
    Effect::new(move |_| {
        let k = kind.get();
        let tab = u.tab.get();
        let plan = u.netplan.get();
        let root = (k == 0 || k == 1) && tab == Tab::Lines && !plan && !guiding.get();
        crate::backnav::sync(root);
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
        <section class="sheet glass" style=sheet_style aria-label="Accueil">
            <div class="handle" on:pointerdown=down on:pointermove=mv on:pointerup=up on:pointercancel=up role="button" tabindex="0" aria-label="Agrandir ou réduire le panneau"
                on:keydown=move |ev: leptos::ev::KeyboardEvent| {
                    // au clavier : Entrée ou Espace alternent les hauteurs, comme un toucher
                    if ev.key() == "Enter" || ev.key() == " " {
                        ev.prevent_default();
                        u.snap.update(|s| *s = if *s == 0 { 1 } else if *s == 1 { 2 } else { 0 });
                    }
                }><i></i></div>
            <div class="scroll">
                // l'accueil n'est pas reconstruit à chaque rafraîchissement : un champ en cours de saisie garde son texte
                <crate::panes::FreeBar free=u.free/>
                {move || match u.view.get() { View::Home(h) => view! { <Home lines=u.lines h=h/> }.into_any(), _ => ().into_any() }}
            </div>
        </section>
        // chaque section a sa propre page, sa mise en page et son animation d'entrée
        {move || match u.tab.get() {
            Tab::Lines => ().into_any(),
            Tab::Route => view! { <section class="pg pg-route glass" aria-label="Itinéraire"><div class="pg-grip" aria-hidden="true"></div><div class="pg-scroll"><crate::panes::RoutePane/></div></section> }.into_any(),
            Tab::Trips => view! { <section class="pg pg-trips" aria-label="Mes trajets"><div class="pg-scroll"><crate::panes::TripsPane/></div></section> }.into_any(),
            Tab::More => view! { <section class="pg pg-wallet" aria-label="Billets"><div class="pg-scroll"><crate::panes::TicketsPane/></div></section> }.into_any(),
            Tab::Settings => view! { <section class="pg pg-settings" aria-label="Réglages"><div class="pg-scroll"><crate::panes::SettingsPane/></div></section> }.into_any(),
        }}
        <crate::screens::VehScreen view=u.view/>
        <crate::screens::StopScreen view=u.view/>
        <crate::screens::BikeScreen view=u.view/>
        <crate::panes::TabBar tab=u.tab/>
        <crate::netplan::NetPlan/>
        <crate::rattrape::Rattrape/>
        <crate::peek::LinePeek/>
        <crate::nav_ui::NavScreen nav=u.nav/>
        <crate::panes::TourOverlay tour=u.tour/>
        <Show when=move || u.toast.get().is_some()>
            {move || u.toast.get().map(|(t, mk)| view! {
                <div class="toast glass" role="status"><crate::moments::Moment kind=mk/><span>{t}</span></div>
            })}
        </Show>
    }
}
