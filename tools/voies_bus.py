"""Repère, pour chaque tracé de ligne, les tronçons de 100 m qui roulent en site propre (voie réservée aux bus),
d'après OpenStreetMap (highway=busway) lu dans les tuiles vectorielles OpenFreeMap déjà utilisées par la carte.
Sur ces tronçons, l'appli n'applique pas la circulation du moment : les bus n'y sont pas gênés par les voitures.

Limite connue : les couloirs de bus peints sur une chaussée ordinaire (lanes:bus) ne sont pas dans ces tuiles ;
ces portions restent traitées comme exposées à la circulation (choix prudent : on corrige plutôt que pas assez).

Usage : python3 tools/voies_bus.py   (écrit data/proteges.json ; données © contributeurs OpenStreetMap, ODbL)
"""
import gzip, json, math, os, subprocess, sys
import mapbox_vector_tile
from shapely.geometry import LineString, Point
from shapely.strtree import STRtree

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
Z, BIN, NEAR_M, SHARE = 14, 100.0, 9.0, 0.6
KX, KY = 111_320.0 * 0.651_294, 111_320.0

d = json.load(open(os.path.join(ROOT, 'data', 'd.json')))
tj = json.loads(subprocess.run(['curl', '-s', '-m', '20', 'https://tiles.openfreemap.org/planet'], capture_output=True).stdout)
URL = tj['tiles'][0]


def dec(a):
    la = lo = 0
    out = []
    for i in range(0, len(a) - 1, 2):
        la += a[i]; lo += a[i + 1]
        out.append((la / 1e5, lo / 1e5))
    return out


def tile_of(lat, lon):
    n = 2 ** Z
    x = int((lon + 180) / 360 * n)
    y = int((1 - math.log(math.tan(math.radians(lat)) + 1 / math.cos(math.radians(lat))) / math.pi) / 2 * n)
    return x, y


def tile_to_ll(x, y, px, py, ext):
    n = 2 ** Z
    lon = (x + px / ext) / n * 360 - 180
    yy = y + 1 - py / ext  # origine des tuiles : en bas à gauche dans mapbox_vector_tile
    lat = math.degrees(math.atan(math.sinh(math.pi * (1 - 2 * yy / n))))
    return lat, lon


shapes = [dec(s) for s in d['sh']]
tiles = set()
for pts in shapes:
    for la, lo in pts:
        tiles.add(tile_of(la, lo))
print(len(tiles), 'tuiles', file=sys.stderr)

lines = []
for k, (x, y) in enumerate(sorted(tiles)):
    b = subprocess.run(['curl', '-s', '-m', '30', '--compressed', URL.format(z=Z, x=x, y=y)], capture_output=True).stdout
    try:
        b = gzip.decompress(b)
    except OSError:
        pass
    if not b:
        continue
    t = mapbox_vector_tile.decode(b)
    lay = t.get('transportation')
    if not lay:
        continue
    ext = lay.get('extent', 4096)
    for f in lay['features']:
        if f['properties'].get('class') not in ('busway', 'bus_guideway'):
            continue
        g = f['geometry']
        parts = [g['coordinates']] if g['type'] == 'LineString' else g['coordinates'] if g['type'] == 'MultiLineString' else []
        for p in parts:
            ll = [tile_to_ll(x, y, px, py, ext) for px, py in p]
            if len(ll) >= 2:
                lines.append(LineString([(lo * KX, la * KY) for la, lo in ll]))
    if k % 40 == 0:
        print(k, len(lines), file=sys.stderr)

tree = STRtree(lines)
out = {}
total = prot = 0
for si, pts in enumerate(shapes):
    if len(pts) < 2:
        continue
    xy = [(lo * KX, la * KY) for la, lo in pts]
    ls = LineString(xy)
    n_bins = int(ls.length // BIN) + 1
    hits = [0] * n_bins
    cnt = [0] * n_bins
    s = 0.0
    while s <= ls.length:
        p = ls.interpolate(s)
        b = int(s // BIN)
        cnt[b] += 1
        near = tree.query(p.buffer(NEAR_M))
        if any(lines[i].distance(p) <= NEAR_M for i in near):
            hits[b] += 1
        s += 20.0
    bins = [b for b in range(n_bins) if cnt[b] and hits[b] / cnt[b] >= SHARE]
    total += n_bins
    prot += len(bins)
    if bins:
        # plages compactes [début, fin] inclusives
        rg = []
        for b in bins:
            if rg and rg[-1][1] == b - 1:
                rg[-1][1] = b
            else:
                rg.append([b, b])
        out[str(si)] = rg

json.dump({'v': 1, 'source': '© contributeurs OpenStreetMap (ODbL), highway=busway via OpenFreeMap', 'bin_m': BIN, 'shapes': out},
          open(os.path.join(ROOT, 'data', 'proteges.json'), 'w'), separators=(',', ':'))
print(f'{len(lines)} voies réservées ; {prot} tronçons protégés sur {total} ({100 * prot / max(total, 1):.1f} %)', file=sys.stderr)
