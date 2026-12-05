# Rouen en direct

Application web personnelle : bus, TEOR et métro du réseau Astuce (Métropole Rouen Normandie) en temps réel, itinéraires, trajets programmés avec alertes de départ.

- Données en direct : [bus-tracker.fr](https://bus-tracker.fr), d'après l'open data de la Métropole Rouen Normandie.
- Fond de carte : OpenFreeMap / © OpenStreetMap. Marche : routing.openstreetmap.de. Adresses : Géoplateforme IGN. Qualité de l'air : Atmo France.
- Projet indépendant, non affilié au réseau Astuce ni à la Métropole.
- Aucune donnée personnelle n'est collectée : lieux, trajets et réglages restent dans le navigateur de l'utilisateur.

## Sécurité
- Bibliothèques (Leaflet 1.9.4, MapLibre GL 4.7.1, maplibre-gl-leaflet 0.0.22) et polices (Inter, Inter Tight, SIL OFL) hébergées dans `vendor/` et `fonts/` : aucun CDN tiers, aucune requête vers Google.
- Politique CSP stricte générée au build (scripts inline autorisés par empreinte SHA-256, connexions limitées aux services listés).
- Aucune donnée personnelle envoyée à un serveur propre ; lieux, trajets et réglages restent dans le navigateur.
- Lieux, trajets et destinations chiffrés au repos (AES-GCM 256, clé non exportable dans IndexedDB, validation des données relues).
- Refus d'affichage dans une page tierce (protection anti-clickjacking côté client).
