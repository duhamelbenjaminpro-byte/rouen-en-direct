//! Écran de guidage : consigne en haut, carte au milieu, fil du trajet en bas.

use crate::nav::{self, Line, NavView, Ph, Recap};
use leptos::prelude::*;
use wasm_bindgen::JsCast;

/// Texte dont seuls les caractères changés roulent (compte à rebours, distance).
#[component]
fn Roll(#[prop(into)] text: Signal<String>) -> impl IntoView {
    view! {
        <span class="roll" aria-hidden="true">
            <For each={move || { let t = text.get(); let n = t.chars().count(); t.chars().enumerate().map(|(i, c)| (n - i, c)).collect::<Vec<_>>() }} key={|x: &(usize, char)| *x} children={|(_, c): (usize, char)| view! { <span>{c.to_string()}</span> }}/>
        </span>
    }
}

#[component]
fn Icon(k: &'static str) -> impl IntoView {
    let d = match k {
        "left" => "M34 42V26a8 8 0 0 0-8-8H12M20 9l-9 9 9 9",
        "right" => "M14 42V26a8 8 0 0 1 8-8h14M28 9l9 9-9 9",
        "sleft" => "M30 42V30L16 14M15 26V13h13",
        "sright" => "M18 42V30l14-16M33 26V13H20",
        "uturn" => "M34 42V20a10 10 0 0 0-20 0v14M6 27l8 8 8-8",
        "stop" => "M24 43V30M12 6h24v18a6 6 0 0 1-6 6H18a6 6 0 0 1-6-6zM12 17h24M18 24h.1M30 24h.1",
        "flag" => "M12 43V7M12 9c8-5 14 5 24 0v18c-10 5-16-5-24 0",
        "clock" => "M24 7a17 17 0 1 0 0 34 17 17 0 0 0 0-34zM24 15v10l7 4",
        _ => "M24 42V8M12 20 24 8l12 12",
    };
    view! { <svg class="nv-ic" viewBox="0 0 48 48" aria-hidden="true"><path d=d pathLength="1"/></svg> }
}

#[component]
fn Badge(l: Line) -> impl IntoView {
    let long = l.name.chars().count() > 3;
    view! { <span class="nv-b" class:long=long style=format!("--bg:{};--fg:{}", l.bg, l.fg)>{l.name}</span> }
}

fn set_html(on: bool) {
    if let Some(h) = web_sys::window().and_then(|w| w.document()).and_then(|d| d.document_element()) {
        let _ = if on { h.set_attribute("data-nav", "1") } else { h.remove_attribute("data-nav") };
    }
}

#[component]
pub fn NavScreen(nav: RwSignal<Option<NavView>>) -> impl IntoView {
    let on = Memo::new(move |_| nav.with(|n| n.is_some()));
    Effect::new(move |was: Option<bool>| {
        let o = on.get();
        set_html(o);
        if o {
            let wide = crate::ui::tabbar_px() == 0.0;
            crate::map::run(move |e| {
                e.pad_top = if wide { 40.0 } else { 190.0 };
                e.pad_bottom = if wide { 40.0 } else { 150.0 };
            });
        } else if was == Some(true) {
            crate::ui::resync_pad();
        }
        o
    });
    move || on.get().then(|| view! { <Body nav=nav/> })
}

