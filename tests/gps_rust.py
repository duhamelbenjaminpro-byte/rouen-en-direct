"""Position en mouvement : simule un trajet à 29 km/h sur le pont Flaubert (un relevé GPS par seconde) et vérifie
que le point glisse sans sauter, que la carte le suit après « Me localiser » et qu'un geste arrête le suivi."""
import asyncio,json,math
from playwright.async_api import async_playwright
# trajet sur le pont Flaubert, vers le nord, 8 m/s (29 km/h), un relevé par seconde
lat0,lon0=49.4300,1.0703
async def main():
    async with async_playwright() as p:
        b=await p.chromium.launch(args=['--use-gl=angle','--use-angle=swiftshader','--enable-unsafe-swiftshader'])
        ctx=await b.new_context(viewport={'width':390,'height':844},is_mobile=True,has_touch=True,locale='fr-FR',geolocation={'latitude':lat0,'longitude':lon0,'accuracy':8},permissions=['geolocation'])
        await ctx.add_init_script("localStorage.setItem('rouen-tour','1')")
        pg=await ctx.new_page();await pg.goto('http://localhost:8766/index.html');await pg.wait_for_timeout(8000)
        await pg.get_by_label('Me localiser').click();await pg.wait_for_timeout(1500)
        m="import('./pkg/rouen.js').then(m=>JSON.parse(m.debug_state()))"
        samples=[]
        t0=asyncio.get_event_loop().time()
        for k in range(1,13):
            await ctx.set_geolocation({'latitude':lat0+8*k/111320,'longitude':lon0,'accuracy':8})
            for _ in range(8):
                st=await pg.evaluate(m)
                samples.append((asyncio.get_event_loop().time()-t0, st['me_px'], st['following']))
                await pg.wait_for_timeout(110)
        # sauts à l'écran entre deux échantillons ; en suivi la position doit rester près du centre
        ys=[s[1][1] for s in samples if s[1]]
        xs=[s[1][0] for s in samples if s[1]]
        print('suivi actif',all(s[2] for s in samples))
        print('écart au centre (px) max',round(max(abs(y-ys[0]) for y in ys),1))
        # sans suivi : on mesure les sauts
        await pg.mouse.move(195,300);await pg.mouse.down();await pg.mouse.move(195,380,steps=5);await pg.mouse.up()
        await pg.wait_for_timeout(300)
        st=await pg.evaluate(m);print('suivi après geste',st['following'])
        prev=None;jumps=[]
        for k in range(13,25):
            await ctx.set_geolocation({'latitude':lat0+8*k/111320,'longitude':lon0,'accuracy':8})
            for _ in range(8):
                st=await pg.evaluate(m)
                if prev and st['me_px']: jumps.append(math.dist(prev,st['me_px']))
                prev=st['me_px'];await pg.wait_for_timeout(110)
        print('pas à l\'écran entre échantillons (px) : max',round(max(jumps),1),'médiane',round(sorted(jumps)[len(jumps)//2],1))
        await b.close()
asyncio.run(main())
