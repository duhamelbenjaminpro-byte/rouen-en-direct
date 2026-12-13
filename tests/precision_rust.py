"""Précision des positions sur données réelles : toutes les 60 s, écart médian et 90e centile (m) entre la position
estimée au moment d'un relevé GPS et ce relevé, pour le modèle retenu et les variantes (figé = ancienne méthode).
Usage : python3 tests/precision_rust.py [durée en s]"""
import asyncio,json,sys,math
from playwright.async_api import async_playwright
DUR=int(sys.argv[1]) if len(sys.argv)>1 else 240
async def main():
    async with async_playwright() as p:
        b=await p.chromium.launch(args=['--use-gl=angle','--use-angle=swiftshader','--enable-unsafe-swiftshader'])
        ctx=await b.new_context(viewport={'width':390,'height':844},locale='fr-FR')
        await ctx.add_init_script("localStorage.setItem('rouen-tour','1')")
        pg=await ctx.new_page();await pg.goto('http://localhost:8766/index.html');await pg.wait_for_timeout(8000)
        await pg.evaluate("import('./pkg/rouen.js').then(m=>m.debug_view(49.4428,1.0905,14.5,0,0))")
        m="import('./pkg/rouen.js').then(m=>JSON.parse(m.debug_state()))"
        prev={};moving=set();back=0;steps=0
        t=0
        while t<DUR:
            st=await pg.evaluate(m)
            for v in st['veh']:
                if v['id'] in prev:
                    d=math.dist(prev[v['id']],(v['lat']*111320,v['lon']*72500))
                    if d>0.3: moving.add(v['id'])
                prev[v['id']]=(v['lat']*111320,v['lon']*72500)
            await pg.wait_for_timeout(2000);t+=2
            if t%60==0: print(t,'s', await pg.evaluate("import('./pkg/rouen.js').then(m=>m.debug_accuracy())"),'véhicules qui bougent',len(moving),'/',len(st['veh']),flush=True)
        await b.close()
asyncio.run(main())