#[component]
fn Body(nav: RwSignal<Option<NavView>>) -> impl IntoView {
    let open = RwSignal::new(false);
    let g = move |f: fn(&NavView) -> String| Signal::derive(move || nav.with(|n| n.as_ref().map(f).unwrap_or_default()));
    let key = Memo::new(move |_| nav.with(|n| n.as_ref().map(|n| n.key.clone()).unwrap_or_default()));
    let ph = Memo::new(move |_| nav.with(|n| n.as_ref().map(|n| n.ph).unwrap_or(Ph::Walk)));
    let line = Memo::new(move |_| nav.with(|n| n.as_ref().and_then(|n| n.line.clone())));
    let icon = Memo::new(move |_| nav.with(|n| n.as_ref().map(|n| n.icon).unwrap_or("straight")));
    let then = Memo::new(move |_| nav.with(|n| n.as_ref().and_then(|n| n.then.clone())));
    let alert = Memo::new(move |_| nav.with(|n| n.as_ref().is_some_and(|n| n.alert)));
    let live = Memo::new(move |_| nav.with(|n| n.as_ref().is_some_and(|n| n.live)));
    let act = Memo::new(move |_| nav.with(|n| n.as_ref().and_then(|n| n.act)));
    let free = Memo::new(move |_| nav.with(|n| n.as_ref().is_some_and(|n| n.free)));
    let over = Memo::new(move |_| nav.with(|n| n.as_ref().is_some_and(|n| n.over)));
    let voice = Memo::new(move |_| nav.with(|n| n.as_ref().is_some_and(|n| n.voice)));
    let sim = Memo::new(move |_| nav.with(|n| n.as_ref().is_some_and(|n| n.sim.is_some())));
    let playing = Memo::new(move |_| nav.with(|n| n.as_ref().and_then(|n| n.sim).is_some_and(|s| s.1)));
    let stops = Memo::new(move |_| nav.with(|n| n.as_ref().map(|n| n.stops.clone()).unwrap_or_default()));
    let recap = Memo::new(move |_| nav.with(|n| n.as_ref().and_then(|n| n.recap.clone())));
    let rows = Memo::new(move |_| nav.with(|n| n.as_ref().map(|n| n.rows.clone()).unwrap_or_default()));
    let words = Memo::new(move |_| nav.with(|n| n.as_ref().map(|n| n.big.chars().count() > 6).unwrap_or(false)));
    let nbars = nav.with_untracked(|n| n.as_ref().map(|n| n.bars.clone()).unwrap_or_default());
    let color = move || line.get().map(|l| format!("--c:{};--f:{}", l.bg, l.fg)).unwrap_or_default();
    view! {
        <div class="nv" class:alert=move || alert.get() class:ln=move || line.get().is_some() class:sim=move || sim.get() class:open=move || open.get() data-ph=move || format!("{:?}", ph.get()) style=color>
            <div class="nv-sky" aria-hidden="true"></div>
            <section class="nv-top" aria-label="Consigne" class:gone=move || ph.get() == Ph::Done && recap.with(|r| r.is_some())>
                // la consigne lue à voix haute par les lecteurs d'écran ne change qu'à chaque moment du trajet
                <p class="sr" role="status">{move || { key.get(); nav.with_untracked(|n| n.as_ref().map(|n| format!("{} {} {}, {}", n.big, n.unit, n.title, n.sub)).unwrap_or_default()) }}</p>
                {move || { key.get(); view! {
                    <div class="nv-card">
                        <div class="nv-lead">
                            {move || match line.get() { Some(l) => view! { <Badge l=l/> }.into_any(), None => view! { <Icon k=icon.get()/> }.into_any() }}
                        </div>
                        <div class="nv-say">
                            <p class="nv-big" class:words=move || words.get()><Roll text=g(|n| n.big.clone())/><small>{g(|n| n.unit.clone())}</small></p>
                            <p class="nv-title">{g(|n| n.title.clone())}</p>
                            <p class="nv-sub">{move || live.get().then(|| view! { <i class="nv-live" title="En direct"></i> })}{g(|n| n.sub.clone())}</p>
                        </div>
                    </div>
                } }}
                {move || then.get().map(|(k, t)| view! { <p class="nv-then"><Icon k=k/>{t}</p> })}
                {move || { let s = stops.get(); (!s.is_empty()).then(|| { let n = s.len(); view! {
                    <div class="nv-rail" aria-hidden="true" style=move || format!("--p:{}", nav.with(|n| n.as_ref().map(|n| n.bead).unwrap_or(0.0)))>
                        <i class="nv-done"></i>
                        {s.into_iter().enumerate().filter(|(k, _)| n < 26 || *k == 0 || k + 1 == n).map(|(k, (_, x))| view! { <i class="nv-st" class:end={k + 1 == n} style=format!("--x:{x:.4}")></i> }).collect_view()}
                        <i class="nv-bead"></i>
                    </div>
                } }) }}
            </section>

            <div class="nv-side">
                <button class="nv-r" class:on=move || over.get() aria-pressed=move || over.get().to_string() aria-label="Voir tout le trajet" title="Voir tout le trajet" on:click=move |_| nav::toggle_over()>
                    <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6 19c9 0 3-14 12-14M6 19a2 2 0 1 0 0 .01M18 5a2 2 0 1 0 0 .01"/></svg>
                </button>
                {move || (!sim.get()).then(|| view! {
                    <button class="nv-r" class:on=move || voice.get() aria-pressed=move || voice.get().to_string() aria-label="Consignes à voix haute" title="Consignes à voix haute" on:click=move |_| nav::toggle_voice()>
                        <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 10v4h3l5 4V6l-5 4z"/><path class="w" d="M15.5 9a4 4 0 0 1 0 6M18 6.5a8 8 0 0 1 0 11"/></svg>
                    </button>
                })}
            </div>
            {move || (free.get() && !over.get()).then(|| view! {
                <button class="nv-re" on:click=move |_| nav::recenter()>
                    <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 4l7 16-7-4-7 4z"/></svg>"Recentrer"
                </button>
            })}

            <section class="nv-dock" aria-label="Trajet" class:gone=move || recap.with(|r| r.is_some())>
                {move || act.get().map(|t| view! { <button class="nv-act" on:click=move |_| nav::act()>{t}</button> })}
                <div class="nv-row">
                    <button class="nv-x" aria-label=move || if sim.get() { "Fermer l'aperçu" } else { "Quitter le guidage" } on:click=move |_| nav::stop()>
                        <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6 6l12 12M18 6 6 18"/></svg>
                    </button>
                    <button class="nv-eta" aria-expanded=move || open.get().to_string() title="Toutes les étapes" on:click=move |_| open.update(|o| *o = !*o)>
                        <span><b>{g(|n| n.left.clone())}</b><small>{g(|n| format!("arrivée {}", n.eta))}</small></span>
                        {move || nav.with(|n| n.as_ref().and_then(|n| n.pace.clone())).map(|(k, t)| view! { <em class=format!("nv-pace {k}")>{t}</em> })}
                        <i class="nv-chev" aria-hidden="true"></i>
                    </button>
                    {move || sim.get().then(|| view! {
                        <button class="nv-x play" aria-label=move || if playing.get() { "Mettre en pause" } else { "Lire" } on:click=move |_| nav::play()>
                            {move || if playing.get() { view! { <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M8 5v14M16 5v14"/></svg> }.into_any() } else { view! { <svg class="fill" viewBox="0 0 24 24" aria-hidden="true"><path d="M8 5l11 7-11 7z"/></svg> }.into_any() }}
                        </button>
                    })}
                </div>
                <div class="nv-bars" aria-hidden="true">
                    {nbars.into_iter().enumerate().map(|(i, b)| view! {
                        <span class:walk=b.walk style=format!("flex:{:.3};--b:{}", b.w, if b.walk { "var(--accent)" } else { &b.bg })>
                            <i style=move || format!("transform:scaleX({})", nav.with(|n| n.as_ref().and_then(|n| n.bars.get(i)).map(|b| b.f).unwrap_or(0.0)))></i>
                        </span>
                    }).collect_view()}
                    {move || sim.get().then(|| view! {
                        <input type="range" min="0" max="1000" aria-label="Avancer dans l'aperçu" prop:value=move || nav.with(|n| n.as_ref().and_then(|n| n.sim).map(|s| s.0 * 1000.0).unwrap_or(0.0)).to_string()
                            on:input=move |ev| nav::seek(event_target_value(&ev).parse::<f64>().unwrap_or(0.0) / 1000.0)/>
                    })}
                </div>
                {move || open.get().then(|| view! {
                    <ol class="nv-rows">
                        {move || rows.get().into_iter().map(|r| view! {
                            <li class=match r.st { 2 => "ok", 1 => "cur", _ => "" }>
                                <span class="nv-k">{match r.line { Some(l) => view! { <Badge l=l/> }.into_any(), None => view! { <svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="13" cy="4" r="1.8"/><path d="M9 21l2.5-6-2.5-3 1.5-5 4 3 3 1M11 15l3.5 2 1 4"/></svg> }.into_any() }}</span>
                                <span><b>{r.title}</b><small>{r.sub}</small></span>
                                <time>{r.time}</time>
                            </li>
                        }).collect_view()}
                    </ol>
                })}
                {move || sim.get().then(|| view! { <button class="nv-act" on:click=move |_| nav::start(false)>"C'est parti"</button> })}
            </section>
            {move || recap.get().map(|r| view! { <Souvenir r=r/> })}
        </div>
    }
}

/// Arrivée : le trajet se redessine, avec ce qu'il a demandé et les lignes découvertes.
#[component]
fn Souvenir(r: Recap) -> impl IntoView {
    let n = r.art.len().max(1);
    view! {
        <section class="nv-end" aria-label="Trajet terminé">
            <svg class="nv-art" viewBox="0 0 300 200" aria-hidden="true">
                {r.art.into_iter().enumerate().map(|(i, (d, c, w))| view! { <path class:walk=w d=d stroke=c pathLength="1" style=format!("--k:{i};--n:{n}")/> }).collect_view()}
            </svg>
            <h2>"Tu es arrivé"</h2>
            <p class="nv-sum">
                <b>{format!("{} min", r.min)}</b>" pour "<b>{format!("{} km", format!("{:.1}", r.km).replace('.', ","))}</b>
                {format!(", dont {} m à pied", r.walk)}{(r.stops > 0).then(|| format!(" et {} arrêt{}", r.stops, if r.stops > 1 { "s" } else { "" }))}"."
            </p>
            {(!r.fresh.is_empty()).then(|| view! {
                <p class="nv-new"><span>{r.fresh.iter().map(|l| view! { <Badge l=l.clone()/> }).collect_view()}</span>{if r.fresh.len() > 1 { "Nouvelles lignes dans ton carnet" } else { "Nouvelle ligne dans ton carnet" }}</p>
            })}
            <p class="nv-car">{if r.known > 1 { format!("{} lignes prises sur {}", r.known, r.lines) } else { format!("1 ligne prise sur {}", r.lines) }}</p>
            <button class="nv-act" on:click=move |_| nav::stop()>"Terminer"</button>
        </section>
    }
}

/// Carnet des lignes déjà empruntées, dans l'onglet Trajets.
#[component]
pub fn Carnet() -> impl IntoView {
    let c = nav::carnet();
    let ls: Vec<(Line, u32)> = crate::app::with(|a| {
        crate::app::line_rows(&a.net).into_iter().filter(|l| nav::collectible(&a.net.r[&l.key])).map(|l| (Line { name: l.name.clone(), bg: l.bg.clone(), fg: l.fg.clone() }, c.lines.get(&l.key).copied().unwrap_or(0))).collect()
    })
    .unwrap_or_default();
    let got = ls.iter().filter(|l| l.1 > 0).count();
    let all = ls.len();
    view! {
        <section class="cn">
            <h2>"Carnet de lignes"</h2>
            <p class="cn-n">{if c.trips == 0 {
                "Chaque ligne que tu prends avec le guidage s'allume ici.".to_string()
            } else {
                format!("{got} sur {all}, en {} trajet{} et {} km. Reste sur ce téléphone.", c.trips, if c.trips > 1 { "s" } else { "" }, ((c.ride + c.walk) / 1000.0).round())
            }}</p>
            <ul>
                {ls.into_iter().enumerate().map(|(k, (l, n))| {
                    let tip = match n { 0 => format!("{} : pas encore prise", l.name), 1 => format!("{} : 1 trajet", l.name), _ => format!("{} : {n} trajets", l.name) };
                    view! { <li class:got={n > 0} style=format!("--bg:{};--fg:{};--k:{}", l.bg, l.fg, k.min(40)) title=tip>{l.name}</li> }
                }).collect_view()}
            </ul>
        </section>
    }
}

/// Reprend le verrou d'écran au retour dans l'appli.
pub fn install() {
    let f = wasm_bindgen::closure::Closure::<dyn FnMut()>::new(|| {
        if web_sys::window().and_then(|w| w.document()).map(|d| !d.hidden()).unwrap_or(false) {
            nav::visible();
        }
    });
    if let Some(d) = web_sys::window().and_then(|w| w.document()) {
        let _ = d.add_event_listener_with_callback("visibilitychange", f.as_ref().unchecked_ref());
    }
    f.forget();
}
