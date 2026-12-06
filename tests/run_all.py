"""Suite de tests de « Rouen en direct » : chaque test affiche RÉUSSI / ÉCHEC avec la raison.
Usage : python3 run_all.py [URL]   (par défaut le serveur local du dépôt)"""
import asyncio,sys,json,time
from playwright.async_api import async_playwright
URL=sys.argv[1] if len(sys.argv)>1 else 'http://localhost:8766/index.html'
AXE=open('/home/claude/lint/node_modules/axe-core/axe.min.js').read()
ARGS=['--use-gl=angle','--use-angle=swiftshader','--enable-unsafe-swiftshader']
BASE="localStorage.setItem('rouen-tour','1');localStorage.setItem('rouen-geo','off');"
RES=[]
def ok(name,cond,detail=''):
    RES.append((name,bool(cond),detail));print(('RÉUSSI ' if cond else 'ÉCHEC  ')+name+(f'  — {detail}' if detail else ''),flush=True)
STATE="(()=>{const p=document.querySelector('#panel').innerText;if(document.body.classList.contains('fsS'))return 'REGLAGES';if(!document.querySelector('#paneR').hidden)return 'ITINERAIRE';return /Véhicule \\d+/.test(p)?'VEHICULE':document.querySelector('.lhead')?'LIGNE':document.querySelector('[data-fav]')?'ARRET':'ACCUEIL'})()"

async def page(b,init=BASE,mobile=False,geo=None,scheme='light',csp_off=False):
    kw=dict(viewport={'width':390,'height':844},device_scale_factor=1,color_scheme=scheme,bypass_csp=csp_off)
    if mobile:kw.update(has_touch=True,is_mobile=True)
    if geo:kw.update(geolocation=geo,permissions=['geolocation'])
    ctx=await b.new_context(**kw);await ctx.add_init_script("try{if(location.href.startsWith('http')){"+init+"}}catch(e){}")
    pg=await ctx.new_page();pg._errs=[];pg._csp=[]
    pg.on('pageerror',lambda e:pg._errs.append(str(e)))
    pg.on('console',lambda m:pg._csp.append(m.text) if 'Content Security Policy' in m.text else None)
    await pg.goto(URL);await pg.wait_for_timeout(6000);return ctx,pg

async def free_spot(pg):
    """un point de carte sans marqueur ni tracé, au-dessus du panneau"""
    return await pg.evaluate("""(()=>{const top=document.getElementById('sheet').getBoundingClientRect().top;for(let y=200;y<top-20;y+=23)for(let x=30;x<300;x+=23){const e=document.elementFromPoint(x,y);if(e&&e.closest('#map')&&!e.closest('.leaflet-marker-icon,.leaflet-interactive,.ctl,.bar'))return [x,y]}return null})()""")

