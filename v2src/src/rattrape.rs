//! « Trop tard ici » n'est pas toujours perdu : le même bus dessert d'autres arrêts tout près.
//!
//! Pour la course choisie, on compare à chaque arrêt encore à venir le temps qu'il faut à pied (en marchant, puis en
//! courant) et le temps que met le bus. L'écran les montre comme une course entre toi et lui.

use crate::app::{self, App};
use crate::data::dist;
use crate::rt::Trip;
use leptos::prelude::*;

/// Trot tenable quelques minutes avec un sac (km/h).
const RUN: f64 = 9.0;
/// on ne propose pas de courir au-delà (m, par les rues)
const RUN_MAX: f64 = 900.0;
const FAR: f64 = 1500.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum How {
    Walk,
    Run,
    No,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Opt {
    /// rang dans la course, et arrêt
    pub n: usize,
    pub i: usize,
    pub name: String,
    pub m: f64,
    /// secondes avant le passage du bus, puis pour y aller (de la façon retenue)
    pub bus: f64,
    pub me: f64,
    pub how: How,
}

/// Façon d'y arriver à temps : (façon, secondes). La marge couvre l'imprécision du GPS et la montée.
fn how(m: f64, bus: f64, spd: f64) -> (How, f64) {
    let (w, r) = (m / (spd / 3.6), m / (RUN.max(spd) / 3.6));
    if bus - w >= 40.0 {
        (How::Walk, w)
    } else if m <= RUN_MAX && RUN > spd && bus - r >= 25.0 {
        (How::Run, r)
    } else {
        (How::No, if m <= RUN_MAX { r } else { w })
    }
}

/// Le meilleur choix : en marchant si possible (le trajet le plus court), sinon là où courir laisse le plus de marge.
fn best(v: &[Opt]) -> Option<usize> {
    let pick = |h: How, key: &dyn Fn(&Opt) -> f64| v.iter().enumerate().filter(|x| x.1.how == h).min_by(|a, b| key(a.1).total_cmp(&key(b.1))).map(|x| x.0);
    pick(How::Walk, &|o| o.m).or_else(|| pick(How::Run, &|o| o.me - o.bus))
}

/// Arrêts à venir de la course autour de toi. Distances estimées à vol d'oiseau, détours compris.
pub fn options(a: &App, t: &Trip, me: (f64, f64), now: f64) -> Vec<Opt> {
    let spd = crate::plan::prefs().0;
    let mut v: Vec<Opt> = vec![];
    for n in 0..t.s.len().saturating_sub(1) {
        let x = a.rt.fix(t, n);
        let bus = (x.d - now) / 1000.0;
        let s = &a.net.s[x.i];
        let d = dist(me.0, me.1, s.1, s.2);
        if bus < 0.0 || d > FAR {
            continue;
        }
        let m = d * 1.3;
        let (h, sec) = how(m, bus, spd);
        v.push(Opt { n, i: x.i, name: s.0.clone(), m, bus, me: sec, how: h });
    }
    v
}

/// Un arrêt à venir de cette course est-il à portée de marche ?
pub fn near(a: &App, t: &Trip, now: f64) -> bool {
    a.me.is_some_and(|m| !options(a, t, (m.lat, m.lon), now).is_empty())
}

/// Mot à mettre sur un départ « trop tard » : là où il reste jouable.
pub fn hint(a: &App, t: &Trip, i: usize, now: f64) -> Option<String> {
    let m = a.me?;
    let v = options(a, t, (m.lat, m.lon), now);
    let o = &v[best(&v)?];
    Some(match (o.name == a.net.s[i].0, o.how) {
        (true, How::Walk) => return None,
        (true, _) => "Jouable ici en courant".to_string(),
        (false, How::Walk) => format!("Trop tard ici, jouable à {}", o.name),
        (false, _) => format!("Trop tard ici, jouable à {} en courant", o.name),
    })
}

// ---------- écran ----------

#[derive(Clone, PartialEq, Debug)]
pub struct View {
    pub tk: String,
    pub badge: String,
    pub bg: String,
    pub fg: String,
    pub head: String,
    pub vid: Option<String>,
    pub state: String,
    pub opts: Vec<Opt>,
    pub best: Option<usize>,
}

thread_local! {
    static SIG: std::cell::RefCell<Option<RwSignal<Option<View>>>> = const { std::cell::RefCell::new(None) };
    /// course ouverte, et position prise à l'ouverture (reprise si tu bouges de plus de 40 m)
    static OPEN: std::cell::RefCell<Option<(String, (f64, f64))>> = const { std::cell::RefCell::new(None) };
}

fn sig() -> Option<RwSignal<Option<View>>> {
    SIG.with(|s| *s.borrow())
}

pub fn is_open() -> bool {
    OPEN.with(|o| o.borrow().is_some())
}

pub fn open(tk: &str) {
    let Some(me) = app::with(|a| a.me.map(|m| (m.lat, m.lon))).flatten() else {
        crate::ui::toast("Active ta position pour savoir où l'attraper");
        return;
    };
    OPEN.with(|o| *o.borrow_mut() = Some((tk.to_string(), me)));
    crate::nav::buzz(&[12]);
    app::with(app::refresh_sheet);
    // cadre la carte entre toi et l'arrêt proposé
    if let Some(v) = sig().and_then(|s| s.get_untracked()) {
        let p = app::with(|a| v.best.map(|b| (a.net.s[v.opts[b].i].1, a.net.s[v.opts[b].i].2))).flatten();
        if let Some(p) = p {
            let (a, b) = (crate::camera::merc(me.0, me.1), crate::camera::merc(p.0, p.1));
            crate::map::run(move |e| {
                // la feuille couvre le bas : on cadre dans ce qui reste, sans changer les marges de l'écran d'arrêt
                let (pb, pt) = (e.pad_bottom, e.pad_top);
                (e.pad_bottom, e.pad_top) = (e.cam.h * 0.7, 84.0);
                app::fit(e, (a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1)));
                (e.pad_bottom, e.pad_top) = (pb, pt);
            });
        }
    }
}

