# Rouen en direct

Application web personnelle : bus, TEOR et métro du réseau Astuce (Métropole Rouen Normandie) en temps réel, itinéraires, trajets programmés avec alertes de départ.

- Données en direct : [bus-tracker.fr](https://bus-tracker.fr), d'après l'open data de la Métropole Rouen Normandie.
- Fond de carte : OpenFreeMap / © OpenStreetMap. Marche : routing.openstreetmap.de. Adresses : Géoplateforme IGN. Qualité de l'air : Atmo France.
- Projet indépendant, non affilié au réseau Astuce ni à la Métropole.
- Aucune donnée personnelle n'est collectée : lieux, trajets et réglages restent dans le navigateur de l'utilisateur.

## Technique
L'application est écrite entièrement en Rust (dossier `v2src/`), compilée en WebAssembly : interface Leptos, moteur de carte vectorielle WebGL2 maison (décodage des tuiles, triangulation, étiquettes), temps réel, calcul d'itinéraires RAPTOR, stockage chiffré. Aucun JavaScript écrit à la main : seuls restent le chargeur généré par `wasm-bindgen` (`pkg/rouen.js`) et le service worker (`sw.js`), que le navigateur impose.

- Construire : `v2src/build.sh` (Rust stable, cible `wasm32-unknown-unknown`, `wasm-bindgen-cli` 0.2.130, `wasm-opt` facultatif).
- Plan schématique : `v2src/src/schema.rs` affiche `data/plan.json`, dessiné par `tools/plan_schema.py` (à relancer quand le tracé d'une ligne change ; nécessite [LOOM](https://github.com/ad-freiburg/loom)).
- Position entre deux relevés : `v2src/src/trajet.rs` lit `data/allure.json`. `releves.yml` enregistre le réseau en semaine et `modele.yml` réentraîne le samedi ; il ne publie que si le nouveau modèle fait mieux sur une journée jamais vue. À la main : `python3 tools/releves.py 5400 DOSSIER`, `python3 tools/modele_positions.py compacter DOSSIER`, puis `python3 tools/modele_positions.py DOSSIER…`.
- Horaires et courses : `python3 tools/maj_donnees.py` régénère `data/` depuis l'offre officielle (GTFS), republiée plusieurs fois par mois.
- Tests : `cargo test` dans `v2src/`, puis, avec un serveur local (`python3 -m http.server 8766`) : `tests/run_rust.py` (parcours complet), `tests/audit_rust.py` (toutes les fiches et 450 itinéraires sur les données du moment), `tests/gps_rust.py` (position en mouvement).

## Sécurité
- Polices (Inter, Inter Tight, SIL OFL) hébergées dans `fonts/` : aucun CDN tiers, aucune requête vers Google. Aucune bibliothèque JavaScript.
- Politique CSP stricte : aucun script inline, `script-src 'self' 'wasm-unsafe-eval'`, connexions limitées aux services listés.
- Aucune donnée personnelle envoyée à un serveur propre ; lieux, trajets et réglages restent dans le navigateur.
- Lieux, trajets et destinations chiffrés au repos (AES-GCM 256, clé non exportable dans IndexedDB, validation des données relues).
- Refus d'affichage dans une page tierce (protection anti-clickjacking côté client).
