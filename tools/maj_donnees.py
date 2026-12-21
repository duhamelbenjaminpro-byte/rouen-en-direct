"""Met à jour data/d.json et data/tt.json depuis l'offre officielle du réseau Astuce (GTFS de la Métropole).

Usage : python3 tools/maj_donnees.py [dossier_gtfs]     (sans argument : télécharge l'offre en cours)

Le réseau republie son offre plusieurs fois par mois et renumérote alors toutes ses courses.
Les index de tracés et d'arrêts déjà en place sont conservés (l'apprentissage enregistré sur les téléphones et
data/proteges.json s'appuient dessus) ; les nouveaux tracés et arrêts sont ajoutés à la fin.
Rien n'est écrit si le résultat paraît anormal."""
import collections, csv, datetime, io, json, math, os, subprocess, sys, tempfile, zipfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
URL = 'https://api.mrn.cityway.fr/dataflow/offre-tc/download?provider=ASTUCE&dataFormat=gtfs&dataProfil=ASTUCE'
KX, KY = 111_320.0 * 0.651_294, 111_320.0
REFS = os.path.join(ROOT, 'tools', 'traces_ref.json')

if len(sys.argv) > 1:
    src = sys.argv[1]
else:
    src = tempfile.mkdtemp()
    z = subprocess.run(['curl', '-sfL', '-m', '180', URL], capture_output=True, check=True).stdout
    with zipfile.ZipFile(io.BytesIO(z)) as f:
        for n in ('routes.txt', 'trips.txt', 'stops.txt', 'stop_times.txt', 'shapes.txt', 'calendar_dates.txt', 'feed_info.txt'):
            open(os.path.join(src, n), 'wb').write(f.read(n))


def rd(f):
    return csv.DictReader(open(os.path.join(src, f), encoding='utf-8-sig'))


def sec(h):
    a, b, c = h.split(':')
    return int(a) * 3600 + int(b) * 60 + int(c)


def seg(p, a, b):
    ax, ay, bx, by, x, y = a[1] * KX, a[0] * KY, b[1] * KX, b[0] * KY, p[1] * KX, p[0] * KY
    dx, dy = bx - ax, by - ay
    L = dx * dx + dy * dy
    t = max(0, min(1, ((x - ax) * dx + (y - ay) * dy) / L)) if L else 0
    return math.hypot(x - ax - t * dx, y - ay - t * dy)


def simplify(P, eps=4.0):
    keep, todo = {0, len(P) - 1}, [(0, len(P) - 1)]
    while todo:
        i, j = todo.pop()
        if j - i < 2:
            continue
        k, m = max(((k, seg(P[k], P[i], P[j])) for k in range(i + 1, j)), key=lambda x: x[1])
        if m > eps:
            keep.add(k)
            todo += [(i, k), (k, j)]
    return [P[k] for k in sorted(keep)]


def enc(P):
    out, la, lo = [], 0, 0
    for a, b in P:
        a, b = round(a * 1e5), round(b * 1e5)
        out += [a - la, b - lo]
        la, lo = a, b
    return out


old = json.load(open(os.path.join(ROOT, 'data', 'd.json')))
refs = json.load(open(REFS))  # empreinte du tracé publié -> index
routes = [r for r in rd('routes.txt') if r['agency_id'] == 'TCAR']
rset = {r['route_id'] for r in routes}
trips = {t['trip_id']: t for t in rd('trips.txt') if t['route_id'] in rset}

# tracés
used = {t['shape_id'] for t in trips.values()}
raw = collections.defaultdict(list)
for p in rd('shapes.txt'):
    if p['shape_id'] in used:
        raw[p['shape_id']].append((int(p['shape_pt_sequence']), round(float(p['shape_pt_lat']), 5), round(float(p['shape_pt_lon']), 5)))
sh, shi, added = old['sh'], {}, 0
for s in sorted(raw):
    P = [x[1:] for x in sorted(raw[s])]
    k = ' '.join(map(str, enc(P)))
    k = __import__('hashlib').sha1(k.encode()).hexdigest()[:16]
    if k not in refs:
        refs[k] = len(sh)
        sh.append(enc(simplify(P)))
        added += 1
    shi[s] = refs[k]

# arrêts et horaires
sid = dict(old['sid'])
info = {s['stop_id']: s for s in rd('stops.txt')}
S = old['s']
st = collections.defaultdict(list)
rstops = collections.defaultdict(set)
for x in rd('stop_times.txt'):
    t = trips.get(x['trip_id'])
    if not t:
        continue
    k = x['stop_id'].split(':', 1)[1]
    if k not in sid:
        sid[k] = len(S)
        S.append(None)
    i = sid[k]
    st[x['trip_id']].append((int(x['stop_sequence']), i, sec(x['departure_time'])))
    rstops[t['route_id']].add(i)