pub fn close() {
    OPEN.with(|o| *o.borrow_mut() = None);
    if let Some(s) = sig() {
        s.set(None);
    }
}

/// Tient l'écran à jour, chaque seconde.
pub fn refresh(a: &App, now: f64) {
    let Some((tk, mut at)) = OPEN.with(|o| o.borrow().clone()) else { return };
    let Some(s) = sig() else { return };
    if let Some(m) = a.me.filter(|m| dist(m.lat, m.lon, at.0, at.1) > 40.0) {
        at = (m.lat, m.lon);
        OPEN.with(|o| *o.borrow_mut() = Some((tk.clone(), at)));
    }
    let Some(t) = a.rt.trips.get(&tk) else { return };
    let Some(r) = a.net.r.get(&t.rk) else { return };
    // d'abord à vue d'oiseau, puis par les rues pour les arrêts qui comptent
    let mut v = options(a, t, at, now);
    v.sort_by(|x, y| x.m.total_cmp(&y.m));
    v.truncate(4);
    v.sort_by_key(|o| o.n);
    for o in v.iter_mut() {
        let p = &a.net.s[o.i];
        let f = crate::plan::walk_path(at, (p.1, p.2)).pts;
        if f.len() > 2 {
            o.m = f.windows(2).map(|w| dist(w[0].0, w[0].1, w[1].0, w[1].1)).sum();
            (o.how, o.me) = how(o.m, o.bus, crate::plan::prefs().0);
        }
        // à la dizaine de secondes : la précision affichée ne dépasse pas la vraie
        o.bus = (o.bus / 10.0).floor() * 10.0;
        o.me = (o.me / 10.0).ceil() * 10.0;
    }
    let veh = a.fleet.v.values().find(|o| o.v.tk == tk);
    let state = match a.rt.held.get(&tk) {
        Some(h) if h.term => "Encore à son terminus".to_string(),
        Some(h) => format!("{} min de retard", (a.rt.fix(t, h.from).dl.unwrap_or(0.0) / 60.0).round().max(1.0)),
        None if veh.is_some() => "Suivi en direct".into(),
        None => "Heure annoncée par le réseau, sans GPS".into(),
    };
    let c = crate::data::badge_bg(r);
    let f = crate::data::txt(r);
    let css = |c: [u8; 3]| format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]);
    let b = best(&v);
    s.set(Some(View { tk, badge: r.n.clone(), bg: css(c), fg: css(f), head: app::clean_head(&t.head), vid: veh.map(|o| o.v.id.clone()), state, opts: v, best: b }));
}

