"""Tests de bout en bout de la version Rust (Playwright, Chromium).
Usage : python3 tests/run_rust.py [URL]   (par défaut http://localhost:8766/index.html)
Serveur local : python3 -m http.server 8766 à la racine du dépôt."""
import asyncio, json, sys, time
from playwright.async_api import async_playwright

URL = sys.argv[1] if len(sys.argv) > 1 else 'http://localhost:8766/index.html'
RES = []


def ok(name, cond, detail=''):
    RES.append((name, bool(cond), detail))
    print(('OK   ' if cond else 'ÉCHEC') + ' ' + name + (f'  ({detail})' if detail else ''), flush=True)


async def dbg(pg, f, *a):
    args = ','.join(json.dumps(x) for x in a)
    r = await pg.evaluate(f"import('./pkg/rouen.js').then(m=>m.{f}({args}))")
    return json.loads(r) if isinstance(r, str) and r[:1] in '{[' else r


async def main():
    async with async_playwright() as p:
        b = await p.chromium.launch(args=['--use-gl=angle', '--use-angle=swiftshader', '--enable-unsafe-swiftshader'])
        ctx = await b.new_context(viewport={'width': 390, 'height': 844}, device_scale_factor=2, has_touch=True, is_mobile=True,
                                  locale='fr-FR', geolocation={'latitude': 49.4431, 'longitude': 1.0993}, permissions=['geolocation'])
        pg = await ctx.new_page()
        errs, reqs = [], []
        # première ouverture : la visite guidée doit apparaître, puis se fermer pour la suite des tests
        await pg.goto(URL)
        await pg.wait_for_timeout(5500)
        tour = await pg.locator('.tcard').count()
        t2 = ''
        if tour:
            await pg.get_by_role('button', name='Suivant').click()
            await pg.wait_for_timeout(500)
            t2 = await pg.locator('.tcard h2').inner_text()
            await pg.get_by_role('button', name='Passer').click()
            await pg.wait_for_timeout(300)
        ok('Visite guidée à la première ouverture, puis fermée', tour == 1 and t2 == 'Les véhicules' and await pg.locator('.tour').count() == 0 and await pg.evaluate("localStorage.getItem('rouen-tour')") == '1')
        pg.on('console', lambda m: errs.append(m.text[:300]) if m.type == 'error' and 'GPU stall' not in m.text else None)
        pg.on('pageerror', lambda e: errs.append('ERR ' + str(e)[:300]))
        pg.on('request', lambda r: reqs.append(r.url))
        # un service tiers peut limiter la machine de test (429) : l'appli s'en passe, ce n'est pas une erreur de l'appli
        pg.on('response', lambda r: errs.append(f'HTTP {r.status} {r.url[:90]}') if r.status >= 400 and not (r.status == 429 and 'localhost' not in r.url) else None)
        await pg.goto(URL)
        await pg.wait_for_timeout(8000)

        # 1. aucun JavaScript écrit à la main
        scripts = await pg.evaluate("[...document.scripts].map(s=>({src:s.getAttribute('src'),inline:s.textContent.trim().length}))")
        js = sorted({u.split('?')[0].rsplit('/', 1)[-1] for u in reqs if u.split('?')[0].endswith('.js')})
        ok('Seuls le chargeur WebAssembly généré et le service worker sont en JavaScript',
           all(s['src'] == 'pkg/rouen.js' and s['inline'] == 0 for s in scripts) and set(js) <= {'rouen.js', 'sw.js'}, f'{scripts} {js}')
        csp = await pg.evaluate("document.querySelector('meta[http-equiv=Content-Security-Policy]').content")
        ok('Politique de sécurité stricte (pas de unsafe-inline pour les scripts)', "script-src 'self' 'wasm-unsafe-eval'" in csp and "unsafe-eval'" not in csp.replace("wasm-unsafe-eval'", ''))

        # 1 bis. chaque course du direct est rattachée à la bonne ligne, même si le réseau a renuméroté son offre
        ids = await dbg(pg, 'debug_ids')
        ok('Courses en direct rattachées à la bonne ligne', ids['incoherentes'] == 0 and ids['introuvables'] <= 0.05 * max(ids['courses'], 1), str(ids))
        ok('Horaires embarqués à jour (sinon : python3 tools/maj_donnees.py)', ids['courses'] < 20 or ids['memes_numeros'] >= 0.95 * ids['courses'], f"{ids['memes_numeros']}/{ids['courses']}")

        # 2. carte dessinée
        from PIL import Image
        import io
        im = Image.open(io.BytesIO(await pg.screenshot(clip={'x': 60, 'y': 200, 'width': 270, 'height': 300}))).convert('RGB').resize((54, 60))
        px = len({(r >> 4, g >> 4, bb >> 4) for r, g, bb in im.get_flattened_data()})
        ok('Carte vectorielle dessinée (WebGL2)', px > 4, f'{px} teintes')

        # 3. flux en direct
        st = await dbg(pg, 'debug_state')
        live = await pg.locator('.live').inner_text()
        ok('Véhicules en direct affichés', len(st['veh']) > 5, f"{len(st['veh'])} véhicules, « {live} »")
        await pg.get_by_label('Me localiser').tap()
        await pg.wait_for_timeout(2500)
        st = await dbg(pg, 'debug_state')
        ok('Bouton « Me localiser » : position prise en compte', st['me'] is not None and abs(st['me'][0] - 49.4431) < 1e-3)

        # 4. fiche véhicule
        # on centre la carte sur un véhicule en ligne (la nuit, le centre-ville peut être vide)
        st = await dbg(pg, 'debug_state')
        v0 = next((c for c in st['veh'] if c.get('rk')), st['veh'][0])
        await dbg(pg, 'debug_view', v0['lat'], v0['lon'], 15.5, 0, 0)
        await pg.wait_for_timeout(2500)
        st = await dbg(pg, 'debug_state')
        vs = [c for c in st['veh'] if 30 < c['x'] < 360 and 120 < c['y'] < 600]
        if vs:
            await pg.touchscreen.tap(vs[0]['x'], vs[0]['y'])
            await pg.wait_for_timeout(1500)
            st2 = await dbg(pg, 'debug_state')
            ok('Toucher un véhicule ouvre sa fiche', st2['sel'] == vs[0]['id'], f"{st2['sel']}")
            await pg.locator('.vs-back').first.tap()
            await pg.wait_for_timeout(800)
            ok('Retour depuis la fiche véhicule', (await dbg(pg, 'debug_state'))['sel'] is None)
        else:
            ok('Toucher un véhicule ouvre sa fiche', False, f"aucun véhicule à l'écran : {v0} -> {[c for c in st['veh'] if c['id']==v0['id']]} suivi={st.get('following')} zoom={st['zoom']}")

        # à bord : carte dédiée sur l'accueil
        vid = (await dbg(pg, 'debug_state'))['veh'][0]['id']
        await dbg(pg, 'debug_board', vid)
        await pg.wait_for_timeout(600)
        bt = await pg.locator('.board').inner_text() if await pg.locator('.board').count() else ''
        await pg.get_by_role('button', name='Je ne suis pas à bord').click() if bt else None
        await pg.wait_for_timeout(500)
        ok('Carte « À bord » puis sortie', 'À bord' in bt and await pg.locator('.board').count() == 0, bt[:60].replace('\n', ' '))

        # masquer une ligne sur la carte
        await pg.locator('.search input').fill('T2')
        await pg.wait_for_timeout(400)
        await pg.locator('.results button', has_text='Mairie').first.click()
        await pg.wait_for_timeout(1200)
        await pg.get_by_role('button', name='Masquer sur la carte').click()
        await pg.wait_for_timeout(400)
        cfg = await pg.evaluate("localStorage.getItem('rouen-cfg')||''")
        await pg.get_by_role('button', name='Afficher sur la carte').click()
        await pg.wait_for_timeout(300)
        cfg2 = await pg.evaluate("localStorage.getItem('rouen-cfg')||''")
        ok('Masquer puis réafficher une ligne', '"hide":["' in cfg and '"hide":[]' in cfg2, cfg[:80])
        await pg.wait_for_timeout(1800)
        sc = await dbg(pg, 'debug_schema')
        await pg.get_by_role('button', name='Liste des arrêts').click()
        await pg.wait_for_timeout(400)
        ok('Une ligne s\'ouvre sur le plan schématique, sa liste d\'arrêts à un toucher', sc['on'] and sc['covers'] and sc['sel'] and await pg.locator('.np.on .np-rail li').count() > 3)
        await pg.keyboard.press('Escape')
        await pg.wait_for_timeout(1500)
        sc = await dbg(pg, 'debug_schema')
        await pg.mouse.click(*sc['theatre'])
        await pg.wait_for_timeout(900)
        s2 = await dbg(pg, 'debug_schema')
        ok('Schéma : 34 lignes, véhicules en direct, arrêt touché avec ses passages', sc['lignes'] >= 30 and sc['vehicules'] > 0 and s2['stop'] and await pg.locator('.np-deps').count() == 1, f"{sc['vehicules']} véhicules, {s2['stop']}")
        await pg.keyboard.press('Escape')
        await pg.wait_for_timeout(500)
        await pg.get_by_role('button', name='Carte', exact=True).click()
        await pg.wait_for_timeout(4000)
        s3 = await dbg(pg, 'debug_schema')
        await pg.get_by_role('button', name='Schéma', exact=True).click()
        await pg.wait_for_timeout(4000)
        s4 = await dbg(pg, 'debug_schema')
        ok('Passage du schéma à la carte et retour', not s3['on'] and s4['covers'])
        await pg.get_by_role('button', name='Fermer le plan').click()
        await pg.wait_for_timeout(500)

        # 5-7. recherche, fiche arrêt, favori
        await pg.locator('.search input').fill('theatre')
        await pg.wait_for_timeout(500)
        txt = await pg.locator('.results').inner_text()
        ok('Recherche sans accents (« theatre »)', 'Théâtre des Arts' in txt)
        await pg.locator('.results button:has(.pin)', has_text='Théâtre des Arts').first.tap()
        await pg.wait_for_timeout(2500)
        sheet = await pg.locator('.sb').inner_text()
        ok('Tableau des départs de l\'arrêt', 'Départs' in sheet and ('min' in sheet or 'Prévu' in sheet or 'quai' in sheet), sheet[:80].replace('\n', ' '))
        await pg.locator('.sb .star').first.tap()
        await pg.wait_for_timeout(300)
        favs = await pg.evaluate("localStorage.getItem('rouen-favs')")
        ok('Arrêt ajouté aux favoris', favs and 'Théâtre des Arts' in favs)
        await pg.locator('.sb-back').first.tap()
        await pg.wait_for_timeout(500)

        # 8. itinéraire
        await pg.get_by_role('tab', name='Itinéraire').tap()
        await pg.wait_for_timeout(400)
        await pg.locator('.field input').nth(1).tap()
        await pg.keyboard.type('Boulingrin')
        await pg.wait_for_timeout(700)
        await pg.locator('.sugg button').first.dispatch_event('mousedown')
        await pg.wait_for_timeout(4000)
        pl = await dbg(pg, 'debug_plan')
        now = time.time() * 1000
        ok('Itinéraire calculé vers Boulingrin', pl['res'] >= 1, f"{pl['res']} trajet(s)")
        ok('Aucune arrivée dans le passé', all(a[0] > now - 120000 for a in pl['arr']))
        steps = await pg.locator('.steps li').count()
        ok('Détail du trajet choisi', steps >= 1, f'{steps} étapes')

        # 9. arriver à
        await pg.get_by_role('button', name='Arriver à').tap()
        await pg.wait_for_timeout(300)
        tom = time.localtime(time.time() + 86400)
        dt = f'{tom.tm_year}-{tom.tm_mon:02}-{tom.tm_mday:02}T09:00'
        await pg.locator('.dt').fill(dt)
        await pg.locator('.dt').dispatch_event('change')
        await pg.wait_for_timeout(5000)
        pl = await dbg(pg, 'debug_plan')
        deadline = time.mktime(time.strptime(dt, '%Y-%m-%dT%H:%M')) * 1000
        ok('« Arriver à 9 h » demain : arrivée à l\'heure', pl['res'] >= 1 and all(a[0] <= deadline + 1000 for a in pl['arr']), f"{pl['arr'][:1]}")

        # 10. lieux et trajets chiffrés
        await pg.get_by_role('tab', name='Trajets').tap()
        await pg.wait_for_timeout(1200)
        await pg.get_by_text('Ajouter un lieu').tap()
        await pg.locator('.form input[type=text]').first.fill('Bureau secret')
        await pg.locator('.form .field input').tap()
        await pg.keyboard.type('Saint-Sever')
        await pg.wait_for_timeout(700)
        await pg.locator('.sugg button').first.dispatch_event('mousedown')
        await pg.locator('.form .primary').tap()
        await pg.wait_for_timeout(1500)
        raw = await pg.evaluate("localStorage.getItem('rouen-places')||''")
        ok('Lieux chiffrés sur l\'appareil (AES-GCM, format enc1)', raw.startswith('enc1:') and 'Bureau' not in raw, raw[:24])
        await pg.reload()
        await pg.wait_for_timeout(6000)
        await pg.get_by_role('tab', name='Trajets').tap()
        await pg.wait_for_timeout(1500)
        ok('Lieux relus après rechargement', 'Bureau secret' in await pg.locator('.pg .pane').inner_text())

        # 11-12. réglages et billets
        await pg.get_by_role('tab', name='Réglages').tap()
        await pg.wait_for_timeout(500)
        await pg.locator('.set .seg button', has_text='Sombre').tap()
        await pg.wait_for_timeout(500)
        ok('Thème sombre depuis l\'onglet Réglages', await pg.evaluate("document.documentElement.dataset.theme") == 'dark' and await pg.locator('a[href^="sms:"]').count() == 0)
        await pg.locator('.set .seg button', has_text='Auto').tap()
        await pg.get_by_role('tab', name='Billets').tap()
        await pg.wait_for_timeout(500)
        n_sms = await pg.locator('a[href^="sms:93000"]').count()
        ok('Onglet Billets : tickets par SMS au 93000, sans les réglages', n_sms == 3 and await pg.locator('.set').count() == 0)

        # 12 bis. guidage : aperçu, départ réel avec GPS, retour protégé, fin propre (contexte à part : position précise)
        c2 = await b.new_context(viewport={'width': 390, 'height': 844}, geolocation={'latitude': 49.4431, 'longitude': 1.0993, 'accuracy': 8}, permissions=['geolocation'], service_workers='block')
        await c2.add_init_script("localStorage.setItem('rouen-tour','1');localStorage.setItem('rouen-geo','precise')")
        g = await c2.new_page()
        gerr = []
        g.on('pageerror', lambda e: gerr.append(str(e)[:200]))
        await g.goto(URL)
        await g.wait_for_timeout(8000)
        await dbg(g, 'debug_go', 49.4243, 1.0651, 'Jardin des Plantes')
        await g.wait_for_timeout(5000)
        await g.locator('.jr-see').first.click()
        await g.wait_for_timeout(3000)
        n1 = await dbg(g, 'debug_nav')
        await g.wait_for_timeout(3000)
        n2 = await dbg(g, 'debug_nav')
        ok('Aperçu du trajet : la caméra avance toute seule', n1 and n2 and (n2['seg'], n2['prog']) > (n1['seg'], n1['prog']) and await g.locator('.tabbar').is_hidden())
        await g.go_back()
        await g.wait_for_timeout(1500)
        await g.locator('.jr .primary').first.click()
        await g.wait_for_timeout(2500)
        n3 = await dbg(g, 'debug_nav')
        await g.go_back()
        await g.wait_for_timeout(800)
        kept = await g.locator('.nv').count()
        await g.go_back()
        await g.wait_for_timeout(1500)
        ok('Guidage : consigne et heure d\'arrivée ; un retour prévient, le second quitte', n3 and n3['title'] and n3['eta'] and kept == 1 and await g.locator('.nv').count() == 0 and not gerr, '; '.join(gerr[:2]))
        await c2.close()

        # 12 ter. trop tard ici : l'écran « attraper » s'ouvre et se ferme, l'arrêt reste derrière
        c3 = await b.new_context(viewport={'width': 390, 'height': 844}, geolocation={'latitude': 49.4431, 'longitude': 1.0893, 'accuracy': 8}, permissions=['geolocation'], service_workers='block')
        await c3.add_init_script("localStorage.setItem('rouen-tour','1');localStorage.setItem('rouen-geo','precise')")
        r = await c3.new_page()
        rerr = []
        r.on('pageerror', lambda e: rerr.append(str(e)[:200]))
        await r.goto(URL)
        await r.wait_for_timeout(8000)
        got = None
        for name in ['Hôtel de Ville', 'Pasteur', 'Boulingrin', 'Saint-Marc', 'Gare-Rue Verte', 'Joffre-Mutualité', 'Martainville']:
            await r.evaluate("n=>import('./pkg/rouen.js').then(m=>m.debug_stop(n))", name)
            await r.wait_for_timeout(1500)
            if await r.locator('.sb-rows li.late').count():
                await r.locator('.sb-rows li.late button').first.click()
                await r.wait_for_timeout(1500)
                got = await dbg(r, 'debug_rattrape')
                other = [x for x in got['arrets'] if x[0] != got['regarde']]
                if other:
                    await r.locator('.rat li button', has_text=other[-1][0]).first.click()
                    await r.wait_for_timeout(1500)
                    g2 = await dbg(r, 'debug_rattrape')
                    ok('Attraper : toucher un autre arrêt le montre et le choisit', g2['regarde'] == other[-1][0] and await r.locator('.rat li.on').inner_text() != '', g2['regarde'])
                break
        await r.go_back()
        await r.wait_for_timeout(700)
        ok('Trop tard ici : les arrêts où attraper le bus, puis retour au tableau', got and await r.locator('.rat').count() == 0 and await r.locator('.sb').count() == 1 and not rerr, str(got)[:120] + '; '.join(rerr[:2]))
        await c3.close()

        # 13. raccourci de l'icône
        await pg.goto(URL.split('?')[0] + '?go=route')
        await pg.wait_for_timeout(6000)
        ok('Raccourci ?go=route ouvre l\'itinéraire', await pg.locator('.tabbar button.on').inner_text() == 'Itinéraire' and '?go' not in pg.url)

        # 14. fluidité pendant un déplacement de la carte
        # la machine de test dessine sans carte graphique : on mesure le calcul de chaque image côté appli
        await dbg(pg, 'debug_view', 49.4428, 1.0905, 15.5, 30, 45)
        await pg.wait_for_timeout(4000)
        ft = (await dbg(pg, 'debug_state'))['ft']
        ok('Fluidité : calcul d\'une image sous 8 ms (carte inclinée, 15,5)', ft < 8, f'{ft:.2f} ms')

        # 15. hors connexion
        if URL.startswith('https') or '//localhost' in URL:
            await pg.wait_for_timeout(2000)
            ctl = await pg.evaluate("navigator.serviceWorker.ready.then(()=>!!navigator.serviceWorker.controller)")
            if not ctl:
                await pg.reload()
                await pg.wait_for_timeout(5000)
            await ctx.set_offline(True)
            await pg.reload()
            await pg.wait_for_timeout(6000)
            st = await dbg(pg, 'debug_state')
            ok('Démarre hors connexion (interface et réseau en cache)', st is not None and await pg.locator('.sheet').count() == 1 and 'Hors ligne' in await pg.locator('.live').inner_text())
            await ctx.set_offline(False)

        # 16. pas de débordement horizontal, mobile et ordinateur
        ov = await pg.evaluate("document.documentElement.scrollWidth<=innerWidth")
        await pg.set_viewport_size({'width': 1280, 'height': 800})
        await pg.wait_for_timeout(800)
        ov2 = await pg.evaluate("document.documentElement.scrollWidth<=innerWidth")
        ok('Aucun débordement horizontal (390 px et 1280 px)', ov and ov2)

        errs = [x for x in errs if 'ERR_INTERNET_DISCONNECTED' not in x and not x.startswith('Failed to load resource')]
        ok('Aucune erreur dans la console', not errs, '; '.join(errs[:3]))
        await b.close()
    n = sum(1 for r in RES if r[1])
    print(f'\n{n}/{len(RES)} tests réussis')
    sys.exit(0 if n == len(RES) else 1)


asyncio.run(main())
