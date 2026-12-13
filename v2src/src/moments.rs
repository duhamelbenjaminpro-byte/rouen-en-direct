//! Micro-animations de confirmation et d'attente, en traits fins (SVG animé en CSS).
//! Chaque moment répond à un vrai événement de l'appli ; aucune boucle décorative au repos.

use leptos::prelude::*;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mk {
    Info,
    Check,
    Shield,
    Star,
    Bus,
    Arrived,
    Trash,
}

/// Icône animée qui accompagne un message.
#[component]
pub fn Moment(kind: Mk) -> impl IntoView {
    let svg = match kind {
        Mk::Info => return ().into_any(),
        // coche qui se dessine dans un cercle qui se ferme
        Mk::Check => view! {
            <svg class="mo mo-check" viewBox="0 0 32 32" aria-hidden="true">
                <circle class="ring" cx="16" cy="16" r="13" pathLength="1"/>
                <path class="tick" d="M10 16.5l4 4 8-9" pathLength="1"/>
            </svg>
        }
        .into_any(),
        // bouclier tracé puis coche : chiffré sur l'appareil
        Mk::Shield => view! {
            <svg class="mo mo-shield" viewBox="0 0 32 32" aria-hidden="true">
                <path class="ring" d="M16 4l10 4v7c0 6.5-4.2 11-10 13-5.8-2-10-6.5-10-13V8z" pathLength="1"/>
                <path class="tick" d="M11.5 16l3.2 3.2 6-6.4" pathLength="1"/>
            </svg>
        }
        .into_any(),
        // étoile qui se remplit, éclats autour
        Mk::Star => view! {
            <svg class="mo mo-star" viewBox="0 0 32 32" aria-hidden="true">
                <g class="rays">
                    <path d="M16 2v3M16 27v3M2 16h3M27 16h3M6 6l2 2M24 24l2 2M26 6l-2 2M8 24l-2 2"/>
                </g>
                <path class="fill" d="M16 7.5l2.6 5.3 5.9.9-4.3 4.1 1 5.8L16 20.9l-5.2 2.7 1-5.8-4.3-4.1 5.9-.9z"/>
            </svg>
        }
        .into_any(),
        // perle qui rejoint la ligne : tu es dans le bus
        Mk::Bus => view! {
            <svg class="mo mo-bus" viewBox="0 0 32 32" aria-hidden="true">
                <path class="line" d="M4 16h24" pathLength="1"/>
                <circle class="bead" cx="6" cy="16" r="3.2"/>
            </svg>
        }
        .into_any(),
        // trait parcouru puis coche : arrivé
        Mk::Arrived => view! {
            <svg class="mo mo-arrived" viewBox="0 0 32 32" aria-hidden="true">
                <path class="line" d="M3 22h15" pathLength="1"/>
                <circle class="ring" cx="23" cy="16" r="6" pathLength="1"/>
                <path class="tick" d="M20.4 16.2l1.8 1.8 3.4-3.6" pathLength="1"/>
            </svg>
        }
        .into_any(),
        Mk::Trash => view! {
            <svg class="mo mo-check" viewBox="0 0 32 32" aria-hidden="true">
                <path class="ring" d="M8 10h16M13 10V7h6v3M10 10l1.2 15h9.6L22 10" pathLength="1"/>
            </svg>
        }
        .into_any(),
    };
    svg
}

/// Anneau-comète : attente d'une donnée.
#[component]
pub fn Comet(#[prop(optional)] label: &'static str) -> impl IntoView {
    view! {
        <span class="comet" role="status">
            <svg viewBox="0 0 24 24" aria-hidden="true">
                <circle class="trk" cx="12" cy="12" r="9"/>
                <circle class="tail" cx="12" cy="12" r="9" pathLength="100"/>
            </svg>
            {(!label.is_empty()).then(|| view! { <span>{label}</span> })}
        </span>
    }
}

/// Anneau qui se vide jusqu'au départ (`frac` = part restante sur la fenêtre affichée).
#[component]
pub fn GoalRing(frac: f64, children: Children) -> impl IntoView {
    let f = frac.clamp(0.0, 1.0);
    view! {
        <span class="goal">
            <svg viewBox="0 0 44 44" aria-hidden="true">
                <circle class="trk" cx="22" cy="22" r="19"/>
                <circle class="arc" cx="22" cy="22" r="19" pathLength="100" style=format!("stroke-dasharray:{:.1} 100", f * 100.0)/>
            </svg>
            <span class="gv">{children()}</span>
        </span>
    }
}

/// États vides dessinés au trait.
#[component]
pub fn Empty(kind: &'static str, text: String) -> impl IntoView {
    let art = match kind {
        // deux arrêts reliés par un trajet
        "route" => view! {
            <svg viewBox="0 0 120 56" aria-hidden="true">
                <path class="draw" d="M16 40c20 0 22-24 44-24s26 24 44 24" pathLength="1"/>
                <circle class="pt" cx="16" cy="40" r="5"/>
                <circle class="pt late" cx="104" cy="40" r="5"/>
            </svg>
        }
        .into_any(),
        // réveil et trajet du quotidien
        "trips" => view! {
            <svg viewBox="0 0 120 56" aria-hidden="true">
                <circle class="draw" cx="38" cy="28" r="16" pathLength="1"/>
                <path class="draw" d="M38 19v9l6 4" pathLength="1"/>
                <path class="draw dash" d="M60 28h44" pathLength="1"/>
                <circle class="pt late" cx="104" cy="28" r="4"/>
            </svg>
        }
        .into_any(),
        // repère de lieu
        _ => view! {
            <svg viewBox="0 0 120 56" aria-hidden="true">
                <path class="draw" d="M60 50s-15-14-15-25a15 15 0 0 1 30 0c0 11-15 25-15 25z" pathLength="1"/>
                <circle class="pt late" cx="60" cy="25" r="5"/>
                <path class="draw dash" d="M24 50h72" pathLength="1"/>
            </svg>
        }
        .into_any(),
    };
    view! {
        <div class="empty">
            {art}
            <p class="muted">{text}</p>
        </div>
    }
}

/// Correspondance à pied : un point qui passe d'un arrêt à l'autre.
#[component]
pub fn Connect() -> impl IntoView {
    view! {
        <svg class="connect" viewBox="0 0 36 16" aria-hidden="true">
            <circle cx="6" cy="8" r="4.5"/>
            <circle cx="30" cy="8" r="4.5"/>
            <path d="M10.5 8h15"/>
            <circle class="dotm" cx="13" cy="8" r="1.8"/>
        </svg>
    }
}