/// Guidage : à pied jusqu'à l'arrêt, puis à bord jusqu'au terminus (on quitte quand on veut).
fn guide(tk: &str, i: usize) {
    use crate::timetable::{self, Journey, Leg};
    let made = app::with(|a| {
        let tt = timetable::get()?;
        let now = app::wall();
        let (pi, tr) = tt.pat.iter().enumerate().filter(|(_, p)| p.st.contains(&i)).find_map(|(pi, _)| tt.trips_on(pi, now).iter().find(|t| t.tk == tk).map(|t| (pi, t.clone())))?;
        let p = &tt.pat[pi];
        let bj = p.st.iter().position(|s| *s == i)?;
        let j = p.st.len() - 1;
        let (dep, arr) = (tt.t_at(&a.rt, p, &tr, bj, true), tt.ride_arr(&a.rt, p, &tr, bj, j));
        let e = &a.net.s[p.st[j]];
        let m = a.me.map(|m| dist(m.lat, m.lon, a.net.s[i].1, a.net.s[i].2)).unwrap_or(0.0);
        let to = crate::plan::Pt { label: e.0.clone(), lat: e.1, lon: e.2, me: false };
        Some((Journey { legs: vec![Leg::WalkStart { to: i, m }, Leg::Ride { pi, tr, bj, j, dep, arr }], arr, rides: 1 }, to))
    })
    .flatten();
    let Some((j, to)) = made else {
        // course ajoutée par le réseau, absente des horaires : itinéraire normal vers l'arrêt
        close();
        app::route_to_stop(i);
        return;
    };
    crate::plan::ST.with(|s| {
        let mut s = s.borrow_mut();
        s.from = crate::plan::Pt::me();
        s.to = Some(to);
        s.when = crate::plan::When::Now;
        s.res = vec![j];
        s.sel = Some(0);
        s.at = app::wall();
    });
    close();
    crate::nav::start(false);
}

fn dur(s: f64) -> String {
    let s = s.max(0.0);
    if s < 60.0 { format!("{} s", s.round()) } else if s < 300.0 && s % 60.0 >= 10.0 { format!("{} min {:02}", (s / 60.0).floor(), (s % 60.0).round()) } else { format!("{} min", (s / 60.0).round()) }
}