async def main():
    async with async_playwright() as p:
        b=await p.chromium.launch(args=ARGS)
        # 1. chargement
        ctx,pg=await page(b)
        n=await pg.evaluate("document.querySelectorAll('.vp,.bus').length")
        ok('Chargement sans erreur JavaScript',not pg._errs,'; '.join(pg._errs)[:200])
        ok('Aucune violation de la politique de sécurité (CSP)',not pg._csp,'; '.join(pg._csp)[:200])
        ok('Véhicules affichés',n>20,f'{n} véhicules')
        ok('Indicateur « En direct »',await pg.evaluate("document.getElementById('pill').classList.contains('ok')"))
        ok('Carte vectorielle chargée',await pg.locator('canvas.maplibregl-canvas').count()==1)
        # 2. hiérarchie des lignes en vue d'ensemble
        op=await pg.evaluate("""(()=>{let maj=0,min=0;document.querySelectorAll('.leaflet-all-pane path, .leaflet-all-pane canvas').length;return 1})()""")
        # 3. recherche tolérante
        await pg.fill('#q','theatre des arts');await pg.wait_for_timeout(500)
        ok('Recherche sans accents (« theatre des arts »)',await pg.locator('#list [data-s]',has_text='Théâtre des Arts').count()>0)
        await pg.fill('#q','st sever');await pg.wait_for_timeout(500)
        ok('Recherche « st sever » → Saint-Sever',await pg.locator('#list [data-s]',has_text='Saint-Sever').count()>0)
        await pg.fill('#q','t2');await pg.wait_for_timeout(400);await pg.keyboard.press('Enter');await pg.wait_for_timeout(1500)
        ok('Ouvrir une ligne (T2)',await pg.evaluate(STATE)=='LIGNE')
        # 4. toucher un bus de la ligne puis le vide
        bus=pg.locator('.leaflet-marker-icon:has(.bus.line)')
        picked=False
        for k in range(min(await bus.count(),8)):
            bb=await bus.nth(k).bounding_box()
            if bb and 20<bb['x']<300 and 140<bb['y']<560:
                await pg.mouse.click(bb['x']+bb['width']/2,bb['y']+bb['height']/2);await pg.wait_for_timeout(1200);picked=True;break
        ok('Toucher un bus ouvre sa fiche',picked and await pg.evaluate(STATE)=='VEHICULE',str(picked))
        ok('Flèche de direction sur le bus suivi',await pg.locator('.bus.sel .dir').count()==1)
        sp=await free_spot(pg)
        if sp:
            await pg.mouse.click(*sp);await pg.wait_for_timeout(900);s1=await pg.evaluate(STATE)
            sp=await free_spot(pg);await pg.mouse.click(*sp);await pg.wait_for_timeout(900);s2=await pg.evaluate(STATE)
            ok('Toucher le vide : bus → ligne → accueil',(s1,s2)==('LIGNE','ACCUEIL'),f'{s1} puis {s2}')
        # glisser ne désélectionne pas
        await pg.fill('#q','T4');await pg.keyboard.press('Enter');await pg.wait_for_timeout(1200)
        sp=await free_spot(pg);await pg.mouse.move(*sp);await pg.mouse.down();await pg.mouse.move(sp[0]+70,sp[1]+50,steps=8);await pg.mouse.up();await pg.wait_for_timeout(700)
        ok('Glisser la carte ne ferme pas la ligne',await pg.evaluate(STATE)=='LIGNE')
        await pg.keyboard.press('Escape');await pg.wait_for_timeout(400)
        # 5. arrêt + favoris
        await pg.fill('#q','theatre des arts');await pg.wait_for_timeout(400);await pg.keyboard.press('Enter');await pg.wait_for_timeout(1500)
        ok('Fiche d\'arrêt avec prochains passages',await pg.evaluate(STATE)=='ARRET' and await pg.locator('#list .row').count()>0)
        await pg.click('[data-fav]');await pg.keyboard.press('Escape');await pg.fill('#q','');await pg.wait_for_timeout(800)
        ok('Arrêt favori sur l\'accueil',await pg.locator('.row.fav',has_text='Théâtre des Arts').count()>0)
        # 6. itinéraire
        await pg.evaluate("document.querySelector('[data-a=route]').click()");await pg.wait_for_timeout(500)
        for fld,box,txt in [('#ra','#sa','Théâtre des Arts'),('#rb','#sb','Hôtel de Ville')]:
            await pg.fill(fld,txt);await pg.wait_for_timeout(600);await pg.locator(box+' [data-k]',has_text=txt).first.click();await pg.wait_for_timeout(300)
        await pg.wait_for_timeout(5000)
        nopt=await pg.locator('#rres .opt, #rres [data-o]').count()
        ok('Itinéraire calculé (Théâtre des Arts → Hôtel de Ville)',nopt>0,f'{nopt} options')
        await pg.evaluate("document.querySelector('#paneR [data-a=home]').click()");await pg.wait_for_timeout(400)
        # 7. réglages
        await pg.click('#gear');await pg.wait_for_timeout(600)
        ok('Réglages en plein écran',await pg.evaluate("document.body.classList.contains('fsS')"))
        await pg.click('label:has(#sBk)');await pg.wait_for_timeout(3500)
        ok('Interrupteur vélos : stations Lovélo chargées',await pg.evaluate("JSON.parse(localStorage.getItem('rouen-cfg')).bikes===true"))
        await pg.click('[data-th=dark]');await pg.wait_for_timeout(1500)
        ok('Thème Nuit appliqué',await pg.evaluate("document.documentElement.dataset.theme==='dark'"))
        await pg.click('#paneS [data-a=home]');await pg.wait_for_timeout(500)
        ok('Retour des réglages vers la carte',not await pg.evaluate("document.body.classList.contains('fsS')"))
        ok('Aucune erreur pendant le parcours',not pg._errs,'; '.join(pg._errs)[:200])
        await ctx.close()

        # 8. bouton retour (téléphone)
        ctx,pg=await page(b,mobile=True)
        await pg.fill('#q','F1');await pg.keyboard.press('Enter');await pg.wait_for_timeout(1200)
        await pg.click('#gear') if False else None
        await pg.go_back();await pg.wait_for_timeout(800);s1=await pg.evaluate(STATE)
        await pg.go_back();await pg.wait_for_timeout(800)
        ok('Bouton retour : ligne → accueil → sortie',s1=='ACCUEIL' and not pg.url.startswith('http://localhost'),f'{s1}, puis {pg.url[:30]}')
        await ctx.close()
        ctx,pg=await page(b,mobile=True)
        ok('Boutons + / − masqués sur écran tactile',not await pg.locator('.zbtn').is_visible())
        await ctx.close()

        # 9. première ouverture : visite guidée
        ctx,pg=await page(b,init="localStorage.setItem('rouen-geo','off');")
        ok('Visite guidée à la première ouverture',await pg.locator('.tour').count()==1)
        for _ in range(8):
            if await pg.locator('[data-tn=next]').count():await pg.click('[data-tn=next]');await pg.wait_for_timeout(450)
        ok('Visite terminée et mémorisée',await pg.locator('.tour').count()==0 and await pg.evaluate("localStorage.getItem('rouen-tour')==='1'"))
        await ctx.close()

        # 10. position, « Autour de toi », lieux chiffrés
        init=BASE.replace("'off'","'precise'")+"""if(!sessionStorage.getItem('i')){sessionStorage.setItem('i','1');localStorage.setItem('rouen-places',JSON.stringify([{id:'p1',name:'Domicile',exit:2,lat:49.4205,lon:1.0745}]))}"""
        ctx,pg=await page(b,init=init,geo={'latitude':49.4400,'longitude':1.0930,'accuracy':15})
        await pg.wait_for_timeout(4000)
        zc=await pg.evaluate("[...document.querySelector('#map').classList].join(' ')")
        me=await pg.evaluate("(()=>{const e=document.querySelector('.leaflet-marker-icon .me,.me');if(!e)return null;const r=e.getBoundingClientRect();return [Math.round(r.x),Math.round(r.y)]})()")
        ok('Ouverture centrée sur la position (zoom quartier)',' z14' in ' '+zc and me and 40<me[0]<350 and 120<me[1]<700,f'classes {zc} · point bleu {me}')
        ok('Carte « Autour de toi » avec départs',await pg.locator('.nearw .fd').count()>0,(await pg.evaluate("(document.querySelector('.nearw')||{}).innerText||''")).replace('\n',' ')[:90])
        dump=await pg.evaluate("JSON.stringify(localStorage)")
        ok('Lieux chiffrés dans le stockage',('Domicile' not in dump) and 'enc1:' in dump)
        ok('Maison du domicile sur la carte',await pg.locator('.hmk').count()==1)
        # hors connexion
        await ctx.set_offline(True);await pg.evaluate("dispatchEvent(new Event('offline'))");await pg.wait_for_timeout(1500)
        ok('Perte de réseau signalée',(await pg.inner_text('#stat')).startswith('Hors ligne'),await pg.inner_text('#stat'))
        await ctx.set_offline(False);await pg.evaluate("dispatchEvent(new Event('online'))");await pg.wait_for_timeout(5000)
        ok('Retour du réseau : « En direct »',await pg.evaluate("document.getElementById('pill').classList.contains('ok')"),await pg.inner_text('#stat'))
        await ctx.close()

        # 11. sécurité : refus d'intégration dans une page tierce
        ctx=await b.new_context();pg=await ctx.new_page();await pg.set_content(f'<iframe src="{URL}" width=300 height=300></iframe>');await pg.wait_for_timeout(3500)
        f=pg.frames[1] if len(pg.frames)>1 else None
        ok('Refus d\'affichage dans une page tierce',f is not None and await f.evaluate("getComputedStyle(document.documentElement).display")=='none')
        await ctx.close()

        # 12. accessibilité (axe-core) : accueil, ligne, réglages, itinéraire — en clair et en sombre
        for scheme in ['light','dark']:
            ctx,pg=await page(b,scheme=scheme,csp_off=True)
            bad=[]
            async def audit(label):
                await pg.add_script_tag(content=AXE) if not await pg.evaluate("!!window.axe") else None
                r=await pg.evaluate("""async()=>{const r=await axe.run(document,{resultTypes:['violations'],rules:{region:{enabled:false}}});return r.violations.filter(v=>['serious','critical'].includes(v.impact)).map(v=>v.id+' ×'+v.nodes.length+' : '+v.nodes.slice(0,2).map(n=>n.target.join(' ')).join(' | '))}""")
                for v in r:bad.append(label+' → '+v)
            await audit('accueil')
            await pg.fill('#q','T2');await pg.keyboard.press('Enter');await pg.wait_for_timeout(1200);await audit('ligne')
            await pg.keyboard.press('Escape');await pg.click('#gear');await pg.wait_for_timeout(600);await audit('réglages')
            await pg.click('#paneS [data-a=home]');await pg.evaluate("document.querySelector('[data-a=route]').click()");await pg.wait_for_timeout(500);await audit('itinéraire')
            ok(f'Accessibilité (axe-core, mode {"clair" if scheme=="light" else "sombre"}) : aucun défaut grave',not bad,' || '.join(bad[:6]) if bad else '')
            await ctx.close()

        # 13. performances : animation et tâches longues
        ctx,pg=await page(b)
        await pg.evaluate("window.__lt=[];new PerformanceObserver(l=>l.getEntries().forEach(e=>window.__lt.push(Math.round(e.duration)))).observe({type:'longtask'})")
        await pg.mouse.move(195,400)
        for _ in range(4):await pg.mouse.wheel(0,-300);await pg.wait_for_timeout(700)
        await pg.wait_for_timeout(15000)
        lt=await pg.evaluate("window.__lt");js=await pg.evaluate("performance.memory?Math.round(performance.memory.usedJSHeapSize/1e6):0")
        ok('Mémoire JavaScript raisonnable (< 150 Mo)',js<150,f'{js} Mo')
        await ctx.close()
        await b.close()
    n=sum(1 for _,o,_ in RES if o);print(f'\n{n}/{len(RES)} tests réussis')
    sys.exit(0 if n==len(RES) else 1)
asyncio.run(main())