wa = []
for k, i in sid.items():
    q = info.get('TCAR:' + k)
    if q:
        S[i] = [q['stop_name'], round(float(q['stop_lat']), 5), round(float(q['stop_lon']), 5)]
        if q['wheelchair_boarding'] == '1':
            wa.append(i)

heads = list(old['hd'])
for h in sorted({t['trip_headsign'] for t in trips.values()}):
    if h not in heads:
        heads.append(h)
hx = {h: i for i, h in enumerate(heads)}

R = {}
for r in routes:
    k = r['route_id'].split(':')[1]
    ts = [t for t in trips.values() if t['route_id'] == r['route_id']]
    s = sorted({shi[t['shape_id']] for t in ts if t['shape_id'] in shi})
    dirs = []
    for d in '01':
        c = collections.Counter(t['trip_headsign'] for t in ts if t['direction_id'] == d)
        dirs.append(c.most_common(1)[0][0] if c else '')
    R[k] = {'n': r['route_short_name'], 'l': r['route_long_name'], 'c': r['route_color'] or '777777', 'tc': r.get('route_text_color') or '',
            't': int(r['route_type']), 's': s, 'h': dirs, 'st': sorted(rstops[r['route_id']])}
    # tracés dessinés sur la carte : les mêmes qu'avant, même si un doublon identique a changé d'index
    same = {json.dumps(sh[x]): x for x in s}
    ds = [same[json.dumps(sh[x])] for x in old['r'].get(k, {}).get('ds', []) if json.dumps(sh[x]) in same]
    R[k]['ds'] = ds or s[:1]

svc = collections.defaultdict(set)
for c in rd('calendar_dates.txt'):
    if c['exception_type'] == '1':
        svc[c['service_id']].add(c['date'])
day = lambda x: datetime.date(int(x[:4]), int(x[4:6]), int(x[6:]))
d0s = min(x for v in svc.values() for x in v)
svl = sorted(svc)
svi = {s: i for i, s in enumerate(svl)}


def delta(l):
    return [l[0]] + [b - a for a, b in zip(l, l[1:])] if l else []


sq, oq, SQ, OQ, pats = [], [], {}, {}, {}
T = {}
for tid, l in st.items():
    l.sort()
    t, t0 = trips[tid], l[0][2]
    if t0 % 60 or any((x[2] - t0) % 60 for x in l):
        l = [(a, b, c // 60 * 60) for a, b, c in l]
        t0 = l[0][2]
    n = tid.split(':')[1]
    s, h = shi.get(t['shape_id'], -1), hx[t['trip_headsign']]
    T[n] = [s, h]
    a, b = tuple(x[1] for x in l), tuple(delta([(x[2] - t0) // 60 for x in l]))
    pats.setdefault((t['route_id'].split(':')[1], a, b, s, h), []).append((t0 // 60, svi.get(t['service_id'], -1), int(n)))
P = []
for (rk, a, b, s, h), tr in pats.items():
    ia = SQ.setdefault(a, len(SQ))
    ib = OQ.setdefault(b, len(OQ))
    flat, pk = [], 0
    for m, v, n in sorted(tr):
        flat += [m, v, n - pk]
        pk = n
    P.append([rk, ia, ib, s, h, flat])
tt = {'d0': d0s, 'sv': [delta(sorted((day(x) - day(d0s)).days for x in svc[s])) for s in svl], 'sq': [list(x) for x in SQ], 'oq': [list(x) for x in OQ], 'p': P}

v = next(iter(rd('feed_info.txt')), {})
new = {'r': R, 'sh': sh, 'hd': heads, 't': T, 's': S, 'sid': sid, 'v': v, 'wa': sorted(wa), 'nbB': old['nbB'], 'nbS': [x for x in old['nbS'] if x[0] in R]}

# contrôles avant écriture
last = max(x for q in svc.values() for x in q)
today = datetime.date.today().strftime('%Y%m%d')
lost = set(old['r']) - set(R)
ok = len(T) > 0.5 * len(old['t']) and len(R) >= 60 and len(lost) <= 8 and d0s <= today <= last and all(S) and all(x[0] >= 0 for x in T.values())
print(f"offre {v.get('feed_version')} du {v.get('feed_start_date')} (avant : {old['v'].get('feed_version')}) ; {len(R)} lignes, {len(T)} courses, {len(S)} arrêts, "
      f"{added} nouveaux tracés, horaires jusqu'au {last}, lignes retirées {sorted(lost)}")
if not ok:
    sys.exit('Résultat anormal : rien écrit')
for f, o in (('data/d.json', new), ('data/tt.json', tt)):
    json.dump(o, open(os.path.join(ROOT, f), 'w'), separators=(',', ':'), ensure_ascii=False)
json.dump(refs, open(REFS, 'w'), separators=(',', ':'))
if added:
    print('Nouveaux tracés : relancer aussi tools/voies_bus.py')