#[component]
pub fn Rattrape() -> impl IntoView {
    let v = RwSignal::new(None::<View>);
    SIG.with(|s| *s.borrow_mut() = Some(v));
    let tk = Memo::new(move |_| v.with(|v| v.as_ref().map(|v| v.tk.clone())));
    let ids = Memo::new(move |_| v.with(|v| v.as_ref().map(|v| v.opts.iter().map(|o| (o.n, o.name.clone())).collect::<Vec<_>>()).unwrap_or_default()));
    let best = Memo::new(move |_| v.with(|v| v.as_ref().and_then(|v| v.best.map(|b| v.opts[b].clone()))));
    move || tk.get().map(|_| {
        let first = v.get_untracked().unwrap_or_else(|| View { tk: String::new(), badge: String::new(), bg: String::new(), fg: String::new(), head: String::new(), vid: None, state: String::new(), opts: vec![], best: None });
        let vid = first.vid.clone();
        view! {
            <div class="rt-veil" on:click=move |_| close()></div>
            <section class="rat" role="dialog" aria-label=format!("Attraper le {}", first.badge) style=format!("--bg:{};--fg:{}", first.bg, first.fg)>
                <header>
                    <span class="rt-b">{first.badge.clone()}</span>
                    <div><h2>{format!("Vers {}", first.head)}</h2><p>{move || v.with(|v| v.as_ref().map(|v| v.state.clone()).unwrap_or_default())}</p></div>
                    <button class="rt-x" aria-label="Fermer" on:click=move |_| close()><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6 6l12 12M18 6L6 18" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"/></svg></button>
                </header>
                <p class="rt-say" aria-live="polite">{move || match best.get() {
                    Some(o) if o.how == How::Walk => format!("Tu l'as à {}, sans courir.", o.name),
                    Some(o) => format!("En courant, tu l'as à {}.", o.name),
                    None => "Celui-là passe avant toi partout. Prends le suivant.".to_string(),
                }}</p>
                <ol>
                    <For each=move || ids.get() key=|x| x.clone() children=move |(n, name)| {
                        let o = Memo::new(move |_| v.with(|v| v.as_ref().and_then(|v| v.opts.iter().find(|o| o.n == n).cloned())));
                        let scale = move || v.with(|v| v.as_ref().map(|v| v.opts.iter().map(|o| o.bus.max(o.me)).fold(60.0, f64::max)).unwrap_or(60.0));
                        let cls = move || match (o.get().map(|o| o.how), best.get().map(|b| b.n) == Some(n)) {
                            (Some(How::No), _) | (None, _) => "no",
                            (_, true) => "go best",
                            _ => "go",
                        };
                        view! {
                            <li class=cls>
                                <b>{name}</b>
                                <em>{move || o.get().map(|o| match o.how {
                                    How::Walk => format!("{} d'avance", dur(o.bus - o.me)),
                                    How::Run => format!("{} d'avance en courant", dur(o.bus - o.me)),
                                    How::No => "trop juste".to_string(),
                                })}</em>
                                <div class="rt-lane me"><i style=move || format!("--w:{:.3}", o.get().map(|o| o.me / scale()).unwrap_or(0.0))></i><span>{move || o.get().map(|o| format!("Toi {}", dur(o.me)))}</span></div>
                                <div class="rt-lane bus"><i style=move || format!("--w:{:.3}", o.get().map(|o| o.bus / scale()).unwrap_or(0.0))></i><span>{move || o.get().map(|o| format!("Bus {}", dur(o.bus)))}</span></div>
                            </li>
                        }
                    }/>
                </ol>
                <footer>
                    {move || best.get().map(|b| {
                        let i = b.i;
                        view! { <button class="rt-go" aria-label=format!("Me guider à {}", b.name) on:click=move |_| { if let Some(t) = tk.get_untracked() { guide(&t, i) } }>"M'y guider"</button> }
                    })}
                    {vid.map(|id| view! { <button class="rt-see" on:click=move |_| { close(); app::select_vehicle(&id, true) }>"Suivre le bus"</button> })}
                </footer>
            </section>
        }
    })
}

/// État de l'écran (tests).
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn debug_rattrape() -> String {
    sig().and_then(|s| s.get_untracked()).map(|v| serde_json::json!({"tk": v.tk, "etat": v.state, "choix": v.best.map(|b| v.opts[b].name.clone()), "arrets": v.opts.iter().map(|o| (o.name.clone(), o.bus, o.me, format!("{:?}", o.how))).collect::<Vec<_>>()}).to_string()).unwrap_or_else(|| "null".into())
}

/// Ouvre un arrêt par son nom (tests).
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn debug_stop(name: &str) {
    if let Some(i) = app::with(|a| a.net.by_name.get(name).and_then(|v| v.first().copied())).flatten() {
        app::select_stop(i);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn o(m: f64, bus: f64) -> Opt {
        let (h, me) = how(m, bus, 4.5);
        Opt { n: 0, i: 0, name: String::new(), m, bus, me, how: h }
    }
    #[test]
    fn facon_d_y_aller() {
        assert_eq!(o(100.0, 200.0).how, How::Walk);
        // 300 m : 240 s à pied, 120 s en courant
        assert_eq!(o(300.0, 180.0).how, How::Run);
        assert_eq!(o(300.0, 100.0).how, How::No);
        // trop loin pour courir
        assert_eq!(o(1000.0, 500.0).how, How::No);
    }
    #[test]
    fn marcher_plutot_que_courir() {
        assert_eq!(best(&[o(300.0, 180.0), o(400.0, 500.0), o(600.0, 900.0)]), Some(1));
        assert_eq!(best(&[o(300.0, 150.0), o(400.0, 240.0)]), Some(1));
        assert_eq!(best(&[o(300.0, 10.0)]), None);
    }
}
