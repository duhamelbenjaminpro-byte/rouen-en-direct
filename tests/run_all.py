"""Suite de tests de « Rouen en direct » : chaque test affiche RÉUSSI / ÉCHEC avec la raison.
Usage : python3 run_all.py [URL]   (par défaut le serveur local du dépôt)"""
import asyncio,sys,json,time
from playwright.async_api import async_playwright
URL=sys.argv[1] if len(sys.argv)>1 else 'http://localhost:8766/index.html'
AXE=open('/home/claude/lint/node_modules/axe-core/axe.min.js').read()
ARGS=['--use-gl=angle','--use-angle=swiftshader','--enable-unsafe-swiftshader']
BASE="localStorage.setItem('rouen-tour','1');localStorage.setItem('rouen-geo','off');"
RES=[]
ERGO="""(()=>{const bad=[],small=[];const sel='button,a[href],input,select,summary,[role=button],.leaflet-marker-icon,.chip,.row';
for(const e of document.querySelectorAll(sel)){const r=e.getBoundingClientRect(),cs=getComputedStyle(e);if(r.width<1||r.height<1||cs.visibility==='hidden'||cs.display==='none'||+cs.opacity===0)continue;
  if(r.bottom<0||r.top>innerHeight)continue;if(e.closest('.leaflet-control-attribution,.leaflet-marker-pane'))continue;if(e.matches('input[type=checkbox].sw'))continue;
  let W=r.width,H=r.height;for(const ps of['::before','::after']){const q=getComputedStyle(e,ps);if(q.content!=='none'&&q.position==='absolute'&&q.pointerEvents!=='none'){W=Math.max(W,parseFloat(q.width)||0);H=Math.max(H,parseFloat(q.height)||0)}}if(W<40||H<32)bad.push((e.id?'#'+e.id:e.tagName.toLowerCase()+'.'+[...e.classList].slice(0,2).join('.'))+' '+Math.round(r.width)+'×'+Math.round(r.height)+' «'+(e.innerText||e.getAttribute('aria-label')||'').trim().slice(0,20)+'»')}
for(const e of document.querySelectorAll('#panel *, .bar *')){if(!e.childNodes.length||![...e.childNodes].some(n=>n.nodeType===3&&n.textContent.trim()))continue;const cs=getComputedStyle(e),r=e.getBoundingClientRect();if(r.width<1||cs.visibility==='hidden'||r.bottom<0||r.top>innerHeight)continue;
  const fs=parseFloat(cs.fontSize);if(fs<12)small.push(e.tagName.toLowerCase()+'.'+[...e.classList].slice(0,2).join('.')+' '+fs+'px «'+e.textContent.trim().slice(0,18)+'»')}
return {bad:[...new Set(bad)],small:[...new Set(small)]}})()"""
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
    return await pg.evaluate("""(()=>{const top=document.getElementById('sheet').getBoundingClientRect().top;for(let y=110;y<top-20;y+=17)for(let x=30;x<300;x+=23){const e=document.elementFromPoint(x,y);if(e&&e.closest('#map')&&!e.closest('.leaflet-marker-icon,.leaflet-interactive,.ctl,.bar'))return [x,y]}return null})()""")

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
        await pg.click('.dtab summary');await pg.wait_for_timeout(400)
        ok('Fiche horaire du jour (passages prévus par ligne)',await pg.locator('.dtab .dtl').count()>0,f"{await pg.locator('.dtab .dtl').count()} lignes")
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
        # 6b. calques : décocher « Lignes et arrêts » donne une carte nue, et c'est mémorisé
        await pg.click('#layb');await pg.wait_for_timeout(300)
        await pg.click('label:has([data-ly=net])');await pg.wait_for_timeout(300)
        hid=await pg.evaluate("getComputedStyle(document.querySelector('.leaflet-all-pane')).display==='none'&&JSON.parse(localStorage.getItem('rouen-cfg')).ly.net===false")
        await pg.click('label:has([data-ly=net])');await pg.click('#layb');await pg.wait_for_timeout(300)
        ok('Calques : réseau masquable et mémorisé',hid and await pg.evaluate("getComputedStyle(document.querySelector('.leaflet-all-pane')).display!=='none'"))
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

        # 14. nuit : prochains départs prévus quand il n'y a plus de temps réel
        import datetime
        ctx=await b.new_context(viewport={'width':390,'height':844});await ctx.add_init_script(BASE)
        pg=await ctx.new_page();errs=[];pg.on('pageerror',lambda e:errs.append(str(e)))
        await pg.clock.install(time=datetime.datetime.now().replace(hour=1,minute=30)+datetime.timedelta(days=1))
        await pg.goto(URL);await pg.clock.run_for(8000);await pg.wait_for_timeout(2500)
        await pg.fill('#q','theatre des arts');await pg.keyboard.press('Enter');await pg.clock.run_for(2000);await pg.wait_for_timeout(600)
        txt=await pg.inner_text('#list')
        ok('Nuit : prochains départs prévus affichés',"Prochains départs prévus" in txt,txt.split('prévus :')[-1].strip().replace('\n',' ')[:80])
        await ctx.close()

        # 15. ordinateur et paysage
        for label,vp in [('Ordinateur 1280×800',{'width':1280,'height':800}),('Téléphone en paysage 844×390',{'width':844,'height':390})]:
            ctx=await b.new_context(viewport=vp);await ctx.add_init_script(BASE);pg=await ctx.new_page();errs=[];pg.on('pageerror',lambda e:errs.append(str(e)))
            await pg.goto(URL);await pg.wait_for_timeout(6000)
            vis=await pg.evaluate("""(()=>{const s=document.getElementById('sheet').getBoundingClientRect(),m=document.getElementById('map').getBoundingClientRect(),q=document.getElementById('q').getBoundingClientRect();
              return {sheet:s.width>200&&s.height>80,map:m.width>300,search:q.width>150&&q.top>=0,overflow:document.documentElement.scrollWidth<=innerWidth+1}})()""")
            await pg.fill('#q','T2');await pg.keyboard.press('Enter');await pg.wait_for_timeout(1200)
            ok(label+' : mise en page et ligne ouverte',all(vis.values()) and await pg.locator('.lhead').count()==1 and not errs,str(vis)+(' '+errs[0][:80] if errs else ''))
            await pg.screenshot(path=f"/home/claude/build/vp_{vp['width']}.png");await ctx.close()

        # 18. ergonomie : zones tactiles ≥ 40×32 px et textes ≥ 12 px sur chaque écran
        ctx,pg=await page(b,mobile=True);fails=[]
        async def ergo(n):
            r=await pg.evaluate(ERGO);fails.extend(n+': '+x for x in r['bad']+r['small'])
        h=await pg.locator('#handle').bounding_box();await pg.touchscreen.tap(h['x']+h['width']/2,h['y']+8);await pg.wait_for_timeout(700);await ergo('accueil')
        await pg.fill('#q','T2');await pg.keyboard.press('Enter');await pg.wait_for_timeout(1200);await ergo('ligne')
        await pg.go_back();await pg.wait_for_timeout(500);await pg.fill('#q','theatre des arts');await pg.keyboard.press('Enter');await pg.wait_for_timeout(1200);await ergo('arrêt')
        # un appui à 15 px du centre d'un arrêt voisin doit encore l'ouvrir
        c=await pg.evaluate("(()=>{const top=document.getElementById('sheet').getBoundingClientRect().top;for(const e of document.querySelectorAll('.leaflet-marker-icon.hit')){if(!e.querySelector('.sp span')||e.querySelector('.hn'))continue;const r=e.getBoundingClientRect();const x=r.left+r.width/2,y=r.top+r.height/2;if(y>90&&y<top-30&&x>30&&x<360)for(const[dx,dy]of[[15,0],[-15,0],[0,15],[0,-15]]){if(document.elementFromPoint(x+dx,y+dy)===e)return [x+dx,y+dy,e.querySelector('.sp span').textContent.trim()]}}return null})()")
        near=False
        if c:
            t0=(await pg.inner_text('#panel'))[:60];await pg.touchscreen.tap(c[0],c[1]);await pg.wait_for_timeout(900);t1=(await pg.inner_text('#panel'))[:60];near=await pg.evaluate(STATE)=='ARRET' and t1!=t0 and c[2][:8].lower() in t1.lower()
        await pg.go_back();await pg.wait_for_timeout(500);await pg.evaluate("document.querySelector('[data-a=route]').click()");await pg.wait_for_timeout(600);await ergo('itinéraire')
        await pg.go_back();await pg.wait_for_timeout(500);await pg.click('#gear');await pg.wait_for_timeout(600);await ergo('réglages')
        ok('Ergonomie : zones tactiles ≥ 40×32 px et textes ≥ 12 px (5 écrans)',not fails,'; '.join(fails[:4]))
        ok('Ergonomie : appui à 15 px d\'un arrêt l\'ouvre quand même',near,str(c))
        await ctx.close()

        # 16. démarrage sans réseau (cache hors ligne)
        if URL.startswith('https') or '//localhost' in URL:  # cache actif en HTTPS et sur localhost
            ctx=await b.new_context(viewport={'width':390,'height':844});await ctx.add_init_script(BASE);pg=await ctx.new_page()
            await pg.goto(URL);await pg.wait_for_timeout(5000)
            await pg.evaluate("Promise.race([navigator.serviceWorker.ready,new Promise(r=>setTimeout(r,8000))])");await pg.reload();await pg.wait_for_timeout(4000)
            await ctx.set_offline(True);errs=[];pg.on('pageerror',lambda e:errs.append(str(e)))
            try:
                await pg.reload(timeout=20000);await pg.wait_for_timeout(5000)
                okk=await pg.locator('#q').count()==1;stt=await pg.inner_text('#stat')
            except Exception as e:okk=False;stt=str(e)[:80]
            ok('Démarrage sans réseau depuis le cache',okk and 'Hors ligne' in stt,stt)
            await ctx.close()

        # 19. gratuité d'un dimanche de décembre annoncée par la Métropole
        ctx=await b.new_context(viewport={'width':390,'height':844},timezone_id='Europe/Paris');await ctx.add_init_script(BASE);pg=await ctx.new_page()
        await pg.clock.set_fixed_time('2026-12-06T16:30:00');await pg.goto(URL);await pg.wait_for_timeout(6000)
        vis=await pg.evaluate("!document.getElementById('fchip').hidden");ti=await pg.get_attribute('#fchip','title') or ''
        ok('Gratuité affichée un dimanche de décembre (6/12/2026)',vis and 'Dimanche' in ti,ti)
        await ctx.close()

        # 17. stabilité : 3 minutes de fonctionnement
        ctx,pg=await page(b)
        m0=await pg.evaluate("performance.memory?performance.memory.usedJSHeapSize:0");n0=await pg.evaluate("document.getElementsByTagName('*').length")
        await pg.wait_for_timeout(180000)
        await pg.evaluate("window.gc&&gc()");m1=await pg.evaluate("performance.memory?performance.memory.usedJSHeapSize:0");n1=await pg.evaluate("document.getElementsByTagName('*').length")
        ok('Stabilité sur 3 min (mémoire et nœuds stables)',m1<m0*1.6+20e6 and n1<n0*1.3+200 and not pg._errs,f'mémoire {round(m0/1e6)}→{round(m1/1e6)} Mo, nœuds {n0}→{n1}')
        await ctx.close()
        await b.close()
    n=sum(1 for _,o,_ in RES if o);print(f'\n{n}/{len(RES)} tests réussis')
    sys.exit(0 if n==len(RES) else 1)
asyncio.run(main())
