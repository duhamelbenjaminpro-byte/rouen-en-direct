"""Audit sur les données réelles du moment : ouvre chaque fiche (lignes, véhicules, un arrêt sur 4), cherche les textes anormaux,
puis lance l'audit interne (lignes perturbées, positions, horaires, 150 itinéraires maintenant, demain 8 h et dans 2 jours 17 h 30).
Usage : python3 tests/audit_rust.py [URL]"""
import asyncio,json,re,sys,time
from playwright.async_api import async_playwright
BAD=re.compile(r'NaN|undefined|Infinity|null|-\d+ min|\b0?-\d+:\d\d|\{|\}|Some\(|None')
async def main():
    async with async_playwright() as p:
        b=await p.chromium.launch(args=['--use-gl=angle','--use-angle=swiftshader','--enable-unsafe-swiftshader'])
        ctx=await b.new_context(viewport={'width':390,'height':844},locale='fr-FR',geolocation={'latitude':49.4431,'longitude':1.0993},permissions=['geolocation'])
        await ctx.add_init_script("localStorage.setItem('rouen-tour','1');localStorage.setItem('rouen-geo','precise')")
        pg=await ctx.new_page();errs=[]
        pg.on('console',lambda m:errs.append(m.text[:200]) if m.type=='error' and 'GPU' not in m.text and 'Failed to load' not in m.text and 'open-meteo' not in m.text else None);pg.on('pageerror',lambda e:errs.append('ERR '+str(e)[:300]))
        await pg.goto(sys.argv[1] if len(sys.argv)>1 else 'http://localhost:8766/index.html');await pg.wait_for_timeout(15000)
        K=json.loads(await pg.evaluate("import('./pkg/rouen.js').then(m=>m.debug_keys())"))
        print('lignes',len(K['lines']),'arrêts',len(K['stops']),'véhicules',len(K['veh']))
        issues=[];perturb=0;slow=[]
        async def check(kind,id):
            nonlocal perturb
            t=time.time()
            await pg.evaluate(f"import('./pkg/rouen.js').then(m=>m.debug_open('{kind}',{json.dumps(str(id))}))")
            await pg.wait_for_timeout(120)
            txt=await pg.locator('.sheet').inner_text()
            dt=time.time()-t
            if dt>1.2: slow.append((kind,id,round(dt,2)))
            if 'Ligne perturbée' in txt: perturb+=1
            m=BAD.search(txt)
            if m: issues.append((kind,id,m.group(0),txt[max(0,m.start()-60):m.end()+40].replace('\n',' | ')))
            if kind=='veh' and 'Prochain arrêt' not in txt and 'Vers' not in txt: issues.append((kind,id,'fiche vide',txt[:120].replace('\n',' | ')))
            return txt
        for k in K['lines']: await check('line',k)
        for v in K['veh']: await check('veh',v)
        for s in K['stops'][::4]: await check('stop',s)
        await check('home','')
        print('fiches avec « Ligne perturbée »',perturb)
        print('anomalies',len(issues))
        for x in issues[:25]: print(' ',x)
        print('lentes',slow[:10]);print('console',errs[:8])
        bad=bool(issues and any(x[2]!='fiche vide' for x in issues)) or bool(errs)
        for at in ['0','new Date(Date.now()+86400000).setHours(8,0,0,0)','new Date(Date.now()+2*86400000).setHours(17,30,0,0)']:
            r=json.loads(await pg.evaluate("import('./pkg/rouen.js').then(m=>m.debug_audit(150,"+at+"))"))
            it=r['stats']['itineraires']
            print('itinéraires',at[:45],'calculés',it['calcules'],'sans résultat',it['sans_resultat'],'ms',it['ms_total'])
            pb=[x for x in r['problemes'] if 'sans résultat' not in x]
            for x in pb: print('  PROBLÈME',x)
            bad=bad or bool(pb)
        print('lignes perturbées',[x['ligne'] for x in r['stats']['lignes_perturbees']])
        print('ÉCHEC' if bad else 'OK : aucune anomalie')
        await b.close()
        sys.exit(1 if bad else 0)
asyncio.run(main())
